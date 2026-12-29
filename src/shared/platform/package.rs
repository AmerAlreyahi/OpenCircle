//! Packaged mode: this exe runs from the MSIX the Microsoft Store installs (Windows only; on
//! every other OS `packaged()` is false). The ONE small interface the rest of the app asks
//! (`docs/internal/reports-064/msix-study.md`): the updater is off (the Store updates), autostart
//! goes through the StartupTask API (the Run key is virtualised in a package), paths handed to
//! other programs are mapped out of the package's private AppData copy, ONNX Runtime comes from
//! the package, and the tray icon's GUID stops depending on the versioned install folder.
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

/// The manifest's `StartupTask TaskId`.
#[cfg_attr(not(windows), allow(dead_code))]
const TASK_ID: &str = "OpenCircleStartup";

/// This process runs with a package identity (cached: it never changes).
pub fn packaged() -> bool {
    static PACKAGED: OnceLock<bool> = OnceLock::new();
    *PACKAGED.get_or_init(os::detect)
}

/// `<name>_<publisher hash>`, e.g. `AmerAlreyahi.250627D672972_4ywyx2kvm9z1y`.
pub fn family_name() -> Option<String> {
    static FAMILY: OnceLock<Option<String>> = OnceLock::new();
    FAMILY
        .get_or_init(|| packaged().then(os::family).flatten())
        .clone()
}

/// A file shipped inside the package, beside the exe (`onnxruntime.dll`); `None` unpackaged
/// or when it is not there.
pub fn bundled(name: &str) -> Option<PathBuf> {
    if !packaged() {
        return None;
    }
    let file = std::env::current_exe().ok()?.with_file_name(name);
    file.is_file().then_some(file)
}

/// The version of this app the Microsoft Store has for this copy, when it is newer (S-07). Windows
/// asks the Store itself; `None`: nothing newer, not from the Store, or the Store can't be asked.
/// Slow (the network): never on the UI's thread.
pub fn store_update() -> Option<String> {
    packaged().then(os::store_update).flatten()
}

/// Opens the app's page in the Store app.
pub fn open_store(page: &str) {
    #[cfg(windows)]
    if let Err(e) = super::sys::open::open_system_settings(page) {
        crate::log!("cannot open {page}: {e}");
    }
    #[cfg(not(windows))]
    let _ = page;
}

/// `version` for the user. Microsoft does not say whether the Store names the new version or the
/// one installed: the installed one is never told as new.
#[cfg_attr(not(windows), allow(dead_code))]
fn said(version: &str) -> String {
    match version == env!("CARGO_PKG_VERSION") {
        true => crate::t!(up_a_newer).to_string(),
        false => version.to_string(),
    }
}

/// What the tray GUID is made from. A package's folder holds the version
/// (`WindowsApps\<name>_<ver>_x64__<hash>`), so hashing it would give every Store update a new
/// icon identity (the user's "always show" choice would reset): packaged, the family name
/// stands in for the folder.
pub fn tray_key(exe: &Path) -> PathBuf {
    tray_key_in(exe, family_name().as_deref())
}

fn tray_key_in(exe: &Path, family: Option<&str>) -> PathBuf {
    let exe_text = exe.to_string_lossy();
    // (split by hand: a Windows path must split the same way on every OS the tests run on)
    match (family, exe_text.rsplit(['\\', '/']).next()) {
        (Some(family), Some(name)) => PathBuf::from(format!("{family}\\{name}")),
        _ => exe.to_path_buf(),
    }
}

/// `path` as OTHER programs see it. In a package, new files under `%LOCALAPPDATA%` land in a
/// private copy (`...\Packages\<family>\LocalCache\Local\...`) that Explorer, the browser and
/// the "Open with" app cannot see: when that copy holds the file, its real location is returned.
pub fn shareable(path: &Path) -> PathBuf {
    if !packaged() {
        return path.to_path_buf();
    }
    match (std::env::var_os("LOCALAPPDATA"), family_name()) {
        (Some(local), Some(family)) => {
            shareable_in(path, Path::new(&local), &family, &|p| p.exists())
        }
        _ => path.to_path_buf(),
    }
}

