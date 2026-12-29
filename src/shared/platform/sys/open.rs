//! Opening things for the user: a web link or address in the browser (the Lens
//! hand-off page too: a one-time local link, `serve_once`), a mail window. One launcher for every caller, no shell: the
//! target is always one argv entry. Linux routes through the desktop portal.

use std::io;
use std::process::{Command, Stdio};

fn bad(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, e.to_string())
}

/// The only web address we open by URL: Google, over https.
const GOOGLE: &str = "https://www.google.com/";

/// Open a `https://www.google.com/...` URL in the default browser (Google AI
/// Mode). Same launcher as every link: no shell, the URL is one argv entry.
/// Any other host, scheme or a URL that is not one plain link is refused.
pub fn open_google(url: &str) -> io::Result<()> {
    if !url.starts_with(GOOGLE) || web_host(url).as_deref() != Some("www.google.com") {
        return Err(bad("only https://www.google.com/ URLs can be opened"));
    }
    spawn(std::ffi::OsStr::new(url))
}

/// The host of `url` (lower case, for the chip to show) if `url` is one plain
/// http(s) link, else `None`. The one URL check every opener and chip uses.
///
/// `text` from outside as it may be shown: without control, text-direction and
/// zero-width characters (they can make it read as something else), on one line.
pub fn visible(text: &str) -> String {
    // Whitespace first: '\n' is also a control, but it separates words.
    let hidden = |c: char| {
        !c.is_whitespace()
            && (c.is_control()
                || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200B}'..='\u{200F}')
                || matches!(
                    c,
                    '\u{2060}'..='\u{2064}' | '\u{061C}' | '\u{FEFF}' | '\u{00AD}' | '\u{180E}'
                ))
    };
    let kept: String = text.chars().filter(|&c| !hidden(c)).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Strict on purpose, so a browser can't read another host than the one we show:
/// scheme http or https (any case), then only `host[:port]`: no userinfo ('@'),
/// '%', '\\' or quotes; the host is LDH labels, IPv4 or a bracketed IPv6 literal.
/// The path, query and fragment hold only RFC 3986 unreserved/reserved bytes and
/// `%XX` escapes (so no spaces, controls, '\\', '"' or non-ASCII anywhere).
pub fn web_host(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")) {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let tail_ok = tail.bytes().enumerate().all(|(i, b)| match b {
        b'%' => tail
            .get(i + 1..i + 3)
            .is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit())),
        _ => crate::features::circle::actions::entities::url_byte(b),
    });
    tail_ok.then(|| crate::features::circle::actions::entities::host_name(authority))?
}

/// Open a link the user clicked (link chip, QR chip) in the default
/// browser. Only http(s): never a file, a script or another app's scheme.
pub fn open_link(url: &str) -> io::Result<()> {
    if web_host(url).is_none() {
        return Err(bad("only http(s) links can be opened"));
    }
    spawn(std::ffi::OsStr::new(url))
}

/// Open a file or folder we wrote in its default app (the "Exported" card's Open).
pub fn open_file(path: &std::path::Path) -> io::Result<()> {
    spawn(super::super::package::shareable(path).as_os_str())
}

