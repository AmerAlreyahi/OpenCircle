//! THE window helper: every window of ours is opened here (`open`), floating
//! popups (`floating`), screen-sized ones (`screen`), the setup's (`setup_window`).
//! The OS side of windows only: opacity, fades, the cut shape, capture exclusion.
//! Which windows exist and what they show is `app::windows`.
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use iced::Size;
use iced::Task;
use iced::window::{self, Level, Position};

use crate::shared::kit::motion; // the one kit part platform reads: the fade's clock and pace

/// Our logo as the window icon (taskbar, Alt+Tab): given once at start by the UI, which owns the
/// picture (platform imports none of the UI).
static ICON: OnceLock<window::Icon> = OnceLock::new();

/// Sets the icon every window gets (the first call wins).
pub fn set_icon(rgba: Vec<u8>, width: u32, height: u32) {
    if let Ok(icon) = window::icon::from_rgba(rgba, width, height) {
        let _ = ICON.set(icon);
    }
}

/// The setup's window (`app::screens::setup`): a fixed-size normal window (taskbar entry,
/// our own header), centred, cut to the design's rounded corners (`radius`, as
/// a floating window: nothing shows outside them, and it fades in and out by
/// `POPUP`). After a `window::resize`, `reshape` cuts it again.
pub fn setup_window(size: Size, radius: f32) -> (window::Id, Task<window::Id>) {
    let fades = super::shape::can_fade();
    let (id, open) = open(window::Settings {
        size,
        resizable: false,
        position: Position::Centered,
        exit_on_close_request: false,
        visible: !fades, // shown once cut (`appear`)
        ..window::Settings::default()
    });
    FLOATING.lock().unwrap().push((id, radius, POPUP));
    let open = open.then(move |id| {
        let shown = match fades {
            true => appear(id, POPUP),
            false => Task::none(),
        };
        reshape::<()>(id)
            .discard()
            .chain(shown)
            .chain(Task::done(id))
    });
    (id, open)
}

/// A small popup (toast, pin, live controller, any future one), opened by `widget::spawn`.
/// Undecorated, always on top, no taskbar entry (Windows), transparent with a
/// fully clear background (`clear_theme`), and cut to its content's rounded
/// rectangle of at most `radius` logical px (`shape`): where the window has no
/// per-pixel alpha (Windows, X11 without a compositor) nothing outside the shape
/// exists, so no box shows behind a pill. Nothing in a floating window may paint
/// outside its content (no shadow: a solid surface, e.g. `kit::toast`).
/// After a `window::resize` nothing is needed: the resize event reshapes it.
/// It comes and goes by `how` (`Motion`): faded in once its shape is cut,
/// faded out by `close`.
/// `seen`: it shows in captures; `unpicked`: never a Snip target nor lifted into its grab (`no_pick`);
/// `never_activated`: Windows never activates it (`no_activate`, asked before it shows).
/// (Windows: the strip stays out of every picture and clickable above Snip's overlay, P-09, owner 2026-12-02.)
pub fn floating_as(
    settings: window::Settings,
    radius: f32,
    how: Motion,
    seen: bool,
    unpicked: bool,
    never_activated: bool,
    composed: bool,
) -> (window::Id, Task<window::Id>) {
    // (shown only once it is told what it is: Linux, a message that takes no keys)
    let hold = cfg!(target_os = "linux") && never_activated;
    let fades = settings.visible && (super::shape::can_fade() || hold);
    let settings = window::Settings {
        decorations: false,
        transparent: true,
        level: Level::AlwaysOnTop,
        exit_on_close_request: false,
        // shown once clear and cut (`appear`)
        visible: settings.visible && !fades,
        ..settings
    };
    // ponytail: Linux cannot hide a window from the taskbar through iced.
    // `drag_and_drop` (never used by a floating widget) is the per-window mark of a plain cut
    // window: the vendored window shell gives no redirection bitmap to the others only
    // (W-F2: decided per window, not by the global flag the last `prepare` left).
    #[cfg(windows)]
    let settings = window::Settings {
        platform_specific: window::settings::PlatformSpecific {
            skip_taskbar: true,
            drag_and_drop: composed,
            ..Default::default()
        },
        ..settings
    };
    // Windows: per-pixel alpha through DirectComposition, still out of captures (`dcomp`)
    #[cfg(windows)]
    super::dcomp::prepare();
    // X11: a compositor may have started or stopped since the last widget
    super::shape::recheck_compositor();
    let (id, open) = open(settings);
    FLOATING.lock().unwrap().push((id, radius, how));
    if !composed {
        PLAIN.lock().unwrap().push(id);
    }
    if seen {
        SEEN.lock().unwrap().push(id);
    }
    if unpicked {
        UNPICKED.lock().unwrap().push(id);
    }
    // (built here, where the id is known: the tests see the call)
    let mut unpick = match unpicked {
        true => Some(no_pick::<window::Id>(id)),
        false => None,
    };
    let mut quiet = match never_activated {
        true => Some(no_activate::<window::Id>(id)),
        false => None,
    };
    let mut at_once = Some(goes_at_once::<window::Id>(id));
    let open = open.then(move |id| {
        let shown = match fades {
            true => appear(id, how),
            false => Task::none(),
        };
        reshape::<()>(id)
            .discard()
            .chain(keep_out(id, seen))
            .chain(unpick.take().unwrap_or_else(Task::none))
            .chain(quiet.take().unwrap_or_else(Task::none))
            .chain(at_once.take().unwrap_or_else(Task::none))
            .chain(shown)
            .chain(Task::done(id))
    });
    (id, open)
}

/// `shape::goes_at_once` for the window `id`; nothing off Linux.
fn goes_at_once<T: Send + 'static>(id: window::Id) -> Task<T> {
    #[cfg(target_os = "linux")]
    record(Rec::AtOnce, id, None);
    #[cfg(target_os = "linux")]
    return window::run(id, |w| {
        if let Ok(handle) = w.window_handle()
            && let Err(e) = super::shape::goes_at_once(handle.as_raw())
        {
            crate::log!("[opencircle] window close: {e}");
        }
    })
    .discard();
    #[cfg(not(target_os = "linux"))]
    {
        let _ = id;
        Task::none()
    }
}