fn shareable_in(
    path: &Path,
    local: &Path,
    family: &str,
    exists: &dyn Fn(&Path) -> bool,
) -> PathBuf {
    let (p, l) = (path.to_string_lossy(), local.to_string_lossy());
    let l = l.trim_end_matches(['\\', '/']);
    // Windows paths ignore case; the root must be followed by a separator
    let rest = (p.len() > l.len() && p.is_char_boundary(l.len()))
        .then(|| p.split_at(l.len()))
        .filter(|(head, rest)| head.eq_ignore_ascii_case(l) && rest.starts_with(['\\', '/']))
        .map(|(_, rest)| rest);
    let Some(rest) = rest else {
        return path.to_path_buf();
    };
    let mapped = PathBuf::from(format!(r"{l}\Packages\{family}\LocalCache\Local{rest}"));
    if exists(&mapped) {
        mapped
    } else {
        path.to_path_buf()
    }
}

/// Windows' state of the startup task (`StartupTaskState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Startup {
    On,
    Off,
    /// Turned off in Windows Settings > Apps > Startup or Task Manager: only the user can undo it.
    ByUser,
    /// A policy forbids it.
    ByPolicy,
    /// A policy turned it on: we may not turn it off.
    OnByPolicy,
}

/// What to do so the startup task matches the setting: `Some(true)` = enable, `Some(false)` =
/// disable, `None` = nothing (already right, or Windows holds it and we may not override).
fn startup_action(state: Startup, want: bool) -> Option<bool> {
    match (state, want) {
        (Startup::Off, true) => Some(true),
        (Startup::On, false) => Some(false),
        _ => None,
    }
}

/// Windows holds "Start with Windows" and the setting cannot change it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Held {
    No = 0,
    /// Off by the user (Settings > Apps > Startup) or a policy: shown off, with the reason.
    Off = 1,
    /// On by a policy: shown on and unchangeable, with the reason.
    On = 2,
}

impl Held {
    fn from_u8(n: u8) -> Held {
        match n {
            1 => Held::Off,
            2 => Held::On,
            _ => Held::No,
        }
    }
}

fn held(state: Startup) -> Held {
    match state {
        Startup::ByUser | Startup::ByPolicy => Held::Off,
        Startup::OnByPolicy => Held::On,
        Startup::On | Startup::Off => Held::No,
    }
}

/// Matches the task to `want`: reads its state, asks `apply` (enable = true / disable = false) only
/// when it differs and Windows allows, and judges what Windows ended up with: `apply` returns the
/// task's state AFTER the call (a request can be refused by the user's or a policy's hold).
fn settle(
    state: Startup,
    want: bool,
    apply: impl FnOnce(bool) -> io::Result<Startup>,
) -> io::Result<Held> {
    Ok(held(match startup_action(state, want) {
        Some(on) => apply(on)?,
        None => state,
    }))
}

/// Set by `sync_startup` and `refresh_startup` (a `Held` as its number).
static HELD: AtomicU8 = AtomicU8::new(0);

/// What Windows holds of "Start with Windows" (Settings shows it with a line).
pub fn startup_held() -> Held {
    Held::from_u8(HELD.load(Ordering::Relaxed))
}

/// Reads the task's state again (Settings opens, or General shows): the user may have changed it in
/// Windows' own startup list since the last look.
pub fn refresh_startup() {
    if packaged()
        && let Ok(state) = os::startup_state()
    {
        HELD.store(held(state) as u8, Ordering::Relaxed);
    }
}

/// Windows started us through the startup task (at sign-in): a Store copy has no argument to say so.
pub fn started_by_windows() -> bool {
    packaged() && os::startup_activation()
}

/// Brings the startup task in line with the setting (the packaged `autostart::apply`).
pub fn sync_startup(want: bool) -> io::Result<()> {
    let held = settle(os::startup_state()?, want, os::set_startup)?;
    HELD.store(held as u8, Ordering::Relaxed);
    Ok(())
}

/// Packaged: ask Windows to start us again after a Store update closed the app.
pub fn register_restart() {
    if packaged() {
        os::register_restart();
    }
}

#[cfg(windows)]
mod os {
    use super::{Startup, TASK_ID};
    use std::io;
    use windows::ApplicationModel::{StartupTask, StartupTaskState};
    use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
    use windows::Win32::Storage::Packaging::Appx::{
        GetCurrentPackageFamilyName, GetCurrentPackageFullName,
    };
    use windows::Win32::System::Recovery::{
        RESTART_NO_CRASH, RESTART_NO_HANG, RESTART_NO_REBOOT, RegisterApplicationRestart,
    };
    use windows::core::{HSTRING, PCWSTR, PWSTR};

    pub fn detect() -> bool {
        let mut len = 0u32;
        // SAFETY: a size query: no buffer is given, `len` is ours.
        let rc = unsafe { GetCurrentPackageFullName(&mut len, None) };
        rc == ERROR_INSUFFICIENT_BUFFER
    }

