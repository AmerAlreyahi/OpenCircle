//! Whether the system asks for plain surfaces, so glass (`kit::glass`) stays off.

/// Battery saver, high contrast, transparency effects switched off, or a remote session.
#[cfg(windows)]
pub fn plain() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_REMOTESESSION, SPI_GETHIGHCONTRAST,
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    use windows::core::w;
    let mut power = SYSTEM_POWER_STATUS::default();
    let mut high = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let (mut see_through, mut size) = (1u32, 4u32);
    // SAFETY: each call writes only into the local it is given, of the size it is told.
    unsafe {
        let saver = GetSystemPowerStatus(&mut power).is_ok() && power.SystemStatusFlag == 1;
        let contrast = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            high.cbSize,
            Some(&mut high as *mut HIGHCONTRASTW as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
            && high.dwFlags.0 & HCF_HIGHCONTRASTON.0 != 0;
        let opaque = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut see_through as *mut u32 as *mut _),
            Some(&mut size),
        )
        .is_ok()
            && see_through == 0;
        saver || contrast || opaque || GetSystemMetrics(SM_REMOTESESSION) != 0
    }
}

/// The low-power profile (the desktops' power saver sets it), or a desktop that asks for more
/// contrast. The desktop is asked on a thread, so the overlay never waits: the answer is the last
/// one (the first asking is at start).
#[cfg(not(windows))]
pub fn plain() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    static CONTRAST: AtomicBool = AtomicBool::new(false);
    #[cfg(all(target_os = "linux", not(test)))]
    std::thread::spawn(|| CONTRAST.store(portal::more_contrast(), Relaxed));
    let saver = std::fs::read_to_string("/sys/firmware/acpi/platform_profile")
        .is_ok_and(|p| p.trim() == "low-power");
    saver || CONTRAST.load(Relaxed)
}

/// The settings portal (GNOME, KDE and wlroots desktops answer it).
#[cfg(target_os = "linux")]
mod portal {
    use gtk::prelude::*;
    use gtk::{gio, glib};

    /// The setting `key` of `space`; `None`: no portal, or it doesn't know it.
    fn read(space: &str, key: &str) -> Option<glib::Variant> {
        let conn = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
        conn.call_sync(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            "Read",
            Some(&(space, key).to_variant()),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            500,
            gio::Cancellable::NONE,
        )
        .ok()
    }

    /// The value inside an answer (`Read` wraps it in one or two variants).
    fn inner(answer: &glib::Variant) -> Option<glib::Variant> {
        let mut v = answer.try_child_value(0)?;
        while let Some(deeper) = v.as_variant() {
            v = deeper;
        }
        Some(v)
    }

    /// `contrast` (1 = higher), or GNOME's older switch.
    pub(super) fn wants_more(answer: &glib::Variant) -> bool {
        inner(answer).is_some_and(|v| v.get::<u32>() == Some(1) || v.get::<bool>() == Some(true))
    }

    #[cfg_attr(test, allow(dead_code))]
    pub(super) fn more_contrast() -> bool {
        [
            ("org.freedesktop.appearance", "contrast"),
            ("org.gnome.desktop.a11y.interface", "high-contrast"),
        ]
        .into_iter()
        .any(|(space, key)| read(space, key).is_some_and(|v| wants_more(&v)))
    }

    #[test]
    fn the_portals_answers_are_read() {
        let answer = |v: glib::Variant| (v.to_variant().to_variant(),).to_variant();
        assert!(wants_more(&answer(1u32.to_variant())));
        assert!(wants_more(&answer(true.to_variant())));
        assert!(!wants_more(&answer(0u32.to_variant())));
        assert!(!wants_more(&answer(false.to_variant())));
        assert!(!wants_more(&answer("high".to_variant())));
    }
}

/// The window `hwnd` hears when what `plain` answers may have changed: Windows tells every window
/// about its settings, but the battery saver and the session only to those that ask.
#[cfg(windows)]
pub fn tell(hwnd: isize) {
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::System::Power::RegisterPowerSettingNotification;
    use windows::Win32::System::RemoteDesktop::{
        NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
    };
    use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE;
    /// `GUID_POWER_SAVING_STATUS`.
    const SAVER: windows::core::GUID =
        windows::core::GUID::from_u128(0xe00958c0_c213_4ace_ac77_fecced2eeea5);
    let hwnd = HWND(hwnd as *mut _);
    // SAFETY: a live window of this process; the system drops both with the window.
    unsafe {
        let _ =
            RegisterPowerSettingNotification(HANDLE(hwnd.0), &SAVER, DEVICE_NOTIFY_WINDOW_HANDLE);
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
    }
}