/// A floating window of ours (Steps strip, pins, pills, the update card, the
/// chat's, the tray menu) is never in what we capture or translate uninvited:
/// Windows keeps it out of every capture (`hide_from_capture`, before it shows),
/// and so out of the targets (`window_rect::list`: a pick would hold what is under
/// it). Linux has no such call: the capture takes it out of the frame
/// (`Windows::leave_frame`). Snip's grab alone has them in, to pick one
/// (`window_rect::widgets_in_grab`; owner, 2026-11-10).
/// `seen`: one that shows in captures (`floating_in_captures`).
fn keep_out<T: Send + 'static>(id: window::Id, seen: bool) -> Task<T> {
    let out = !seen
        && crate::shared::platform::sys::test_hook(crate::shared::platform::sys::CAPTURABLE)
            .is_none();
    hide_from_capture(id, out)
}

/// How a floating window comes and goes (`motion`): its pace, and how far it
/// rises as it shows (sinks as it goes), logical px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub pace: motion::Pace,
    pub rise: f32,
}

/// A window whose content moves by itself (the touch button's slices bloom out of it): no
/// fade of the whole window over that.
pub const INSTANT: Motion = Motion {
    pace: motion::Pace {
        open: (Duration::ZERO, motion::Curve::Out),
        close: (Duration::ZERO, motion::Curve::In),
    },
    rise: 0.0,
};
/// Popups (pin, update card, live controller): the design's widget open/close.
pub const POPUP: Motion = Motion {
    pace: motion::WIDGET,
    rise: 0.0,
};
/// The toast pill: fade and an 8 px rise (#52).
pub const TOAST: Motion = Motion {
    pace: motion::TOAST_PACE,
    rise: motion::TOAST_RISE,
};

/// Shows the hidden window `id` from fully clear and fades it in by `how`
/// (`fade`; the task ends at once, the fade runs on).
pub fn appear<T: Send + 'static>(id: window::Id, how: Motion) -> Task<T> {
    opacity(id, 0.0)
        .chain(show(id, window::Mode::Windowed))
        .chain(fade(id, true, how, false))
}

/// Shows our always-on-top window `id` in `mode` (a floating one Windowed, the
/// overlay Fullscreen): THE way one is shown. X11: "always on top" again once
/// mapped. A window manager drops a state asked while the window was unmapped
/// (EWMH: `_NET_WM_STATE` messages are for mapped windows; winit asks at
/// creation), so a window opened hidden came back as a normal one (#172, KDE
/// X11): the chat under any window the user activated, the overlay under the
/// Plasma panel (KWin keeps docks over a full-screen window that isn't "above").
/// Windows keeps the level itself; Wayland has none.
pub fn show<T: Send + 'static>(id: window::Id, mode: window::Mode) -> Task<T> {
    let shown = window::set_mode(id, mode);
    #[cfg(target_os = "linux")]
    let shown = shown.chain(window::set_level(id, Level::AlwaysOnTop));
    shown
}

/// Closes the window `id`: a floating one fades out first (by its `Motion`),
/// where windows can fade; any other closes at once.
pub fn close<T: Send + 'static>(id: window::Id) -> Task<T> {
    let how = (FLOATING.lock().unwrap().iter())
        .find(|(f, ..)| *f == id)
        .map(|(_, _, how)| *how);
    match how {
        Some(how) if super::shape::can_fade() => {
            fade(id, false, how, true).chain(window::close(id))
        }
        _ => window::close(id),
    }
}

/// The window `id` at `alpha` (0..1) of its opacity, as a whole (`super::shape::opacity`).
pub fn opacity<T: Send + 'static>(id: window::Id, alpha: f32) -> Task<T> {
    window::run(id, move |w| {
        if let Ok(handle) = w.window_handle()
            && let Err(e) = super::shape::opacity(handle.as_raw(), alpha)
        {
            crate::log!("[opencircle] window opacity: {e}");
        }
    })
    .discard()
}

/// Fades the window `id` in (`open`) or out by `how` on a thread of its own
/// (`super::shape::fade`: the OS composites each step, nothing is redrawn); the
/// task ends at once, or with the fade when `wait`. Nothing where windows
/// can't fade.
pub fn fade<T: Send + 'static>(id: window::Id, open: bool, how: Motion, wait: bool) -> Task<T> {
    if !super::shape::can_fade() {
        return Task::none();
    }
    let started = window::run(id, move |w| {
        let (done, finished) = iced::futures::channel::oneshot::channel::<()>();
        let window = w
            .window_handle()
            .ok()
            .and_then(|h| super::shape::fadeable(h.as_raw()));
        if let Some(window) = window {
            motion::refresh();
            let now = Instant::now();
            let shown = match open {
                true => motion::Shown::opening(how.pace, now),
                false => motion::Shown::closing(how.pace, now),
            };
            let run = super::shape::fade(window, shown, how.rise);
            std::thread::spawn(move || {
                run();
                let _ = done.send(());
            });
        }
        finished
    });
    match wait {
        true => started.then(Task::future).discard(),
        false => started.discard(),
    }
}

/// Wayland's long capture pop-up (`features::snip::screens::long_capture_popup`, a helper process
/// on XWayland): an X11 override-redirect window, so it sits exactly where
/// asked and stays over every other window (a Wayland window can't be placed
/// or kept on top on GNOME). Takes no keyboard. `popup_shape` cuts it.
pub fn x11_popup(settings: window::Settings) -> (window::Id, Task<window::Id>) {
    #[cfg(target_os = "linux")]
    let settings = window::Settings {
        platform_specific: window::settings::PlatformSpecific {
            override_redirect: true,
            ..settings.platform_specific
        },
        ..settings
    };
    open(window::Settings {
        decorations: false,
        resizable: false,
        level: Level::AlwaysOnTop,
        exit_on_close_request: false,
        ..settings
    })
}

/// Cuts the window `id` to `parts` (logical px of it, each with its corner
/// radius) at `scale` (`super::shape::parts`).
pub fn popup_shape<T: Send + 'static>(
    id: window::Id,
    parts: Vec<(iced::Rectangle, f32)>,
    scale: f32,
) -> Task<T> {
    let px = move |(r, radius): (iced::Rectangle, f32)| {
        let at = |v: f32| (v * scale).round() as i32;
        let (x, y) = (at(r.x), at(r.y));
        let (w, h) = (at(r.x + r.width) - x, at(r.y + r.height) - y);
        (
            (x, y, w.max(0) as u32, h.max(0) as u32),
            (radius * scale).round() as u32,
        )
    };
    window::run(id, move |w| {
        let parts: Vec<_> = parts.into_iter().map(px).collect();
        if let Ok(handle) = w.window_handle()
            && let Err(e) = super::shape::parts(handle.as_raw(), &parts)
        {
            crate::log!("[opencircle] window shape: {e}");
        }
    })
    .discard()
}

