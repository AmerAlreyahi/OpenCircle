//! Start OpenCircle with the OS (`general.autostart`, on by default): Windows
//! `HKCU\...\Run` value "OpenCircle" = the quoted path of the running exe;
//! Linux `~/.config/autostart/com.opencircle.app.desktop`. A bare launch is
//! already silent (tray only, no window), so the entry has no arguments.
//! `apply` writes or removes it when the setting changes and on every start
//! (an exe that moved or was updated gets its path fixed). Release builds only:
//! a dev or test build never touches the machine's entries.
use std::io;
use std::path::Path;

use crate::shared::config::Config;
use crate::shared::platform::package;

/// The argument the OS entry (Run key / `.desktop`) starts us with: a start at sign-in. When another
/// copy already runs it exits silently instead of opening Settings (a second start by hand does open
/// them). A Store copy's startup task has no argument: its activation kind says the same
/// (`package::started_by_windows`). Additive: the CLI is untouched.
pub const ARG: &str = "--autostart";

/// This launch is the OS starting us at sign-in.
pub fn launched_by_autostart(args: &[String], by_windows: impl FnOnce() -> bool) -> bool {
    args.first().map(String::as_str) == Some(ARG) || by_windows()
}

/// Brings the OS entry in line with the setting (errors are logged, never fatal).
pub fn apply(config: &Config) {
    if cfg!(any(test, debug_assertions)) {
        return;
    }
    // No config file, or onboarding still pending = it is not finished: no entry yet.
    let onboarded = config.onboarded(Config::path().is_some_and(|p| p.exists()));
    // The Store copy: the Run key is virtualised in a package (Windows never reads it), so the
    // manifest's startup task is the entry.
    if package::packaged() {
        if onboarded && let Err(e) = package::sync_startup(config.general.autostart) {
            crate::log!("[opencircle] start with the OS (startup task): {e}");
        }
        return;
    }
    let result = crate::shared::platform::sys::launcher().and_then(|exe| {
        sync_when_onboarded(&Store::real(), &exe, config.general.autostart, onboarded)
    });
    if let Err(e) = result {
        crate::log!("[opencircle] start with the OS: {e}");
    }
}

/// The setup's "Start with Windows": the entry for `exe` written (`on`) or
/// removed now, whatever the onboarding state (the user just chose).
pub fn choose(exe: &Path, on: bool) -> io::Result<()> {
    sync(&Store::real(), exe, on)
}

/// The uninstall: the entry goes if it starts `exe` (another copy's entry stays).
pub fn forget(exe: &Path) -> io::Result<()> {
    forget_in(&Store::real(), exe)
}

fn forget_in(store: &Store, exe: &Path) -> io::Result<()> {
    match store.read() {
        // (an entry from before `ARG` is ours too)
        Some(have) if have == store.entry(exe) || have == store.old_entry(exe) => store.remove(),
        _ => Ok(()),
    }
}

/// `sync`, but only once onboarding is finished: its Finish saves the user's choice.
fn sync_when_onboarded(store: &Store, exe: &Path, on: bool, onboarded: bool) -> io::Result<()> {
    if onboarded {
        sync(store, exe, on)
    } else {
        Ok(())
    }
}

/// Writes the entry for `exe` when `on` and it differs, removes it when off.
fn sync(store: &Store, exe: &Path, on: bool) -> io::Result<()> {
    let want = on.then(|| store.entry(exe));
    match (want, store.read()) {
        (Some(want), have) if have.as_ref() != Some(&want) => store.write(&want),
        (None, Some(_)) => store.remove(),
        _ => Ok(()),
    }
}

use self::os::Store;

