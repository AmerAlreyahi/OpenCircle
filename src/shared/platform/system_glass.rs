//! Glass over other apps (G-04): what is behind a floating widget's window, blurred by Windows, in
//! the round shape of each tray the widget draws (a bar and the list it opens are two). The blur
//! is a brush of the system (`HostBackdropBrush`) on visuals of ours, each clipped to a rounded
//! rectangle, under the widget's own picture (`dcomp`), which is see-through there
//! (`kit::glass::over_system`). The accents and Windows 11's backdrop type were tried and dropped:
//! a square box round the corners, a frozen screen while dragging.
//!
//! `on` says whether it is there: settled when such a widget opens and when Settings changes it
//! (`set`, through `theme::apply_system_glass`), and off again when the system says something
//! changed (`changes`) or it can't be made. The widgets' coat reads it as it is drawn, so none stays
//! see-through with nothing behind it. Linux has none: solid.
//! Part of the UI (a window; `app::arch_tests`).

use std::sync::atomic::{AtomicBool, Ordering};

use iced::{Rectangle, Size};

/// The see-through trays a window drew last, each with its corners' radius, and the size of all it
/// drew them in (all logical px); empty: it drew none.
pub type Trays = (Size, Vec<(Rectangle, f32)>);

/// Windows 11 gets it too. `false` until the owner has tried it there: solid.
const ON_WINDOWS_11: bool = false;

/// Floating widgets are glass now.
static ON: AtomicBool = AtomicBool::new(false);

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The first Windows with all of it (10, version 1809: `CompositionGeometricClip`).
#[cfg_attr(not(windows), allow(dead_code))]
const FIRST: u32 = 17_763;
#[cfg_attr(not(windows), allow(dead_code))]
const WINDOWS_11: u32 = 22_000;

/// The Windows of this `build` gets it (`eleven`: 11 does).
#[cfg_attr(not(windows), allow(dead_code))]
fn runs_on(build: u32, eleven: bool) -> bool {
    build >= FIRST && (build < WINDOWS_11 || eleven)
}

/// Floating widgets are glass from now on if they are `wanted` so (the Glass switch) and the
/// system can; the open ones follow. `trays` hands over what the window being drawn drew.
pub fn set(wanted: bool, trays: fn() -> Trays) {
    #[cfg(windows)]
    win::set(wanted && win::usable(), trays);
    #[cfg(not(windows))]
    let _ = (wanted, trays, ON_WINDOWS_11);
}

/// A window that can be glass is open.
pub fn any() -> bool {
    #[cfg(windows)]
    return win::any();
    #[cfg(not(windows))]
    false
}

#[cfg(windows)]
pub use win::{Px, changes, drawn, follow, forget, mark, shrinks};

#[cfg(windows)]
mod win {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::sync::LazyLock;
    use std::sync::atomic::Ordering;

    use iced::Size;
    use windows::System::DispatcherQueueController;
    use windows::UI::Composition::Desktop::DesktopWindowTarget;
    use windows::UI::Composition::{
        CompositionRoundedRectangleGeometry, Compositor, ContainerVisual, SpriteVisual,
    };
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::DwmFlush;
    use windows::Win32::Graphics::Gdi::InvalidateRect;
    use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
    use windows::Win32::System::WinRT::{
        CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
        DispatcherQueueOptions,
    };
    use windows::core::Interface;

    use super::{ON, Trays, on};
    use crate::shared::platform::{dcomp, shape, sys};

    struct Maker {
        compositor: Compositor,
        /// The compositor needs one on its thread.
        _queue: DispatcherQueueController,
    }

    /// The blur of one tray and its shape.
    struct Part {
        visual: SpriteVisual,
        shape: CompositionRoundedRectangleGeometry,
    }

    /// The blurs behind a window, and what they were last fitted to (px).
    struct Blur {
        _target: DesktopWindowTarget,
        root: ContainerVisual,
        parts: Vec<Part>,
        fitted: Vec<Px>,
    }

    /// A tray in physical px: its place, its size, its corners' radius.
    pub type Px = [f32; 5];

    thread_local! {
        /// The UI thread's: every window opens, draws and closes there.
        static MAKER: RefCell<Option<Maker>> = const { RefCell::new(None) };
        /// The windows that ask for it, and the blur of those that have one.
        static WINDOWS: RefCell<HashMap<isize, Option<Blur>>> = RefCell::new(HashMap::new());
        /// Who knows the trays just drawn.
        static TRAYS: Cell<fn() -> Trays> = const { Cell::new(|| (Size::ZERO, Vec::new())) };
        /// It could not be made once: solid for the rest of the run.
        static FAILED: Cell<bool> = const { Cell::new(false) };
    }