/// While held, our CPU renderer sends a window only its redrawn rectangles on
/// X11 too (as on Windows): a compositor keeps every window's pixels. Held by
/// the live layer on a composited X11, so a new patch or a fade step goes to
/// the X server as its own rectangle, not as the whole screen-sized window.
#[derive(Debug)]
pub struct ChangesOnly(());

pub fn present_changes_only() -> ChangesOnly {
    #[cfg(target_os = "linux")]
    iced_tiny_skia::window::compositor::CHANGES_ONLY
        .store(true, std::sync::atomic::Ordering::Relaxed);
    ChangesOnly(())
}

impl Drop for ChangesOnly {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        iced_tiny_skia::window::compositor::CHANGES_ONLY
            .store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

/// A screen-sized window (the capture overlay, the live layer): no frame, not
/// cut to a shape; each sets its own transparency and level.
/// Never a snip target (`no_pick`).
pub fn screen(settings: window::Settings) -> (window::Id, Task<window::Id>) {
    let (id, open) = open(settings);
    (id, open.then(|id| no_pick(id).chain(Task::done(id))))
}

/// Snip never outlines or picks the window `id` (`window_rect::no_pick`): the
/// overlay and the screen-sized ones (`screen`). Every other window of ours is a
/// target like any app's (Settings, onboarding; the floating ones while they are
/// in the grab, `keep_out`).
pub fn no_pick<T: Send + 'static>(id: window::Id) -> Task<T> {
    use iced::window::raw_window_handle::RawWindowHandle;
    record(Rec::NoPick, id, None);
    window::run(id, |w| {
        let handle = match w.window_handle().map(|h| h.as_raw()) {
            #[cfg(windows)]
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            Ok(RawWindowHandle::Xlib(h)) => h.window as isize,
            Ok(RawWindowHandle::Xcb(h)) => h.window.get() as isize,
            _ => return,
        };
        crate::shared::platform::capture::window_rect::no_pick(handle);
    })
    .discard()
}

/// What the three above share: `app_window`'s settings, and on Windows no classic
/// title bar painted over the window at (de)activation (`super::shape::no_caption`).
/// A window asked off the taskbar (`skip_taskbar`: the overlay, popups) is a tool
/// window for good (`super::shape::no_taskbar`: winit's own skip comes undone).
pub(crate) fn open(settings: window::Settings) -> (window::Id, Task<window::Id>) {
    #[cfg(windows)]
    let no_taskbar = settings.platform_specific.skip_taskbar;
    #[cfg(not(windows))]
    let no_taskbar = false;
    let transparent = settings.transparent;
    #[cfg(windows)]
    let _ =
        iced_tiny_skia::window::compositor::WINDOW_SIZE.get_or_init(|| super::shape::client_size);
    let (id, opened) = window::open(app_window(settings));
    let caption_off = move |id| {
        window::run(id, move |w| {
            if let Ok(handle) = w.window_handle() {
                super::shape::no_caption(handle.as_raw());
                super::shape::no_backdrop(handle.as_raw(), transparent);
                if no_taskbar {
                    super::shape::no_taskbar(handle.as_raw());
                }
                if let Some(raw) = super::shape::fadeable(handle.as_raw()) {
                    HANDLES.lock().unwrap().push((id, raw));
                }
            }
        })
        .discard()
        .chain(Task::done(id))
    };
    (id, opened.then(caption_off))
}

/// Every window `open` opened, with its handle as `super::shape::fadeable` gives it
/// (where windows can fade), for the calls that cannot wait on a task.
static HANDLES: Mutex<Vec<(window::Id, isize)>> = Mutex::new(Vec::new());

/// The window `id` clear NOW, on the UI thread, any fade of it stopped
/// (`super::shape::clear_now`): every frame it draws from here on stays unseen until
/// its opacity is set again (`show` does). A `Task` would run after the next
/// frame may already be on screen. Nothing where windows can't fade.
pub fn clear_now(id: window::Id) {
    #[cfg(test)]
    CLEARED.with(|c| c.borrow_mut().push(id));
    opacity_now(id, 0.0);
}

/// The window `id` at `alpha` NOW, on the UI thread (`super::shape::opacity_now`):
/// it hides or comes back in the same frame, with the picture it last drew (no
/// blank first frame, as a hidden window's show has). Nothing where windows
/// can't fade.
pub fn opacity_now(id: window::Id, alpha: f32) {
    #[cfg(test)]
    ALPHA_NOW.with(|c| c.borrow_mut().push((id, alpha)));
    let raw = (HANDLES.lock().unwrap().iter()).find_map(|(w, raw)| (*w == id).then_some(*raw));
    if let Some(raw) = raw {
        super::shape::opacity_now(raw, alpha);
    }
}

/// The window calls the tests look for (`record`).
#[derive(Clone, Copy)]
enum Rec {
    NoPick,
    Stacked,
    Raised,
    NoActivate,
    Activatable,
    StayTop,
    /// `takes_keys` and `goes_at_once`: the calls made (X11).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    TakesKeys,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    AtOnce,
}

/// Tests: the call `what` was made for `id` (and above `owner`) on this thread; nothing outside tests.
#[cfg(test)]
fn record(what: Rec, id: window::Id, owner: Option<window::Id>) {
    match (what, owner) {
        (Rec::NoPick, _) => NO_PICKED.with(|s| s.borrow_mut().push(id)),
        (Rec::Stacked, Some(owner)) => STACKED.with(|s| s.borrow_mut().push((id, owner))),
        (Rec::Raised, _) => RAISED.with(|s| s.borrow_mut().push(id)),
        (Rec::NoActivate, _) => NO_ACTIVATED.with(|s| s.borrow_mut().push(id)),
        (Rec::Activatable, _) => ACTIVATABLE.with(|s| s.borrow_mut().push(id)),
        (Rec::StayTop, _) => STAY_TOP.with(|s| s.borrow_mut().push(id)),
        (Rec::TakesKeys, _) => KEYS_TOLD.with(|s| s.borrow_mut().push(id)),
        (Rec::AtOnce, _) => AT_ONCE.with(|s| s.borrow_mut().push(id)),
        (Rec::Stacked, None) => {}
    }
}
#[cfg(not(test))]
fn record(_: Rec, _: window::Id, _: Option<window::Id>) {}

