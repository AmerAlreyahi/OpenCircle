//! A click-through, always-on-top window showing one picture with per-pixel
//! alpha (Windows: `UpdateLayeredWindow`), for what our CPU renderer can't
//! draw with partial alpha (Live translate's edge glow over a game): drawn
//! once, faded in on a thread of its own, faded out and closed when dropped.
//! It costs nothing while it shows (the system keeps its picture). Captures
//! show it: Windows refuses `WDA_EXCLUDEFROMCAPTURE` for such a window.
//!
//! `picture`: the same per-pixel alpha on a window of ours that takes input (the touch
//! button): its face is this still picture, never what the renderer presents. Unlike the
//! click-through window it may stay out of captures (its affinity is set when it opens).
//! Part of the UI (a window; `app::arch_tests`).

use iced::window::raw_window_handle::RawWindowHandle;

/// The window (dropping it fades it out and closes it).
#[derive(Debug)]
pub struct AlphaWindow {
    #[cfg(windows)]
    hwnd: isize,
}

impl Drop for AlphaWindow {
    fn drop(&mut self) {
        #[cfg(windows)]
        win::close(self.hwnd);
    }
}

/// The window over `at` (x, y, w, h, physical desktop px) showing `strips`
/// (rectangles in window px, RGBA straight alpha), just under the window
/// `under_of`; `None` where there is no such window (only Windows has one;
/// elsewhere a window of ours blends by itself: X11 with a compositor) or it
/// couldn't be made (logged).
pub fn show(
    under_of: RawWindowHandle,
    at: (i32, i32, u32, u32),
    strips: Vec<([u32; 4], Vec<u8>)>,
) -> Option<AlphaWindow> {
    match under_of {
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => {
            win::open(h.hwnd.get(), at, strips).map(|hwnd| AlphaWindow { hwnd })
        }
        _ => {
            let _ = (at, strips);
            None
        }
    }
}

/// The window behind `handle` shows `rgba` (`w` x `h` physical px, premultiplied by its
/// alpha) as its whole face from now on: smooth edges, clear pixels clicked through. It is
/// faded by `picture_alpha` and never cut (`shape`). Windows only (nothing elsewhere).
pub fn picture(handle: RawWindowHandle, size: (u32, u32), rgba: &[u8]) -> Result<(), String> {
    match handle {
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => win::picture(h.hwnd.get(), size, rgba),
        _ => {
            let _ = (size, rgba);
            Ok(())
        }
    }
}

#[cfg(windows)]
pub(super) use win::{is_picture, picture_alpha};

/// Premultiplied RGBA into the BGRA `UpdateLayeredWindow` takes.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn bgra(out: &mut [u8], rgba: &[u8]) {
    for (o, p) in out
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(rgba.as_chunks::<4>().0)
    {
        *o = [p[2], p[1], p[0], p[3]];
    }
}

