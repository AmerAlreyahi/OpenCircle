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

/// The low-power profile (the desktops' power saver sets it).
// ponytail: high contrast and a remote session are not asked for here yet: the settings portal's
// `org.freedesktop.appearance contrast` and logind's `Remote` before glass ships.
#[cfg(not(windows))]
pub fn plain() -> bool {
    std::fs::read_to_string("/sys/firmware/acpi/platform_profile")
        .is_ok_and(|p| p.trim() == "low-power")
}

/// Test hook (Windows): the record result widget takes the system's acrylic (G-02, a trial).
pub fn system_blur() -> bool {
    cfg!(windows) && super::test_hook("OPENCIRCLE_TEST_ACRYLIC").is_some() && !plain()
}

/// Test hook: the overlay's glass at its other strength (`OPENCIRCLE_TEST_GLASS=light`; G-02).
pub fn light_glass() -> bool {
    super::test_hook("OPENCIRCLE_TEST_GLASS").is_some_and(|v| v == "light")
}