#[cfg(test)]
thread_local! {
    /// `raise`'s and `no_activate`'s calls (this test's thread).
    pub static RAISED: std::cell::RefCell<Vec<window::Id>> = const { std::cell::RefCell::new(Vec::new()) };
    pub static NO_ACTIVATED: std::cell::RefCell<Vec<window::Id>> = const { std::cell::RefCell::new(Vec::new()) };
    pub static ACTIVATABLE: std::cell::RefCell<Vec<window::Id>> = const { std::cell::RefCell::new(Vec::new()) };
    pub static KEYS_TOLD: std::cell::RefCell<Vec<window::Id>> = const { std::cell::RefCell::new(Vec::new()) };
    pub static AT_ONCE: std::cell::RefCell<Vec<window::Id>> = const { std::cell::RefCell::new(Vec::new()) };
    pub static STAY_TOP: std::cell::RefCell<Vec<window::Id>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
thread_local! {
    /// `no_pick`'s calls (this test's thread).
    pub static NO_PICKED: std::cell::RefCell<Vec<window::Id>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
thread_local! {
    /// `keep_above`'s calls (a window, the one it stays above), this test's thread.
    pub static STACKED: std::cell::RefCell<Vec<(window::Id, window::Id)>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
thread_local! {
    /// The windows `clear_now` was called on (this test's thread).
    pub static CLEARED: std::cell::RefCell<Vec<window::Id>> = const { std::cell::RefCell::new(Vec::new()) };
    /// `opacity_now`'s calls (this test's thread).
    pub static ALPHA_NOW: std::cell::RefCell<Vec<(window::Id, f32)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The floating windows that show in captures (`floating_in_captures`), for the tests.
pub(crate) static SEEN: Mutex<Vec<window::Id>> = Mutex::new(Vec::new());

/// Tests: the window `id` is one that shows in captures.
#[cfg_attr(not(test), allow(dead_code))]
pub fn in_captures(id: window::Id) -> bool {
    SEEN.lock().unwrap().contains(&id)
}

/// The floating windows that are plain cut windows, never DirectComposition (`Behaviours::composed`).
pub(crate) static PLAIN: Mutex<Vec<window::Id>> = Mutex::new(Vec::new());

/// Tests: the window `id` opened as a plain cut window.
#[cfg_attr(not(test), allow(dead_code))]
pub fn plain(id: window::Id) -> bool {
    PLAIN.lock().unwrap().contains(&id)
}

/// The floating windows Snip never lifts into its grab nor picks (`floating_unpicked`).
pub(crate) static UNPICKED: Mutex<Vec<window::Id>> = Mutex::new(Vec::new());

/// Tests: the window `id` is one that stays out of Snip's grab.
#[cfg_attr(not(test), allow(dead_code))]
pub fn unpicked(id: window::Id) -> bool {
    UNPICKED.lock().unwrap().contains(&id)
}

/// Floating windows and their corner radius (see `floating`).
pub(crate) static FLOATING: Mutex<Vec<(window::Id, f32, Motion)>> = Mutex::new(Vec::new());

pub fn is_floating(id: window::Id) -> bool {
    FLOATING.lock().unwrap().iter().any(|(f, ..)| *f == id)
}

/// `id` is no floating window (no re-cut, no fade-out); its capture flags stay.
fn unfloat(id: window::Id) {
    FLOATING.lock().unwrap().retain(|(f, ..)| *f != id);
}

fn forget_floating(id: window::Id) {
    SEEN.lock().unwrap().retain(|f| *f != id);
    UNPICKED.lock().unwrap().retain(|f| *f != id);
    PLAIN.lock().unwrap().retain(|f| *f != id);
    FLOATING.lock().unwrap().retain(|(f, ..)| *f != id);
}

/// A closed window: no longer floating, its handle dropped.
pub fn forget(id: window::Id) {
    forget_floating(id);
    #[cfg(windows)]
    if let Some(raw) =
        (HANDLES.lock().unwrap().iter()).find_map(|(w, raw)| (*w == id).then_some(*raw))
    {
        super::dcomp::forget(raw);
    }
    HANDLES.lock().unwrap().retain(|(w, _)| *w != id);
}

/// The theme of floating windows: a fully clear background.
pub fn clear_theme() -> iced::Theme {
    static THEME: std::sync::LazyLock<iced::Theme> = std::sync::LazyLock::new(|| {
        let mut palette = iced::Theme::Dark.palette();
        palette.background = iced::Color::TRANSPARENT;
        iced::Theme::custom("clear", palette)
    });
    THEME.clone()
}

/// Cuts an existing window (the capture overlay shrunk to a pill) to its content's
/// rounded rectangle of at most `radius` px, now and after every resize, until
/// `uncut`. Where a window is opened as a popup, `floating` does this itself.
pub fn cut<T: Send + 'static>(id: window::Id, radius: f32) -> Task<T> {
    forget_floating(id);
    FLOATING.lock().unwrap().push((id, radius, POPUP));
    reshape(id)
}

/// The system refused to keep a window of ours out of captures.
static REFUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Our windows asked out of captures really are (Windows that never refused); elsewhere
/// they have to leave the screen.
pub fn keeps_out() -> bool {
    cfg!(windows) && !REFUSED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Windows: keeps the window out of every screen capture (`on`), or back in:
/// every floating window (`keep_out`), and the overlay during a long capture
/// (its pill sits over the area it grabs: in the frames its changing text would
/// keep the page from ever settling, and end up in the stitched image). Needs
/// Windows 10 2004+; elsewhere nothing.
pub fn hide_from_capture<T: Send + 'static>(id: window::Id, on: bool) -> Task<T> {
    window::run(id, move |w| {
        #[cfg(windows)]
        if let Ok(handle) = w.window_handle()
            && let iced::window::raw_window_handle::RawWindowHandle::Win32(h) = handle.as_raw()
        {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::WindowsAndMessaging::{
                SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
            };
            let affinity = if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
            // SAFETY: `h` is this window's live handle (an iced window of ours).
            if let Err(e) =
                unsafe { SetWindowDisplayAffinity(HWND(h.hwnd.get() as *mut _), affinity) }
            {
                crate::log!("[opencircle] window affinity: {e}");
                if on {
                    REFUSED.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }
        #[cfg(not(windows))]
        let _ = (w, on);
    })
    .discard()
}

/// Windows: the message that lifts a finger the system took back (a palm, an edge swipe,
/// the pen coming near) carries the "cancelled" flag, which winit drops: it arrives there as
/// an ordinary lift. From now on the window `id`'s cancelled contacts are noted
/// (`take_cancelled`). Nothing elsewhere (X11 reports a lost finger itself).
pub fn watch_cancel<T: Send + 'static>(id: window::Id) -> Task<T> {
    window::run(id, |w| {
        #[cfg(windows)]
        if let Ok(handle) = w.window_handle()
            && let iced::window::raw_window_handle::RawWindowHandle::Win32(h) = handle.as_raw()
        {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::Shell::SetWindowSubclass;
            // SAFETY: `h` is this window's live handle; `note_cancel` is a plain subclass
            // procedure that passes every message on.
            let set = unsafe {
                SetWindowSubclass(HWND(h.hwnd.get() as *mut _), Some(note_cancel), 0xA01, 0)
            };
            if !set.as_bool() {
                crate::log!("[opencircle] touch button: cancelled contacts are not seen");
            }
        }
        #[cfg(not(windows))]
        let _ = w;
    })
    .discard()
}

static CANCELLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the contact lifted last was cancelled (asked once per lift).
pub fn take_cancelled() -> bool {
    CANCELLED.swap(false, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(windows)]
unsafe extern "system" fn note_cancel(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _id: usize,
    _data: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Shell::DefSubclassProc;
    use windows::Win32::UI::WindowsAndMessaging::{POINTER_MESSAGE_FLAG_CANCELED, WM_POINTERUP};
    // (the flags are the high word of wParam)
    if msg == WM_POINTERUP && (wparam.0 >> 16) as u32 & POINTER_MESSAGE_FLAG_CANCELED != 0 {
        CANCELLED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // SAFETY: the subclass chain of this window.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// The OS handle of the window `id` (`None` where there is none).
pub fn hwnd(id: window::Id) -> Task<Option<isize>> {
    window::run(id, |w| {
        (w.window_handle().ok()).and_then(|h| super::shape::raw_id(h.as_raw()))
    })
}

/// The window `id` always stacked above the window `owner` (the AI chat over
/// the overlay, #170), whichever of them comes to the front, while `owner`
/// still gets every click outside it (`super::shape::keep_above`).
pub fn keep_above<T: Send + 'static>(id: window::Id, owner: window::Id) -> Task<T> {
    record(Rec::Stacked, id, Some(owner));
    window::run(owner, |w| {
        w.window_handle()
            .ok()
            .and_then(|h| super::shape::raw_id(h.as_raw()))
    })
    .then(move |owner| {
        window::run(id, move |w| {
            if let (Some(owner), Ok(handle)) = (owner, w.window_handle())
                && let Err(e) = super::shape::keep_above(handle.as_raw(), owner)
            {
                crate::log!("[opencircle] window stacking: {e}");
            }
        })
    })
    .discard()
}

/// The window `id` above the other topmost ones again, without activating it (Windows,
/// `sys::open::raise_topmost`; X11 restacks it).
pub fn raise<T: Send + 'static>(id: window::Id) -> Task<T> {
    record(Rec::Raised, id, None);
    window::run(id, |w| {
        #[cfg(windows)]
        if let Ok(handle) = w.window_handle()
            && let iced::window::raw_window_handle::RawWindowHandle::Win32(h) = handle.as_raw()
        {
            crate::shared::platform::sys::open::raise_topmost(h.hwnd.get());
        }
        #[cfg(not(windows))]
        if let Ok(handle) = w.window_handle()
            && let Err(e) = super::shape::raise(handle.as_raw())
        {
            crate::log!("[opencircle] window raise: {e}");
        }
    })
    .discard()
}

/// Windows: the window `id` goes back to the topmost band after a hand-off to the browser drops
/// the overlay and what it owns out of it (`sys::open::mark_stay_topmost`). Elsewhere nothing.
pub fn stay_topmost<T: Send + 'static>(id: window::Id) -> Task<T> {
    record(Rec::StayTop, id, None);
    window::run(id, |w| {
        #[cfg(windows)]
        if let Ok(handle) = w.window_handle()
            && let iced::window::raw_window_handle::RawWindowHandle::Win32(h) = handle.as_raw()
        {
            crate::shared::platform::sys::open::mark_stay_topmost(h.hwnd.get());
        }
        #[cfg(not(windows))]
        let _ = w;
    })
    .discard()
}

/// Windows, X11: a click on the window `id` never activates it (no keys taken from the overlay or
/// the user's app); it still gets the mouse. Elsewhere nothing.
pub fn no_activate<T: Send + 'static>(id: window::Id) -> Task<T> {
    record(Rec::NoActivate, id, None);
    activation(id, false)
}

/// Windows: a click on the window `id` activates it again, so it takes keys (`no_activate` undone).
pub fn activatable<T: Send + 'static>(id: window::Id) -> Task<T> {
    record(Rec::Activatable, id, None);
    activation(id, true)
}

fn activation<T: Send + 'static>(id: window::Id, on: bool) -> Task<T> {
    let set = window::run(id, move |w| {
        #[cfg(windows)]
        if let Ok(handle) = w.window_handle()
            && let iced::window::raw_window_handle::RawWindowHandle::Win32(h) = handle.as_raw()
        {
            crate::shared::platform::sys::open::set_activatable(h.hwnd.get(), on);
        }
        #[cfg(not(windows))]
        let _ = (w, on);
    })
    .discard();
    #[cfg(target_os = "linux")]
    let set = set.chain(takes_keys(id, on));
    set
}

#[cfg(target_os = "linux")]
fn takes_keys<T: Send + 'static>(id: window::Id, on: bool) -> Task<T> {
    record(Rec::TakesKeys, id, None);
    window::run(id, move |w| {
        if let Ok(handle) = w.window_handle()
            && let Err(e) = super::shape::takes_keys(handle.as_raw(), on)
        {
            crate::log!("[opencircle] window input: {e}");
        }
    })
    .discard()
}