#[cfg(windows)]
mod os {
    use std::io;
    use std::path::Path;

    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };
    use windows::core::PCWSTR;

    use crate::shared::platform::sys::wide;

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "OpenCircle";

    /// A registry key under HKCU holding the value.
    pub struct Store {
        pub(super) subkey: String,
    }

    fn check(e: windows::Win32::Foundation::WIN32_ERROR) -> io::Result<()> {
        match e.0 {
            0 => Ok(()),
            code => Err(io::Error::from_raw_os_error(code as i32)),
        }
    }

    impl Store {
        pub fn real() -> Store {
            Store { subkey: RUN.into() }
        }

        /// The Run value: the quoted path and the sign-in argument.
        pub fn entry(&self, exe: &Path) -> String {
            format!("\"{}\" {}", exe.display(), super::ARG)
        }

        /// What copies before `ARG` wrote.
        pub fn old_entry(&self, exe: &Path) -> String {
            format!("\"{}\"", exe.display())
        }

        pub fn read(&self) -> Option<String> {
            let (key, name) = (wide(&self.subkey), wide(NAME));
            let mut buf = [0u16; 1024];
            let mut bytes = std::mem::size_of_val(&buf) as u32;
            // SAFETY: plain registry query into a buffer of `bytes` bytes.
            let e = unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    PCWSTR(key.as_ptr()),
                    PCWSTR(name.as_ptr()),
                    RRF_RT_REG_SZ,
                    None,
                    Some(buf.as_mut_ptr().cast()),
                    Some(&mut bytes),
                )
            };
            let len = (bytes as usize / 2).min(buf.len());
            (e.0 == 0).then(|| {
                String::from_utf16_lossy(&buf[..len])
                    .trim_end_matches('\0')
                    .into()
            })
        }

        pub fn write(&self, entry: &str) -> io::Result<()> {
            let (key, name, data) = (wide(&self.subkey), wide(NAME), wide(entry));
            // SAFETY: `data` is a NUL-terminated UTF-16 string of the size given.
            check(unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    PCWSTR(key.as_ptr()),
                    PCWSTR(name.as_ptr()),
                    REG_SZ.0,
                    Some(data.as_ptr().cast()),
                    (data.len() * 2) as u32,
                )
            })
        }

        pub fn remove(&self) -> io::Result<()> {
            let (key, name) = (wide(&self.subkey), wide(NAME));
            // SAFETY: plain registry call on NUL-terminated names.
            check(unsafe {
                RegDeleteKeyValueW(
                    HKEY_CURRENT_USER,
                    PCWSTR(key.as_ptr()),
                    PCWSTR(name.as_ptr()),
                )
            })
        }
    }

    #[cfg(test)]
    pub fn temp_store(tag: &str) -> Store {
        // a throwaway key, never the real Run key
        Store {
            subkey: format!(
                r"Software\OpenCircleTest\autostart-{tag}-{}",
                std::process::id()
            ),
        }
    }

    #[cfg(test)]
    pub fn drop_temp(store: &Store) {
        use windows::Win32::System::Registry::RegDeleteTreeW;
        let key = wide(&store.subkey);
        // SAFETY: plain registry call on a NUL-terminated name.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr())) };
    }
}

#[cfg(not(windows))]
mod os {
    use std::io;
    use std::path::{Path, PathBuf};

    /// The `.desktop` file in the user's autostart folder.
    pub struct Store {
        pub(super) file: PathBuf,
    }

    impl Store {
        pub fn real() -> Store {
            let dir = dirs::config_dir().unwrap_or_default().join("autostart");
            Store {
                file: dir.join("com.opencircle.app.desktop"),
            }
        }

        pub fn entry(&self, exe: &Path) -> String {
            self.desktop(exe, &format!(" {}", super::ARG))
        }

        /// What copies before `ARG` wrote.
        pub fn old_entry(&self, exe: &Path) -> String {
            self.desktop(exe, "")
        }

        fn desktop(&self, exe: &Path, args: &str) -> String {
            let exe =
                crate::shared::platform::desktop_entry::exec_quote(&exe.display().to_string());
            format!(
                "[Desktop Entry]\nType=Application\nName=OpenCircle\n\
                 Comment=Circle anything on screen\nExec={exe}{args}\n\
                 Icon=com.opencircle.app\nTerminal=false\n\
                 X-GNOME-Autostart-enabled=true\n"
            )
        }

        pub fn read(&self) -> Option<String> {
            std::fs::read_to_string(&self.file).ok()
        }

        pub fn write(&self, entry: &str) -> io::Result<()> {
            if let Some(dir) = self.file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&self.file, entry)
        }

