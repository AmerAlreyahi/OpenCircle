//! The windows on screen, for snip (hover a window, click it; Window mode): outer
//! rectangles (with the frame) in physical desktop pixels, topmost first, with
//! their titles. Our own count too (Settings, onboarding, and in Snip the floating
//! widgets: Steps strip, pins, pills, the chat's; owner, 2026-11-10), except the
//! overlay and the screen-sized ones (`no_pick`) and any window of ours that is
//! not in the grab (Windows: kept out of captures; Linux: hidden for it), whose
//! pick would hold what is under it.
//!
//! Windows: `EnumWindows` (z-order) + the DWM extended frame bounds (no invisible
//! resize border). X11: `_NET_CLIENT_LIST_STACKING` + geometry + `_NET_FRAME_EXTENTS`.
//! Native Wayland has no such API: empty (the UI hides Window mode).

/// x, y, width, height: physical desktop px.
pub type WinRect = (i32, i32, u32, u32);

/// One window on screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Win {
    pub rect: WinRect,
    pub title: String,
    /// Windows: its handle (for UI Automation); X11: its id.
    pub handle: isize,
    /// Windows: kept out of captures by its app (display affinity), so a
    /// capture shows it black or not at all. Never set elsewhere.
    pub protected: bool,
}

/// Every visible top-level window, topmost first; empty where unknown.
pub fn list() -> Vec<Win> {
    platform().unwrap_or_else(|e| {
        crate::log!("[opencircle] window list unavailable: {e}");
        Vec::new()
    })
}

/// Windows: set on our windows that are never a snip target (the overlay and
/// its window on every other screen, the live layer): `no_pick`.
#[cfg(windows)]
const NO_PICK: windows::core::PCWSTR = windows::core::w!("OpenCircle.no_pick");
/// X11: the same mark, a property on the window.
#[cfg(target_os = "linux")]
const NO_PICK_X11: &str = "_OPENCIRCLE_NO_PICK";

/// The window `handle` (one of ours; Windows: its HWND, X11: its id) is left out of
/// `list` from now on.
pub fn no_pick(handle: isize) {
    #[cfg(windows)]
    // SAFETY: a property of ours on a live window of ours.
    unsafe {
        use windows::Win32::Foundation::{HANDLE, HWND};
        let _ = windows::Win32::UI::WindowsAndMessaging::SetPropW(
            HWND(handle as *mut _),
            NO_PICK,
            Some(HANDLE(std::ptr::dangling_mut())),
        );
    }
    #[cfg(target_os = "linux")]
    if let Err(e) = x11_no_pick(handle as u32) {
        crate::log!("[opencircle] no_pick: {e}");
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = handle;
}

#[cfg(target_os = "linux")]
fn x11_no_pick(window: u32) -> Result<(), String> {
    use xcb::{XidNew, x};
    let (conn, _) = xcb::Connection::connect(None).map_err(|e| e.to_string())?;
    let atom = conn
        .wait_for_reply(conn.send_request(&x::InternAtom {
            only_if_exists: false,
            name: NO_PICK_X11.as_bytes(),
        }))
        .map_err(|e| format!("{e:?}"))?
        .atom();
    let window = x::Window::new(window); // the id of a live X11 window of ours
    conn.send_and_check_request(&x::ChangeProperty {
        mode: x::PropMode::Replace,
        window,
        property: atom,
        r#type: x::ATOM_CARDINAL,
        data: &[1u32],
    })
    .map_err(|e| format!("{e:?}"))
}

/// Snip (owner, 2026-11-10): our floating widgets (Steps strip, pins, pills, the
/// chat's) are in this one grab, so a hover + click picks one like any window, and
/// `list` has them; every other capture still leaves them out
/// (`shared::platform::windows::keep_out`). Windows: each one's capture exclusion is
/// lifted until the guard drops (then back on); the grab follows the next screen
/// composition. Linux: nothing here (the UI leaves them on screen until Snip's
/// grab is over, `App::capture`).
#[must_use]
pub struct InGrab(#[cfg_attr(not(windows), allow(dead_code))] Vec<isize>);

pub fn widgets_in_grab() -> InGrab {
    #[cfg(windows)]
    {
        let lifted = win::lift_exclusion();
        if !lifted.is_empty() {
            // the exclusion goes with the next composition: two, so the grab's
            // frame surely has them
            // SAFETY: plain calls.
            unsafe {
                let _ = windows::Win32::Graphics::Dwm::DwmFlush();
                let _ = windows::Win32::Graphics::Dwm::DwmFlush();
            }
        }
        InGrab(lifted)
    }
    #[cfg(not(windows))]
    InGrab(Vec::new())
}

impl Drop for InGrab {
    fn drop(&mut self) {
        #[cfg(windows)]
        win::exclude(&self.0);
    }
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetPropW, GetWindowDisplayAffinity, GetWindowThreadProcessId, IsWindowVisible,
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };
    use windows::core::BOOL;

    /// Every visible window of ours kept out of captures and not `no_pick` (the
    /// floating widgets): in captures now. Their handles, to `exclude` again.
    pub(super) fn lift_exclusion() -> Vec<isize> {
        unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> BOOL {
            // SAFETY: `out` is the `&mut Vec` passed to EnumWindows below, alive for
            // the call; plain queries on a window handle EnumWindows just gave us,
            // and the affinity of a window of this process.
            unsafe {
                let out = &mut *(out.0 as *mut Vec<isize>);
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                let mut affinity = 0;
                let _ = GetWindowDisplayAffinity(hwnd, &mut affinity);
                if pid == std::process::id()
                    && IsWindowVisible(hwnd).as_bool()
                    && GetPropW(hwnd, super::NO_PICK).is_invalid()
                    && affinity == WDA_EXCLUDEFROMCAPTURE.0
                    && SetWindowDisplayAffinity(hwnd, WDA_NONE).is_ok()
                {
                    out.push(hwnd.0 as isize);
                }
            }
            BOOL(1)
        }
        let mut out: Vec<isize> = Vec::new();
        // SAFETY: `each` only uses `out` during this call.
        let _ = unsafe { EnumWindows(Some(each), LPARAM((&raw mut out) as isize)) };
        out
    }

    /// The windows `lift_exclusion` gave: out of captures again (a closed one's
    /// call just fails).
    pub(super) fn exclude(windows: &[isize]) {
        for &h in windows {
            // SAFETY: a handle of a window of ours; a stale one just fails.
            let done =
                unsafe { SetWindowDisplayAffinity(HWND(h as *mut _), WDA_EXCLUDEFROMCAPTURE) };
            if let Err(e) = done {
                crate::log!("[opencircle] window affinity: {e}");
            }
        }
    }
}

/// Windows: which visible, not minimised window is a snip target, like iTop's:
/// every normal one, OpenCircle's own (Settings, onboarding, the floating widgets
/// while `widgets_in_grab` has them in) unless `no_pick` (marked: the overlay; or
/// out of the grab: a floating widget outside Snip), and the taskbar; not the desktop (Progman /
/// WorkerW: over the wallpaper and its icons the target is the screen) nor
/// another app's tool windows (invisible helpers, floating palettes) nor its
/// click-through ones (`through`: WS_EX_TRANSPARENT, e.g. a GPU overlay or a
/// screen tint over a whole monitor; a click goes to what is under them).
#[cfg_attr(not(windows), allow(dead_code))]
fn listed(class: &str, tool: bool, ours: bool, no_pick: bool, through: bool) -> bool {
    let taskbar = matches!(class, "Shell_TrayWnd" | "Shell_SecondaryTrayWnd");
    let desktop = matches!(class, "Progman" | "WorkerW");
    match ours {
        true => !no_pick,
        false => !desktop && !through && (!tool || taskbar),
    }
}

/// The rects of the windows their apps keep out of captures (none off Windows).
pub fn protected() -> Vec<WinRect> {
    protected_in(&list())
}

fn protected_in(wins: &[Win]) -> Vec<WinRect> {
    wins.iter()
        .filter(|w| w.protected)
        .map(|w| w.rect)
        .collect()
}

/// A-01: a point (physical px) of the screen a full-screen app covers (a game, F11, a
/// video): the window in front, never the desktop or a maximised window. `None` on
/// Wayland. No handle on the window's process is opened.
pub fn full_screen_app() -> Option<(i32, i32)> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect, IsZoomed,
            WS_CAPTION,
        };
        // SAFETY: plain queries on the foreground window's handle.
        unsafe {
            let h = GetForegroundWindow();
            if h.is_invalid() {
                return None;
            }
            let mut buf = [0u16; 256];
            let n = GetClassNameW(h, &mut buf).max(0) as usize;
            let class = String::from_utf16_lossy(&buf[..n]);
            let mut win = RECT::default();
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..MONITORINFO::default()
            };
            if GetWindowRect(h, &mut win).is_err()
                || !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info)
                    .as_bool()
            {
                return None;
            }
            let m = info.rcMonitor;
            let covers = covers(
                [win.left, win.top, win.right, win.bottom],
                [m.left, m.top, m.right, m.bottom],
            );
            // (a maximised window with a title bar reaches past every edge where the
            // taskbar hides: not a full-screen app)
            let caption = GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
            is_full_screen(covers, IsZoomed(h).as_bool() && caption, &class)
                .then_some(((m.left + m.right) / 2, (m.top + m.bottom) / 2))
        }
    }
    #[cfg(target_os = "linux")]
    {
        use xcb::{XidNew, x};
        let window = x::Window::new(x11_foreground()? as u32);
        let (conn, screen) = xcb::Connection::connect(None).ok()?;
        let root = conn.get_setup().roots().nth(screen as usize)?.root();
        let atom = |name: &str| {
            conn.wait_for_reply(conn.send_request(&x::InternAtom {
                only_if_exists: true,
                name: name.as_bytes(),
            }))
            .ok()
            .map(|r| r.atom())
        };
        // the window manager's state only: a maximised window is as big as the screen too
        let state = conn
            .wait_for_reply(conn.send_request(&x::GetProperty {
                delete: false,
                window,
                property: atom("_NET_WM_STATE")?,
                r#type: x::ATOM_ATOM,
                long_offset: 0,
                long_length: 256,
            }))
            .ok()?;
        let full = atom("_NET_WM_STATE_FULLSCREEN")?;
        if !state.value::<x::Atom>().contains(&full) {
            return None;
        }
        let size = conn
            .wait_for_reply(conn.send_request(&x::GetGeometry {
                drawable: x::Drawable::Window(window),
            }))
            .ok()?;
        let at = conn
            .wait_for_reply(conn.send_request(&x::TranslateCoordinates {
                src_window: window,
                dst_window: root,
                src_x: (size.width() / 2) as i16,
                src_y: (size.height() / 2) as i16,
            }))
            .ok()?;
        Some((at.dst_x().into(), at.dst_y().into()))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    None
}