/// `strips` (monitor px, RGBA straight alpha) into a `w`-wide BGRA picture,
/// premultiplied (what `UpdateLayeredWindow` takes).
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(super) fn premultiplied_bgra(px: &mut [u8], w: u32, strips: &[([u32; 4], Vec<u8>)]) {
    for ([x0, y0, sw, _], rgba) in strips {
        for (i, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (x0 + i as u32 % sw, y0 + i as u32 / sw);
            let j = ((y * w + x) * 4) as usize;
            let a = u32::from(p[3]);
            let pre = |c: u8| ((u32::from(c) * a + 127) / 255) as u8;
            if let Some(out) = px.get_mut(j..j + 4) {
                out.copy_from_slice(&[pre(p[2]), pre(p[1]), pre(p[0]), p[3]]);
            }
        }
    }
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{COLORREF, HANDLE, HWND};
    use windows::Win32::Graphics::Gdi::SetWindowRgn;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetPropW, GetWindowLongPtrW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetPropW,
        SetWindowLongPtrW, SetWindowPos, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };

    /// The message closing the window (fade out, destroy).
    const CLOSE: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;

    /// `super::open`: the window on a thread of its own (it waits in its
    /// message loop for `close`); its handle once it is drawn.
    pub fn open(
        layer: isize,
        at: (i32, i32, u32, u32),
        strips: Vec<([u32; 4], Vec<u8>)>,
    ) -> Option<isize> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || match draw(layer, at, &strips) {
            Ok(hwnd) => {
                drop(strips);
                let _ = tx.send(Some(hwnd.0 as isize));
                run(hwnd);
            }
            Err(e) => {
                crate::log!("[opencircle] alpha window: {e}");
                let _ = tx.send(None);
            }
        });
        rx.recv_timeout(std::time::Duration::from_secs(3))
            .ok()
            .flatten()
    }

    pub fn close(hwnd: isize) {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
        // SAFETY: posting to a window of this process (its own thread destroys it).
        let _ = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), CLOSE, WPARAM(0), LPARAM(0)) };
    }

    /// `hwnd`'s picture (`fill` writes it, BGRA premultiplied, into a clear one) at the
    /// constant `alpha`, moved to `at` if given. The system keeps its own copy.
    ///
    /// # Safety
    /// `hwnd` is a live layered window of this process.
    unsafe fn update(
        hwnd: HWND,
        at: Option<windows::Win32::Foundation::POINT>,
        (w, h): (u32, u32),
        alpha: u8,
        fill: impl FnOnce(&mut [u8]),
    ) -> Result<(), String> {
        use windows::Win32::Foundation::{POINT, SIZE};
        use windows::Win32::Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
        };
        use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
        let os = |e: windows::core::Error| e.to_string();
        // SAFETY: the picture is made, copied by UpdateLayeredWindow and freed here; `bits`
        // holds `w * h` 32-bit pixels.
        unsafe {
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let drawn = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                Ok(bitmap) if !bits.is_null() => {
                    let px = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
                    px.fill(0);
                    fill(px);
                    let old = SelectObject(dc, bitmap.into());
                    let size = SIZE {
                        cx: w as i32,
                        cy: h as i32,
                    };
                    let done = UpdateLayeredWindow(
                        hwnd,
                        Some(screen),
                        at.as_ref().map(std::ptr::from_ref),
                        Some(&size),
                        Some(dc),
                        Some(&POINT::default()),
                        COLORREF(0),
                        Some(&blend(alpha)),
                        ULW_ALPHA,
                    );
                    SelectObject(dc, old);
                    let _ = DeleteObject(bitmap.into());
                    done.map_err(os)
                }
                Ok(_) => Err("no bitmap".into()),
                Err(e) => Err(os(e)),
            };
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            drawn
        }
    }

    /// Set on a window `picture` drew: its constant alpha, plus 1 (never null).
    const PICTURE: windows::core::PCWSTR = windows::core::w!("OpenCircle.picture");

    pub fn is_picture(hwnd: isize) -> bool {
        // SAFETY: reading a property of ours.
        !unsafe { GetPropW(HWND(hwnd as *mut _), PICTURE) }.is_invalid()
    }

    fn keep_alpha(hwnd: HWND, alpha: u8) -> Result<(), String> {
        let tag = usize::from(alpha) + 1;
        // SAFETY: a property of ours on a live window of this process.
        unsafe { SetPropW(hwnd, PICTURE, Some(HANDLE(tag as *mut _))) }.map_err(|e| e.to_string())
    }

    /// `super::picture`.
    pub fn picture(hwnd: isize, size: (u32, u32), rgba: &[u8]) -> Result<(), String> {
        let h = HWND(hwnd as *mut _);
        if rgba.len() != (size.0 * size.1 * 4) as usize {
            return Err("picture: wrong size".into());
        }
        // SAFETY: a live window of this process: its property, style and region.
        unsafe {
            let held = GetPropW(h, PICTURE).0 as usize;
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let layered = WS_EX_LAYERED.0 as isize;
            if held == 0 {
                // (off and on again: a window once faded by SetLayeredWindowAttributes
                // refuses UpdateLayeredWindow)
                SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !layered);
                SetWindowRgn(h, None, false);
            }
            crate::shared::platform::shape::keep_layered(hwnd)?;
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex | layered);
            let alpha = held.checked_sub(1).map_or(255, |a| a as u8);
            keep_alpha(h, alpha)?;
            update(h, None, size, alpha, |px| super::bgra(px, rgba))
        }
    }

    /// A `picture` window faded to `alpha` (its picture stays).
    pub fn picture_alpha(hwnd: isize, alpha: u8) -> Result<(), String> {
        use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
        let h = HWND(hwnd as *mut _);
        keep_alpha(h, alpha)?;
        // SAFETY: a live layered window of this process; only its constant alpha changes.
        unsafe {
            UpdateLayeredWindow(
                h,
                None,
                None,
                None,
                None,
                None,
                COLORREF(0),
                Some(&blend(alpha)),
                ULW_ALPHA,
            )
        }
        .map_err(|e| e.to_string())
    }

    /// The window, drawn once (still invisible: constant alpha 0), just under `under_of`.
    fn draw(
        under_of: isize,
        (x, y, w, h): (i32, i32, u32, u32),
        strips: &[([u32; 4], Vec<u8>)],
    ) -> Result<HWND, String> {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SW_SHOWNOACTIVATE,
            ShowWindow, WNDCLASSW, WS_POPUP,
        };
        use windows::core::w;
        static CLASS: std::sync::Once = std::sync::Once::new();
        unsafe extern "system" fn proc(
            hwnd: HWND,
            msg: u32,
            w: windows::Win32::Foundation::WPARAM,
            l: windows::Win32::Foundation::LPARAM,
        ) -> windows::Win32::Foundation::LRESULT {
            // SAFETY: the system's default handling of this window's messages.
            unsafe { DefWindowProcW(hwnd, msg, w, l) }
        }
        let os = |e: windows::core::Error| e.to_string();
        // SAFETY: a window of this thread; its picture is made, copied into it by
        // UpdateLayeredWindow (the system keeps its own copy) and freed here.
        unsafe {
            let instance = GetModuleHandleW(None).map_err(os)?;
            CLASS.call_once(|| {
                let class = WNDCLASSW {
                    lpfnWndProc: Some(proc),
                    hInstance: instance.into(),
                    lpszClassName: w!("OpenCircleAlpha"),
                    ..Default::default()
                };
                RegisterClassW(&class);
            });
            let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
            let hwnd = CreateWindowExW(
                ex | WS_EX_TOOLWINDOW,
                w!("OpenCircleAlpha"),
                w!("OpenCircle"),
                WS_POPUP,
                x,
                y,
                w as i32,
                h as i32,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .map_err(os)?;
            let drawn = update(hwnd, Some(POINT { x, y }), (w, h), 0, |px| {
                super::premultiplied_bgra(px, w, strips)
            });
            if let Err(e) = drawn {
                let _ = DestroyWindow(hwnd);
                return Err(e);
            }
            // just under `under_of`, topmost with it
            let _ = SetWindowPos(
                hwnd,
                Some(HWND(under_of as *mut _)),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            crate::shared::platform::capture::window_rect::no_pick(hwnd.0 as isize);
            Ok(hwnd)
        }
    }

    fn blend(alpha: u8) -> windows::Win32::Graphics::Gdi::BLENDFUNCTION {
        use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
        BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        }
    }

    /// The fade in, the wait for `CLOSE`, the fade out, the end.
    fn run(hwnd: HWND) {
        use crate::shared::kit::motion::{FRAME, Shown, WIDGET};
        use std::time::Instant;
        use windows::Win32::UI::WindowsAndMessaging::{
            DestroyWindow, DispatchMessageW, GetMessageW, MSG, ULW_ALPHA, UpdateLayeredWindow,
        };
        let fade = |shown: Shown| {
            let mut next = Instant::now();
            loop {
                let now = Instant::now();
                let a = (shown.at(now) * 255.0).round() as u8;
                // SAFETY: this thread's window; only its constant alpha changes
                // (no source: the picture drawn once stays).
                let _ = unsafe {
                    UpdateLayeredWindow(
                        hwnd,
                        None,
                        None,
                        None,
                        None,
                        None,
                        COLORREF(0),
                        Some(&blend(a)),
                        ULW_ALPHA,
                    )
                };
                if !shown.moving(now) {
                    break;
                }
                next += FRAME;
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        };
        fade(Shown::opening(WIDGET, Instant::now()));
        let mut msg = MSG::default();
        // SAFETY: this thread's message loop; its window is destroyed on it.
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == CLOSE {
                    break;
                }
                DispatchMessageW(&msg);
            }
        }
        fade(Shown::closing(WIDGET, Instant::now()));
        // SAFETY: as above.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A-01: the button's picture goes in as BGRA, its alpha kept.
    #[test]
    fn a01_the_button_picture_is_bgra_premultiplied() {
        let mut out = [0u8; 8];
        bgra(&mut out, &[10, 20, 30, 128, 1, 2, 3, 0]);
        assert_eq!(out, [30, 20, 10, 128, 3, 2, 1, 0]);
    }

    /// The glow window's picture: each strip at its place, BGRA, colours
    /// premultiplied by their alpha, clear elsewhere.
    #[test]
    fn the_glow_window_takes_its_strips_premultiplied() {
        let mut px = vec![0u8; 4 * 3 * 4];
        let strips = vec![([1, 1, 2, 1], vec![200, 100, 50, 128, 10, 20, 30, 255])];
        premultiplied_bgra(&mut px, 4, &strips);
        let at = |x: usize, y: usize| px[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4].to_vec();
        assert_eq!(at(1, 1), [25, 50, 100, 128]);
        assert_eq!(at(2, 1), [30, 20, 10, 255]);
        assert!([at(0, 0), at(3, 1), at(1, 2)].iter().all(|p| p == &[0; 4]));
    }
}