/// "Open with..." (owner, 2026-11-24): the SYSTEM's own chooser for `path`, like right-clicking
/// a file in the file manager. Windows: the Open with dialog (`SHOpenWithDialog`); Linux: the
/// OpenURI portal with `ask` (the desktop's app chooser). No list of ours. Blocks while the
/// dialog is up on Windows: call it off the UI thread.
pub fn open_with(path: &std::path::Path) -> io::Result<()> {
    let path = &super::super::package::shareable(path); // a packaged copy's private file, as others see it
    #[cfg(test)]
    {
        LAUNCHED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("open-with:{}", path.display()));
        Ok(())
    }
    #[cfg(all(windows, not(test)))]
    {
        use windows::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
        };
        use windows::Win32::UI::Shell::{
            OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPEN_AS_INFO_FLAGS, OPENASINFO, SHOpenWithDialog,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId,
        };
        use windows::core::{HSTRING, PCWSTR};
        let file = HSTRING::from(path.as_os_str());
        // The dialog needs an STA thread (this one is fresh and ours). Uninitialise only what we
        // initialised (a thread already in another mode keeps its own).
        // SAFETY: plain COM init on this thread, undone below when it succeeded.
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        // The owner: our own window in front (the thumbnail the user just pressed), if there is one.
        // SAFETY: both calls only read.
        let owner = unsafe {
            let front = GetForegroundWindow();
            let mut pid = 0u32;
            GetWindowThreadProcessId(front, Some(&mut pid));
            (!front.is_invalid() && pid == std::process::id()).then_some(front)
        };
        let info = OPENASINFO {
            pcszFile: PCWSTR(file.as_ptr()),
            pcszClass: PCWSTR::null(),
            oaifInFlags: OPEN_AS_INFO_FLAGS(OAIF_EXEC.0 | OAIF_ALLOW_REGISTRATION.0),
        };
        // SAFETY: `info` and the string it points to live through the call.
        let done = unsafe { SHOpenWithDialog(owner, &info) }.map_err(io::Error::other);
        if com {
            // SAFETY: pairs the successful CoInitializeEx above.
            unsafe { CoUninitialize() };
        }
        done
    }
    #[cfg(all(target_os = "linux", not(test)))]
    {
        open_uri_asking(&file_uri(path)).map_err(io::Error::other)
    }
    #[cfg(not(any(windows, target_os = "linux", test)))]
    {
        open_file(path)
    }
}

/// Show `path` in the file manager with it selected: Explorer on Windows, the
/// FileManager1 D-Bus service on Linux, else (or when that fails) the folder that
/// holds it (a folder `path` is shown inside its parent).
pub fn show_in_folder(path: &std::path::Path) -> io::Result<()> {
    let path = &super::super::package::shareable(path);
    #[cfg(all(windows, not(test)))]
    if test_browser().is_none() {
        use std::os::windows::process::CommandExt;
        let mut explorer = Command::new("explorer.exe");
        explorer.raw_arg(explorer_select_arg(path)); // (our own quoting: names hold commas)
        return reap(&mut explorer);
    }
    #[cfg(all(target_os = "linux", not(test)))]
    if test_browser().is_none() {
        match show_items(&file_uri(path)) {
            Ok(()) => return Ok(()),
            Err(e) => {
                crate::log!("[opencircle] FileManager1 could not show it ({e}); opening the folder")
            }
        }
    }
    spawn(path.parent().unwrap_or(path).as_os_str())
}

/// Explorer's argument that selects `path`: `/select,"<path>"`. The quotes keep a comma or
/// a space in the name from splitting it (Explorer reads the first comma only).
#[cfg_attr(not(windows), allow(dead_code))]
fn explorer_select_arg(path: &std::path::Path) -> String {
    format!("/select,\"{}\"", path.display())
}

/// `path` as the `file://` URI FileManager1 takes: everything but unreserved bytes and `/`
/// percent-encoded.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn file_uri(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    let mut uri = String::from("file://");
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                uri.push(b as char)
            }
            _ => uri.push_str(&format!("%{b:02X}")),
        }
    }
    uri
}