/// Windows: whether the window in front is a full-screen app: it covers its screen, is
/// no maximised window with a title bar, and is not the desktop nor the shell's own
/// (Start, search, the lock screen, Task View).
#[cfg_attr(not(windows), allow(dead_code))]
fn is_full_screen(covers: bool, maximised: bool, class: &str) -> bool {
    let shell = matches!(
        class,
        "Progman"
            | "WorkerW"
            | "Windows.UI.Core.CoreWindow"
            | "MultitaskingViewFrame"
            | "XamlExplorerHostIslandWindow"
    );
    covers && !maximised && !shell
}

/// The window the user is in (Windows: its handle), read before the overlay shows.
pub fn foreground() -> Option<isize> {
    #[cfg(windows)]
    {
        // SAFETY: plain query.
        let h = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        (!h.is_invalid()).then_some(h.0 as isize)
    }
    #[cfg(target_os = "linux")]
    {
        x11_foreground()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    None
}

/// X11: the window the user is in (`x11_active`), as an id.
#[cfg(target_os = "linux")]
fn x11_foreground() -> Option<isize> {
    use xcb::Xid;
    if super::wayland_session() || std::env::var_os("DISPLAY").is_none() {
        return None;
    }
    let (conn, screen) = xcb::Connection::connect(None).ok()?;
    let root = conn.get_setup().roots().nth(screen as usize)?.root();
    x11_active(&conn, root, false).map(|w| w.resource_id() as isize)
}

/// X11: asks the window manager to activate `window` (EWMH `_NET_ACTIVE_WINDOW`,
/// source 2 = a pager-like tool, so it is honoured).
#[cfg(target_os = "linux")]
fn x11_activate(window: isize) {
    use xcb::{XidNew, x};
    let Ok((conn, screen)) = xcb::Connection::connect(None) else {
        return;
    };
    let Some(root) = conn
        .get_setup()
        .roots()
        .nth(screen as usize)
        .map(|s| s.root())
    else {
        return;
    };
    let Ok(atom) = conn.wait_for_reply(conn.send_request(&x::InternAtom {
        only_if_exists: true,
        name: b"_NET_ACTIVE_WINDOW",
    })) else {
        return;
    };
    let event = x::ClientMessageEvent::new(
        x::Window::new(window as u32),
        atom.atom(),
        x::ClientMessageData::Data32([2, 0, 0, 0, 0]),
    );
    conn.send_request(&x::SendEvent {
        propagate: false,
        destination: x::SendEventDest::Window(root),
        event_mask: x::EventMask::SUBSTRUCTURE_REDIRECT | x::EventMask::SUBSTRUCTURE_NOTIFY,
        event: &event,
    });
    let _ = conn.flush();
}

/// The window the user is in, as far as the OS tells an app (Windows, X11).
/// Facts only: the title, the window class (the browser test) and whether it
/// covers its whole screen (a game's full-screen or borderless window).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Focused {
    pub title: String,
    pub class: String,
    pub covers_screen: bool,
}