    fn maker() -> windows::core::Result<Maker> {
        let options = DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        // SAFETY: a queue on this thread, which pumps messages for the whole run.
        let _queue = unsafe { CreateDispatcherQueueController(options) }?;
        Ok(Maker {
            compositor: Compositor::new()?,
            _queue,
        })
    }

    /// Whether the system can blur behind a window now: this Windows, a graphics card (the
    /// software adapter draws no blur), windows of per-pixel alpha, no plain surfaces asked for
    /// (`effects::plain`: transparency off, battery saver, high contrast, a remote session).
    pub fn usable() -> bool {
        static BUILD: LazyLock<bool> = LazyLock::new(|| {
            crate::shared::platform::hotkey::windows_build()
                .is_some_and(|build| super::runs_on(build, super::ON_WINDOWS_11))
        });
        if !*BUILD || FAILED.get() || sys::effects::plain() || !dcomp::hardware() {
            return false;
        }
        if MAKER.with_borrow(|m| m.is_some()) {
            return true;
        }
        match maker() {
            Ok(maker) => MAKER.set(Some(maker)),
            Err(e) => failed(&e),
        }
        !FAILED.get()
    }

    fn failed(e: &windows::core::Error) {
        crate::log!("[opencircle] glass over other apps: {e}; off for this run");
        FAILED.set(true);
    }

    /// The window `hwnd` shows a widget that is glass where it can be.
    pub fn mark(hwnd: isize) {
        WINDOWS.with_borrow_mut(|w| {
            w.entry(hwnd).or_default();
        });
        sys::effects::tell(hwnd);
    }

    /// `hwnd` closed.
    pub fn forget(hwnd: isize) {
        WINDOWS.with_borrow_mut(|w| w.remove(&hwnd));
    }

    pub fn any() -> bool {
        WINDOWS.with_borrow(|w| !w.is_empty())
    }

    fn marked(hwnd: isize) -> bool {
        WINDOWS.with_borrow(|w| w.contains_key(&hwnd))
    }

    /// The trays of the picture drawn last, `width` px wide.
    pub fn drawn(width: u32) -> Vec<Px> {
        let (whole, trays) = TRAYS.get()();
        let k = width as f32 / whole.width.max(1.0);
        (trays.into_iter())
            .map(|(r, radius)| [r.x, r.y, r.width, r.height, radius].map(|v| v * k))
            .collect()
    }

    /// The picture of `hwnd` is about to show with these `trays` (`resized`: at another size than
    /// before, `dcomp`): its blurs follow, in the same frame.
    pub fn follow(hwnd: isize, trays: &[Px], resized: bool) {
        // (a widget's first picture comes before its `mark`)
        if trays.is_empty() && !marked(hwnd) {
            return;
        }
        if resized && blurred(hwnd) {
            // the window's own new size is on the screen first, or the picture is cut off square
            // SAFETY: waits for the compositor's next frame.
            let _ = unsafe { DwmFlush() };
        }
        // (a widget that closes draws nothing at once, then its window fades)
        if trays.is_empty() || !on() {
            WINDOWS.with_borrow_mut(|w| w.insert(hwnd, None));
        } else if let Err(e) = fit(hwnd, trays) {
            failed(&e);
            solid();
        }
    }

    fn blurred(hwnd: isize) -> bool {
        WINDOWS.with_borrow(|w| matches!(w.get(&hwnd), Some(Some(_))))
    }

    /// `hwnd` is about to become `size` px: a widget of one tray gets round ends at the size that
    /// is left of it, before the window cuts it off square.
    pub fn shrinks(hwnd: isize, size: (u32, u32)) {
        let Some(has) = dcomp::size(hwnd).filter(|_| blurred(hwnd)) else {
            return;
        };
        let left = (has.0.min(size.0), has.1.min(size.1));
        let one = WINDOWS.with_borrow(|w| match w.get(&hwnd) {
            Some(Some(blur)) if blur.fitted.len() == 1 => Some(blur.fitted[0]),
            _ => None,
        });
        let Some([x, y, _, _, radius]) = one.filter(|_| left != has && left.0 > 0 && left.1 > 0)
        else {
            return;
        };
        let (w, h) = (left.0 as f32, left.1 as f32);
        let radius = radius.min(w / 2.0).min(h / 2.0);
        dcomp::clip(hwnd, left, radius);
        // (no waiting for a frame here: the blur follows only once this message is done, so the
        // frame would show it bare under the clipped picture)
        let _ = fit(hwnd, &[[x, y, w - x, h - y, radius]]);
    }