/// The full-screen overlay with `hole` (logical px, `scale` physical px per
/// logical) cut out of it but for `keep` (its bars there): clicks and the
/// wheel in the hole reach the app under it (Snip's long capture). `uncut`
/// makes it whole again.
pub fn hole<T: Send + 'static>(
    id: window::Id,
    hole: iced::Rectangle,
    keep: Vec<(iced::Rectangle, f32)>,
    scale: f32,
) -> Task<T> {
    forget_floating(id);
    // outward to whole px, as `picture::crop_bounds`: what is grabbed is in the hole
    let px = move |r: iced::Rectangle| {
        let (x0, y0) = ((r.x * scale).floor() as i32, (r.y * scale).floor() as i32);
        let (x1, y1) = (
            ((r.x + r.width) * scale).ceil() as i32,
            ((r.y + r.height) * scale).ceil() as i32,
        );
        (x0, y0, (x1 - x0).max(0) as u32, (y1 - y0).max(0) as u32)
    };
    window::run(id, move |w| {
        let keep: Vec<_> = (keep.into_iter())
            .map(|(r, corner)| (px(r), (corner * scale).round() as u32))
            .collect();
        if let Ok(handle) = w.window_handle()
            && let Err(e) = super::shape::hole(handle.as_raw(), px(hole), &keep)
        {
            crate::log!("[opencircle] window shape: {e}");
        }
    })
    .discard()
}