/// The window the user is in; `None` on Wayland, which has no such API. Only
/// its title, class and size are read: no handle on the window's process is
/// opened (a game's anti-cheat watches for that).
#[cfg_attr(test, allow(dead_code))] // (tests double it: `FOCUSED_FORCED`)
pub fn focused() -> Option<Focused> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowTextW,
        };
        // SAFETY: plain queries on the foreground window's handle.
        unsafe {
            let h = GetForegroundWindow();
            if h.is_invalid() {
                return None;
            }
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(h, &mut buf).max(0) as usize;
            let title = String::from_utf16_lossy(&buf[..n]);
            let n = GetClassNameW(h, &mut buf).max(0) as usize;
            let class = String::from_utf16_lossy(&buf[..n]);
            let mut win = RECT::default();
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..MONITORINFO::default()
            };
            let covers_screen = GetWindowRect(h, &mut win).is_ok()
                && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info)
                    .as_bool()
                && covers(
                    [win.left, win.top, win.right, win.bottom],
                    [
                        info.rcMonitor.left,
                        info.rcMonitor.top,
                        info.rcMonitor.right,
                        info.rcMonitor.bottom,
                    ],
                );
            Some(Focused {
                title,
                class,
                covers_screen,
            })
        }
    }
    #[cfg(target_os = "linux")]
    {
        use xcb::{XidNew, x};
        if super::wayland_session() || std::env::var_os("DISPLAY").is_none() {
            return None;
        }
        let (conn, screen) = xcb::Connection::connect(None).ok()?;
        let root_info = conn.get_setup().roots().nth(screen as usize)?;
        let root = root_info.root();
        let atom = |name: &str| {
            conn.wait_for_reply(conn.send_request(&x::InternAtom {
                only_if_exists: true,
                name: name.as_bytes(),
            }))
            .ok()
            .map(|r| r.atom())
        };
        let prop = |window, property, r#type| {
            conn.wait_for_reply(conn.send_request(&x::GetProperty {
                delete: false,
                window,
                property,
                r#type,
                long_offset: 0,
                long_length: 256,
            }))
            .ok()
        };
        let active = prop(root, atom("_NET_ACTIVE_WINDOW")?, x::ATOM_WINDOW)?;
        let id = *active.value::<u32>().first().filter(|&&w| w != 0)?;
        let window = x::Window::new(id);
        let title = prop(window, atom("_NET_WM_NAME")?, atom("UTF8_STRING")?)?;
        let title = String::from_utf8_lossy(title.value::<u8>()).into_owned();
        // WM_CLASS = "instance\0class\0": the class is the second name
        let class = prop(window, x::ATOM_WM_CLASS, x::ATOM_STRING)?;
        let class = (class.value::<u8>().split(|&b| b == 0))
            .rfind(|n| !n.is_empty())
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .unwrap_or_default();
        // full-screen by the window manager's state, or a window as big as the
        // screen (a borderless game)
        let fullscreen = match (atom("_NET_WM_STATE"), atom("_NET_WM_STATE_FULLSCREEN")) {
            (Some(state), Some(full)) => prop(window, state, x::ATOM_ATOM)
                .is_some_and(|p| p.value::<x::Atom>().contains(&full)),
            _ => false,
        };
        let big = conn
            .wait_for_reply(conn.send_request(&x::GetGeometry {
                drawable: x::Drawable::Window(window),
            }))
            .is_ok_and(|g| {
                g.width() >= root_info.width_in_pixels()
                    && g.height() >= root_info.height_in_pixels()
            });
        Some(Focused {
            title,
            class,
            covers_screen: fullscreen || big,
        })
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    None
}

/// `win` (left, top, right, bottom) covers all of `screen`.
#[cfg(any(windows, test))]
fn covers(win: [i32; 4], screen: [i32; 4]) -> bool {
    win[0] <= screen[0] && win[1] <= screen[1] && win[2] >= screen[2] && win[3] >= screen[3]
}

// Tests pin the answer (per thread), so a screen drawn with it looks the same
// on every machine (CI has no X display).
#[cfg(test)]
thread_local!(pub static TITLES_FORCED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) });

/// Whether [`focused`] can answer here (Windows, X11): the glossary's
/// "Use for windows named" is shown only then.
pub fn titles_available() -> bool {
    #[cfg(test)]
    if let Some(v) = TITLES_FORCED.with(|c| c.get()) {
        return v;
    }
    #[cfg(windows)]
    return true;
    #[cfg(target_os = "linux")]
    return !super::wayland_session() && std::env::var_os("DISPLAY").is_some();
    #[cfg(not(any(windows, target_os = "linux")))]
    false
}

/// The window read when the last capture started (before the overlay took the
/// focus): what the glossary tells a game, and which one, by.
#[cfg(not(test))]
static CAPTURED: std::sync::Mutex<Option<Focused>> = std::sync::Mutex::new(None);
// Tests: per thread (parallel tests don't overwrite each other), and the OS call
// is a test double.
#[cfg(test)]
thread_local!(pub static CAPTURED: std::cell::RefCell<Option<Focused>> = const { std::cell::RefCell::new(None) });
#[cfg(test)]
thread_local!(pub static FOCUSED_FORCED: std::cell::RefCell<Option<Focused>> = const { std::cell::RefCell::new(None) });

/// Reads [`focused`] now, for [`captured`]. Called once at every capture's entry
/// (`App::capture`), before the overlay takes the focus.
pub fn remember_focused() {
    #[cfg(test)]
    {
        let now = FOCUSED_FORCED.with(|f| f.borrow().clone());
        CAPTURED.with(|c| *c.borrow_mut() = now);
    }
    #[cfg(not(test))]
    {
        *CAPTURED.lock().unwrap_or_else(|e| e.into_inner()) = focused();
    }
}