/// FileManager1.ShowItems: the file manager opens the folder with `uri` selected.
#[cfg(all(target_os = "linux", not(test)))]
fn show_items(uri: &str) -> Result<(), String> {
    use crate::shared::platform::capture::portal;
    use gtk::gio::{Cancellable, DBusCallFlags};
    use gtk::glib::ToVariant;

    let args = (vec![uri.to_string()], "").to_variant();
    portal::session_bus()?
        .call_sync(
            Some("org.freedesktop.FileManager1"),
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1",
            "ShowItems",
            Some(&args),
            None,
            DBusCallFlags::NONE,
            5000,
            None::<&Cancellable>,
        )
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Open a new message to `address` (the email chip) in the default
/// mail app. `address` must be a plain address: no `?subject=`, `&`/`=` headers,
/// `%` escapes that could smuggle them in, or anything but printable ASCII.
pub fn open_mailto(address: &str) -> io::Result<()> {
    let plain = address
        .bytes()
        .all(|b| b.is_ascii_graphic() && !b"%?&=#".contains(&b));
    if !plain || !crate::features::circle::actions::entities::is_email(address) {
        return Err(bad("not an email address"));
    }
    spawn(std::ffi::OsStr::new(&format!("mailto:{address}")))
}

/// Debug builds only: tests and manual runs point this at a script that
/// gets the target as its one argument, so no real browser opens.
fn test_browser() -> Option<std::ffi::OsString> {
    #[cfg(debug_assertions)]
    return std::env::var_os("OPENCIRCLE_TEST_BROWSER");
    #[cfg(not(debug_assertions))]
    None
}

/// Tests: every target `spawn` was asked to open (none is really opened), newest last.
#[cfg(test)]
static LAUNCHED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
pub(crate) fn launched() -> Vec<String> {
    LAUNCHED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn spawn(target: &std::ffi::OsStr) -> io::Result<()> {
    #[cfg(windows)]
    hand_off_foreground();
    if let Some(program) = test_browser() {
        return reap(Command::new(program).arg(target));
    }
    #[cfg(test)]
    {
        LAUNCHED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(target.to_string_lossy().into_owned());
        Ok(())
    }
    #[cfg(not(test))]
    {
        #[cfg(target_os = "linux")]
        if open_on_linux(target) {
            return Ok(());
        }
        reap(&mut launcher(target))
    }
}

/// How Linux hands `target` to the desktop.
#[cfg(any(target_os = "linux", test))]
#[derive(Debug, PartialEq, Eq)]
enum Route {
    /// A web link or `mailto:`: the desktop portal (OpenURI), which finds the
    /// browser itself. `xdg-open` fetches the page and opens its source in a text
    /// editor when no https handler is set (Ubuntu 26.04 out of the box).
    Portal,
    /// Anything else: the plain launcher.
    Command,
}

#[cfg(any(target_os = "linux", test))]
fn route(target: &str) -> Route {
    if web_host(target).is_some() || target.starts_with("mailto:") {
        Route::Portal
    } else {
        Route::Command
    }
}

/// Opens `target` by its [`Route`]; `false` = fall back to `xdg-open` (logged).
#[cfg(target_os = "linux")]
#[cfg_attr(test, allow(dead_code))] // tests record the target instead (`spawn`)
fn open_on_linux(target: &std::ffi::OsStr) -> bool {
    let Some(target) = target.to_str() else {
        return false;
    };
    let opened = match route(target) {
        Route::Portal => open_uri(target),
        Route::Command => return false,
    };
    if let Err(e) = &opened {
        crate::log!("[opencircle] cannot open a link through the desktop ({e}); trying xdg-open");
    }
    opened.is_ok()
}

#[cfg(target_os = "linux")]
#[cfg_attr(test, allow(dead_code))]
fn open_uri(uri: &str) -> Result<(), String> {
    portal_open(uri, false)
}

/// OpenURI with `ask`: the desktop shows its app chooser even when a default app is set.
#[cfg(target_os = "linux")]
#[cfg_attr(test, allow(dead_code))]
fn open_uri_asking(uri: &str) -> Result<(), String> {
    portal_open(uri, true)
}

#[cfg(target_os = "linux")]
#[cfg_attr(test, allow(dead_code))]
fn portal_open(uri: &str, ask: bool) -> Result<(), String> {
    use crate::shared::platform::capture::portal;
    use gtk::gio::{Cancellable, DBusCallFlags};
    use gtk::glib::{ToVariant, VariantDict};

    let options = VariantDict::new(None);
    if ask {
        options.insert("ask", true);
    }
    let args = ("", uri, options).to_variant();
    portal::session_bus()?
        .call_sync(
            Some(portal::DESKTOP),
            portal::PATH,
            "org.freedesktop.portal.OpenURI",
            "OpenURI",
            Some(&args),
            None,
            DBusCallFlags::NONE,
            5000,
            None::<&Cancellable>,
        )
        .map(drop)
        .map_err(|e| e.to_string())
}

/// The property that marks a window of ours as one that stays above the browser a hand-off starts.
#[cfg(windows)]
const STAY_TOPMOST: windows::core::PCWSTR = windows::core::w!("OpenCircle.stay_topmost");

/// Windows: the window `hwnd` (ours: the Steps strip) is put back in the topmost band after a
/// hand-off to the browser drops the overlay and what it owns out of it.
#[cfg(windows)]
pub fn mark_stay_topmost(hwnd: isize) {
    // SAFETY: a property of ours on a live window of ours.
    unsafe {
        use windows::Win32::Foundation::{HANDLE, HWND};
        let _ = windows::Win32::UI::WindowsAndMessaging::SetPropW(
            HWND(hwnd as *mut _),
            STAY_TOPMOST,
            Some(HANDLE(std::ptr::dangling_mut())),
        );
    }
}

/// After a hand-off: does the window go back to topmost? Only a marked window of ours that is shown
/// and dropped out of the band (never an unpinned chat or a file dialog the overlay owns).
#[cfg_attr(not(windows), allow(dead_code))]
fn raise_after_hand_off(ours: bool, visible: bool, topmost: bool, marked: bool) -> bool {
    ours && visible && !topmost && marked
}

#[cfg(test)]
#[test]
fn only_the_marked_strip_goes_back_to_topmost_after_a_hand_off() {
    assert!(raise_after_hand_off(true, true, false, true));
    assert!(
        !raise_after_hand_off(true, true, false, false),
        "an unpinned chat"
    );
    assert!(
        !raise_after_hand_off(true, true, true, true),
        "still topmost"
    );
    assert!(!raise_after_hand_off(true, false, false, true), "hidden");
    assert!(
        !raise_after_hand_off(false, true, false, true),
        "another app's"
    );
}

/// Windows: a click on `hwnd` (ours) activates it (`on`) or never does (`WS_EX_NOACTIVATE`): the
/// one place the style bit is set, for every widget and the live layer.
#[cfg(windows)]
pub fn set_activatable(hwnd: isize, on: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_NOACTIVATE,
    };
    let hwnd = HWND(hwnd as *mut _);
    // SAFETY: a live window of this process; one style bit.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let bit = WS_EX_NOACTIVATE.0 as isize;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, if on { ex & !bit } else { ex | bit });
    }
}