/// The window `id` is cut to `pieces` (window px) and nothing else (`shape::pieces`).
/// It is no floating window afterwards (R-19): a resize (DPI, rounding, an X11 ConfigureNotify)
/// must never re-cut it to a whole rounded rectangle, a solid box over the area. It stays out of
/// captures (`SEEN` is kept) and closes at once.
pub fn pieces<T: Send + 'static>(id: window::Id, pieces: Vec<(i32, i32, u32, u32)>) -> Task<T> {
    // nothing to cut where the window has its own alpha, and it must stay floating: `theme`
    // clears the background of floating windows only, and an opaque one is presented the GDI
    // way, which a DirectComposition window never shows (A-01: the slices were invisible)
    if has_alpha(
        cfg!(windows),
        composing(),
        PLAIN.lock().unwrap().contains(&id),
    ) {
        return Task::none();
    }
    unfloat(id);
    window::run(id, move |w| {
        if let Ok(handle) = w.window_handle()
            && let Err(e) = super::shape::pieces(handle.as_raw(), &pieces)
        {
            crate::log!("[opencircle] window shape: {e}");
        }
    })
    .discard()
}

/// Whether a floating window draws with per-pixel alpha through DirectComposition: on
/// Windows, while the window shell gives new windows no redirection bitmap (`dcomp::prepare`),
/// unless the window asked for a plain cut one.
fn has_alpha(windows: bool, composing: bool, plain: bool) -> bool {
    windows && composing && !plain
}

fn composing() -> bool {
    #[cfg(windows)]
    return iced_winit::NO_REDIRECTION.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(windows))]
    false
}

/// The window `id` shows the still picture `rgba` (`size` physical px, premultiplied) as
/// its face (`alpha_window::picture`; Windows only).
pub fn picture<T: Send + 'static>(id: window::Id, size: (u32, u32), rgba: Vec<u8>) -> Task<T> {
    window::run(id, move |w| {
        if let Ok(handle) = w.window_handle()
            && let Err(e) = super::alpha_window::picture(handle.as_raw(), size, &rgba)
        {
            crate::log!("[opencircle] window picture: {e}");
        }
    })
    .discard()
}

/// No system backdrop behind the transparent window `id` again
/// (`super::shape::no_backdrop`; `open` did it once): a theming mod re-applies its
/// blur to every window when its settings change, and long capture grabs
/// through the overlay's hole.
pub fn no_backdrop<T: Send + 'static>(id: window::Id) -> Task<T> {
    window::run(id, |w| {
        if let Ok(handle) = w.window_handle() {
            super::shape::no_backdrop(handle.as_raw(), true);
        }
    })
    .discard()
}

/// The system's blur behind the transparent window `id` (`super::shape::acrylic`).
pub fn acrylic<T: Send + 'static>(
    id: window::Id,
    dark: bool,
    blur: super::sys::effects::Blur,
) -> Task<T> {
    window::run(id, move |w| {
        if let Ok(handle) = w.window_handle() {
            super::shape::acrylic(handle.as_raw(), dark, blur);
        }
    })
    .discard()
}

/// No blur behind the window `id` any more: it is closing, and its picture goes first.
pub fn unblur<T: Send + 'static>(id: window::Id) -> Task<T> {
    window::run(id, |_w| {
        #[cfg(windows)]
        if let Ok(iced::window::raw_window_handle::RawWindowHandle::Win32(h)) =
            _w.window_handle().map(|h| h.as_raw())
        {
            super::host_blur::forget(h.hwnd.get());
        }
    })
    .discard()
}

/// Whole again (and not floating): the overlay is going full-screen.
pub fn uncut<T: Send + 'static>(id: window::Id) -> Task<T> {
    forget_floating(id);
    window::run(id, |w| {
        if let Ok(handle) = w.window_handle()
            && let Err(e) = super::shape::clear(handle.as_raw())
        {
            crate::log!("[opencircle] window shape: {e}");
        }
    })
    .discard()
}

/// The floating window `id` shows only a panel against one edge
/// (`super::shape::panel`), or all of it again (`None`). Nothing for any other window.
pub fn panel_cut<T: Send + 'static>(id: window::Id, panel: super::shape::Panel) -> Task<T> {
    #[cfg(test)]
    PANEL_CUTS.with(|c| c.borrow_mut().push((id, panel)));
    let radius = FLOATING
        .lock()
        .unwrap()
        .iter()
        .find(|(f, ..)| *f == id)
        .map(|(_, r, _)| *r);
    let Some(radius) = radius else {
        return Task::none();
    };
    window::run(id, move |w| {
        if let Ok(handle) = w.window_handle()
            && let Err(e) = super::shape::panel(handle.as_raw(), radius, panel)
        {
            crate::log!("[opencircle] window shape: {e}");
        }
    })
    .discard()
}