/// The focused window as the last capture started.
pub fn captured() -> Option<Focused> {
    #[cfg(test)]
    return CAPTURED.with(|c| c.borrow().clone());
    #[cfg(not(test))]
    CAPTURED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Gives the focus back to `foreground()`'s window (the overlay shrank to a pill:
/// the user goes on in their app, e.g. pastes into a chat).
pub fn activate(window: Option<isize>) {
    #[cfg(windows)]
    if let Some(h) = window {
        // SAFETY: plain call on a handle; a stale one just fails.
        let _ = unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(
                windows::Win32::Foundation::HWND(h as *mut _),
            )
        };
    }
    #[cfg(target_os = "linux")]
    if let Some(w) = window {
        x11_activate(w);
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = window;
}

/// What the focus watch does with the foreground window it sees (`refocus_from_strip`).
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Refocus {
    /// The never-activated Steps strip has the focus: back to the user's app.
    Give,
    /// A window of ours that is no strip (the overlay going away): look again.
    Wait,
    /// Another app has it (the user clicked or alt-tabbed, a browser came): hands off.
    Stop,
}

/// The one decision of the focus watch: `ours` = the foreground window is of this process,
/// `no_activate` = it is a never-activated window (the strip, `windows::no_activate`).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn refocus_step(ours: bool, no_activate: bool) -> Refocus {
    match (ours, no_activate) {
        (true, true) => Refocus::Give,
        (true, false) => Refocus::Wait,
        (false, _) => Refocus::Stop,
    }
}

/// What the foreground is, for the watch after a recording's pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Front {
    /// The user's app from before the pick.
    Prior,
    /// One of the recording's own floating widgets (a tool window: bar, ring, outline).
    Widget,
    /// Another window of ours (a dialog, an overlay the user opened): never taken from.
    Ours,
    /// A different app: the user went elsewhere.
    Other,
}

/// The watch after a recording's pick (`refocus_after_pick`), over `ticks` looks: a recording
/// widget holding the keys gives them back (`give`); the user's app in front is watched on (a
/// widget may still open and take them); another window of ours is waited out, never taken from;
/// a different app ends the watch. `look` samples the foreground and waits one beat.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn watch_pick(ticks: u32, look: &mut dyn FnMut() -> Front, give: &mut dyn FnMut()) {
    for _ in 0..ticks {
        match look() {
            Front::Widget => give(),
            Front::Prior | Front::Ours => {}
            Front::Other => break,
        }
    }
}

/// Windows: the overlay of a recording's pick just closed and one of the recording's windows (the
/// bar, the ring, a zone outline) may be given the keys: they go back to the user's app `prior`
/// (the foreground when the capture started), so typing goes on there while it records (K5: the
/// widgets never take the keyboard). Only a recording widget (a tool window of ours) is taken
/// from; a different app in front ends the watch.
pub fn refocus_after_pick(prior: Option<isize>) {
    #[cfg(windows)]
    // SAFETY: plain queries on handles; a stale one just fails.
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetForegroundWindow, GetWindowLongW, GetWindowThreadProcessId,
            WS_EX_TOOLWINDOW,
        };
        // the recording's windows open a moment after the overlay hides: watch for 1.5 s
        let mut look = || {
            let now = GetForegroundWindow();
            let mut pid = 0u32;
            GetWindowThreadProcessId(now, Some(&raw mut pid));
            let front = match (pid == std::process::id(), Some(now.0 as isize) == prior) {
                (_, true) => Front::Prior,
                (true, _) if GetWindowLongW(now, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 => {
                    Front::Widget
                }
                (true, _) => Front::Ours,
                _ => Front::Other,
            };
            std::thread::sleep(std::time::Duration::from_millis(100));
            front
        };
        watch_pick(15, &mut look, &mut || activate(prior));
    }
    #[cfg(not(windows))]
    let _ = prior;
}

/// Windows: the overlay just closed and Windows gave the focus to the Steps strip (a never-activated
/// window of ours, P-09): it goes back to the user's app `prior` (the foreground when the capture
/// started), so typing goes on there. Only the strip is ever taken from: any other window of ours
/// (a countdown, a dialog) keeps its keys, and the first foreign foreground ends the watch.
pub fn refocus_from_strip(prior: Option<isize>) {
    #[cfg(windows)]
    // SAFETY: plain queries on handles; a stale one just fails.
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetForegroundWindow, GetWindowLongW, GetWindowThreadProcessId,
            WS_EX_NOACTIVATE,
        };
        // the hand-over may come a moment after the overlay hides: watch for 1.5 s
        for _ in 0..15 {
            let now = GetForegroundWindow();
            let mut pid = 0u32;
            GetWindowThreadProcessId(now, Some(&raw mut pid));
            match refocus_step(
                pid == std::process::id(),
                GetWindowLongW(now, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 != 0,
            ) {
                Refocus::Give => {
                    activate(prior);
                    break;
                }
                Refocus::Stop => break,
                Refocus::Wait => std::thread::sleep(std::time::Duration::from_millis(100)),
            }
        }
    }
    #[cfg(not(windows))]
    let _ = prior;
}

/// Where one window is, asked again at every frame of a recording that hides an app (R-06).
/// Windows: `GetWindowRect` (the outer rectangle, the invisible resize border too: it hides a
/// little more, never less). X11: the geometry in root coordinates with the window manager's
/// frame, over one connection kept open. Native Wayland has no window positions: `None` always
/// (the UI offers no "Hide app" there, `list` is empty).
#[derive(Default)]
pub struct Follow {
    #[cfg(target_os = "linux")]
    x11: Option<(xcb::Connection, xcb::x::Window, xcb::x::Atom)>,
}

