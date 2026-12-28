//! Cuts a floating window to the rounded rectangle of its content, so no pixel
//! outside it exists (no white or black box behind a pill). Our CPU renderer
//! (softbuffer) has no per-pixel alpha on any platform, so the window itself is
//! cut: Windows `SetWindowRgn`, X11 the SHAPE extension (with or without a
//! compositor). Wayland has no way to cut a window, so there floating contents
//! are drawn square (`radius`) and fill the window: no stray pixel either.
//! Called by `platform/windows.rs` after a floating window opens and on every resize.
//! Also `opacity`: a whole window faded by the OS (Windows), for every open
//! and close (`motion`), so the CPU never redraws a fade.
//! Also `no_caption`: on Windows no window of ours ever gets the system's
//! classic title bar painted over its top (#126).
use iced::window::raw_window_handle::RawWindowHandle;

/// Whether a floating window can be cut to a rounded shape here (not on Wayland).
pub fn available() -> bool {
    super::monitor::can_hide_windows()
}

/// The corner radius a floating window's content should draw: `r` where the window
/// is cut to match, else 0 (square: a rounded corner would leave stray pixels).
pub fn radius(r: f32) -> f32 {
    if available() || smooth() { r } else { 0.0 }
}

/// Whether a floating window has real per-pixel alpha here, so its rounded corners are
/// anti-aliased by the renderer and nothing is cut: every Wayland compositor (the
/// window is ARGB: vendored softbuffer's `set_alpha`), X11 with a compositor. Windows
/// and X11 without one cut the window (`available`): a 1-bit edge.
pub fn smooth() -> bool {
    #[cfg(target_os = "linux")]
    {
        smooth_for(available(), x11::compositing)
    }
    #[cfg(not(target_os = "linux"))]
    false
}

/// `smooth` for a window system that can (`cut`) or can't cut windows; `compositing` is
/// asked only where windows are cut (X11).
#[cfg(any(target_os = "linux", test))]
fn smooth_for(cut: bool, compositing: impl FnOnce() -> bool) -> bool {
    !cut || compositing()
}

/// Asks the X server again whether a compositor runs (one may start or stop while we do):
/// called before each floating widget opens; windows opened from now on follow the answer.
pub fn recheck_compositor() {
    #[cfg(target_os = "linux")]
    if available() {
        x11::recheck();
    }
}

/// The corner radius a `w` x `h` window can take: `max`, but never more than half
/// its shorter side (so a pill's huge radius becomes a full round end).
pub fn corner(max: f32, w: f32, h: f32) -> f32 {
    max.min(w.min(h) / 2.0).max(0.0)
}

/// A `w` x `h` rounded rectangle of corner radius `r` (pixels) as `(x, y, w, h)`
/// bands: one rectangle per corner row, one for the straight middle.
// ponytail: hard (aliased) edge; X11 without a compositor has no better.
pub fn round_rect(w: u32, h: u32, r: u32) -> Vec<(i32, i32, u32, u32)> {
    let r = r.min(w / 2).min(h / 2);
    let mut bands = Vec::new();
    for row in 0..r {
        // Distance from the circle's centre row to this row's middle.
        let dy = r as f32 - row as f32 - 0.5;
        let inset = (r as f32 - (r as f32 * r as f32 - dy * dy).max(0.0).sqrt()).ceil() as u32;
        let inset = inset.min(w / 2);
        let width = w - 2 * inset;
        bands.push((inset as i32, row as i32, width, 1));
        bands.push((inset as i32, (h - 1 - row) as i32, width, 1));
    }
    if h > 2 * r {
        bands.push((0, r as i32, w, h - 2 * r));
    }
    bands
}

/// Removes the shape: the window is whole again (the overlay went full-screen).
pub fn clear(handle: RawWindowHandle) -> Result<(), String> {
    match handle {
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => win::clear(h.hwnd.get()),
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xlib(h) => x11::clear(h.window as u32),
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xcb(h) => x11::clear(h.window.get()),
        _ => Ok(()),
    }
}

/// The edge of its window a panel sits against (`panel`): the window is wider
/// (taller) than the panel on the other side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Left,
    Right,
    Bottom,
}

/// A panel cut (`panel`): its anchor and extent (px), or `None` for the whole window.
pub type Panel = Option<(Anchor, u32)>;

thread_local! {
    /// The windows showing only a panel (`panel`): window, anchor, panel extent (px).
    static PANELS: std::cell::RefCell<Vec<(u64, Anchor, u32)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(any(windows, target_os = "linux"))]
fn has_panel(id: u64) -> bool {
    PANELS.with(|p| p.borrow().iter().any(|(i, ..)| *i == id))
}

/// The part of a `w` x `h` window (`id`) its cut shows: the panel `panel` set,
/// else all of it.
#[cfg(any(windows, target_os = "linux", test))]
fn shown(id: u64, w: u32, h: u32) -> Px {
    let spec = PANELS.with(|p| {
        p.borrow()
            .iter()
            .find(|(i, ..)| *i == id)
            .map(|(_, a, e)| (*a, *e))
    });
    match spec {
        None => (0, 0, w, h),
        Some((Anchor::Left, e)) => (0, 0, e.min(w), h),
        Some((Anchor::Right, e)) => (w.saturating_sub(e) as i32, 0, e.min(w), h),
        Some((Anchor::Bottom, e)) => (0, h.saturating_sub(e) as i32, w, e.min(h)),
    }
}

/// The cut window behind `handle` shows only a panel `extent` px wide (tall
/// for `Bottom`) against its `anchor` edge, rounded at `max_radius`; `None`:
/// all of it again (W61). Kept through later size changes: an inner-edge drag
/// sizes the window once to the widest the drag can reach, then only this
/// cut follows the pointer (no window move or size per step: nothing shakes).
pub fn panel(handle: RawWindowHandle, max_radius: f32, panel: Panel) -> Result<(), String> {
    let id = match handle {
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => h.hwnd.get() as u64,
        // (the ids `x11::place` / `x11::apply` look it up by)
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xlib(h) => u64::from(h.window as u32),
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xcb(h) => u64::from(h.window.get()),
        _ => return Ok(()),
    };
    PANELS.with(|p| {
        let mut p = p.borrow_mut();
        p.retain(|(i, ..)| *i != id);
        if let Some((anchor, extent)) = panel {
            p.push((id, anchor, extent));
        }
    });
    apply(handle, max_radius)
}

/// Shapes the window behind `handle` to its rounded rectangle (`max_radius` in
/// logical px, see `corner`). `Ok` also when this window system needs nothing.
pub fn apply(handle: RawWindowHandle, max_radius: f32) -> Result<(), String> {
    match handle {
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => win::apply(h.hwnd.get(), max_radius),
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xlib(h) => x11::apply(h.window as u32, max_radius),
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xcb(h) => x11::apply(h.window.get(), max_radius),
        _ => {
            let _ = max_radius;
            Ok(())
        }
    }
}

/// X11: moves and sizes the window behind `handle` in ONE request (`origin`,
/// `px`: physical desktop px), so no frame shows it moved at its old size
/// (one edge would jump with the other). A cut window (`max_radius`) is cut
/// first to the larger of its old and new size: its held edge never shows
/// clipped meanwhile (the exact cut follows its `Resized`). `Ok(false)`: not
/// an X11 window (the caller moves and sizes it itself).
#[cfg(not(windows))]
pub fn place(
    handle: RawWindowHandle,
    origin: (i32, i32),
    px: (u32, u32),
    max_radius: Option<f32>,
) -> Result<bool, String> {
    match handle {
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xlib(h) => {
            x11::place(h.window as u32, origin, px, max_radius).map(|_| true)
        }
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xcb(h) => x11::place(h.window.get(), origin, px, max_radius).map(|_| true),
        _ => {
            let _ = (origin, px, max_radius);
            Ok(false)
        }
    }
}

/// The floating widgets' surface colour (sRGB), set with the theme
/// (`shared::theme`): what a cut window's grown part shows until it draws
/// again (W61).
static FILL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x14_17_21);