#[cfg(test)]
thread_local! {
    /// Tests: every `panel_cut` asked.
    pub static PANEL_CUTS: std::cell::RefCell<Vec<(window::Id, super::shape::Panel)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Cuts the floating window `id` to its content's shape again (it was resized).
/// Nothing for any other window.
pub fn reshape<T: Send + 'static>(id: window::Id) -> Task<T> {
    let radius = FLOATING
        .lock()
        .unwrap()
        .iter()
        .find(|(f, ..)| *f == id)
        .map(|(_, r, _)| *r);
    let Some(radius) = radius else {
        return Task::none();
    };
    window::run(id, move |w| {
        if let Ok(handle) = w.window_handle()
            && let Err(e) = super::shape::apply(handle.as_raw(), radius)
        {
            crate::log!("[opencircle] window shape: {e}");
        }
    })
    .discard()
}

/// `settings` with no OS title bar (every window of ours draws its own header or
/// none, whatever the caller asked for), our logo as the window icon (taskbar,
/// Alt+Tab) and, on Linux,
/// our app id: the desktop ties the window to `APP_ID.desktop`, and GNOME asks for
/// screenshot permission only for the app it sees in front.
pub(crate) fn app_window(settings: window::Settings) -> window::Settings {
    let settings = window::Settings {
        decorations: false,
        icon: ICON.get().cloned(),
        ..settings
    };
    #[cfg(target_os = "linux")]
    return window::Settings {
        platform_specific: window::settings::PlatformSpecific {
            application_id: crate::shared::platform::capture::portal::APP_ID.into(),
            ..settings.platform_specific
        },
        ..settings
    };
    #[cfg(not(target_os = "linux"))]
    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R19-9: a ring cut to pieces is no floating window: a resize does not re-cut it to a whole
    /// rectangle (`reshape` does nothing), and it stays out of captures.
    #[test]
    fn r19_9_a_resize_never_recuts_the_ring_to_a_box() {
        let id = window::Id::unique();
        FLOATING.lock().unwrap().push((id, 0.0, POPUP));
        SEEN.lock().unwrap().retain(|f| *f != id);
        PLAIN.lock().unwrap().push(id); // (as the area border asks: cut on Windows too)
        assert_eq!(reshape::<()>(id).units(), 1, "a floating window is re-cut");
        let _ = pieces::<()>(id, vec![(0, 0, 2, 10)]);
        assert!(!is_floating(id));
        assert_eq!(reshape::<()>(id).units(), 0, "the ring is not re-cut");
        assert!(!in_captures(id), "and stays out of captures");
    }

    /// A-01: cutting a DirectComposition window made it forget it was floating, so its
    /// background turned opaque and nothing of it was shown.
    #[test]
    fn a01_a_window_with_its_own_alpha_is_never_cut() {
        assert!(has_alpha(true, true, false), "the slices on Windows");
        assert!(
            !has_alpha(true, true, true),
            "a plain window is cut (area border)"
        );
        assert!(!has_alpha(true, false, false), "no DirectComposition: cut");
        assert!(!has_alpha(false, true, false), "X11 is cut");
    }

    #[test]
    fn no_window_ever_gets_the_os_title_bar() {
        let asked = window::Settings {
            decorations: true,
            ..window::Settings::default()
        };
        assert!(!app_window(asked).decorations);
    }

    /// Every window is opened by `normal` (app/windows.rs), `floating`, `screen` or `setup_window` here, all
    /// through `open`, so none can show a box, a gray strip or the OS title bar by forgetting
    /// a setting.
    #[test]
    fn no_window_is_opened_outside_the_helpers() {
        let call = concat!("window::", "open(");
        let mut stray = Vec::new();
        let mut dirs = vec![std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src"
        ))];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    // The tests of this very file mention the call.
                    let code = text.split("#[cfg(test)]").next().unwrap();
                    let n = code.matches(call).count();
                    if path.ends_with("shared/platform/windows.rs") {
                        assert_eq!(n, 1, "normal, floating and screen all go through open");
                    } else if n > 0 {
                        stray.push(path.display().to_string());
                    }
                }
            }
        }
        assert!(
            stray.is_empty(),
            "open windows through windows::floating / screen: {stray:?}"
        );
    }
}

/// The keyboard for `id` (a capture overlay shown from a shortcut), so Esc,
/// Enter and the arrows work without a click. `gain_focus` (winit: an Alt tap,
/// then SetForegroundWindow) is refused while the foreground is a hidden
/// window, e.g. the one Explorer keeps for the activation watermark (Windows
/// VM, 2026-11-03: SetForegroundWindow again, SwitchToThisWindow and
/// AllowSetForegroundWindow from our own process all failed). Then only
/// joining the foreground thread's input for the call works; it is skipped
/// for a hung window (attaching would hang us with it).
///
/// The Start menu or the Search pane (also the Action Center on Windows 10)
/// in front: Windows keeps its band above every app window and refuses the
/// foreground while it is open, so it is closed first (`shell_launcher`).
///
/// Linux: the shell's overview (GNOME's Activities) is drawn over every window;
/// it is left first, else the overlay stays behind it (#173, `sys::shell`).
pub fn foreground<T: Send + 'static>(id: window::Id) -> Task<T> {
    #[cfg(target_os = "linux")]
    crate::shared::platform::sys::shell::leave_overview();
    // Start / Search is closed before gain_focus: its Alt tap would reach
    // Start first and, with the shortcut's Alt still held (Alt+A), leave it in
    // its access-key mode, where Esc no longer closes it (VM).
    #[cfg(windows)]
    let close_launcher = window::run(id, |_| win::close_launcher()).discard();
    #[cfg(not(windows))]
    let close_launcher = Task::none();
    close_launcher
        .chain(window::gain_focus(id))
        .chain(window::run(id, |w| {
            #[cfg(windows)]
            if let Ok(handle) = w.window_handle()
                && let iced::window::raw_window_handle::RawWindowHandle::Win32(h) = handle.as_raw()
            {
                win::take_foreground(h.hwnd.get());
            }
            #[cfg(not(windows))]
            let _ = w;
        }))
        .discard()
}