impl Follow {
    /// `handle`'s outer rectangle now, desktop px; `None` when it cannot be read (closed, minimised).
    pub fn rect(&mut self, handle: isize) -> Option<WinRect> {
        #[cfg(windows)]
        // SAFETY: a plain query on a handle; a stale one just fails.
        unsafe {
            use windows::Win32::Foundation::{HWND, RECT};
            use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic};
            let hwnd = HWND(handle as *mut _);
            let mut r = RECT::default();
            if IsIconic(hwnd).as_bool() || GetWindowRect(hwnd, &mut r).is_err() {
                return None;
            }
            (r.right > r.left && r.bottom > r.top).then_some((
                r.left,
                r.top,
                (r.right - r.left) as u32,
                (r.bottom - r.top) as u32,
            ))
        }
        #[cfg(target_os = "linux")]
        {
            use xcb::{XidNew, x};
            if self.x11.is_none() {
                let (conn, screen) = xcb::Connection::connect(None).ok()?;
                let root = conn.get_setup().roots().nth(screen as usize)?.root();
                let atom = conn
                    .wait_for_reply(conn.send_request(&x::InternAtom {
                        only_if_exists: true,
                        name: b"_NET_FRAME_EXTENTS",
                    }))
                    .ok()?
                    .atom();
                self.x11 = Some((conn, root, atom));
            }
            let (conn, root, extents) = self.x11.as_ref()?;
            let window = x::Window::new(handle as u32); // an id `list` gave
            let geometry = conn
                .wait_for_reply(conn.send_request(&x::GetGeometry {
                    drawable: x::Drawable::Window(window),
                }))
                .ok()?;
            let at = conn
                .wait_for_reply(conn.send_request(&x::TranslateCoordinates {
                    src_window: window,
                    dst_window: *root,
                    src_x: 0,
                    src_y: 0,
                }))
                .ok()?;
            let [l, r, t, b] = match conn.wait_for_reply(conn.send_request(&x::GetProperty {
                delete: false,
                window,
                property: *extents,
                r#type: x::ATOM_CARDINAL,
                long_offset: 0,
                long_length: 4,
            })) {
                Ok(e) if e.value::<u32>().len() == 4 => {
                    let v = e.value::<u32>();
                    [v[0], v[1], v[2], v[3]]
                }
                _ => [0; 4],
            };
            Some((
                i32::from(at.dst_x()) - l as i32,
                i32::from(at.dst_y()) - t as i32,
                u32::from(geometry.width()) + l + r,
                u32::from(geometry.height()) + t + b,
            ))
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = handle;
            None
        }
    }
}

#[cfg(target_os = "linux")]
fn platform() -> Result<Vec<Win>, String> {
    use xcb::x;

    if super::wayland_session() || std::env::var_os("DISPLAY").is_none() {
        return Ok(Vec::new());
    }
    let err = |e: xcb::Error| format!("{e:?}");
    let (conn, screen) = xcb::Connection::connect(None).map_err(|e| e.to_string())?;
    let root = conn
        .get_setup()
        .roots()
        .nth(screen as usize)
        .ok_or("no X11 screen")?
        .root();
    let atom = |name: &str| {
        conn.wait_for_reply(conn.send_request(&x::InternAtom {
            only_if_exists: true,
            name: name.as_bytes(),
        }))
        .map(|r| r.atom())
    };
    let (stacking, extents) = (
        atom("_NET_CLIENT_LIST_STACKING").map_err(err)?,
        atom("_NET_FRAME_EXTENTS").map_err(err)?,
    );
    let (name, utf8, pid, marked) = (
        atom("_NET_WM_NAME").map_err(err)?,
        atom("UTF8_STRING").map_err(err)?,
        atom("_NET_WM_PID").map_err(err)?,
        atom(NO_PICK_X11).map_err(err)?,
    );
    if stacking == x::ATOM_NONE {
        return Ok(Vec::new()); // no EWMH window manager
    }
    let property = |window, property, r#type, long_length| {
        conn.wait_for_reply(conn.send_request(&x::GetProperty {
            delete: false,
            window,
            property,
            r#type,
            long_offset: 0,
            long_length,
        }))
    };
    let clients = property(root, stacking, x::ATOM_WINDOW, 4096).map_err(err)?;
    let mut out = Vec::new();
    // Bottom to top in the property: reversed for topmost first.
    for &window in clients.value::<x::Window>().iter().rev() {
        let viewable = conn
            .wait_for_reply(conn.send_request(&x::GetWindowAttributes { window }))
            .is_ok_and(|a| a.map_state() == x::MapState::Viewable);
        if !viewable {
            continue; // minimised or another desktop
        }
        let ours = pid != x::ATOM_NONE
            && property(window, pid, x::ATOM_CARDINAL, 1)
                .is_ok_and(|p| p.value::<u32>().first() == Some(&std::process::id()));
        // ours: a target unless `no_pick` (a floating widget out of the grab is
        // hidden, not viewable)
        let no_pick = marked != x::ATOM_NONE
            && property(window, marked, x::ATOM_CARDINAL, 1)
                .is_ok_and(|p| !p.value::<u32>().is_empty());
        if ours && no_pick {
            continue;
        }
        let title = match property(window, name, utf8, 1024) {
            Ok(t) if name != x::ATOM_NONE && !t.value::<u8>().is_empty() => {
                String::from_utf8_lossy(t.value::<u8>()).into_owned()
            }
            _ => property(window, x::ATOM_WM_NAME, x::ATOM_STRING, 1024)
                .map(|t| String::from_utf8_lossy(t.value::<u8>()).into_owned())
                .unwrap_or_default(),
        };
        let Ok(geometry) = conn.wait_for_reply(conn.send_request(&x::GetGeometry {
            drawable: x::Drawable::Window(window),
        })) else {
            continue;
        };
        let Ok(at) = conn.wait_for_reply(conn.send_request(&x::TranslateCoordinates {
            src_window: window,
            dst_window: root,
            src_x: 0,
            src_y: 0,
        })) else {
            continue;
        };
        // left, right, top, bottom decorations drawn by the window manager.
        let [l, r, t, b] = match property(window, extents, x::ATOM_CARDINAL, 4) {
            Ok(e) if extents != x::ATOM_NONE && e.value::<u32>().len() == 4 => {
                let v = e.value::<u32>();
                [v[0], v[1], v[2], v[3]]
            }
            _ => [0; 4],
        };
        let rect = (
            i32::from(at.dst_x()) - l as i32,
            i32::from(at.dst_y()) - t as i32,
            u32::from(geometry.width()) + l + r,
            u32::from(geometry.height()) + t + b,
        );
        out.push(Win {
            rect,
            title,
            handle: xcb::Xid::resource_id(&window) as isize,
            protected: false,
        });
    }
    Ok(out)
}

