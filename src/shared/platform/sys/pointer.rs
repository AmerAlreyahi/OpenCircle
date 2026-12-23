//! The pointer, the Ctrl key and a window's place read from anywhere on the desktop, for a live
//! pin that lets clicks pass through (it gets no input of its own then). Windows only (live
//! pins capture a Windows window): `GetCursorPos`, `GetAsyncKeyState`, `GetWindowRect`, all in
//! physical px. Elsewhere nothing can be read (`can_probe` is false) and the pin keeps its own
//! toggle and the tray row.

/// What the desktop says right now (physical desktop px).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    pub ctrl: bool,
    pub at: (i32, i32),
}

/// Whether `probe` can answer in this session.
pub const fn can_probe() -> bool {
    cfg!(windows)
}

#[cfg(windows)]
pub fn probe() -> Option<Probe> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT::default();
    // SAFETY: plain out-parameter; the key read has no pointers
    unsafe { GetCursorPos(&mut p).ok()? };
    let ctrl = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } < 0; // high bit = down now
    Some(Probe {
        ctrl,
        at: (p.x, p.y),
    })
}

/// Whether Escape is held down, whichever app has the keyboard (the touch button never does).
#[cfg_attr(test, allow(dead_code))]
pub fn escape_down() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
        // SAFETY: no pointers; the high bit is "down now"
        unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 }
    }
    #[cfg(target_os = "linux")]
    {
        use xcb::x;
        let ask = || -> Option<bool> {
            let (conn, _) = xcb::Connection::connect(None).ok()?;
            let keys = conn
                .wait_for_reply(conn.send_request(&x::QueryKeymap {}))
                .ok()?;
            // keycode 9 is Escape on every evdev keyboard
            Some(keys.keys()[9 / 8] & (1 << (9 % 8)) != 0)
        };
        ask().unwrap_or(false)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    false
}

/// The virtual key of the primary mouse button: the left one, the right one when the buttons are
/// swapped (left-handed setting).
#[cfg(any(windows, test))]
const fn primary_key(swapped: bool) -> i32 {
    if swapped { 0x02 } else { 0x01 } // VK_RBUTTON, VK_LBUTTON
}

/// Whether the primary mouse button (left, or right when swapped) is down right now. Elsewhere
/// (no way to ask) `true`.
#[cfg(windows)]
pub fn left_button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    // SAFETY: no pointers; the high bit is "down now"
    let key = primary_key(unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0);
    (unsafe { GetAsyncKeyState(key) }) < 0
}

#[cfg(not(windows))]
pub fn left_button_down() -> bool {
    true
}

/// The window `hwnd`'s rectangle `[left, top, right, bottom]`; `None` once it is gone.
#[cfg(windows)]
pub fn window_rect(hwnd: isize) -> Option<[i32; 4]> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut r = RECT::default();
    // SAFETY: plain out-parameter; a stale handle just fails
    unsafe { GetWindowRect(HWND(hwnd as *mut _), &mut r).ok()? };
    Some([r.left, r.top, r.right, r.bottom])
}

#[cfg(not(windows))]
pub fn probe() -> Option<Probe> {
    None
}

#[cfg(not(windows))]
pub fn window_rect(_: isize) -> Option<[i32; 4]> {
    None
}

#[cfg(test)]
mod tests {
    /// P2 review: swapped mouse buttons make the right button the one a drag starts with.
    #[test]
    fn p2_4_the_drag_button_follows_the_swap_setting() {
        assert_eq!(super::primary_key(false), 0x01);
        assert_eq!(super::primary_key(true), 0x02);
    }
}