/// Windows: `hwnd` at the top of the topmost band, not activated. Also used after a hand-off to
/// the browser dropped the overlay (and the windows it owns) out of that band.
#[cfg(windows)]
pub fn raise_topmost(hwnd: isize) {
    let _ = try_raise_topmost(hwnd);
}

/// `raise_topmost`, with the OS's answer.
#[cfg(windows)]
pub fn try_raise_topmost(hwnd: isize) -> windows::core::Result<()> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };
    // SAFETY: a live window of this process; the flags change only its z-order.
    unsafe {
        SetWindowPos(
            HWND(hwnd as *mut _),
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    }
}

/// Windows keeps a new window behind the always-on-top overlay, and only lets a
/// process take the foreground if the foreground process allows it. Before the
/// browser starts: allow any process to take the foreground, and drop our own
/// full-screen overlay out of the topmost band (the next `show` re-asserts it).
/// The overlay then closes (`Ui::close`), so nothing of ours stays on screen.
/// The live layer (click-through) and small pins are left alone.
#[cfg(windows)]
fn hand_off_foreground() {
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        ASFW_ANY, AllowSetForegroundWindow, EnumWindows, GWL_EXSTYLE, GetSystemMetrics,
        GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, HWND_NOTOPMOST, IsWindowVisible,
        SM_CXSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT,
    };
    use windows::core::BOOL;

    unsafe extern "system" fn each(hwnd: HWND, _: LPARAM) -> BOOL {
        // SAFETY: plain queries on a window handle EnumWindows just gave us.
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let mut r = RECT::default();
            let big = GetWindowRect(hwnd, &mut r).is_ok()
                && (r.right - r.left) * 10 >= GetSystemMetrics(SM_CXSCREEN) * 9;
            if pid == std::process::id()
                && IsWindowVisible(hwnd).as_bool()
                && ex & WS_EX_TOPMOST.0 != 0
                && ex & WS_EX_TRANSPARENT.0 == 0
                && big
            {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_NOTOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        BOOL(1)
    }

    // The Steps strip (P-09), owned by the overlay, left the topmost band with it: back in it,
    // so it stays above the browser. Only windows marked `mark_stay_topmost` (an unpinned AI
    // chat, owned too, is deliberately a normal window).
    unsafe extern "system" fn again(hwnd: HWND, _: LPARAM) -> BOOL {
        use windows::Win32::UI::WindowsAndMessaging::GetPropW;
        // SAFETY: plain queries on a window handle EnumWindows just gave us.
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if raise_after_hand_off(
                pid == std::process::id(),
                IsWindowVisible(hwnd).as_bool(),
                ex & WS_EX_TOPMOST.0 != 0,
                !GetPropW(hwnd, STAY_TOPMOST).is_invalid(),
            ) {
                raise_topmost(hwnd.0 as isize);
            }
        }
        BOOL(1)
    }

    // SAFETY: plain Win32 calls; `each` and `again` keep no state.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = EnumWindows(Some(each), LPARAM(0));
        let _ = EnumWindows(Some(again), LPARAM(0));
    }
}