#[cfg(windows)]
fn platform() -> Result<Vec<Win>, String> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetClassNameW, GetPropW, GetWindowDisplayAffinity,
        GetWindowLongW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, WDA_EXCLUDEFROMCAPTURE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };
    use windows::core::BOOL;

    unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> BOOL {
        // SAFETY: `out` is the `&mut Vec` passed to EnumWindows below, alive for the call.
        let out = unsafe { &mut *(out.0 as *mut Vec<Win>) };
        // SAFETY: plain queries on a window handle EnumWindows just gave us.
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let tool = ex & WS_EX_TOOLWINDOW.0 != 0;
            let through = ex & WS_EX_TRANSPARENT.0 != 0;
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let ours = pid == std::process::id();
            let mut class = [0u16; 64];
            let n = GetClassNameW(hwnd, &mut class).max(0) as usize;
            let class = String::from_utf16_lossy(&class[..n]);
            let mut affinity = 0;
            let _ = GetWindowDisplayAffinity(hwnd, &mut affinity);
            // ours out of the grab: its pick would hold what is under it
            let unseen = ours && affinity == WDA_EXCLUDEFROMCAPTURE.0;
            let unpickable = unseen || !GetPropW(hwnd, NO_PICK).is_invalid();
            if !IsWindowVisible(hwnd).as_bool()
                || IsIconic(hwnd).as_bool()
                || !listed(&class, tool, ours, unpickable, through)
            {
                return BOOL(1);
            }
            // Cloaked: on another virtual desktop, or a suspended store app.
            let mut cloaked = 0u32;
            let hidden = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast::<c_void>(),
                size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0;
            let mut r = RECT::default();
            let bounds = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut r).cast::<c_void>(),
                size_of::<RECT>() as u32,
            )
            .or_else(|_| GetWindowRect(hwnd, &mut r));
            if !hidden && bounds.is_ok() && r.right > r.left && r.bottom > r.top {
                let mut title = [0u16; 256];
                let n = GetWindowTextW(hwnd, &mut title).max(0) as usize;
                out.push(Win {
                    rect: (
                        r.left,
                        r.top,
                        (r.right - r.left) as u32,
                        (r.bottom - r.top) as u32,
                    ),
                    title: String::from_utf16_lossy(&title[..n]),
                    handle: hwnd.0 as isize,
                    protected: !ours && affinity != 0,
                });
            }
        }
        BOOL(1)
    }

    let mut out: Vec<Win> = Vec::new();
    // SAFETY: `each` only uses `out` during this call.
    unsafe { EnumWindows(Some(each), LPARAM((&raw mut out) as isize)) }
        .map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn platform() -> Result<Vec<Win>, String> {
    Ok(Vec::new())
}

/// A browser's tabs and toolbar, logical px (Edge, Chrome, Firefox at
/// 100 %: about 80; a restored window has about 8 more above the tabs).
/// ponytail: fixed; a bookmarks bar stays in (and is translated); the page's
/// own child window (Chromium's render widget) is the exact upgrade.
const BROWSER_BARS: f32 = 86.0;
/// Process (Windows) or WM_CLASS (X11) names that are browsers.
const BROWSERS: [&str; 7] = [
    "msedge", "chrome", "chromium", "firefox", "brave", "opera", "vivaldi",
];

/// The window in use, for translating it instead of the whole screen, on a
/// monitor whose frame starts at `origin` (desktop px) and is `size` big:
/// its client area (no title bar, frame or taskbar), and for a browser only
/// the page below its tabs and address bar (unless it fills the monitor:
/// full screen has no bars). Our own windows (the overlay, the live layer)
/// are passed over for the next one down, a popup for its owner. Frame px
/// x0, y0, x1, y1 (ends exclusive); `None`: unknown (Wayland), the desktop,
/// or under 64 px of it on this monitor. `scale` = the monitor's.
pub fn region(origin: (i32, i32), size: (u32, u32), scale: f32) -> Option<[u32; 4]> {
    let (client, app, maximized) = active(true)?;
    let full = client == (origin.0, origin.1, size.0, size.1);
    let browser = !full && BROWSERS.iter().any(|b| app.to_lowercase().contains(b));
    let (x, y, w, h) = page(client, browser, maximized, scale)?;
    clip((x - origin.0, y - origin.1, w, h), size)
}

fn clip((x, y, w, h): WinRect, (fw, fh): (u32, u32)) -> Option<[u32; 4]> {
    let (x0, x1) = (x.clamp(0, fw as i32), (x + w as i32).clamp(0, fw as i32));
    let (y0, y1) = (y.clamp(0, fh as i32), (y + h as i32).clamp(0, fh as i32));
    (x1 >= x0 + 64 && y1 >= y0 + 64).then_some([x0 as u32, y0 as u32, x1 as u32, y1 as u32])
}

/// The part of a client area that is content (see [`region`]).
fn page((x, y, w, h): WinRect, browser: bool, maximized: bool, scale: f32) -> Option<WinRect> {
    let bars = match (browser, maximized) {
        (false, _) => 0.0,
        (true, true) => BROWSER_BARS,
        (true, false) => BROWSER_BARS + 8.0,
    };
    let bars = (bars * scale).round() as u32;
    (w > 32 && h > bars + 32).then(|| (x, y + bars as i32, w, h - bars))
}

/// The file name of process `pid`'s exe ("firefox.exe"), empty when it can't
/// be read (another user's or a protected process).
#[cfg(windows)]
pub fn exe_name(pid: u32) -> String {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::core::PWSTR;

    let mut name = [0u16; 260];
    let mut len = name.len() as u32;
    // SAFETY: the buffer outlives the call; the process handle is closed.
    let path = unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let ok = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(name.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(process);
        if !ok {
            return String::new();
        }
        String::from_utf16_lossy(&name[..len as usize])
    };
    path.rsplit('\\').next().unwrap_or_default().to_string()
}

