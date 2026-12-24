//! Windows: what is behind a window, blurred by the system, in a round shape with smooth edges
//! (G-04, a trial: `OPENCIRCLE_TEST_ACRYLIC=host`). The accent's own acrylic (`shape::acrylic`)
//! always fills the window's rectangle; here the same blur is a brush (`HostBackdropBrush`) on a
//! visual of ours, clipped to a rounded rectangle, under the widget's own picture (`dcomp`).
use std::cell::RefCell;
use std::collections::HashMap;

use windows::System::DispatcherQueueController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionRoundedRectangleGeometry, Compositor};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::Win32::UI::WindowsAndMessaging::IsWindow;
use windows::core::Interface;

struct Maker {
    compositor: Compositor,
    /// The compositor needs one on its thread.
    _queue: DispatcherQueueController,
}

#[derive(Default)]
struct State {
    maker: Option<Maker>,
    windows: HashMap<isize, (DesktopWindowTarget, CompositionRoundedRectangleGeometry)>,
}

thread_local! {
    /// The UI thread's.
    static STATE: RefCell<State> = RefCell::new(State::default());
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

/// No blur behind `hwnd` any more (it is closing: its picture goes first).
pub fn forget(hwnd: isize) {
    STATE.with_borrow_mut(|s| s.windows.remove(&hwnd));
}

/// The blur behind `hwnd`, `w` x `h` px with corners of `radius` px: made, or fitted to a new size.
pub fn fit(hwnd: isize, (w, h): (f32, f32), radius: f32) -> windows::core::Result<()> {
    STATE.with_borrow_mut(|s| {
        // SAFETY: asking whether a handle is still a window.
        (s.windows).retain(|h, _| unsafe { IsWindow(Some(HWND(*h as *mut _))) }.as_bool());
        if !s.windows.contains_key(&hwnd) {
            if s.maker.is_none() {
                s.maker = Some(maker()?);
            }
            let compositor = &s.maker.as_ref().expect("just made").compositor;
            let desktop: ICompositorDesktopInterop = compositor.cast()?;
            // SAFETY: a live window of this thread; under its other target (`dcomp`, topmost).
            let target = unsafe { desktop.CreateDesktopWindowTarget(HWND(hwnd as *mut _), false) }?;
            let visual = compositor.CreateSpriteVisual()?;
            let mut whole = visual.RelativeSizeAdjustment()?;
            (whole.X, whole.Y) = (1.0, 1.0);
            visual.SetRelativeSizeAdjustment(whole)?;
            visual.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
            let shape = compositor.CreateRoundedRectangleGeometry()?;
            visual.SetClip(&compositor.CreateGeometricClipWithGeometry(&shape)?)?;
            target.SetRoot(&visual)?;
            s.windows.insert(hwnd, (target, shape));
        }
        let shape = &s.windows[&hwnd].1;
        let mut size = shape.Size()?;
        (size.X, size.Y) = (w, h);
        shape.SetSize(size)?;
        let mut corner = shape.CornerRadius()?;
        (corner.X, corner.Y) = (radius, radius);
        shape.SetCornerRadius(corner)
    })
}