    pub fn family() -> Option<String> {
        let mut len = 0u32;
        // SAFETY: a size query first, then a buffer of exactly `len` UTF-16 units.
        unsafe {
            if GetCurrentPackageFamilyName(&mut len, None) != ERROR_INSUFFICIENT_BUFFER {
                return None;
            }
            let mut buf = vec![0u16; len as usize];
            if GetCurrentPackageFamilyName(&mut len, Some(PWSTR(buf.as_mut_ptr()))) != ERROR_SUCCESS
            {
                return None;
            }
            Some(String::from_utf16_lossy(
                &buf[..(len as usize).saturating_sub(1)],
            ))
        }
    }

    fn task() -> io::Result<StartupTask> {
        StartupTask::GetAsync(&HSTRING::from(TASK_ID))
            .and_then(|op| op.join())
            .map_err(io::Error::other)
    }

    pub fn startup_state() -> io::Result<Startup> {
        task()?.State().map(state_of).map_err(io::Error::other)
    }

    fn state_of(state: StartupTaskState) -> Startup {
        match state {
            StartupTaskState::Enabled => Startup::On,
            StartupTaskState::EnabledByPolicy => Startup::OnByPolicy,
            StartupTaskState::DisabledByUser => Startup::ByUser,
            StartupTaskState::DisabledByPolicy => Startup::ByPolicy,
            _ => Startup::Off,
        }
    }

    /// Enables or disables the task; the state it is in afterwards (a request can be refused).
    pub fn set_startup(on: bool) -> io::Result<Startup> {
        let task = task()?;
        if on {
            // a desktop app's request shows no dialog
            task.RequestEnableAsync()
                .and_then(|op| op.join())
                .map(state_of)
                .map_err(io::Error::other)
        } else {
            task.Disable().map_err(io::Error::other)?;
            Ok(Startup::Off)
        }
    }

    pub fn store_update() -> Option<String> {
        use windows::Services::Store::StoreContext;
        let found = || {
            let updates = StoreContext::GetDefault()?
                .GetAppAndOptionalStorePackageUpdatesAsync()?
                .join()?;
            if updates.Size()? == 0 {
                return Ok(None);
            }
            let v = updates.GetAt(0)?.Package()?.Id()?.Version()?;
            windows::core::Result::Ok(Some((v.Major, v.Minor, v.Build)))
        };
        match found() {
            Ok(v) => v.map(|(a, b, c)| super::said(&format!("{a}.{b}.{c}"))),
            Err(e) => {
                crate::log!("[opencircle] update: the Store can't be asked: {e}");
                None
            }
        }
    }

    pub fn startup_activation() -> bool {
        use windows::ApplicationModel::Activation::ActivationKind;
        windows::ApplicationModel::AppInstance::GetActivatedEventArgs()
            .and_then(|args| args.Kind())
            .is_ok_and(|kind| kind == ActivationKind::StartupTask)
    }

    pub fn register_restart() {
        // after an update only (not a crash, a hang or a reboot): the app comes back in the tray
        // SAFETY: a null command line = the same one; plain flags.
        let _ = unsafe {
            RegisterApplicationRestart(
                PCWSTR::null(),
                RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_REBOOT,
            )
        };
    }
}

#[cfg(not(windows))]
mod os {
    use super::Startup;
    use std::io;

    pub fn detect() -> bool {
        false
    }
    pub fn store_update() -> Option<String> {
        None
    }

    pub fn family() -> Option<String> {
        None
    }
    pub fn startup_state() -> io::Result<Startup> {
        Err(io::Error::other("no packages here"))
    }
    pub fn set_startup(on: bool) -> io::Result<Startup> {
        Ok(if on { Startup::On } else { Startup::Off })
    }
    pub fn startup_activation() -> bool {
        false
    }
    pub fn register_restart() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    const PFN: &str = "AmerAlreyahi.250627D672972_4ywyx2kvm9z1y";

    #[test]
    fn a_test_run_is_not_packaged() {
        assert!(!packaged());
        assert_eq!(family_name(), None);
        assert_eq!(bundled("onnxruntime.dll"), None);
        let p = Path::new(r"C:\Users\me\AppData\Local\OpenCircle\x.mp4");
        assert_eq!(shareable(p), p);
    }