/// The active window not ours: its client rect, app name, maximised. When ours
/// (or none usable) is active: the next window down if `next_down`, else none.
#[cfg(windows)]
fn active(next_down: bool) -> Option<(WinRect, String, bool)> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        GA_ROOTOWNER, GW_HWNDNEXT, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetForegroundWindow,
        GetTopWindow, GetWindow, GetWindowInfo, GetWindowLongW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, IsZoomed, WINDOWINFO, WS_EX_TOOLWINDOW,
    };

    // SAFETY (whole block): plain queries on window handles the system just
    // gave us; buffers outlive the calls.
    unsafe {
        let me = GetCurrentProcessId();
        let pid = |hwnd: HWND| {
            let mut p = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut p));
            p
        };
        let class = |hwnd: HWND| {
            let mut b = [0u16; 64];
            let n = GetClassNameW(hwnd, &mut b).max(0) as usize;
            String::from_utf16_lossy(&b[..n])
        };
        let usable = |hwnd: HWND| {
            let mut cloaked = 0u32;
            let hidden = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast::<c_void>(),
                size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0;
            let tool = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
            IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && !tool && !hidden
        };
        let taskbar = |c: &str| c == "Shell_TrayWnd" || c == "Shell_SecondaryTrayWnd";
        let mut hwnd = GetForegroundWindow();
        if hwnd.is_invalid() || pid(hwnd) == me || !usable(hwnd) {
            if !next_down {
                return None;
            }
            // ours has the focus (the overlay), or a hidden window (a console
            // app run from a script): the next window down
            // ponytail: another app's always-on-top window wins over the
            // focused one here
            let mut next = GetTopWindow(None).ok();
            hwnd = loop {
                let h = next?;
                if usable(h) && pid(h) != me && !taskbar(&class(h)) {
                    break h;
                }
                next = GetWindow(h, GW_HWNDNEXT).ok();
            };
        }
        // a popup (a browser's "Restore pages" bubble, a dialog): the app
        // window that owns it
        let owner = GetAncestor(hwnd, GA_ROOTOWNER);
        if !owner.is_invalid() && usable(owner) {
            hwnd = owner;
        }
        let c = class(hwnd);
        if matches!(c.as_str(), "Progman" | "WorkerW") || taskbar(&c) {
            return None; // the desktop
        }
        let mut info = WINDOWINFO {
            cbSize: size_of::<WINDOWINFO>() as u32,
            ..Default::default()
        };
        GetWindowInfo(hwnd, &mut info).ok()?;
        let r = info.rcClient;
        let app = exe_name(pid(hwnd));
        (r.right > r.left && r.bottom > r.top).then(|| {
            let rect = (
                r.left,
                r.top,
                (r.right - r.left) as u32,
                (r.bottom - r.top) as u32,
            );
            (rect, app, IsZoomed(hwnd).as_bool())
        })
    }
}

#[cfg(target_os = "linux")]
fn active(next_down: bool) -> Option<(WinRect, String, bool)> {
    use xcb::{Xid, x};

    if super::wayland_session() || std::env::var_os("DISPLAY").is_none() {
        return None;
    }
    let (conn, screen) = xcb::Connection::connect(None).ok()?;
    let root = conn.get_setup().roots().nth(screen as usize)?.root();
    let window = x11_active(&conn, root, next_down)?;
    let (atom, property, words) = x11_props(&conn);
    let geometry = conn
        .wait_for_reply(conn.send_request(&x::GetGeometry {
            drawable: x::Drawable::Window(window),
        }))
        .ok()?;
    let at = conn
        .wait_for_reply(conn.send_request(&x::TranslateCoordinates {
            src_window: window,
            dst_window: root,
            src_x: 0,
            src_y: 0,
        }))
        .ok()?;
    let class = property(window, x::ATOM_WM_CLASS, x::ATOM_STRING)
        .map(|r| String::from_utf8_lossy(r.value::<u8>()).replace('\0', " "))
        .unwrap_or_default();
    let maximized = atom("_NET_WM_STATE_MAXIMIZED_VERT")
        .is_some_and(|m| words(window, "_NET_WM_STATE", x::ATOM_ATOM).contains(&m.resource_id()));
    let rect = (
        i32::from(at.dst_x()),
        i32::from(at.dst_y()),
        u32::from(geometry.width()),
        u32::from(geometry.height()),
    );
    Some((rect, class, maximized))
}

/// Atom, property and 32-bit-words readers on `conn` (X11 window lookups).
#[cfg(target_os = "linux")]
#[allow(clippy::type_complexity)]
fn x11_props(
    conn: &xcb::Connection,
) -> (
    impl Fn(&str) -> Option<xcb::x::Atom> + '_,
    impl Fn(xcb::x::Window, xcb::x::Atom, xcb::x::Atom) -> Option<xcb::x::GetPropertyReply> + '_,
    impl Fn(xcb::x::Window, &str, xcb::x::Atom) -> Vec<u32> + '_,
) {
    use xcb::x;
    let atom = move |name: &str| {
        let a = conn
            .wait_for_reply(conn.send_request(&x::InternAtom {
                only_if_exists: true,
                name: name.as_bytes(),
            }))
            .ok()?
            .atom();
        (a != x::ATOM_NONE).then_some(a)
    };
    let property = move |window, property, r#type| {
        conn.wait_for_reply(conn.send_request(&x::GetProperty {
            delete: false,
            window,
            property,
            r#type,
            long_offset: 0,
            long_length: 4096,
        }))
        .ok()
    };
    let words = move |window, name: &str, r#type| -> Vec<u32> {
        atom(name)
            .and_then(|a| property(window, a, r#type))
            .map(|r| r.value::<u32>().to_vec())
            .unwrap_or_default()
    };
    (atom, property, words)
}