/// A Windows Settings page (`ms-settings:...`), through the same launcher as links.
#[cfg(windows)]
pub fn open_system_settings(uri: &str) -> io::Result<()> {
    reap(&mut launcher(std::ffi::OsStr::new(uri)))
}

/// Opens the OS microphone privacy / sound settings page:
/// Windows: ms-settings:privacy-microphone; Linux: GNOME / KDE / PulseAudio sound settings.
pub fn open_mic_privacy_settings() -> io::Result<()> {
    #[cfg(windows)]
    {
        open_system_settings("ms-settings:privacy-microphone")
    }
    #[cfg(not(windows))]
    {
        for (bin, args) in [
            ("gnome-control-center", &["sound"][..]),
            ("kcmshell6", &["kcm_pulseaudio"][..]),
            ("kcmshell5", &["kcm_pulseaudio"][..]),
            ("pavucontrol", &[][..]),
        ] {
            let mut c = Command::new(bin);
            c.args(args);
            if reap(&mut c).is_ok() {
                return Ok(());
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no desktop sound settings command found",
        ))
    }
}

/// The OS command that opens `target` in the default app. `target` is its one
/// argument: no shell, so nothing in it can be read as an option or a command.
fn launcher(target: &std::ffi::OsStr) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler").arg(target);
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new("xdg-open");
        c.arg(target);
        c
    }
}