    #[test]
    fn the_private_copy_is_returned_only_when_it_holds_the_file() {
        let local = Path::new(r"C:\Users\me\AppData\Local");
        let file = Path::new(r"c:\users\me\appdata\local\OpenCircle\recordings-tmp\a.mp4");
        let private = PathBuf::from(format!(
            r"C:\Users\me\AppData\Local\Packages\{PFN}\LocalCache\Local\OpenCircle\recordings-tmp\a.mp4"
        ));
        // the file is in the real folder only: as it is
        assert_eq!(shareable_in(file, local, PFN, &|_| false), file);
        // the private copy holds it (the case of the root does not matter)
        assert_eq!(shareable_in(file, local, PFN, &|p| p == private), private);
        // outside AppData, or a look-alike folder: untouched
        for other in [
            r"C:\Users\me\Videos\a.mp4",
            r"C:\Users\me\AppData\LocalLow\a.mp4",
        ] {
            assert_eq!(
                shareable_in(Path::new(other), local, PFN, &|_| true),
                Path::new(other)
            );
        }
    }

    #[test]
    fn the_tray_key_is_the_family_not_the_versioned_folder() {
        let v1 = Path::new(
            r"C:\Program Files\WindowsApps\AmerAlreyahi.250627D672972_1.0.0.0_x64__4ywyx2kvm9z1y\opencircle.exe",
        );
        let v2 = Path::new(
            r"C:\Program Files\WindowsApps\AmerAlreyahi.250627D672972_1.0.1.0_x64__4ywyx2kvm9z1y\opencircle.exe",
        );
        assert_eq!(tray_key_in(v1, Some(PFN)), tray_key_in(v2, Some(PFN)));
        assert_ne!(
            tray_key_in(v1, None),
            tray_key_in(v2, None),
            "unpackaged: the path"
        );
        assert_eq!(tray_key_in(v1, None), v1);
    }

    #[test]
    fn the_startup_task_follows_the_setting_but_never_fights_windows() {
        assert_eq!(startup_action(Startup::Off, true), Some(true));
        assert_eq!(startup_action(Startup::On, false), Some(false));
        assert_eq!(startup_action(Startup::On, true), None);
        assert_eq!(startup_action(Startup::Off, false), None);
        for held in [Startup::ByUser, Startup::ByPolicy] {
            assert_eq!(
                startup_action(held, true),
                None,
                "the user's choice in Windows stands"
            );
            assert_eq!(startup_action(held, false), None);
        }
    }

    #[test]
    fn a_policy_that_turned_it_on_is_never_disabled_and_shows_as_held_on() {
        let apply = |_: bool| -> io::Result<Startup> { panic!("Disable() must not be called") };
        assert_eq!(settle(Startup::OnByPolicy, false, apply).unwrap(), Held::On);
        assert_eq!(settle(Startup::OnByPolicy, true, apply).unwrap(), Held::On);
    }

    #[test]
    fn a_refused_request_is_held_at_once_from_the_state_it_returns() {
        // asked to enable, Windows answers "disabled by the user / a policy": held off immediately
        for refused in [Startup::ByUser, Startup::ByPolicy] {
            assert_eq!(
                settle(Startup::Off, true, |on| {
                    assert!(on);
                    Ok(refused)
                })
                .unwrap(),
                Held::Off
            );
        }
        assert_eq!(
            settle(Startup::Off, true, |_| Ok(Startup::On)).unwrap(),
            Held::No
        );
        assert_eq!(
            settle(Startup::On, false, |on| {
                assert!(!on);
                Ok(Startup::Off)
            })
            .unwrap(),
            Held::No
        );
        // already held off by the user: not even asked
        let never = |_: bool| -> io::Result<Startup> { panic!("not asked") };
        assert_eq!(settle(Startup::ByUser, true, never).unwrap(), Held::Off);
        // a failed request is an error, not a silent "free"
        assert!(settle(Startup::Off, true, |_| Err(io::Error::other("x"))).is_err());
    }

    #[test]
    fn held_has_fixed_numbers_and_a_stale_value_reads_as_free() {
        for h in [Held::No, Held::Off, Held::On] {
            assert_eq!(Held::from_u8(h as u8), h);
        }
        assert_eq!((Held::No as u8, Held::Off as u8, Held::On as u8), (0, 1, 2));
        assert_eq!(Held::from_u8(9), Held::No);
        // a change made in Windows' startup list shows at once (the re-read maps the same way)
        assert_eq!(held(Startup::ByUser), Held::Off);
        assert_eq!(held(Startup::On), Held::No);
    }

    #[test]
    fn a_test_run_was_not_started_by_windows() {
        assert!(!started_by_windows());
        refresh_startup(); // not packaged: nothing to read, nothing changes
        assert_eq!(startup_held(), Held::No);
    }
}