/// The window opened next takes the activation token its trigger brought (the
/// desktop's permission to come to the front: Wayland xdg-activation, X11
/// startup notification), once; elsewhere there is none.
pub fn activate_next() {
    let token = crate::shared::platform::hotkey::activation::take();
    #[cfg(target_os = "linux")]
    if let Some(token) = token {
        crate::log!("[opencircle] the window opens with the desktop's activation token");
        iced_winit::activate_next_window(token);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = token;
}

/// Whether `foreground` must join the foreground thread's input: another
/// window than `ours` is in front (none: nothing to join) and it answers (a
/// hung one would hang us).
#[cfg_attr(not(windows), allow(dead_code))]
fn must_join(front: isize, ours: isize, hung: bool) -> bool {
    front != 0 && front != ours && !hung
}

/// The processes that host the Start menu, the Search pane and (Windows 10)
/// the Action Center / tray flyouts, by exe name: Windows 10 1903+ and 11 use
/// the first three, older Windows 10 ShellExperienceHost for Start too.
#[cfg_attr(not(windows), allow(dead_code))]
fn shell_launcher(exe: &str) -> bool {
    [
        "StartMenuExperienceHost.exe",
        "SearchApp.exe",
        "SearchHost.exe",
        "ShellExperienceHost.exe",
    ]
    .iter()
    .any(|n| n.eq_ignore_ascii_case(exe))
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput, SetFocus, VIRTUAL_KEY, VK_CONTROL,
        VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT,
        VK_SHIFT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsHungAppWindow,
        SetForegroundWindow,
    };

    /// Whether `front` belongs to the Start / Search host.
    fn launcher(front: HWND) -> bool {
        let mut pid = 0u32;
        // SAFETY: a plain query on a window handle the system gave us.
        unsafe { GetWindowThreadProcessId(front, Some(&mut pid)) };
        pid != 0
            && super::shell_launcher(&crate::shared::platform::capture::window_rect::exe_name(
                pid,
            ))
    }

    /// Closes the Start menu / Search pane in front with an Esc, the way the
    /// user would. Windows has no documented call that dismisses it
    /// (IAppVisibility only reports it). The shortcut's modifiers may still be
    /// held: they are released first, else the Esc becomes Ctrl+Shift+Esc
    /// (Task Manager), Alt+Esc (next window) or Ctrl+Esc (Start again).
    fn dismiss_launcher() {
        let key = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        // The generic key is checked (a synthetic Alt without a scan code
        // sets only VK_MENU, VM); both sides go up.
        let ext = KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY;
        let mut keys: Vec<INPUT> = [
            (VK_CONTROL, VK_LCONTROL, VK_RCONTROL),
            (VK_SHIFT, VK_LSHIFT, VK_RSHIFT),
            (VK_MENU, VK_LMENU, VK_RMENU),
        ]
        .into_iter()
        // SAFETY: a plain key-state query.
        .filter(|(vk, _, _)| unsafe { GetAsyncKeyState(i32::from(vk.0)) } < 0)
        .flat_map(|(_, left, right)| {
            let right_flags = if right == VK_RSHIFT {
                KEYEVENTF_KEYUP
            } else {
                ext
            };
            [key(left, KEYEVENTF_KEYUP), key(right, right_flags)]
        })
        .collect();
        keys.extend([
            key(VK_ESCAPE, KEYBD_EVENT_FLAGS(0)),
            key(VK_ESCAPE, KEYEVENTF_KEYUP),
        ]);
        // SAFETY: INPUTs of ours, their size given.
        unsafe { SendInput(&keys, size_of::<INPUT>() as i32) };
    }

    /// Closes the Start menu / Search pane when it is in front.
    pub fn close_launcher() {
        // SAFETY: plain queries on the foreground window.
        let mut front = unsafe { GetForegroundWindow() };
        if !launcher(front) {
            return;
        }
        dismiss_launcher();
        // ponytail: waits on the UI thread, at most 0.5 s and only with Start /
        // Search open; Start hands the foreground back to the app below it
        // within a few frames (to no window for a moment)
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            front = unsafe { GetForegroundWindow() };
            if !front.is_invalid() && !launcher(front) {
                break;
            }
        }
        crate::log!(
            "[opencircle] closed the Start menu / Search in front of the overlay: {}",
            !launcher(front)
        );
    }

    pub fn take_foreground(hwnd: isize) {
        let ours = HWND(hwnd as *mut _);
        // SAFETY: plain Win32 calls on our live window and the foreground one;
        // the input is detached again before returning.
        unsafe {
            let front = GetForegroundWindow();
            let hung = IsHungAppWindow(front).as_bool();
            if !super::must_join(front.0 as isize, hwnd, hung) {
                return;
            }
            let (them, me) = (GetWindowThreadProcessId(front, None), GetCurrentThreadId());
            let joined = them != me && AttachThreadInput(them, me, true).as_bool();
            let _ = SetForegroundWindow(ours);
            let _ = BringWindowToTop(ours);
            let _ = SetFocus(Some(ours));
            if joined {
                let _ = AttachThreadInput(them, me, false);
            }
            let taken = GetForegroundWindow() == ours;
            crate::log!("[opencircle] overlay took the keyboard from a refusing window: {taken}");
        }
    }
}

#[cfg(test)]
mod foreground_tests {
    use super::{must_join, shell_launcher};

    #[test]
    fn the_start_menu_and_search_hosts_are_closed_first_and_nothing_else() {
        for exe in [
            "StartMenuExperienceHost.exe",
            "SearchApp.exe",
            "SearchHost.exe",
            "shellexperiencehost.EXE",
        ] {
            assert!(shell_launcher(exe), "{exe}");
        }
        for exe in ["explorer.exe", "firefox.exe", "opencircle.exe", ""] {
            assert!(!shell_launcher(exe), "{exe}");
        }
    }

    #[test]
    fn the_overlay_joins_the_foreground_input_only_when_another_live_window_holds_it() {
        assert!(
            must_join(0x10116, 0x2000, false),
            "a refusing window holds it"
        );
        assert!(!must_join(0x2000, 0x2000, false), "ours already");
        assert!(
            !must_join(0, 0x2000, false),
            "no foreground: nothing to join"
        );
        assert!(
            !must_join(0x10116, 0x2000, true),
            "a hung window: never attach"
        );
    }
}