fn reap(cmd: &mut Command) -> io::Result<()> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Reap it without blocking: xdg-open can stay alive while the browser runs.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R02-20: Open with is one function that asks the system's chooser for the file (a test
    /// records the ask instead of opening a dialog).
    #[test]
    fn r02_20_open_with_asks_the_system_chooser_for_the_file() {
        open_with(std::path::Path::new("/tmp/clip.mp4")).unwrap();
        assert!(launched().contains(&"open-with:/tmp/clip.mp4".to_string()));
    }

    /// W108: Show in folder's arguments, built by pure helpers for both OS branches.
    #[test]
    fn show_in_folder_arguments_are_quoted_and_encoded() {
        use std::path::Path;
        assert_eq!(
            explorer_select_arg(Path::new(r"C:\Users\a b\steps,1\p.png")),
            r#"/select,"C:\Users\a b\steps,1\p.png""#
        );
        assert_eq!(
            file_uri(Path::new("/home/a b/steps,1/p é.png")),
            "file:///home/a%20b/steps%2C1/p%20%C3%A9.png"
        );
    }

    #[test]
    fn open_link_takes_only_plain_http_urls() {
        for (ok, host) in [
            ("https://example.com", "example.com"),
            ("http://example.com/a?b=c&d=e#f", "example.com"),
            ("https://192.168.0.1:8080/x", "192.168.0.1"),
            ("HTTPS://Example.COM/Path", "example.com"),
            ("https://[::1]:8443/x", "[::1]"),
            ("https://medium.com/@user/post", "medium.com"),
            ("https://a.io/x%20y?q=%E2%82%AC#top", "a.io"),
            (
                "https://en.wikipedia.org/wiki/Rust_(language)",
                "en.wikipedia.org",
            ),
            ("https://example.com:65535", "example.com"),
        ] {
            assert_eq!(web_host(ok).as_deref(), Some(host), "{ok:?}");
        }
        for bad in [
            "ftp://example.com",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "mailto:a@b.com",
            "data:text/html,x",
            "https://",
            "https:// example.com",
            "https://exa mple.com",
            "https://example.com/a\nb",
            "https://example.com/\u{645}",
            "-x",
            "--help",
            "https:///etc",
            "",
            // userinfo, and the ways browsers and we could disagree on the host
            "https://google.com@evil.com/",
            "https://good.com\\@evil.com",
            "https://good.com%2f@evil.com",
            "https://good.com:443@evil.com",
            "https://@evil.com",
            "https://evil.com\\.good.com/",
            "https://\"good.com\"/",
            "https://good.com'/",
            "https://good.com/\"onmouseover",
            "https://good.com/a\\b",
            "https://good.com/a%2",
            "https://good.com/a%zz",
            "https://good.com/a<b>",
            "https://good.com/a`b",
            "https://ex%61mple.com",
            "https://example.com\u{202e}moc.live",
            "https://example.com:",
            "https://example.com:65536",
            "https://example.com:8a",
            "https://01.2.3.4/",
            "https://999.1.1.1/",
            "https://0x7f.0.0.1/",
            "https://[::1%25eth0]/",
            "https://[not-ip]/",
            "https://localhost/",
            "https://-bad-.com/",
        ] {
            assert_eq!(web_host(bad), None, "{bad:?}");
            assert!(open_link(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn mailto_takes_only_a_plain_address() {
        for bad in [
            "a@b.com?cc=c@d.com",
            "a b@c.com",
            "-oProxyCommand=x",
            "a@b",
            "",
            // percent escapes and query bytes that would add headers
            "a%3Fcc%3Dx@y.com",
            "a%40b@c.com",
            "x%26body%3Dhi@y.com",
            "a&b@c.com",
            "a=b@c.com",
            "a#b@c.com",
            "a@b.com&cc=x@y.com",
            "\u{645}@b.com",
            "a@b.com\n",
        ] {
            assert!(open_mailto(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_launcher_gets_the_target_as_its_one_argument() {
        // No shell: a hostile-looking link stays one argv entry.
        let target = "https://example.com/a b;rm -rf x&y|z$(id)";
        let cmd = launcher(std::ffi::OsStr::new(target));
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args.last().copied(), Some(std::ffi::OsStr::new(target)));
        #[cfg(not(windows))]
        {
            assert_eq!(cmd.get_program(), "xdg-open");
            assert_eq!(args.len(), 1);
        }
        #[cfg(windows)]
        assert_eq!(args.len(), 2); // "url.dll,FileProtocolHandler" + target
    }

    #[test]
    fn links_go_to_the_portal() {
        // A web link or mailto: never goes through xdg-open on Linux (no https
        // handler = the page source in a text editor); the Lens hand-off page
        // is a link too (`serve_once`), so a snap/Flatpak browser gets it.
        for link in [
            "https://github.com/AmerAlreyahi/OpenCircle",
            "HTTP://example.com/a?b=c",
            "mailto:me@example.com",
            "http://127.0.0.1:41234/0123456789abcdef0123456789abcdef",
        ] {
            assert_eq!(route(link), Route::Portal, "{link}");
        }
        for other in [
            "/tmp/opencircle-lens-1-2.html",
            "file:///etc/passwd",
            "-x",
            "ftp://example.com/",
            "",
        ] {
            assert_eq!(route(other), Route::Command, "{other}");
        }
    }

    #[test]
    fn open_url_takes_only_google_https() {
        for bad in [
            "http://www.google.com/search?q=a",
            "https://www.google.com.evil.test/search?q=a",
            "https://evil.test/https://www.google.com/",
            "https://www.google.com/search?q=a b",
            "https://www.google.com/search?q=a\nb",
            "https://www.google.com/search?q=a\"b",
            "https://www.google.com/search?q=a\\b",
            "https://www.google.com/search?q=%zz",
            "file:///etc/passwd",
            "-x",
            "",
        ] {
            assert!(open_google(bad).is_err(), "{bad:?}");
        }
    }
}