/// The window the user is in on X11 (`_NET_ACTIVE_WINDOW`; with `next_down`,
/// when that is ours or none, the topmost of the rest): viewable, not ours,
/// not the desktop or a dock.
#[cfg(target_os = "linux")]
pub(super) fn x11_active(
    conn: &xcb::Connection,
    root: xcb::x::Window,
    next_down: bool,
) -> Option<xcb::x::Window> {
    use xcb::{Xid, XidNew, x};

    let (atom, property, words) = x11_props(conn);
    let me = std::process::id();
    let shell: Vec<u32> = ["_NET_WM_WINDOW_TYPE_DESKTOP", "_NET_WM_WINDOW_TYPE_DOCK"]
        .iter()
        .filter_map(|n| atom(n))
        .map(|a| a.resource_id())
        .collect();
    let skip = |w: x::Window| {
        let ours = words(w, "_NET_WM_PID", x::ATOM_CARDINAL).first() == Some(&me);
        let kind = words(w, "_NET_WM_WINDOW_TYPE", x::ATOM_ATOM);
        ours || kind.iter().any(|k| shell.contains(k))
    };
    // the active window, else (ours is active) the topmost of the rest
    let active = words(root, "_NET_ACTIVE_WINDOW", x::ATOM_WINDOW);
    let stacking: Vec<u32> = atom("_NET_CLIENT_LIST_STACKING")
        .and_then(|a| property(root, a, x::ATOM_WINDOW))
        .map(|r| r.value::<u32>().to_vec())
        .unwrap_or_default();
    let stacking = stacking.into_iter().rev().filter(|_| next_down);
    (active.into_iter().chain(stacking))
        .filter(|&id| id != 0)
        // (ids the window manager lists as client windows)
        .map(x::Window::new)
        .find(|&w| {
            let viewable = conn
                .wait_for_reply(conn.send_request(&x::GetWindowAttributes { window: w }))
                .is_ok_and(|a| a.map_state() == x::MapState::Viewable);
            viewable && !skip(w)
        })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn active(_: bool) -> Option<(WinRect, String, bool)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game's window covers its screen (borderless or full-screen); a framed one doesn't.
    #[test]
    fn a_window_covers_its_screen_only_when_it_spans_all_of_it() {
        let screen = [0, 0, 1920, 1080];
        assert!(covers([0, 0, 1920, 1080], screen));
        assert!(covers([-8, -8, 1928, 1088], screen));
        assert!(!covers([0, 0, 1920, 1040], screen));
        assert!(!covers([100, 100, 1500, 900], screen));
    }

    /// Snip picks our own widgets (owner, 2026-11-10, #154): a floating window of
    /// ours (visible, kept out of captures as `keep_out` keeps it) is no target in
    /// any other capture (its pick would hold what is under it), but is in Snip's
    /// grab (`widgets_in_grab`, taken on the grab's thread, not the window's), and
    /// out of captures again after it. The overlay (`no_pick`) is never one.
    #[cfg(windows)]
    #[test]
    fn our_widgets_are_snip_targets_in_its_grab_only() {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindowDisplayAffinity, SetWindowDisplayAffinity,
            WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
        };
        use windows::core::w;
        // SAFETY: a window of this thread, destroyed at the end.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("widget test"),
                WS_POPUP | WS_VISIBLE,
                40,
                40,
                120,
                60,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        };
        // SAFETY: our window, alive.
        unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).unwrap() };
        let h = hwnd.0 as isize;
        let target = move || list().iter().any(|w| w.handle == h);
        let affinity = || {
            let mut a = 0;
            // SAFETY: a plain query on our window.
            let _ = unsafe { GetWindowDisplayAffinity(HWND(h as *mut _), &mut a) };
            a
        };
        assert!(!target(), "out of every other capture: no target");
        // (listed on this thread: a title is read through the window's own one)
        let grab = std::thread::spawn(widgets_in_grab).join().unwrap();
        assert!(target(), "in Snip's grab: a target");
        assert_eq!(affinity(), WDA_NONE.0, "in the grab's frame");
        drop(grab);
        assert_eq!(
            affinity(),
            WDA_EXCLUDEFROMCAPTURE.0,
            "out of captures again"
        );
        assert!(!target());
        // the overlay: never, not even in Snip's grab
        no_pick(h);
        let grab = widgets_in_grab();
        assert!(!target() && affinity() == WDA_EXCLUDEFROMCAPTURE.0);
        drop(grab);
        // SAFETY: our window.
        unsafe { DestroyWindow(hwnd).unwrap() };
    }

    #[test]
    fn only_windows_kept_out_of_captures_are_protected() {
        let win = |x, protected| Win {
            rect: (x, 0, 10, 10),
            title: String::new(),
            handle: 0,
            protected,
        };
        assert_eq!(
            protected_in(&[win(1, false), win(2, true), win(3, false)]),
            vec![(2, 0, 10, 10)]
        );
        assert!(protected_in(&[win(1, false)]).is_empty());
    }

    /// Like iTop: every app window, ours (Settings, chat, pins: tool windows
    /// too) unless marked off (the overlay, toasts), the taskbar; not the
    /// desktop (the screen is the target there) nor other apps' tool windows.
    #[test]
    fn snip_lists_every_normal_window_ours_too_but_not_the_overlay() {
        // class, tool window, ours, marked no_pick, click-through
        assert!(
            listed("Chrome_WidgetWin_1", false, false, false, false),
            "Edge"
        );
        assert!(
            listed("Window Class", false, true, false, false),
            "our Settings"
        );
        assert!(
            listed("Window Class", true, true, false, false),
            "our pin, chat"
        );
        assert!(
            !listed("Window Class", true, true, true, false),
            "our overlay, toasts"
        );
        assert!(
            listed("Shell_TrayWnd", true, false, false, false),
            "the taskbar"
        );
        assert!(listed("Shell_SecondaryTrayWnd", true, false, false, false));
        assert!(
            !listed("Progman", false, false, false, false),
            "the desktop"
        );
        assert!(
            !listed("WorkerW", false, false, false, false),
            "the wallpaper"
        );
        assert!(
            !listed("SomeHelper", true, false, false, false),
            "another tool window"
        );
        // a click-through overlay over a whole monitor: what is under it counts
        assert!(
            !listed("CEF-OSC-WIDGET", false, false, false, true),
            "another app's click-through window"
        );
    }

    #[test]
    fn a_browser_loses_its_bars_other_apps_keep_the_client_area() {
        let client = (0, 0, 1716, 1200);
        assert_eq!(page(client, false, true, 1.68), Some(client));
        // 86 logical px at 168 %
        assert_eq!(page(client, true, true, 1.68), Some((0, 144, 1716, 1056)));
        assert_eq!(page(client, true, false, 1.0), Some((0, 94, 1716, 1106)));
        assert_eq!(
            page((0, 0, 1716, 150), true, true, 1.68),
            None,
            "no page left"
        );
        // on the monitor: clipped to the frame, nothing if hardly on it
        assert_eq!(
            clip((-8, 144, 1732, 1056), (1716, 1271)),
            Some([0, 144, 1716, 1200])
        );
        assert_eq!(clip((1700, 0, 800, 600), (1716, 1271)), None);
    }
}

#[cfg(test)]
mod a01 {
    use super::*;

    /// A-01: a game hides the touch button; the desktop and a maximised window do not.
    #[test]
    fn a01_full_screen_is_a_game_not_the_desktop_nor_a_maximised_window() {
        assert!(is_full_screen(true, false, "UnrealWindow"));
        assert!(!is_full_screen(true, false, "Progman"));
        assert!(!is_full_screen(true, false, "WorkerW"));
        assert!(!is_full_screen(true, true, "Notepad"));
        assert!(!is_full_screen(false, false, "Notepad"));
    }

    /// A-01: the shell's own screens are no full-screen app (the button stays).
    #[test]
    fn a01_start_task_view_and_the_lock_screen_are_no_full_screen_app() {
        for class in ["Windows.UI.Core.CoreWindow", "MultitaskingViewFrame"] {
            assert!(!is_full_screen(true, false, class), "{class}");
        }
        assert!(is_full_screen(true, false, "UnityWndClass"));
    }
}