pub fn set_fill(rgb: [u8; 3]) {
    let [r, g, b] = rgb.map(u32::from);
    FILL.store(r << 16 | g << 8 | b, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(any(windows, target_os = "linux"))]
fn fill() -> [u8; 3] {
    let v = FILL.load(std::sync::atomic::Ordering::Relaxed);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// Windows: the client size (physical px) of the window behind `window` now,
/// for the CPU renderer (`iced_tiny_skia`'s `WINDOW_SIZE`, W61).
#[cfg(windows)]
pub fn client_size(
    window: &dyn iced::window::raw_window_handle::HasWindowHandle,
) -> Option<(u32, u32)> {
    let RawWindowHandle::Win32(h) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let mut r = windows::Win32::Foundation::RECT::default();
    // SAFETY: reading the client rect of a live window of this process.
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetClientRect(
            windows::Win32::Foundation::HWND(h.hwnd.get() as *mut _),
            &mut r,
        )
    }
    .ok()?;
    Some((
        (r.right - r.left).max(0) as u32,
        (r.bottom - r.top).max(0) as u32,
    ))
}

/// A window px rectangle: x, y, width, height.
pub type Px = (i32, i32, u32, u32);

/// Edges: left, top, right, bottom.
#[cfg(any(windows, test))]
pub type Edges = (i32, i32, i32, i32);

/// A window resized from `old` to `new` (its client area, desktop px) by its
/// LEFT edge, its right one held (a chat docked right, sized by its inner
/// edge): the part of its old picture to keep, right-aligned, as the
/// destination and source rectangles (W56). The system keeps the old picture
/// top-left aligned, so until the window draws again its docked right edge
/// would jump with the left one. `None`: the default is right.
#[cfg(any(windows, test))]
pub fn kept_right(old: Edges, new: Edges) -> Option<(Edges, Edges)> {
    if new.2 != old.2 || new.0 == old.0 {
        return None;
    }
    let width = (new.2 - new.0).min(old.2 - old.0);
    let height = (new.3 - new.1).min(old.3 - old.1);
    (width > 0 && height > 0).then_some((
        (new.2 - width, new.1, new.2, new.1 + height),
        (old.2 - width, old.1, old.2, old.1 + height),
    ))
}

/// A `w` x `h` window less `hole`, but with `keep` (bars over the hole, each
/// with its corner radius: a bar's round ends keep no square of the window
/// behind them): the bands above, below, left and right of the hole, then `keep`.
pub fn holed(w: u32, h: u32, hole: Px, keep: &[(Px, u32)]) -> Vec<Px> {
    let (wi, hi) = (w as i32, h as i32);
    let (x0, y0) = (hole.0.clamp(0, wi), hole.1.clamp(0, hi));
    let (x1, y1) = (
        (hole.0 + hole.2 as i32).clamp(x0, wi),
        (hole.1 + hole.3 as i32).clamp(y0, hi),
    );
    let bands = [
        (0, 0, wi, y0),
        (0, y1, wi, hi - y1),
        (0, y0, x0, y1 - y0),
        (x1, y0, wi - x1, y1 - y0),
    ];
    (bands.into_iter())
        .filter(|b| b.2 > 0 && b.3 > 0)
        .map(|(x, y, w, h)| (x, y, w as u32, h as u32))
        .chain(keep.iter().flat_map(|&((x, y, w, h), r)| {
            (round_rect(w, h, r).into_iter())
                .filter(|b| b.2 > 0 && b.3 > 0)
                .map(move |(bx, by, bw, bh)| (x + bx, y + by, bw, bh))
        }))
        .collect()
}

/// Shapes the window behind `handle` to `holed`: clicks and the wheel in the
/// hole reach the window under it (Snip's long capture). `Ok` also where
/// nothing can be cut (Wayland).
pub fn hole(handle: RawWindowHandle, hole: Px, keep: &[(Px, u32)]) -> Result<(), String> {
    match handle {
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => win::rects(h.hwnd.get(), |w, h| {
            // the owner's Windows 11 PC showed the area blurred (2026-11-03): the cut vs the window
            crate::log!("[opencircle] window hole: window {w}x{h}, hole {hole:?}, kept {keep:?}");
            holed(w, h, hole, keep)
        }),
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xlib(h) => x11::rects(h.window as u32, |w, h| holed(w, h, hole, keep)),
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xcb(h) => x11::rects(h.window.get(), |w, h| holed(w, h, hole, keep)),
        _ => {
            let _ = (hole, keep);
            Ok(())
        }
    }
}

/// Shapes the window behind `handle` to exactly `pieces` (window px): R-19's ring.
/// `Ok` also where nothing can be cut (Wayland).
pub fn pieces(handle: RawWindowHandle, pieces: &[Px]) -> Result<(), String> {
    match handle {
        #[cfg(windows)]
        // a DirectComposition window draws only the pieces (`kit::recording::area_border`) and is
        // not cut: DWM showed nothing of one cut to a region (W-F)
        RawWindowHandle::Win32(h) if super::dcomp::is_dcomp(h.hwnd.get()) => {
            win::clear(h.hwnd.get())
        }
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => win::rects(h.hwnd.get(), |_, _| pieces.to_vec()),
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xlib(h) => x11::rects(h.window as u32, |_, _| pieces.to_vec()),
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xcb(h) => x11::rects(h.window.get(), |_, _| pieces.to_vec()),
        _ => {
            let _ = pieces;
            Ok(())
        }
    }
}

/// Shapes the X11 window behind `handle` to `parts` (window px, each with its
/// corner radius): Wayland's long capture pop-up, a picture over a panel.
/// `Ok` where nothing can be cut.
pub fn parts(handle: RawWindowHandle, parts: &[(Px, u32)]) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let of = |_, _| {
        (parts.iter())
            .flat_map(|&((x, y, w, h), r)| {
                round_rect(w, h, r)
                    .into_iter()
                    .map(move |(bx, by, bw, bh)| (x + bx, y + by, bw, bh))
            })
            .collect()
    };
    match handle {
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xlib(h) => x11::rects(h.window as u32, of),
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xcb(h) => x11::rects(h.window.get(), of),
        _ => {
            let _ = parts;
            Ok(())
        }
    }
}

/// Whether a whole window can fade here (`opacity`): Windows (DWM composites
/// a layered window's alpha on the GPU, free for our CPU renderer).
// ponytail: Windows only. X11 has _NET_WM_WINDOW_OPACITY (compositor-only),
// Wayland nothing; there windows show and go at once (Linux test round).
pub fn can_fade() -> bool {
    cfg!(windows)
}

/// The window behind `handle` drawn at `alpha` (0..1) of its opacity, as a
/// whole (a fade without redrawing a pixel). Nothing where `can_fade` is false.
pub fn opacity(handle: RawWindowHandle, alpha: f32) -> Result<(), String> {
    match handle {
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => win::opacity(h.hwnd.get(), alpha),
        _ => {
            let _ = alpha;
            Ok(())
        }
    }
}

/// The window behind `handle` as `fade` takes it (a plain number, for a
/// thread); `None` where windows can't fade.
pub fn fadeable(handle: RawWindowHandle) -> Option<isize> {
    match handle {
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Fades the window `fadeable` gave along `shown` (its opacity), one step per
/// screen refresh, and returns when `shown` is done; `rise` (logical px): it
/// also sits that much lower while closed (rises as it opens, sinks as it
/// closes). The fade is the window's latest from this call (an older one
/// stops; a later `clear_now` stops this one); the returned run blocks: call
/// it on a thread of its own (`windows::fade`).
pub fn fade(
    window: isize,
    shown: crate::shared::kit::motion::Shown,
    rise: f32,
) -> impl FnOnce() + Send {
    #[cfg(windows)]
    return win::fade(window, shown, rise);
    #[cfg(not(windows))]
    move || {
        let _ = (window, shown, rise);
    }
}

/// How many LOGICAL px of a window's client area hang below the visible window, at `scale`
/// (physical px per logical px, the window's own monitor's; `windows`: we are on Windows): there winit's undecorated-shadow
/// window moves its client rect down 1 PHYSICAL px (`WM_NCCALCSIZE`: top and bottom `+= 1`), so
/// the last row is cut off, except maximised (the work area). Elsewhere 0.
pub(crate) fn shift_for(windows: bool, maximised: bool, scale: f32) -> f32 {
    match windows && !maximised {
        // <= 0.1: the scale is not known yet (taken as 1)
        true => 1.0 / if scale > 0.1 { scale } else { 1.0 },
        false => 0.0,
    }
}

/// Windows: the system never paints its classic title bar over the window behind
/// `handle` (`win::no_caption`). Called once by `platform/windows.rs` for every window it
/// opens. Elsewhere nothing.
pub fn no_caption(handle: RawWindowHandle) {
    #[cfg(windows)]
    if let RawWindowHandle::Win32(h) = handle {
        win::no_caption(h.hwnd.get());
    }
    #[cfg(not(windows))]
    let _ = handle;
}

/// Windows: the window `fadeable` gave at `alpha` at once, from the calling thread,
/// its fade (if any) stopped. 0 = clear: nothing it draws shows until its opacity
/// is set again (the overlay's close: its last frames, the empty view and the
/// restore from full-screen, are drawn before it hides, and none of them may
/// show); back up, it shows the picture it last drew, nothing redrawn. Nothing
/// where windows can't fade.
pub fn opacity_now(window: isize, alpha: f32) {
    #[cfg(windows)]
    win::opacity_now(window, alpha);
    #[cfg(not(windows))]
    let _ = (window, alpha);
}

/// Windows: the window behind `handle` never gets a taskbar button: a tool
/// window (`WS_EX_TOOLWINDOW`, not `WS_EX_APPWINDOW`) now and after every style
/// winit writes (`win::wndproc`). winit's `skip_taskbar` only deletes the
/// button once; the window's next show (or leaving full-screen) brings it back.
/// Needs `no_caption` first (its subclass). Elsewhere nothing.
pub fn no_taskbar(handle: RawWindowHandle) {
    #[cfg(windows)]
    if let RawWindowHandle::Win32(h) = handle {
        win::no_taskbar(h.hwnd.get());
    }
    #[cfg(not(windows))]
    let _ = handle;
}

/// The window behind `handle` as a plain number (`keep_above` takes it): its
/// HWND (Windows) or X11 window id; `None` elsewhere.
pub fn raw_id(handle: RawWindowHandle) -> Option<isize> {
    match handle {
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xlib(h) => Some(h.window as isize),
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xcb(h) => Some(h.window.get() as isize),
        _ => None,
    }
}

/// The window behind `handle` always above the window `owner` (`raw_id`) in
/// z-order: Windows makes `owner` its owner (an owned window is always above
/// its owner and is not hidden with it: the chat outlives the overlay's hide),
/// X11 its transient (`WM_TRANSIENT_FOR`: window managers stack a transient
/// over its parent, a full-screen one too). Clicks outside it still reach
/// `owner`: two windows. `Ok` where nothing can be done (Wayland).
pub fn keep_above(handle: RawWindowHandle, owner: isize) -> Result<(), String> {
    match handle {
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::WindowsAndMessaging::{GWLP_HWNDPARENT, SetWindowLongPtrW};
            // SAFETY: both are live windows of this process (the UI's raw handles);
            // GWLP_HWNDPARENT on a top-level window sets its owner.
            unsafe { SetWindowLongPtrW(HWND(h.hwnd.get() as *mut _), GWLP_HWNDPARENT, owner) };
            Ok(())
        }
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xlib(h) => x11::transient(h.window as u32, owner as u32),
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xcb(h) => x11::transient(h.window.get(), owner as u32),
        _ => {
            let _ = owner;
            Ok(())
        }
    }
}

/// X11: the window on top of the others (ours have no window manager above them to do it).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn raise(handle: RawWindowHandle) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if let Some(window) = xid(handle) {
        return x11::raise(window);
    }
    let _ = handle;
    Ok(())
}

/// X11: whether the window manager may give this window the keyboard (`WM_HINTS`
/// input; asked before it is mapped, a window never takes it on the way up). Nothing elsewhere.
#[cfg(target_os = "linux")]
pub fn takes_keys(handle: RawWindowHandle, on: bool) -> Result<(), String> {
    match xid(handle) {
        Some(window) => x11::takes_keys(window, on),
        None => Ok(()),
    }
}

/// X11 (KDE): the window goes at once when it closes; KWin would fade it out, into the
/// capture that follows. Nothing elsewhere.
#[cfg(target_os = "linux")]
pub fn goes_at_once(handle: RawWindowHandle) -> Result<(), String> {
    match xid(handle) {
        Some(window) => x11::goes_at_once(window),
        None => Ok(()),
    }
}