        pub fn remove(&self) -> io::Result<()> {
            std::fs::remove_file(&self.file)
        }
    }

    #[cfg(test)]
    pub fn temp_store(tag: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("oc-autostart-{tag}-{}", std::process::id()));
        Store {
            file: dir.join("autostart").join("com.opencircle.app.desktop"),
        }
    }

    #[cfg(test)]
    pub fn drop_temp(store: &Store) {
        let _ = std::fs::remove_dir_all(store.file.parent().and_then(Path::parent).unwrap());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_writes_fixes_and_removes_the_entry() {
        assert!(Config::default().general.autostart, "on by default");
        let store = os::temp_store("setting");
        let exe = Path::new(if cfg!(windows) {
            r"C:\Program Files\OpenCircle\opencircle.exe"
        } else {
            "/opt/Open Circle/opencircle"
        });
        assert_eq!(store.read(), None);
        // onboarding not finished: nothing is written, whatever the setting says
        sync_when_onboarded(&store, exe, true, false).unwrap();
        assert_eq!(store.read(), None);
        sync(&store, exe, false).unwrap(); // off and absent: nothing to do
        assert_eq!(store.read(), None);
        sync(&store, exe, true).unwrap();
        let first = store.read().expect("written");
        assert!(first.contains(&exe.display().to_string()), "{first}");
        assert!(first.contains('"'), "the path is quoted: {first}");
        // the exe moved or was updated: the path is fixed
        let moved = Path::new(if cfg!(windows) {
            r"D:\OpenCircle\opencircle.exe"
        } else {
            "/home/me/opencircle"
        });
        sync(&store, moved, true).unwrap();
        let second = store.read().unwrap();
        assert_ne!(second, first);
        assert!(second.contains(&moved.display().to_string()));
        // off: gone; off again: still fine
        sync(&store, moved, false).unwrap();
        assert_eq!(store.read(), None);
        sync(&store, moved, false).unwrap();
        os::drop_temp(&store);
    }

    /// An uninstall removes its own entry, never another copy's (#55).
    /// L9: the entry's Exec is the shared, spec-escaped program (`desktop_entry::exec_quote`).
    #[cfg(not(windows))]
    #[test]
    fn the_exec_line_is_the_escaped_program() {
        let store = os::temp_store("escape");
        let entry = store.entry(Path::new("/Apps 100%/$HOME/OC"));
        assert!(
            entry
                .lines()
                .any(|l| l == r#"Exec="/Apps 100%%/\\$HOME/OC" --autostart"#),
            "{entry}"
        );
        os::drop_temp(&store);
    }

    #[test]
    fn the_uninstall_forgets_only_its_own_entry() {
        let store = os::temp_store("uninstall");
        let (mine, other) = if cfg!(windows) {
            (
                Path::new(r"C:\Program Files\OpenCircle\opencircle.exe"),
                Path::new(r"C:\oc\opencircle.exe"),
            )
        } else {
            (
                Path::new("/opt/oc/opencircle"),
                Path::new("/home/me/opencircle"),
            )
        };
        sync(&store, other, true).unwrap();
        forget_in(&store, mine).unwrap();
        assert!(store.read().is_some(), "another copy's entry stays");
        sync(&store, mine, true).unwrap();
        forget_in(&store, mine).unwrap();
        assert_eq!(store.read(), None);
        forget_in(&store, mine).unwrap(); // none: fine
        os::drop_temp(&store);
    }

    /// F1 (VM test): a sign-in start that finds a running copy must not open Settings, so the
    /// OS entry carries the argument, and an old entry (none) is still ours to rewrite / forget.
    #[test]
    fn the_sign_in_entry_carries_the_autostart_argument_and_the_old_one_is_still_ours() {
        let store = os::temp_store("arg");
        let exe = Path::new(if cfg!(windows) {
            r"C:\oc\opencircle.exe"
        } else {
            "/opt/oc/opencircle"
        });
        assert!(store.entry(exe).contains(ARG), "{}", store.entry(exe));
        assert!(!store.old_entry(exe).contains(ARG));
        // an entry from before the argument is rewritten with it at the next start ...
        store.write(&store.old_entry(exe)).unwrap();
        sync(&store, exe, true).unwrap();
        assert_eq!(store.read(), Some(store.entry(exe)));
        // ... and an uninstall removes either form
        store.write(&store.old_entry(exe)).unwrap();
        forget_in(&store, exe).unwrap();
        assert_eq!(store.read(), None);
        os::drop_temp(&store);
    }

    #[test]
    fn a_launch_is_a_sign_in_start_by_its_argument_or_by_windows() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let asked = std::cell::Cell::new(false);
        let windows = |said: bool| {
            let asked = &asked;
            move || {
                asked.set(true);
                said
            }
        };
        assert!(launched_by_autostart(&a(&["--autostart"]), windows(false)));
        assert!(!asked.get(), "the argument answers: Windows is not asked");
        assert!(
            launched_by_autostart(&a(&[]), windows(true)),
            "the Store copy's startup task has no argument"
        );
        assert!(
            !launched_by_autostart(&a(&[]), windows(false)),
            "a double-click opens Settings when running"
        );
        assert!(!launched_by_autostart(&a(&["capture"]), windows(false)));
    }

    #[test]
    fn apply_never_touches_the_machine_in_tests() {
        // (a test or debug build returns first; this would write the real entry)
        let before = Store::real().read();
        apply(&Config::default());
        assert_eq!(Store::real().read(), before);
    }
}