    /// The blurs behind `hwnd`, made or fitted to `trays`.
    fn fit(hwnd: isize, trays: &[Px]) -> windows::core::Result<()> {
        MAKER.with_borrow(|maker| {
            let Some(Maker { compositor, .. }) = maker else {
                return Err(windows::core::Error::empty());
            };
            if !blurred(hwnd) {
                let blur = blur(compositor, hwnd)?;
                WINDOWS.with_borrow_mut(|w| w.insert(hwnd, Some(blur)));
            }
            WINDOWS.with_borrow_mut(|windows| {
                let Some(Some(blur)) = windows.get_mut(&hwnd) else {
                    return Ok(());
                };
                if blur.fitted == trays {
                    return Ok(());
                }
                while blur.parts.len() > trays.len() {
                    let part = blur.parts.pop().expect("more than none");
                    blur.root.Children()?.Remove(&part.visual)?;
                }
                while blur.parts.len() < trays.len() {
                    let part = part(compositor)?;
                    blur.root.Children()?.InsertAtTop(&part.visual)?;
                    blur.parts.push(part);
                }
                for (part, &[x, y, w, h, radius]) in blur.parts.iter().zip(trays) {
                    let mut at = part.visual.Offset()?;
                    (at.X, at.Y) = (x, y);
                    part.visual.SetOffset(at)?;
                    let mut size = part.visual.Size()?;
                    (size.X, size.Y) = (w, h);
                    part.visual.SetSize(size)?;
                    part.shape.SetSize(size)?;
                    (size.X, size.Y) = (radius, radius);
                    part.shape.SetCornerRadius(size)?;
                }
                blur.fitted = trays.to_vec();
                Ok(())
            })
        })
    }

    fn part(compositor: &Compositor) -> windows::core::Result<Part> {
        let visual = compositor.CreateSpriteVisual()?;
        visual.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
        let shape = compositor.CreateRoundedRectangleGeometry()?;
        visual.SetClip(&compositor.CreateGeometricClipWithGeometry(&shape)?)?;
        Ok(Part { visual, shape })
    }

    fn blur(compositor: &Compositor, hwnd: isize) -> windows::core::Result<Blur> {
        shape::see_behind(hwnd);
        let desktop: ICompositorDesktopInterop = compositor.cast()?;
        // SAFETY: a live window of this thread; under its other target (`dcomp`, topmost).
        let target = unsafe { desktop.CreateDesktopWindowTarget(HWND(hwnd as *mut _), false) }?;
        let root = compositor.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        Ok(Blur {
            _target: target,
            root,
            parts: Vec::new(),
            fitted: Vec::new(),
        })
    }

    /// Every such widget is solid from now on, the open ones at once: they are asked to draw, their
    /// coat is opaque then, and each one's blur goes with that picture (`follow`), not before.
    fn solid() {
        ON.store(false, Ordering::Relaxed);
        repaint();
    }

    fn repaint() {
        let open: Vec<isize> = WINDOWS.with_borrow(|w| w.keys().copied().collect());
        for hwnd in open {
            // SAFETY: asks a window of ours to draw itself; a closed one is an error, ignored.
            let _ = unsafe { InvalidateRect(Some(HWND(hwnd as *mut _)), None, false) };
        }
    }

    /// On or off, and the open widgets with it (their blurs come with their next picture).
    pub fn set(now: bool, trays: fn() -> Trays) {
        TRAYS.set(trays);
        match (on(), now) {
            (true, false) => solid(),
            (false, true) => {
                ON.store(true, Ordering::Relaxed);
                repaint();
            }
            _ => {}
        }
    }

    /// The system told the window `hwnd` that something changed (its colours and transparency,
    /// its power, its screens, its session): a widget that is glass and can't be is solid.
    pub fn changes(hwnd: isize) {
        if marked(hwnd) && on() && !usable() {
            crate::log!("[opencircle] glass over other apps: off, the system asks for solid");
            solid();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows 10 from 1809; Windows 11 by its one constant, which is this test's only business
    /// with it: flipping it is the whole switch-over.
    #[test]
    fn it_runs_on_windows_10_and_on_11_only_when_told() {
        for (build, on_10, on_11) in [
            (17_134, false, false), // 1803
            (17_763, true, true),   // 1809
            (19_045, true, true),   // 22H2
            (22_000, false, true),  // 11
            (26_100, false, true),
        ] {
            assert_eq!(runs_on(build, false), on_10, "{build}");
            assert_eq!(runs_on(build, true), on_11, "{build}");
        }
        #[cfg(not(windows))]
        {
            set(true, Default::default);
            assert!(!on(), "Linux stays solid");
        }
    }
}