#[cfg(target_os = "linux")]
fn xid(handle: RawWindowHandle) -> Option<u32> {
    match handle {
        RawWindowHandle::Xlib(h) => Some(h.window as u32),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}

/// Windows: no system backdrop (blur, acrylic, mica) behind the window behind
/// `handle`, whatever put it there. A theming mod (Windhawk "Translucent Windows",
/// owner 2026-11-03) gives every new top-level window of every process an
/// acrylic blur over its whole rect, our cut-out holes included: long capture
/// grabbed the blur instead of the page, and pills sat on a grey box. Called once
/// by `platform/windows.rs` for every window it opens, after it is created
/// (where such mods act); `transparent`: the window's per-pixel alpha (winit's
/// empty blur-behind region) stays on. Elsewhere nothing.
pub fn no_backdrop(handle: RawWindowHandle, transparent: bool) {
    #[cfg(windows)]
    if let RawWindowHandle::Win32(h) = handle {
        win::no_backdrop(h.hwnd.get(), transparent);
    }
    #[cfg(not(windows))]
    let _ = (handle, transparent);
}

#[cfg(windows)]
pub(super) use win::{keep_layered, see_behind};

#[cfg(windows)]
mod win {
    use super::corner;
    use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_OR, SetWindowRgn,
    };
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, GWL_EXSTYLE, GWL_STYLE, GWLP_WNDPROC, GetPropW, GetWindowLongPtrW,
        GetWindowRect, NCCALCSIZE_PARAMS, RemovePropW, STYLESTRUCT, SWP_NOSIZE, SetPropW,
        SetWindowLongPtrW, WINDOWPOS, WM_DISPLAYCHANGE, WM_DPICHANGED,
        WM_DWMCOLORIZATIONCOLORCHANGED, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY,
        WM_POWERBROADCAST, WM_SETICON, WM_SETTEXT, WM_SETTINGCHANGE, WM_STYLECHANGING,
        WM_WINDOWPOSCHANGED, WM_WINDOWPOSCHANGING, WM_WTSSESSION_CHANGE, WNDPROC, WS_EX_LAYERED,
        WS_EX_TRANSPARENT, WS_VISIBLE, WVR_VALIDRECTS,
    };
    use windows::core::{PCWSTR, w};

    /// The window's own procedure (winit's), kept while ours sits in front of it.
    const NEXT: PCWSTR = w!("OpenCircle.next_wndproc");

    /// winit keeps an undecorated window's style overlapped (it hides the caption
    /// with its WM_NCCALCSIZE) and hands WM_NCACTIVATE on to DefWindowProc. Where
    /// DWM does not draw the frame (the full-screen overlay, windows cut by a
    /// region) DefWindowProc then paints the classic caption, "OpenCircle", over
    /// the top 22 px of our content at every (de)activation (the Start menu, a
    /// click on another app), and nothing paints over it: only damage is redrawn.
    /// lParam -1 tells DefWindowProc not to repaint the non-client area; winit
    /// still sees every activation. The other ways the system paints that caption
    /// (Windows 11 draws its themed one through them): the theme engine's
    /// WM_NCUAHDRAWCAPTION / WM_NCUAHDRAWFRAME (swallowed), and DefWindowProc's
    /// WM_SETTEXT / WM_SETICON on a visible window (run with WS_VISIBLE off for
    /// the call, so nothing is painted; the text and icon are still set).
    pub fn no_caption(hwnd: isize) {
        let hwnd = HWND(hwnd as *mut _);
        let ours = wndproc as *const () as isize;
        // SAFETY: `hwnd` is a live window of this thread. The next procedure is
        // stored before ours is installed, so `wndproc` always finds it.
        unsafe {
            let next = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
            if next == ours || SetPropW(hwnd, NEXT, Some(HANDLE(next as *mut _))).is_err() {
                return;
            }
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, ours);
        }
    }

    unsafe extern "system" fn wndproc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        // SAFETY: the property holds the procedure `no_caption` replaced, a valid
        // WNDPROC of this window (never null: it is set before ours goes in).
        unsafe {
            let next: WNDPROC = std::mem::transmute(GetPropW(h, NEXT).0);
            if msg == WM_NCDESTROY {
                let _ = RemovePropW(h, NEXT);
                let _ = RemovePropW(h, LAYERED);
                let _ = RemovePropW(h, CLEAR);
                let _ = RemovePropW(h, TOOL);
                let _ = RemovePropW(h, SHAPE);
            }
            // Resized by its left edge, its right one held: the old picture kept
            // right-aligned until the window draws again, so the held edge stays
            // put (`kept_right`), as a docked side panel does.
            if msg == WM_NCCALCSIZE && w.0 != 0 {
                let params = l.0 as *mut NCCALCSIZE_PARAMS;
                let edges = |r: RECT| (r.left, r.top, r.right, r.bottom);
                let old = edges((*params).rgrc[2]);
                let result = CallWindowProcW(next, h, msg, w, l);
                let kept = super::kept_right(old, edges((*params).rgrc[0]));
                if let (0, Some((to, from))) = (result.0, kept) {
                    let rect = |(left, top, right, bottom)| RECT {
                        left,
                        top,
                        right,
                        bottom,
                    };
                    ((*params).rgrc[1], (*params).rgrc[2]) = (rect(to), rect(from));
                    return LRESULT(WVR_VALIDRECTS as isize);
                }
                return result;
            }
            // A cut window's shape follows every change of its size or DPI here,
            // as it happens: a move onto a monitor of another scale resizes the
            // window inside winit's WM_DPICHANGED, and iced's `Resized` (`reshape`)
            // can come late or not at all (no size change), leaving the old cut.
            let sized = |m| m == msg && (*(l.0 as *const WINDOWPOS)).flags.0 & SWP_NOSIZE.0 == 0;
            let cut_window = !GetPropW(h, SHAPE).is_invalid();
            if sized(WM_WINDOWPOSCHANGING) {
                let to = &*(l.0 as *const WINDOWPOS);
                let to = (to.cx.max(0) as u32, to.cy.max(0) as u32);
                crate::shared::platform::system_glass::shrinks(h.0 as isize, to);
            }
            if matches!(
                msg,
                WM_SETTINGCHANGE
                    | WM_DWMCOLORIZATIONCOLORCHANGED
                    | WM_POWERBROADCAST
                    | WM_WTSSESSION_CHANGE
                    | WM_DISPLAYCHANGE
            ) {
                crate::shared::platform::system_glass::changes(h.0 as isize);
            }
            if sized(WM_WINDOWPOSCHANGING) && cut_window {
                let mut was = RECT::default();
                if GetWindowRect(h, &mut was).is_ok() {
                    BEFORE.set(Some((h.0 as isize, was)));
                }
            }
            let resized = msg == WM_DPICHANGED || sized(WM_WINDOWPOSCHANGED);
            if resized && cut_window {
                let result = CallWindowProcW(next, h, msg, w, l);
                let max_radius = (GetPropW(h, SHAPE).0 as usize - 1) as f32 / 100.0;
                if let Err(e) = cut(h, max_radius) {
                    crate::log!("[opencircle] window shape: {e}");
                }
                if msg == WM_WINDOWPOSCHANGED {
                    fill_grown(h);
                }
                return result;
            }
            // winit rewrites the extended style whole on every show, hide or
            // full-screen change: a faded window (`opacity`) stays layered, its
            // alpha kept (else it would flash in opaque before its fade)
            if msg == WM_STYLECHANGING
                && w.0 as i32 == GWL_EXSTYLE.0
                && !GetPropW(h, LAYERED).is_invalid()
            {
                let style = &mut *(l.0 as *mut STYLESTRUCT);
                style.styleNew |= WS_EX_LAYERED.0;
                if !GetPropW(h, CLEAR).is_invalid() {
                    style.styleNew |= WS_EX_TRANSPARENT.0;
                }
            }
            // ... and a tool window stays one (no taskbar button, `no_taskbar`)
            if msg == WM_STYLECHANGING
                && w.0 as i32 == GWL_EXSTYLE.0
                && !GetPropW(h, TOOL).is_invalid()
            {
                let style = &mut *(l.0 as *mut STYLESTRUCT);
                style.styleNew = tool_style(style.styleNew);
            }
            match msg {
                WM_NCUAHDRAWCAPTION | WM_NCUAHDRAWFRAME => LRESULT(0),
                WM_NCACTIVATE => CallWindowProcW(next, h, msg, w, LPARAM(-1)),
                WM_SETTEXT | WM_SETICON => {
                    let style = GetWindowLongPtrW(h, GWL_STYLE);
                    let shown = style & WS_VISIBLE.0 as isize != 0;
                    if shown {
                        SetWindowLongPtrW(h, GWL_STYLE, style & !(WS_VISIBLE.0 as isize));
                    }
                    let result = CallWindowProcW(next, h, msg, w, l);
                    if shown {
                        let now = GetWindowLongPtrW(h, GWL_STYLE);
                        SetWindowLongPtrW(h, GWL_STYLE, now | WS_VISIBLE.0 as isize);
                    }
                    result
                }
                _ => CallWindowProcW(next, h, msg, w, l),
            }
        }
    }

    /// Undocumented: the theme engine asks the window to paint its caption / frame.
    pub(super) const WM_NCUAHDRAWCAPTION: u32 = 0x00AE;
    pub(super) const WM_NCUAHDRAWFRAME: u32 = 0x00AF;

    thread_local! {
        /// A cut window's rect as a size change of it began (`fill_grown`).
        static BEFORE: std::cell::Cell<Option<(isize, RECT)>> = const { std::cell::Cell::new(None) };
    }

    /// A cut window just grew (W61): the part its old picture doesn't cover is
    /// painted in the widget's colour at once, opaque, so no frame shows the
    /// desktop through it before iced draws the new size (a floating window is
    /// transparent: its unpainted area is see-through). A 1 px 32-bit DIB
    /// stretched over it: GDI's own fills leave alpha 0 there.
    fn fill_grown(h: HWND) {
        use windows::Win32::Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, ReleaseDC, SRCCOPY,
            StretchDIBits,
        };
        let Some((_, was)) = BEFORE.take().filter(|(w, _)| *w == h.0 as isize) else {
            return;
        };
        let mut now = RECT::default();
        // SAFETY: `h` is a live window of this thread.
        if unsafe { GetWindowRect(h, &mut now) }.is_err() {
            return;
        }
        let size = |r: RECT| (r.right - r.left, r.bottom - r.top);
        let ((w, ht), (ow, oh)) = (size(now), size(was));
        let apart = was.right <= now.left
            || was.left >= now.right
            || was.bottom <= now.top
            || was.top >= now.bottom;
        if (w, ht) == (ow, oh) || apart || w <= 0 || ht <= 0 {
            return;
        }
        let hole = (was.left - now.left, was.top - now.top, ow as u32, oh as u32);
        let bands = super::holed(w as u32, ht as u32, hole, &[]);
        if bands.is_empty() {
            return;
        }
        let [r, g, b] = super::fill();
        let pixel = [b, g, r, 255u8];
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 1,
                biHeight: 1,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: `h` is a live window of this thread; its DC is released
        // below; `pixel` is the 1x1 32-bit DIB `info` describes.
        unsafe {
            let dc = GetDC(Some(h));
            if dc.is_invalid() {
                return;
            }
            for (x, y, bw, bh) in bands {
                let (bw, bh) = (bw as i32, bh as i32);
                let bits = Some(pixel.as_ptr().cast());
                StretchDIBits(
                    dc,
                    x,
                    y,
                    bw,
                    bh,
                    0,
                    0,
                    1,
                    1,
                    bits,
                    &info,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            }
            ReleaseDC(Some(h), dc);
        }
    }

    /// Set on a window `opacity` made layered (`wndproc` keeps it so).
    const LAYERED: PCWSTR = w!("OpenCircle.layered");
    /// Set on a window `opacity` made clear: the mouse goes through it (`wndproc` keeps it so).
    const CLEAR: PCWSTR = w!("OpenCircle.clear");
    /// Set on a window `no_taskbar` made a tool window (`wndproc` keeps it so).
    const TOOL: PCWSTR = w!("OpenCircle.tool");
    /// Set on a window `apply` cut: its max radius in 1/100 logical px, plus 1
    /// (never null); `wndproc` cuts it again at every size or DPI change.
    const SHAPE: PCWSTR = w!("OpenCircle.shape");

    /// An extended style with no taskbar button.
    pub(super) fn tool_style(ex: u32) -> u32 {
        use windows::Win32::UI::WindowsAndMessaging::{WS_EX_APPWINDOW, WS_EX_TOOLWINDOW};
        (ex | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0
    }

    pub fn no_taskbar(hwnd: isize) {
        let hwnd = HWND(hwnd as *mut _);
        // SAFETY: `hwnd` is a live window of this thread; a property of ours and
        // its extended style (which our `wndproc` then keeps).
        unsafe {
            if SetPropW(hwnd, TOOL, Some(HANDLE(std::ptr::dangling_mut()))).is_ok() {
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, tool_style(ex as u32) as isize);
            }
        }
    }

    /// `SetWindowCompositionAttribute`'s data (undocumented, user32).
    #[repr(C)]
    struct Composition {
        attribute: u32,
        data: *mut std::ffi::c_void,
        size: usize,
    }
    /// Its accent: `state` 0 = none (no blur, no acrylic behind the window).
    #[repr(C)]
    #[derive(Default)]
    pub(super) struct Accent {
        pub(super) state: u32,
        flags: u32,
        colour: u32,
        animation: u32,
    }
    const WCA_ACCENT_POLICY: u32 = 19;
    type Attribute = unsafe extern "system" fn(HWND, *mut Composition) -> i32;

    /// user32's undocumented `name` (`Set`/`GetWindowCompositionAttribute`).
    fn composition(name: windows::core::PCSTR) -> Option<Attribute> {
        use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
        // SAFETY: user32 is loaded in every GUI process; both exports have this
        // signature since Windows 7.
        unsafe {
            let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
            GetProcAddress(user32, name).map(|f| std::mem::transmute::<_, Attribute>(f))
        }
    }

    /// The window's accent `state` and colour, or set (`set`) to `accent`.
    pub(super) fn accent(hwnd: HWND, set: Option<(u32, u32)>) -> Option<(u32, u32)> {
        let name = match set {
            Some(_) => windows::core::s!("SetWindowCompositionAttribute"),
            None => windows::core::s!("GetWindowCompositionAttribute"),
        };
        let call = composition(name)?;
        let (state, colour) = set.unwrap_or_default();
        let mut accent = Accent {
            state,
            colour,
            ..Accent::default()
        };
        let mut data = Composition {
            attribute: WCA_ACCENT_POLICY,
            data: &mut accent as *mut Accent as *mut _,
            size: std::mem::size_of::<Accent>(),
        };
        // SAFETY: `data` points at a live `Accent` of the size given.
        (unsafe { call(hwnd, &mut data) } != 0).then_some((accent.state, accent.colour))
    }

    /// The system's brush (`system_glass`) sees what is behind `hwnd`: Windows 11's attribute, or
    /// Windows 10's accent for it, which draws nothing by itself.
    pub fn see_behind(hwnd: isize) {
        use windows::Win32::Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute};
        const ACCENT_ENABLE_HOSTBACKDROP: u32 = 5;
        let hwnd = HWND(hwnd as *mut _);
        let yes = 1i32;
        // SAFETY: `hwnd` is a live window of this thread; the value is the 4 bytes told.
        let told = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                (&raw const yes).cast(),
                std::mem::size_of_val(&yes) as u32,
            )
        };
        if told.is_err() {
            let _ = accent(hwnd, Some((ACCENT_ENABLE_HOSTBACKDROP, 0)));
        }
    }

    pub fn no_backdrop(hwnd: isize, transparent: bool) {
        use windows::Win32::Graphics::Dwm::{
            DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DWMSBT_NONE,
            DWMWA_SYSTEMBACKDROP_TYPE, DwmEnableBlurBehindWindow, DwmSetWindowAttribute,
        };
        let hwnd = HWND(hwnd as *mut _);
        // no accent (the blur / acrylic such a mod sets)
        let _ = accent(hwnd, Some((0, 0)));
        // SAFETY: `hwnd` is a live window of this thread; these calls only set
        // its DWM attributes and, for a moment, its extended style.
        unsafe {
            // blur-behind: winit's empty region (per-pixel alpha) or off
            let region = CreateRectRgn(0, 0, -1, -1);
            let behind = DWM_BLURBEHIND {
                dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                fEnable: transparent.into(),
                hRgnBlur: region,
                fTransitionOnMaximized: false.into(),
            };
            let _ = DwmEnableBlurBehindWindow(hwnd, &behind);
            let _ = DeleteObject(region.into());
            // no system backdrop (Windows 11 22H2+; an error elsewhere). Such a mod
            // also rewrites this call, but leaves click-through windows alone: the
            // window is one for this call only (no input can arrive in between).
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_TRANSPARENT.0 as isize);
            let none = DWMSBT_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &none as *const _ as *const _,
                std::mem::size_of_val(&none) as u32,
            );
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
        }
    }

    pub fn opacity_now(hwnd: isize, alpha: f32) {
        // under the lock: no fade step lands after it (`fade`)
        let mut latest = LATEST.lock().unwrap();
        latest.retain(|(w, _)| *w != hwnd);
        if let Err(e) = opacity(hwnd, alpha) {
            crate::log!("[opencircle] window clear: {e}");
        }
    }

    /// From now on `hwnd` stays layered whatever styles winit writes (`wndproc`).
    pub(crate) fn keep_layered(hwnd: isize) -> Result<(), String> {
        // SAFETY: a property of ours on a live window of this process.
        unsafe {
            SetPropW(
                HWND(hwnd as *mut _),
                LAYERED,
                Some(HANDLE(std::ptr::dangling_mut())),
            )
        }
        .map_err(|e| e.to_string())
    }

    /// A layered window (style set once) at `alpha`; GDI still paints into it
    /// as before (the system keeps its picture) and its region still cuts it.
    /// A colour key already set (the live controller) stays. Clear (0), the mouse goes through it:
    /// Windows still gives a window that shows nothing the pointer (the pinned chat, clear above
    /// Snip, held Snip's crosshair back). On the window's own thread (`mouse_through`).
    pub fn opacity(hwnd: isize, alpha: f32) -> Result<(), String> {
        blend(hwnd, alpha)?;
        // (a picture window keeps its own style)
        match crate::shared::platform::alpha_window::is_picture(hwnd) {
            true => Ok(()),
            false => mouse_through(hwnd, (alpha.clamp(0.0, 1.0) * 255.0).round() == 0.0),
        }
    }

    /// `opacity`'s picture part alone: from any thread (a fade's steps).
    fn blend(hwnd: isize, alpha: f32) -> Result<(), String> {
        use windows::Win32::Foundation::COLORREF;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetLayeredWindowAttributes, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, LWA_COLORKEY,
            SetLayeredWindowAttributes,
        };
        let alpha = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        if crate::shared::platform::alpha_window::is_picture(hwnd) {
            return crate::shared::platform::alpha_window::picture_alpha(hwnd, alpha);
        }
        let hwnd = HWND(hwnd as *mut _);
        // SAFETY: `hwnd` is a live window of this process (the UI's raw handle);
        // these calls only read and change its extended style, its alpha and
        // a property of ours.
        unsafe {
            keep_layered(hwnd.0 as isize)?;
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let (mut key, mut flags) = (COLORREF(0), LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
            if ex & WS_EX_LAYERED.0 as isize == 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
            } else if GetLayeredWindowAttributes(hwnd, Some(&mut key), None, Some(&mut flags))
                .is_err()
            {
                flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
            }
            let flags = LWA_ALPHA | (flags & LWA_COLORKEY);
            SetLayeredWindowAttributes(hwnd, key, alpha, flags).map_err(|e| e.to_string())
        }
    }

    /// The mouse goes through `hwnd` while it is `clear`, and stops at it again after. Only on the
    /// window's own thread: a style changed from another one waits for that thread to answer.
    fn mouse_through(hwnd: isize, clear: bool) -> Result<(), String> {
        let hwnd = HWND(hwnd as *mut _);
        // SAFETY: a live window of this thread; its extended style and a property of ours.
        unsafe {
            let was = !GetPropW(hwnd, CLEAR).is_invalid();
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let through = WS_EX_TRANSPARENT.0 as isize;
            // (a window that lets the mouse through anyway, the live layer, is left alone)
            if clear && !was && ex & through == 0 {
                let set = SetPropW(hwnd, CLEAR, Some(HANDLE(std::ptr::dangling_mut())));
                set.map_err(|e| e.to_string())?;
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | through);
            } else if !clear && was {
                let _ = RemovePropW(hwnd, CLEAR);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !through);
            }
        }
        Ok(())
    }

    /// The latest fade of each window: an older one still running stops (a
    /// close during the opening, an overlay opened again).
    static LATEST: std::sync::Mutex<Vec<(isize, u64)>> = std::sync::Mutex::new(Vec::new());

    /// `super::fade`: a step per beat of the frame clock (`motion::FRAME`):
    /// the window changes once a frame, by the clock.
    pub fn fade(
        hwnd: isize,
        shown: crate::shared::kit::motion::Shown,
        rise: f32,
    ) -> impl FnOnce() + Send {
        // never reused (a number reused after a `clear_now` emptied the list
        // would let a stopped fade run on)
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let me = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // here, on the window's own thread, before the lock: a step that did it held the lock
        // and waited for this thread, which waited for the lock (#173, frozen after a recording)
        if shown.is_open()
            && let Err(e) = mouse_through(hwnd, false)
        {
            crate::log!("[opencircle] window fade: {e}");
        }
        {
            let mut latest = LATEST.lock().unwrap();
            latest.retain(|(w, _)| *w != hwnd);
            latest.push((hwnd, me));
        }
        move || steps(hwnd, me, shown, rise)
    }

    fn steps(hwnd: isize, me: u64, shown: crate::shared::kit::motion::Shown, rise: f32) {
        use std::time::{Duration, Instant};
        use windows::Win32::UI::WindowsAndMessaging::{
            SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
        };
        let mine = || LATEST.lock().unwrap().contains(&(hwnd, me));
        let h = HWND(hwnd as *mut _);
        let mut rest = RECT::default();
        // SAFETY: `h` is a live window of this process; reading its place and
        // DPI, and moving it (asynchronously: never waits on the UI thread).
        let px = rise * unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0;
        // the steps' gaps, for the log (the VM frame budget, #23)
        let (mut steps, mut last, mut worst) = (0, Instant::now(), Duration::ZERO);
        let mut next = Instant::now();
        if px == 0.0 || unsafe { GetWindowRect(h, &mut rest) }.is_ok() {
            // until done, or a newer fade took over
            while mine() {
                let step = Instant::now();
                (steps, worst, last) = (steps + 1, worst.max(step - last), step);
                let a = shown.at(step);
                // checked and stepped under the lock: never after a `clear_now`
                // (the window is already layered, `appear` made it so on the UI
                // thread: no style change here, so nothing waits on that thread;
                // `blend`, never `opacity`)
                let latest = LATEST.lock().unwrap();
                if !latest.contains(&(hwnd, me)) {
                    break;
                }
                if let Err(e) = blend(hwnd, a) {
                    crate::log!("[opencircle] window fade: {e}");
                    break;
                }
                drop(latest);
                if px != 0.0 {
                    let y = rest.top + ((1.0 - a) * px).round() as i32;
                    let how = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
                    // SAFETY: as above.
                    let _ = unsafe { SetWindowPos(h, None, rest.left, y, 0, 0, how) };
                }
                if !shown.moving(step) {
                    break;
                }
                // the frame clock's beat (`motion::FRAME`), on deadlines
                next += crate::shared::kit::motion::FRAME;
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        }
        LATEST.lock().unwrap().retain(|e| *e != (hwnd, me));
        crate::log!(
            "[opencircle] window fade: {steps} steps, max {} ms apart",
            worst.as_millis()
        );
    }

    pub fn clear(hwnd: isize) -> Result<(), String> {
        // SAFETY: `hwnd` is a live window of this process; no region = the whole window.
        unsafe {
            let _ = RemovePropW(HWND(hwnd as *mut _), SHAPE);
            SetWindowRgn(HWND(hwnd as *mut _), None, true)
        };
        Ok(())
    }

    /// Shapes the window to the union of `of(width, height)`'s rectangles.
    pub fn rects(hwnd: isize, of: impl FnOnce(u32, u32) -> Vec<super::Px>) -> Result<(), String> {
        let hwnd = HWND(hwnd as *mut _);
        let mut rect = RECT::default();
        // SAFETY: `hwnd` is a live window of this process. Each part region is
        // deleted after it is merged; the whole one is handed to the system.
        unsafe {
            let _ = RemovePropW(hwnd, SHAPE); // no rounded cut over these
            GetWindowRect(hwnd, &mut rect).map_err(|e| e.to_string())?;
            let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
            let region = CreateRectRgn(0, 0, 0, 0);
            for (x, y, rw, rh) in of(w.max(0) as u32, h.max(0) as u32) {
                let part = CreateRectRgn(x, y, x + rw as i32, y + rh as i32);
                CombineRgn(Some(region), Some(region), Some(part), RGN_OR);
                let _ = DeleteObject(part.into());
            }
            if SetWindowRgn(hwnd, Some(region), true) == 0 {
                return Err("SetWindowRgn failed".into());
            }
        }
        Ok(())
    }

    /// Cuts the window now and after every later size or DPI change (`wndproc`).
    pub fn apply(hwnd: isize, max_radius: f32) -> Result<(), String> {
        let hwnd = HWND(hwnd as *mut _);
        let tag = (max_radius.max(0.0) * 100.0).round() as usize + 1;
        // SAFETY: a property of ours on a live window of this process.
        unsafe { SetPropW(hwnd, SHAPE, Some(HANDLE(tag as *mut _))) }.map_err(|e| e.to_string())?;
        cut(hwnd, max_radius)
    }

    /// The corner radius, physical px, of a `w` x `h` window at `dpi` cut to
    /// `max_radius` logical px: the radius the kit draws there.
    pub(super) fn radius_px(max_radius: f32, dpi: u32, w: i32, h: i32) -> i32 {
        let scale = dpi.max(96) as f32 / 96.0;
        corner(max_radius * scale, w as f32, h as f32).round() as i32
    }

    fn cut(hwnd: HWND, max_radius: f32) -> Result<(), String> {
        // its picture has the alpha (`alpha_window::picture`): a cut would jag its edge
        if crate::shared::platform::alpha_window::is_picture(hwnd.0 as isize) {
            return Ok(());
        }
        // per-pixel alpha (DirectComposition, `super::super::dcomp`): the renderer draws the
        // rounded corners and nothing is cut, except a panel's edge
        if crate::shared::platform::dcomp::is_dcomp(hwnd.0 as isize)
            && !super::has_panel(hwnd.0 as u64)
        {
            // SAFETY: removing the region of a live window of this process.
            unsafe { SetWindowRgn(hwnd, None, true) };
            return Ok(());
        }
        let mut rect = RECT::default();
        // SAFETY: `hwnd` is a live window of this process (the UI's raw handle). The
        // region is handed to the system, which owns it after a successful call.
        unsafe {
            GetWindowRect(hwnd, &mut rect).map_err(|e| e.to_string())?;
            let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
            let (x, y, w, h) = super::shown(hwnd.0 as u64, w.max(0) as u32, h.max(0) as u32);
            let (w, h) = (w as i32, h as i32);
            let r = radius_px(max_radius, GetDpiForWindow(hwnd), w, h);
            let region = if r <= 0 {
                CreateRectRgn(x, y, x + w, y + h)
            } else {
                // The ellipse is 2r wide; the +1 is GDI's exclusive far edge.
                CreateRoundRectRgn(x, y, x + w + 1, y + h + 1, 2 * r, 2 * r)
            };
            if SetWindowRgn(hwnd, Some(region), true) == 0 {
                return Err("SetWindowRgn failed".into());
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod x11 {
    use super::{corner, round_rect};
    use xcb::{XidNew, shape, x};

    pub fn clear(window: u32) -> Result<(), String> {
        let (conn, _) =
            xcb::Connection::connect_with_extensions(None, &[xcb::Extension::Shape], &[])
                .map_err(|e| format!("X11: {e:?}"))?;
        conn.send_and_check_request(&shape::Mask {
            operation: shape::So::Set,
            destination_kind: shape::Sk::Bounding,
            destination_window: x::Window::new(window),
            x_offset: 0,
            y_offset: 0,
            source_bitmap: xcb::Xid::none(),
        })
        .map_err(|e| format!("X11: {e:?}"))
    }

    /// `window` is `parent`'s transient (`WM_TRANSIENT_FOR`).
    pub fn transient(window: u32, parent: u32) -> Result<(), String> {
        let (conn, _) = xcb::Connection::connect(None).map_err(|e| format!("X11: {e:?}"))?;
        conn.send_and_check_request(&x::ChangeProperty {
            mode: x::PropMode::Replace,
            window: x::Window::new(window),
            property: x::ATOM_WM_TRANSIENT_FOR,
            r#type: x::ATOM_WINDOW,
            data: &[x::Window::new(parent)],
        })
        .map_err(|e| format!("X11: {e:?}"))
    }

    pub fn raise(window: u32) -> Result<(), String> {
        let (conn, _) = xcb::Connection::connect(None).map_err(|e| format!("X11: {e:?}"))?;
        conn.send_and_check_request(&x::ConfigureWindow {
            window: x::Window::new(window),
            value_list: &[x::ConfigWindow::StackMode(x::StackMode::Above)],
        })
        .map_err(|e| format!("X11: {e:?}"))
    }

    pub fn takes_keys(window: u32, on: bool) -> Result<(), String> {
        // ICCCM WM_HINTS: flags (InputHint), input, and seven fields left unset
        let hints = [1u32, u32::from(on), 0, 0, 0, 0, 0, 0, 0];
        set(window, x::ATOM_WM_HINTS, x::ATOM_WM_HINTS, &hints)
    }

    pub fn goes_at_once(window: u32) -> Result<(), String> {
        let (conn, _) = xcb::Connection::connect(None).map_err(|e| format!("X11: {e:?}"))?;
        let atom = conn
            .wait_for_reply(conn.send_request(&x::InternAtom {
                only_if_exists: false,
                name: b"_KDE_NET_WM_SKIP_CLOSE_ANIMATION",
            }))
            .map_err(|e| format!("X11: {e:?}"))?
            .atom();
        set(window, atom, x::ATOM_CARDINAL, &[1])
    }

    fn set(window: u32, property: x::Atom, r#type: x::Atom, data: &[u32]) -> Result<(), String> {
        let (conn, _) = xcb::Connection::connect(None).map_err(|e| format!("X11: {e:?}"))?;
        conn.send_and_check_request(&x::ChangeProperty {
            mode: x::PropMode::Replace,
            window: x::Window::new(window),
            property,
            r#type,
            data,
        })
        .map_err(|e| format!("X11: {e:?}"))
    }

    pub fn place(
        window: u32,
        (x, y): (i32, i32),
        (w, h): (u32, u32),
        max_radius: Option<f32>,
    ) -> Result<(), String> {
        let os = |e: &dyn std::fmt::Debug| format!("X11: {e:?}");
        let (conn, _) =
            xcb::Connection::connect_with_extensions(None, &[xcb::Extension::Shape], &[])
                .map_err(|e| os(&e))?;
        let window = x::Window::new(window);
        if let Some(max_radius) = max_radius {
            let was = conn
                .wait_for_reply(conn.send_request(&x::GetGeometry {
                    drawable: x::Drawable::Window(window),
                }))
                .map_err(|e| os(&e))?;
            // what the server paints a grown part with before we draw it: the
            // widget's colour, opaque, not see-through (W61)
            let [r, g, b] = super::fill().map(u32::from);
            let rgb = r << 16 | g << 8 | b;
            let pixel = if was.depth() == 32 {
                0xff00_0000 | rgb
            } else {
                rgb
            };
            conn.send_request(&x::ChangeWindowAttributes {
                window,
                value_list: &[x::Cw::BackPixel(pixel)],
            });
            // (a panel cut, `super::panel`: its part of the new size)
            let id = u64::from(xcb::Xid::resource_id(&window));
            let (px, py, cw, ch) = match super::has_panel(id) {
                true => super::shown(id, w, h),
                false => (0, 0, w.max(was.width().into()), h.max(was.height().into())),
            };
            let r = corner(max_radius, cw as f32, ch as f32).round() as u32;
            // (alpha instead of a cut: `super::smooth`, no panel)
            let smooth = compositing() && !super::has_panel(id);
            let rects: Vec<x::Rectangle> = round_rect(cw, ch, r)
                .into_iter()
                .map(|(x, y, w, h)| (x + px, y + py, w, h))
                .map(|(x, y, w, h)| x::Rectangle {
                    x: x as i16,
                    y: y as i16,
                    width: w as u16,
                    height: h as u16,
                })
                .collect();
            if !smooth {
                conn.send_request(&shape::Rectangles {
                    operation: shape::So::Set,
                    destination_kind: shape::Sk::Bounding,
                    ordering: x::ClipOrdering::Unsorted,
                    destination_window: window,
                    x_offset: 0,
                    y_offset: 0,
                    rectangles: &rects,
                });
            }
        }
        refix(&conn, window, (w, h))?;
        conn.send_and_check_request(&x::ConfigureWindow {
            window,
            value_list: &[
                x::ConfigWindow::X(x),
                x::ConfigWindow::Y(y),
                x::ConfigWindow::Width(w),
                x::ConfigWindow::Height(h),
            ],
        })
        .map_err(|e| os(&e))
    }

    /// A window that can't be resized says so as its minimum = maximum size
    /// (`WM_NORMAL_HINTS`), and the window manager holds it to that: our own new size
    /// is said there first, else only the move happens (U-1: a card under the record
    /// bar moved the bar and never showed).
    fn refix(conn: &xcb::Connection, window: x::Window, (w, h): (u32, u32)) -> Result<(), String> {
        const FIXED: u32 = 16 | 32; // PMinSize | PMaxSize
        let os = |e: &dyn std::fmt::Debug| format!("X11: {e:?}");
        let reply = conn
            .wait_for_reply(conn.send_request(&x::GetProperty {
                delete: false,
                window,
                property: x::ATOM_WM_NORMAL_HINTS,
                r#type: x::ATOM_WM_SIZE_HINTS,
                long_offset: 0,
                long_length: 18,
            }))
            .map_err(|e| os(&e))?;
        if reply.format() != 32 {
            return Ok(());
        }
        let mut hints = reply.value::<u32>().to_vec();
        // (min width, min height, max width, max height)
        if hints.len() < 9 || hints[0] & FIXED != FIXED || hints[5..7] != hints[7..9] {
            return Ok(());
        }
        hints[5..9].copy_from_slice(&[w, h, w, h]);
        conn.send_and_check_request(&x::ChangeProperty {
            mode: x::PropMode::Replace,
            window,
            property: x::ATOM_WM_NORMAL_HINTS,
            r#type: x::ATOM_WM_SIZE_HINTS,
            data: &hints,
        })
        .map_err(|e| os(&e))
    }

    /// A compositing manager owns the screen (EWMH `_NET_WM_CM_S<n>`): ARGB windows blend.
    pub fn compositing() -> bool {
        match CM.load(std::sync::atomic::Ordering::Relaxed) {
            0 => recheck(),
            n => n == 2,
        }
    }

    /// 0 = not asked yet, 1 = no compositor, 2 = a compositor.
    static CM: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

    pub fn recheck() -> bool {
        let on = probe();
        CM.store(if on { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
        on
    }

    fn probe() -> bool {
        let Ok((conn, n)) = xcb::Connection::connect(None) else {
            return false;
        };
        let name = format!("_NET_WM_CM_S{n}");
        let Ok(atom) = conn.wait_for_reply(conn.send_request(&x::InternAtom {
            only_if_exists: true,
            name: name.as_bytes(),
        })) else {
            return false;
        };
        conn.wait_for_reply(conn.send_request(&x::GetSelectionOwner {
            selection: atom.atom(),
        }))
        .is_ok_and(|o| xcb::Xid::resource_id(&o.owner()) != 0)
    }

    pub fn apply(window: u32, max_radius: f32) -> Result<(), String> {
        // alpha: no cut, the renderer draws the rounded corners (a panel still needs its cut)
        if compositing() && !super::has_panel(window.into()) {
            return clear(window);
        }
        rects(window, |w, h| {
            let (px, py, w, h) = super::shown(window.into(), w, h);
            let r = corner(max_radius, w as f32, h as f32).round() as u32;
            (round_rect(w, h, r).into_iter())
                .map(|(x, y, w, h)| (x + px, y + py, w, h))
                .collect()
        })
    }

    /// Shapes the window to the union of `of(width, height)`'s rectangles.
    pub fn rects(window: u32, of: impl FnOnce(u32, u32) -> Vec<super::Px>) -> Result<(), String> {
        let os = |e: &dyn std::fmt::Debug| format!("X11: {e:?}");
        let (conn, _) =
            xcb::Connection::connect_with_extensions(None, &[xcb::Extension::Shape], &[])
                .map_err(|e| os(&e))?;
        let window = x::Window::new(window);
        let geometry = conn
            .wait_for_reply(conn.send_request(&x::GetGeometry {
                drawable: x::Drawable::Window(window),
            }))
            .map_err(|e| os(&e))?;
        let rects: Vec<x::Rectangle> = of(geometry.width().into(), geometry.height().into())
            .into_iter()
            .map(|(x, y, w, h)| x::Rectangle {
                x: x as i16,
                y: y as i16,
                width: w as u16,
                height: h as u16,
            })
            .collect();
        conn.send_and_check_request(&shape::Rectangles {
            operation: shape::So::Set,
            destination_kind: shape::Sk::Bounding,
            ordering: x::ClipOrdering::Unsorted,
            destination_window: window,
            x_offset: 0,
            y_offset: 0,
            rectangles: &rects,
        })
        .map_err(|e| os(&e))
    }

    #[cfg(test)]
    pub fn bounding(window: u32) -> Vec<(i32, i32, u32, u32)> {
        let (conn, _) =
            xcb::Connection::connect_with_extensions(None, &[xcb::Extension::Shape], &[]).unwrap();
        let reply = conn
            .wait_for_reply(conn.send_request(&shape::GetRectangles {
                window: x::Window::new(window),
                source_kind: shape::Sk::Bounding,
            }))
            .unwrap();
        reply
            .rectangles()
            .iter()
            .map(|r| (r.x as i32, r.y as i32, r.width as u32, r.height as u32))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F2: only a Windows window that is not maximised has its last row cut off, and it is 1
    /// PHYSICAL px: 1 logical at 100 %, two thirds at 150 %, half at 200 %.
    #[test]
    fn only_a_windows_window_that_is_not_maximised_hangs_one_physical_px_below() {
        assert_eq!(shift_for(true, false, 1.0), 1.0);
        assert!((shift_for(true, false, 1.5) - 2.0 / 3.0).abs() < 1e-6);
        assert_eq!(shift_for(true, false, 2.0), 0.5);
        assert_eq!(shift_for(true, false, 0.0), 1.0);
        assert_eq!(shift_for(true, true, 2.0), 0.0);
        assert_eq!(shift_for(false, false, 2.0), 0.0);
    }

    /// W61: a panel cut shows the panel's part of its window, against its anchor.
    #[test]
    fn a_panel_cut_shows_the_panel_against_its_edge() {
        let cut = |anchor| {
            PANELS.with(|p| *p.borrow_mut() = vec![(7, anchor, 300)]);
            shown(7, 1000, 800)
        };
        assert_eq!(cut(Anchor::Right), (700, 0, 300, 800));
        assert_eq!(cut(Anchor::Left), (0, 0, 300, 800));
        assert_eq!(cut(Anchor::Bottom), (0, 500, 1000, 300));
        assert_eq!(shown(8, 1000, 800), (0, 0, 1000, 800), "no cut: all of it");
    }

    /// W56: a chat docked right, sized by its left edge, keeps its old picture
    /// right-aligned; any other resize keeps the system's default.
    #[test]
    fn a_window_sized_by_its_left_edge_keeps_its_picture_on_the_right() {
        let old = (1000, 10, 1500, 900);
        let wider = (900, 10, 1500, 900);
        assert_eq!(
            kept_right(old, wider),
            Some(((1000, 10, 1500, 900), (1000, 10, 1500, 900)))
        );
        let thinner = (1100, 10, 1500, 900);
        assert_eq!(
            kept_right(old, thinner),
            Some(((1100, 10, 1500, 900), (1100, 10, 1500, 900)))
        );
        assert_eq!(
            kept_right(old, (1000, 10, 1600, 900)),
            None,
            "by its right edge"
        );
        assert_eq!(kept_right(old, (1100, 10, 1600, 900)), None, "moved");
    }

    fn area(bands: &[(i32, i32, u32, u32)]) -> u32 {
        bands.iter().map(|b| b.2 * b.3).sum()
    }

    /// Long capture's window: everything but the area, its toolbar kept even
    /// over the area; a hole at the window's edge leaves no empty band.
    #[test]
    fn a_holed_window_is_all_but_the_hole_plus_what_is_kept() {
        let inside = |r: &[Px], (px, py): (i32, i32)| {
            (r.iter())
                .any(|&(x, y, w, h)| px >= x && py >= y && px < x + w as i32 && py < y + h as i32)
        };
        let bands = holed(100, 80, (20, 10, 50, 40), &[((30, 40, 20, 5), 0)]);
        assert_eq!(area(&bands[..4]), 100 * 80 - 50 * 40);
        assert!(!inside(&bands, (20, 10)) && !inside(&bands, (69, 49)));
        assert!(inside(&bands, (19, 10)) && inside(&bands, (70, 49)) && inside(&bands, (20, 50)));
        assert!(inside(&bands, (35, 42)), "the toolbar over the area stays");
        // the whole window: only what is kept
        assert_eq!(holed(100, 80, (0, 0, 100, 80), &[]), vec![]);
        assert_eq!(
            holed(100, 80, (-5, 0, 200, 10), &[]),
            vec![(0, 10, 100, 70)]
        );
    }

    /// B-11: a bar kept over the hole is cut to its round ends, not its square.
    #[test]
    fn b11_a_bar_kept_over_the_hole_is_cut_to_its_round_ends() {
        let bands = holed(400, 300, (0, 0, 400, 300), &[((100, 50, 200, 40), 20)]);
        let inside = |px: i32, py: i32| {
            (bands.iter())
                .any(|&(x, y, w, h)| px >= x && py >= y && px < x + w as i32 && py < y + h as i32)
        };
        for corner in [(100, 50), (299, 50), (100, 89), (299, 89)] {
            assert!(!inside(corner.0, corner.1), "{corner:?} stays");
        }
        assert!(inside(101, 70) && inside(298, 70) && inside(200, 50) && inside(200, 89));
    }

    /// #126: DefWindowProc must get WM_NCACTIVATE with lParam -1 (no caption
    /// painted), never the theme engine's caption / frame paints, and WM_SETTEXT /
    /// WM_SETICON only while the window is not visible (visible again after);
    /// every other message reaches the window's own procedure unchanged, and
    /// installing twice changes nothing.
    #[cfg(windows)]
    #[test]
    fn the_system_never_paints_the_caption() {
        use std::sync::atomic::{AtomicIsize, Ordering};
        use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GWL_STYLE, GWLP_WNDPROC, GetWindowLongPtrW,
            HWND_MESSAGE, SendMessageW, SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE,
            WM_NCACTIVATE, WM_SETTEXT, WM_USER, WS_VISIBLE,
        };
        use windows::core::w;

        // [NCACTIVATE lParam, WM_USER lParam, theme paints seen, visible during SETTEXT]
        static SEEN: [AtomicIsize; 4] = [const { AtomicIsize::new(0) }; 4];
        unsafe extern "system" fn own(h: HWND, msg: u32, _: WPARAM, l: LPARAM) -> LRESULT {
            match msg {
                WM_NCACTIVATE => SEEN[0].store(l.0, Ordering::SeqCst),
                WM_USER => SEEN[1].store(l.0, Ordering::SeqCst),
                win::WM_NCUAHDRAWCAPTION | win::WM_NCUAHDRAWFRAME => {
                    SEEN[2].fetch_add(1, Ordering::SeqCst);
                }
                WM_SETTEXT => {
                    // SAFETY: reads the style of the live test window.
                    let style = unsafe { GetWindowLongPtrW(h, GWL_STYLE) };
                    SEEN[3].store(style & WS_VISIBLE.0 as isize, Ordering::SeqCst);
                }
                _ => {}
            }
            LRESULT(1)
        }
        // SAFETY: a message-only window of this thread, destroyed at the end.
        let visible_after = unsafe {
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("caption test"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
            .unwrap();
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, own as *const () as isize);
            no_caption(RawWindowHandle::Win32(
                iced::window::raw_window_handle::Win32WindowHandle::new(
                    std::num::NonZeroIsize::new(hwnd.0 as isize).unwrap(),
                ),
            ));
            win::no_caption(hwnd.0 as isize); // twice: no loop, no second hop
            SendMessageW(hwnd, WM_NCACTIVATE, Some(WPARAM(0)), Some(LPARAM(0)));
            SendMessageW(hwnd, WM_USER, Some(WPARAM(0)), Some(LPARAM(7)));
            SendMessageW(hwnd, win::WM_NCUAHDRAWCAPTION, None, None);
            SendMessageW(hwnd, win::WM_NCUAHDRAWFRAME, None, None);
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            SetWindowLongPtrW(hwnd, GWL_STYLE, style | WS_VISIBLE.0 as isize);
            SEEN[3].store(-1, Ordering::SeqCst);
            SendMessageW(
                hwnd,
                WM_SETTEXT,
                None,
                Some(LPARAM(w!("new").as_ptr() as isize)),
            );
            let after = GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_VISIBLE.0 as isize != 0;
            let _ = DestroyWindow(hwnd);
            after
        };
        assert_eq!(
            SEEN[0].load(Ordering::SeqCst),
            -1,
            "caption repaint not skipped"
        );
        assert_eq!(
            SEEN[1].load(Ordering::SeqCst),
            7,
            "other messages unchanged"
        );
        assert_eq!(SEEN[2].load(Ordering::SeqCst), 0, "theme caption painted");
        assert_eq!(
            SEEN[3].load(Ordering::SeqCst),
            0,
            "title set on a visible window"
        );
        assert!(visible_after, "the window stays visible");
    }

    /// A hidden top-level test window of this thread (winit's default style:
    /// overlapped, `WS_EX_APPWINDOW`), with our subclass; destroyed by the caller.
    #[cfg(windows)]
    fn test_window() -> windows::Win32::Foundation::HWND {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, WS_EX_APPWINDOW, WS_OVERLAPPEDWINDOW,
        };
        use windows::core::w;
        // SAFETY: a plain window of this thread, never shown.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_APPWINDOW,
                w!("STATIC"),
                w!("style test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                100,
                100,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        };
        win::no_caption(hwnd.0 as isize);
        hwnd
    }

    /// The owner's taskbar flash: winit rewrites the whole extended style (with
    /// `WS_EX_APPWINDOW`) on every show, hide and full-screen change, so the
    /// overlay got a taskbar button whenever it was shown windowed (leaving
    /// full-screen as it closed). A `no_taskbar` window stays a tool window
    /// through any such rewrite; another window is left as it is.
    #[cfg(windows)]
    #[test]
    fn a_window_off_the_taskbar_stays_off_it() {
        use windows::Win32::UI::WindowsAndMessaging::{
            DestroyWindow, GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_ACCEPTFILES,
            WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
        };
        let (tool, app) = (test_window(), test_window());
        win::no_taskbar(tool.0 as isize);
        let rewrite = (WS_EX_APPWINDOW | WS_EX_ACCEPTFILES).0 as isize;
        // SAFETY: the test's own windows, destroyed at the end.
        let (tool_ex, app_ex) = unsafe {
            let first = GetWindowLongPtrW(tool, GWL_EXSTYLE) as u32;
            assert!(
                first & WS_EX_TOOLWINDOW.0 != 0,
                "not a tool window: {first:x}"
            );
            SetWindowLongPtrW(tool, GWL_EXSTYLE, rewrite); // winit, on a show
            SetWindowLongPtrW(app, GWL_EXSTYLE, rewrite);
            let ex = |h| GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            let got = (ex(tool), ex(app));
            let _ = DestroyWindow(tool);
            let _ = DestroyWindow(app);
            got
        };
        assert!(
            tool_ex & WS_EX_TOOLWINDOW.0 != 0,
            "tool style dropped: {tool_ex:x}"
        );
        assert!(
            tool_ex & WS_EX_APPWINDOW.0 == 0,
            "app window again: {tool_ex:x}"
        );
        assert!(
            tool_ex & WS_EX_ACCEPTFILES.0 != 0,
            "the rest of winit's style kept"
        );
        assert_eq!(app_ex & WS_EX_TOOLWINDOW.0, 0, "another window untouched");
    }

    /// The owner's gray flash, the fade's part: `clear_now` leaves the window
    /// clear, and a fade asked before it (the overlay's fade-in, Esc during the
    /// opening) never steps it visible again, even one whose thread had not
    /// started yet.
    #[cfg(windows)]
    #[test]
    fn a_cleared_window_stays_clear() {
        use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, GetLayeredWindowAttributes};
        let hwnd = test_window();
        let raw = hwnd.0 as isize;
        // a session without a desktop (a service, SSH) has no layered windows
        if let Err(e) = win::opacity(raw, 1.0) {
            eprintln!("skipped: no layered windows in this session ({e})");
            // SAFETY: the test's own window.
            let _ = unsafe { DestroyWindow(hwnd) };
            return;
        }
        let now = std::time::Instant::now();
        let fade_in = fade(
            raw,
            crate::shared::kit::motion::Shown::opening(crate::shared::kit::motion::WIDGET, now),
            0.0,
        );
        opacity_now(raw, 0.0);
        fade_in(); // its thread, late
        let mut alpha = 255u8;
        // SAFETY: the test's own window, destroyed at the end.
        unsafe {
            GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), None).unwrap();
            let _ = DestroyWindow(hwnd);
        }
        assert_eq!(alpha, 0, "shown again after the clear");
    }

    /// #173 (1.1.0 froze after a recording): a fade never waits for the window's own thread. That
    /// thread may be starting the next window's fade, which waits for the lock this one holds.
    /// Here it answers no message at all while the fade runs.
    #[cfg(windows)]
    #[test]
    fn b21_a_fade_never_waits_for_the_windows_own_thread() {
        use windows::Win32::UI::WindowsAndMessaging::{
            DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
        };
        let hwnd = test_window();
        let raw = hwnd.0 as isize;
        if win::opacity(raw, 0.0).is_err() {
            eprintln!("skipped: no layered windows in this session");
            // SAFETY: the test's own window.
            let _ = unsafe { DestroyWindow(hwnd) };
            return;
        }
        let now = std::time::Instant::now();
        let shown =
            crate::shared::kit::motion::Shown::opening(crate::shared::kit::motion::WIDGET, now);
        let fade_in = fade(raw, shown, 0.0);
        let (done, ended) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            fade_in();
            let _ = done.send(());
        });
        let free = ended
            .recv_timeout(std::time::Duration::from_secs(3))
            .is_ok();
        // (answers what a waiting fade asked, so the test ends when it fails too)
        while !thread.is_finished() {
            let mut msg = MSG::default();
            // SAFETY: the messages of the test's own window, on its thread.
            unsafe {
                if PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        // SAFETY: the test's own window, destroyed at the end.
        let _ = unsafe { DestroyWindow(hwnd) };
        assert!(free, "the fade waited for a thread that was busy");
    }

    /// A clear window lets the mouse through, also after winit rewrites its style, and takes it
    /// again once it shows (the pinned chat, clear above Snip, took the pointer from it); a
    /// window that always lets it through stays so.
    #[cfg(windows)]
    #[test]
    fn a_clear_window_lets_the_mouse_through() {
        use windows::Win32::UI::WindowsAndMessaging::{
            DestroyWindow, GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_TRANSPARENT,
        };
        let hwnd = test_window();
        let raw = hwnd.0 as isize;
        let bit = WS_EX_TRANSPARENT.0 as isize;
        // SAFETY: the test's own window.
        let ex = || unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
        if win::opacity(raw, 1.0).is_err() {
            eprintln!("skipped: no layered windows in this session");
            // SAFETY: the test's own window.
            let _ = unsafe { DestroyWindow(hwnd) };
            return;
        }
        let shown = ex() & bit;
        opacity_now(raw, 0.0);
        let clear = ex() & bit;
        // SAFETY: the test's own window.
        unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex() & !bit) };
        let kept = ex() & bit;
        opacity_now(raw, 0.5);
        let back = ex() & bit;
        // SAFETY: the test's own window.
        unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex() | bit) };
        opacity_now(raw, 0.0);
        opacity_now(raw, 1.0);
        let always = ex() & bit;
        // SAFETY: the test's own window, destroyed at the end.
        let _ = unsafe { DestroyWindow(hwnd) };
        assert_eq!((shown, clear, kept, back, always), (0, bit, bit, 0, bit));
    }

    /// The owner's box behind the Copied pill: a cut window resized after its
    /// cut (a move onto a monitor of another scale resizes it inside winit's
    /// WM_DPICHANGED, before or without iced's `Resized`) kept the old region.
    /// A theming mod's acrylic blur (Windhawk "Translucent Windows" sets accent 4,
    /// colour 0x3A232323, on every new window) is gone after `no_backdrop`.
    #[cfg(windows)]
    #[test]
    fn a_window_keeps_no_blur_a_mod_gave_it() {
        use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
        let hwnd = test_window();
        win::accent(hwnd, Some((4, 0x3A23_2323))).expect("accent set");
        // CI's Windows Server session sets an accent but can't read one back
        // (no check possible there; `no_backdrop` ignores a failed set)
        let Some(before) = win::accent(hwnd, None) else {
            let e = windows::core::Error::from_thread();
            eprintln!("skipped: this session can't read a window's accent ({e})");
            // SAFETY: the test's own window.
            let _ = unsafe { DestroyWindow(hwnd) };
            return;
        };
        win::no_backdrop(hwnd.0 as isize, true);
        let after = win::accent(hwnd, None).expect("accent read");
        // SAFETY: the test's own window.
        let _ = unsafe { DestroyWindow(hwnd) };
        assert_eq!(before.0, 4, "the mod's blur is on (the check can see it)");
        assert_eq!(after.0, 0, "no blur behind our window");
    }

    /// The region follows the window at once, whatever moved it, at every scale
    /// (a 200x60 logical card at 1.0 / 1.25 / 1.5 / 2.0, back to 1.0; a test
    /// window can't be smaller than a caption's minimum, 153x44 at 1.0).
    #[cfg(windows)]
    #[test]
    fn a_cut_window_keeps_its_shape_through_every_resize() {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::Graphics::Gdi::{COMPLEXREGION, GetWindowRgnBox};
        use windows::Win32::UI::WindowsAndMessaging::{
            DestroyWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos,
        };
        let hwnd = test_window();
        let mut boxes = Vec::new();
        // SAFETY: the test's own window, destroyed at the end.
        unsafe {
            win::apply(hwnd.0 as isize, 12.0).unwrap();
            for scale in [1.0, 1.25, 1.5, 2.0, 1.0] {
                let (w, h) = ((200.0 * scale) as i32, (60.0 * scale) as i32);
                let how = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
                SetWindowPos(hwnd, None, 0, 0, w, h, how).unwrap();
                let mut b = RECT::default();
                let kind = GetWindowRgnBox(hwnd, &mut b);
                boxes.push((scale, (w, h), (b.right - b.left, b.bottom - b.top), kind));
            }
            let _ = DestroyWindow(hwnd);
        }
        for (scale, want, got, kind) in boxes {
            assert_eq!(got, want, "region at {scale}x");
            assert_eq!(kind, COMPLEXREGION, "rounded at {scale}x");
        }
    }

    /// The cut's corner is the one the kit draws: radius x the window's scale,
    /// at most half its shorter side.
    #[cfg(windows)]
    #[test]
    fn the_cut_corner_scales_with_the_monitor() {
        let px = |scale: f32| (84.0 * scale) as i32;
        let at = |scale: f32| win::radius_px(12.0, (96.0 * scale) as u32, px(scale), px(scale));
        assert_eq!([1.0, 1.25, 1.5, 2.0].map(at), [12, 15, 18, 24]);
        assert_eq!(
            win::radius_px(999.0, 144, 126, 51),
            26,
            "a pill: a half circle"
        );
    }

    #[test]
    fn alpha_is_asked_of_x11_only_where_windows_are_cut() {
        // Wayland (no cut): always alpha, X11 never asked
        assert!(smooth_for(false, || unreachable!(
            "Wayland has no X11 to ask"
        )));
        // X11: alpha only with a compositor, else the SHAPE cut stays
        assert!(smooth_for(true, || true));
        assert!(!smooth_for(true, || false));
    }

    #[test]
    fn corner_is_capped_by_the_shorter_side() {
        assert_eq!(
            corner(999.0, 300.0, 36.0),
            18.0,
            "a pill ends in a half circle"
        );
        assert_eq!(corner(20.0, 300.0, 200.0), 20.0);
        assert_eq!(corner(20.0, 28.0, 28.0), 14.0, "a dot is a circle");
        assert_eq!(corner(-1.0, 28.0, 28.0), 0.0);
    }

    #[test]
    fn a_rounded_rectangle_has_no_pixel_in_its_corners() {
        let (w, h, r) = (200, 80, 20);
        let bands = round_rect(w, h, r);
        // The first and last pixel rows are inset; the middle is the full width.
        let top = bands.iter().find(|b| b.1 == 0).unwrap();
        assert!(top.0 > 0 && top.2 < w, "{top:?}");
        assert!(bands.iter().any(|b| *b == (0, r as i32, w, h - 2 * r)));
        // Less than the full rectangle, more than the rectangle minus four squares.
        let full = w * h;
        assert!(
            area(&bands) < full && area(&bands) > full - 4 * r * r,
            "{}",
            area(&bands)
        );
        // Symmetric top and bottom.
        for b in bands.iter().filter(|b| b.1 < r as i32) {
            let mirror = (b.0, (h as i32) - 1 - b.1, b.2, b.3);
            assert!(bands.contains(&mirror), "{b:?}");
        }
        // No rounding: one rectangle.
        assert_eq!(round_rect(50, 20, 0), vec![(0, 0, 50, 20)]);
        // A full pill: the radius is capped at half the height.
        let pill = round_rect(100, 20, 999);
        assert!(pill.iter().all(|b| b.0 + b.2 as i32 <= 100));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn x11_window_gets_the_shape() {
        use xcb::{Xid, x};
        if std::env::var_os("DISPLAY").is_none() {
            crate::log!("no X11 display: skipped");
            return;
        }
        let (conn, screen) = xcb::Connection::connect(None).unwrap();
        let root = conn.get_setup().roots().nth(screen as usize).unwrap();
        let window: x::Window = conn.generate_id();
        conn.send_and_check_request(&x::CreateWindow {
            depth: x::COPY_FROM_PARENT as u8,
            wid: window,
            parent: root.root(),
            x: 0,
            y: 0,
            width: 120,
            height: 40,
            border_width: 0,
            class: x::WindowClass::InputOutput,
            visual: root.root_visual(),
            value_list: &[],
        })
        .unwrap();
        x11::apply(window.resource_id(), 999.0).unwrap();
        let got = x11::bounding(window.resource_id());
        if x11::compositing() {
            // (W74) a compositor blends the window's alpha: nothing is cut
            assert_eq!(area(&got), 120 * 40, "{got:?}");
            return;
        }
        let want = round_rect(120, 40, 20);
        assert_eq!(area(&got), area(&want), "{got:?}");
        // A corner pixel is outside every band, the centre inside one.
        let inside = |px: i32, py: i32| {
            got.iter()
                .any(|b| px >= b.0 && px < b.0 + b.2 as i32 && py >= b.1 && py < b.1 + b.3 as i32)
        };
        assert!(!inside(0, 0) && !inside(119, 39) && inside(60, 20));
        // Cleared: the whole window again.
        x11::clear(window.resource_id()).unwrap();
        assert_eq!(area(&x11::bounding(window.resource_id())), 120 * 40);
    }

    /// U-3, U-2: what a message window tells the window manager before it is mapped: no
    /// keyboard for it, and (KDE) no fade when it goes.
    #[cfg(target_os = "linux")]
    #[test]
    fn x11_a_message_asks_for_no_keys_and_no_close_fade() {
        use xcb::{Xid, x};
        if std::env::var_os("DISPLAY").is_none() {
            crate::log!("no X11 display: skipped");
            return;
        }
        let (conn, screen) = xcb::Connection::connect(None).unwrap();
        let root = conn.get_setup().roots().nth(screen as usize).unwrap();
        let window: x::Window = conn.generate_id();
        conn.send_and_check_request(&x::CreateWindow {
            depth: x::COPY_FROM_PARENT as u8,
            wid: window,
            parent: root.root(),
            x: 0,
            y: 0,
            width: 40,
            height: 40,
            border_width: 0,
            class: x::WindowClass::InputOutput,
            visual: root.root_visual(),
            value_list: &[],
        })
        .unwrap();
        x11::takes_keys(window.resource_id(), false).unwrap();
        x11::goes_at_once(window.resource_id()).unwrap();
        let read = |property, r#type| {
            let reply = conn
                .wait_for_reply(conn.send_request(&x::GetProperty {
                    delete: false,
                    window,
                    property,
                    r#type,
                    long_offset: 0,
                    long_length: 9,
                }))
                .unwrap();
            reply.value::<u32>().to_vec()
        };
        assert_eq!(read(x::ATOM_WM_HINTS, x::ATOM_WM_HINTS)[..2], [1, 0]);
        let fade = conn
            .wait_for_reply(conn.send_request(&x::InternAtom {
                only_if_exists: true,
                name: b"_KDE_NET_WM_SKIP_CLOSE_ANIMATION",
            }))
            .unwrap()
            .atom();
        assert_eq!(read(fade, x::ATOM_CARDINAL), [1]);
    }

    /// U-1: a window that can't be resized by the user still takes our new size under a
    /// window manager, which holds it to the size its hints say.
    #[cfg(target_os = "linux")]
    #[test]
    fn x11_placing_a_fixed_window_moves_its_fixed_size_too() {
        use xcb::{Xid, x};
        if std::env::var_os("DISPLAY").is_none() {
            crate::log!("no X11 display: skipped");
            return;
        }
        let (conn, screen) = xcb::Connection::connect(None).unwrap();
        let root = conn.get_setup().roots().nth(screen as usize).unwrap();
        let window: x::Window = conn.generate_id();
        conn.send_and_check_request(&x::CreateWindow {
            depth: x::COPY_FROM_PARENT as u8,
            wid: window,
            parent: root.root(),
            x: 0,
            y: 0,
            width: 528,
            height: 52,
            border_width: 0,
            class: x::WindowClass::InputOutput,
            visual: root.root_visual(),
            value_list: &[],
        })
        .unwrap();
        let mut hints = [0u32; 18];
        hints[0] = 16 | 32;
        hints[5..9].copy_from_slice(&[528, 52, 528, 52]);
        conn.send_and_check_request(&x::ChangeProperty {
            mode: x::PropMode::Replace,
            window,
            property: x::ATOM_WM_NORMAL_HINTS,
            r#type: x::ATOM_WM_SIZE_HINTS,
            data: &hints,
        })
        .unwrap();
        x11::place(window.resource_id(), (10, 20), (420, 188), None).unwrap();
        let reply = conn
            .wait_for_reply(conn.send_request(&x::GetProperty {
                delete: false,
                window,
                property: x::ATOM_WM_NORMAL_HINTS,
                r#type: x::ATOM_WM_SIZE_HINTS,
                long_offset: 0,
                long_length: 18,
            }))
            .unwrap();
        assert_eq!(reply.value::<u32>()[5..9], [420, 188, 420, 188]);
    }

    /// X11: the AI chat's window is the overlay's transient, so the window
    /// manager keeps it above the overlay (#170). Unmapped windows: nothing shows.
    #[cfg(target_os = "linux")]
    #[test]
    fn x11_keep_above_makes_a_transient() {
        use xcb::{Xid, x};
        if std::env::var_os("DISPLAY").is_none() {
            crate::log!("no X11 display: skipped");
            return;
        }
        let (conn, screen) = xcb::Connection::connect(None).unwrap();
        let root = conn.get_setup().roots().nth(screen as usize).unwrap();
        let make = || {
            let window: x::Window = conn.generate_id();
            conn.send_and_check_request(&x::CreateWindow {
                depth: x::COPY_FROM_PARENT as u8,
                wid: window,
                parent: root.root(),
                x: 0,
                y: 0,
                width: 40,
                height: 40,
                border_width: 0,
                class: x::WindowClass::InputOutput,
                visual: root.root_visual(),
                value_list: &[],
            })
            .unwrap();
            window
        };
        let (overlay, chat) = (make(), make());
        x11::transient(chat.resource_id(), overlay.resource_id()).unwrap();
        let reply = conn
            .wait_for_reply(conn.send_request(&x::GetProperty {
                delete: false,
                window: chat,
                property: x::ATOM_WM_TRANSIENT_FOR,
                r#type: x::ATOM_WINDOW,
                long_offset: 0,
                long_length: 1,
            }))
            .unwrap();
        assert_eq!(reply.value::<x::Window>(), &[overlay]);
    }
}

/// fuzz064: the Windows 1-px shift is finite, never negative, at most 10 logical px.
#[cfg(test)]
mod fuzz064 {
    use crate::shared::fuzz_kit::prop;

    #[test]
    fn prop_shift_for_is_bounded() {
        prop("shift_for", 20_000, |r| {
            let s = super::shift_for(r.below(2) == 0, r.below(2) == 0, r.wild_f32());
            assert!(s.is_finite() && (0.0..=10.0).contains(&s), "shift {s}");
        });
    }
}
