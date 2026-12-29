//! Save: the crop as a PNG (or JPEG, `snip.format`) in Settings -> General's save
//! folder (else Pictures/OpenCircle), named OpenCircle-date-time. Scaled to `snip.max_edge` (the one Picture size; `snip.save_original` is read only to migrate old files).
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex, PoisonError, mpsc};
use std::time::Duration;

use super::{Action, Key};
use crate::shared::app_language::{S, Said, fmt};
use crate::shared::config::{Config, Format, SnipConfig};
use crate::shared::picture::Crop;

pub const ACTION: Action = Action {
    id: "save",
    label: S::c_save,
    key: Key {
        ctrl: true,
        letter: 's',
    },
    icon: '\u{e0b6}', // lucide "download"
    run: super::Run::Finish(run),
};

/// Ctrl+S: straight into the save folder (no dialog); Ok = the pill's text.
fn run(crop: Crop) -> Result<String, String> {
    let config = crate::shared::config::current();
    let (crop, format) = export(crop, &config.snip);
    store(crop, format, &config)
}

/// "Save full screen": the screen at full size (the Picture size setting is for crops).
pub fn screen(crop: Crop, config: &Config) -> Result<String, String> {
    store(crop, config.snip.format, config)
}

type Job = Box<dyn FnOnce() + Send>;

/// Jobs not written yet, and the signal that one was.
static PENDING: (Mutex<u32>, Condvar) = (Mutex::new(0), Condvar::new());

/// How long quitting waits for pictures being written.
pub const QUIT_WAIT: Duration = Duration::from_secs(5);

/// At most two pictures are encoded at once (a 4K screen is ~33 MB raw); the rest wait
/// their turn, in order.
static QUEUE: LazyLock<mpsc::Sender<Job>> = LazyLock::new(|| {
    let (tx, rx) = mpsc::channel::<Job>();
    let rx = Arc::new(Mutex::new(rx));
    for _ in 0..2 {
        let rx = rx.clone();
        std::thread::spawn(move || {
            loop {
                // (the lock is let go before the job runs)
                let job = rx.lock().unwrap_or_else(PoisonError::into_inner).recv();
                let Ok(job) = job else { return };
                // (a panic is a picture lost, not a queue stuck)
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                *PENDING.0.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
                PENDING.1.notify_all();
            }
        });
    }
    tx
});

pub fn queued(job: impl FnOnce() + Send + 'static) {
    *PENDING.0.lock().unwrap_or_else(PoisonError::into_inner) += 1;
    let _ = QUEUE.send(Box::new(job));
}

/// Waits (at most `max`) until every queued picture is written: quitting would cut one off.
pub fn wait_written(max: Duration) {
    let pending = PENDING.0.lock().unwrap_or_else(PoisonError::into_inner);
    let (left, _) = (PENDING.1)
        .wait_timeout_while(pending, max, |n| *n > 0)
        .unwrap_or_else(PoisonError::into_inner);
    if *left > 0 {
        crate::log!("save: {} pictures not written at quit", *left);
    }
}

fn store(crop: Crop, format: Format, config: &Config) -> Result<String, String> {
    let folder = start_folder(&config.general.save_folder).ok_or_else(|| NOT_SAVED.to_string())?;
    write_into(&folder, &crop, format)
}

fn write_into(folder: &Path, crop: &Crop, format: Format) -> Result<String, String> {
    let format = match crate::shared::picture::fits_jpeg(crop) {
        true => format,
        false => Format::Png,
    };
    let ext = match format {
        Format::Png => "png",
        Format::Jpeg => "jpg",
    };
    let stamp = timestamp();
    crate::shared::picture::encode(crop, format)
        .and_then(|bytes| write_new(folder, &stamp, ext, &bytes).map_err(|e| e.to_string()))
        .map_err(|e| {
            crate::log!("save failed: {e}");
            NOT_SAVED.to_string()
        })
        .map(crate::shared::notices::saved)?;
    Ok(fmt(S::pill_saved, &[&short_path(folder)]))
}

/// `bytes` as a new `OpenCircle-<date>_<time>.<ext>` in the save folder; where it went.
pub fn file(ext: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let config = crate::shared::config::current();
    let folder = start_folder(&config.general.save_folder).ok_or_else(|| NOT_SAVED.to_string())?;
    let path = write_new(&folder, &timestamp(), ext, bytes).map_err(|e| {
        crate::log!("save failed: {e}");
        NOT_SAVED.to_string()
    })?;
    crate::shared::notices::saved(path.clone());
    Ok(path)
}

/// Nothing for the first try, `-2`, `-3`, ... after: the one collision rule of every saved file
/// (pictures and recordings).
pub fn suffix(n: u32) -> String {
    match n {
        0 | 1 => String::new(),
        n => format!("-{n}"),
    }
}

/// Writes `OpenCircle-<stamp>.<ext>`, or `-2`, `-3`, ... if that name is taken:
/// a second save in the same second never overwrites the first.
fn write_new(folder: &Path, stamp: &str, ext: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    write_new_with(folder, stamp, ext, |file| file.write_all(bytes))
}

/// `write_new` with the writing given. The picture goes to a temp file first, then the
/// name is taken (created exclusively) and the temp file renamed onto it: a write that
/// fails part way (a full disk) leaves no cut-off `OpenCircle-<stamp>.<ext>` behind.
fn write_new_with(
    folder: &Path,
    stamp: &str,
    ext: &str,
    put: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<PathBuf> {
    static PARTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let part = PARTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = folder.join(format!(
        ".OpenCircle-{stamp}-{}-{part}.part",
        std::process::id()
    ));
    let written = std::fs::File::create(&tmp).and_then(|mut file| put(&mut file));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    for n in 1u32.. {
        let suffix = suffix(n);
        let path = folder.join(format!("OpenCircle-{stamp}{suffix}.{ext}"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            // the name is ours now (empty for an instant); the finished picture takes its place
            Ok(_) => {
                return std::fs::rename(&tmp, &path)
                    .inspect_err(|_| {
                        let _ = std::fs::remove_file(&path);
                        let _ = std::fs::remove_file(&tmp);
                    })
                    .map(|()| path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        }
    }
    unreachable!()
}

/// The error pill's text (the cause goes to the log).
const NOT_SAVED: Said = Said(S::pill_not_saved);

/// `folder` for a pill: all of it, or its tail after an ellipsis.
pub fn short_path(folder: &Path) -> String {
    const MAX: usize = 36;
    let full = folder.display().to_string();
    let n = full.chars().count();
    match n > MAX {
        true => format!("…{}", full.chars().skip(n - (MAX - 1)).collect::<String>()),
        false => full,
    }
}

/// What Save writes: the crop at the export size (or original), and its format.
fn export(crop: Crop, snip: &SnipConfig) -> (Crop, Format) {
    let max = snip.max_edge; // F11: one Picture size; `save_original` is read only to migrate it
    (
        crate::shared::picture::fit_long_edge(crop, max),
        snip.format,
    )
}

/// Where saves go when no folder is set: the Pictures folder + `OpenCircle`.
pub fn default_folder() -> Option<PathBuf> {
    crate::shared::paths::pictures_folder()
}

/// The folder saves go to: the configured one if set and existing, else the
/// default folder, created on first use.
pub fn start_folder(configured: &str) -> Option<PathBuf> {
    start_in(configured, default_folder())
}

fn start_in(configured: &str, default: Option<PathBuf>) -> Option<PathBuf> {
    let folder = PathBuf::from(configured);
    if !configured.is_empty() && folder.is_dir() {
        return Some(folder);
    }
    let folder = default?;
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

/// `OpenCircle-<infix><date and time>`: a name for an exported file or folder.
pub fn stamped_name(infix: &str) -> String {
    let stamp = timestamp();
    format!("OpenCircle-{infix}{stamp}")
}

/// The date (`YYYY-MM-DD`) and the time (`HH-MM-SS`), local: a name pattern's
/// `{date}` and `{time}`.
pub fn date_time() -> (String, String) {
    let (y, mo, d, h, mi, s) = local_now();
    (
        format!("{y:04}-{mo:02}-{d:02}"),
        format!("{h:02}-{mi:02}-{s:02}"),
    )
}

/// Local time as `YYYY-MM-DD_HH-MM-SS` (sorts by name, valid on every filesystem).
fn timestamp() -> String {
    let (y, mo, d, h, mi, s) = local_now();
    format!("{y:04}-{mo:02}-{d:02}_{h:02}-{mi:02}-{s:02}")
}

#[cfg(unix)]
fn local_now() -> (i32, u32, u32, u32, u32, u32) {
    // SAFETY: `time(NULL)` only reads the clock; `localtime_r` writes into our `tm`.
    let tm = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        tm
    };
    let field = |v: libc::c_int| v.max(0) as u32;
    (
        tm.tm_year + 1900,
        field(tm.tm_mon + 1),
        field(tm.tm_mday),
        field(tm.tm_hour),
        field(tm.tm_min),
        field(tm.tm_sec),
    )
}

#[cfg(windows)]
fn local_now() -> (i32, u32, u32, u32, u32, u32) {
    // SAFETY: plain query of the local clock.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (
        t.wYear.into(),
        t.wMonth.into(),
        t.wDay.into(),
        t.wHour.into(),
        t.wMinute.into(),
        t.wSecond.into(),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_dialog_starts_in_the_configured_folder_when_it_exists() {
        let dir = std::env::temp_dir();
        let configured = dir.to_string_lossy();
        assert_eq!(super::start_folder(&configured), Some(dir.clone()));
        // Not set, missing, or a file: the default folder, created on first save.
        let want = dir
            .join(format!("oc-pictures-{}", std::process::id()))
            .join("OpenCircle");
        let gone = dir.join(format!("oc-no-such-folder-{}", std::process::id()));
        let file = dir.join(format!("oc-save-test-{}", std::process::id()));
        std::fs::write(&file, b"x").unwrap();
        assert!(!want.exists());
        for unset in ["", &*gone.to_string_lossy(), &*file.to_string_lossy()] {
            assert_eq!(
                super::start_in(unset, Some(want.clone())),
                Some(want.clone())
            );
        }
        assert!(want.is_dir());
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir_all(want.parent().unwrap());
    }

    #[test]
    fn save_writes_into_the_folder_and_a_bad_folder_is_an_error_not_a_panic() {
        let crop = || super::Crop {
            width: 4,
            height: 4,
            rgba: vec![200; 64],
        };
        let dir = std::env::temp_dir().join(format!("oc-save-into-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let said = super::write_into(&dir, &crop(), crate::shared::config::Format::Png).unwrap();
        assert!(
            said.starts_with(&crate::shared::app_language::fmt(
                crate::shared::app_language::S::pill_saved,
                &[&""]
            )),
            "{said}"
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // taller than a JPEG can be: saved all the same, as a PNG
        let tall = super::Crop {
            width: 1,
            height: 65_536,
            rgba: vec![200; 4 * 65_536],
        };
        super::write_into(&dir, &tall, crate::shared::config::Format::Jpeg).unwrap();
        let files = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path());
        assert_eq!(files.filter(|f| f.extension().unwrap() == "png").count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
        let said = super::write_into(&dir, &crop(), crate::shared::config::Format::Png);
        assert_eq!(
            said.unwrap_err(),
            super::NOT_SAVED.to_string(),
            "folder is gone"
        );
    }

    /// S01-5: a folder that can't be written to is said, never silent.
    #[cfg(unix)]
    #[test]
    fn s01_5_a_read_only_folder_is_an_error() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::shared::paths::test_dir("s01-read-only");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        // (root writes anyway: nothing to prove then)
        if std::fs::write(dir.join("probe"), b"x").is_err() {
            let mut cfg = crate::shared::config::Config::default();
            cfg.general.save_folder = dir.to_string_lossy().into_owned();
            let crop = super::Crop {
                width: 1,
                height: 1,
                rgba: vec![9; 4],
            };
            let said = super::screen(crop, &cfg);
            assert_eq!(said.unwrap_err(), super::NOT_SAVED.to_string());
        }
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// S01: two encodes at once at most, the rest in the order they came.
    #[test]
    fn s01_8_the_queue_runs_two_at_a_time_in_order() {
        use std::sync::{Arc, Mutex};
        let running = Arc::new(Mutex::new((0, 0, Vec::new())));
        for i in 0..6 {
            let running = running.clone();
            super::queued(move || {
                {
                    let mut r = running.lock().unwrap();
                    r.0 += 1;
                    r.1 = r.1.max(r.0);
                    r.2.push(i);
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
                running.lock().unwrap().0 -= 1;
            });
        }
        super::wait_written(super::QUIT_WAIT);
        let (now, most, order) = running.lock().unwrap().clone();
        assert_eq!((now, order.len()), (0, 6), "{order:?}");
        assert!(most <= 2, "{most} at once");
        // (two workers: a pair may swap, never more)
        assert!(
            order.iter().enumerate().all(|(at, i)| at.abs_diff(*i) <= 1),
            "{order:?}"
        );
    }

    /// S01 speed: key to file on a 4K screen (release):
    /// `cargo test --release s01_perf -- --ignored --nocapture`.
    #[test]
    #[ignore = "a timing, run by hand"]
    fn s01_perf_a_4k_screen_to_a_file() {
        let dir = crate::shared::paths::test_dir("s01-perf");
        let mut cfg = crate::shared::config::Config::default();
        cfg.general.save_folder = dir.to_string_lossy().into_owned();
        let shot = crate::shared::picture::screenshot_like(3840, 2160, 1);
        for format in [
            crate::shared::config::Format::Png,
            crate::shared::config::Format::Jpeg,
        ] {
            let t = std::time::Instant::now();
            let crop = shot.clone();
            println!("PERF copy the pixels: {:?}", t.elapsed());
            let t = std::time::Instant::now();
            let bytes = crate::shared::picture::encode(&crop, format).unwrap();
            println!(
                "PERF encode {format:?} ({} KB): {:?}",
                bytes.len() / 1024,
                t.elapsed()
            );
            let t = std::time::Instant::now();
            super::write_new(&dir, "2026-01-01_00-00-00", "bin", &bytes).unwrap();
            println!("PERF write: {:?}", t.elapsed());
            cfg.snip.format = format;
            let t = std::time::Instant::now();
            super::screen(crop, &cfg).unwrap();
            println!("PERF save::screen whole: {:?}", t.elapsed());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_saves_in_one_second_keep_both_files() {
        let dir = std::env::temp_dir().join(format!("oc-save-twice-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        super::write_new(&dir, "2026-01-01_00-00-00", "png", b"first").unwrap();
        super::write_new(&dir, "2026-01-01_00-00-00", "png", b"second").unwrap();
        let read = |n: &str| std::fs::read(dir.join(n)).unwrap();
        assert_eq!(read("OpenCircle-2026-01-01_00-00-00.png"), b"first");
        assert_eq!(read("OpenCircle-2026-01-01_00-00-00-2.png"), b"second");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// L13: a write that fails part way (a full disk) leaves no cut-off picture, and no
    /// temp file; a good save leaves only the picture.
    #[test]
    fn a_failed_write_leaves_no_cut_off_file() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("oc-save-cut-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let failed = super::write_new_with(&dir, "2026-01-01_00-00-00", "png", |file| {
            file.write_all(b"half a picture")?;
            Err(std::io::Error::other("disk full"))
        });
        assert_eq!(failed.unwrap_err().to_string(), "disk full");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing left");
        super::write_new(&dir, "2026-01-01_00-00-00", "png", b"whole").unwrap();
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["OpenCircle-2026-01-01_00-00-00.png"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_long_folder_is_cut_to_its_tail_for_the_pill() {
        let long = std::path::Path::new("/home/someone/a/very/long/path/to/Pictures/OpenCircle");
        let short = super::short_path(long);
        assert_eq!(short.chars().count(), 36);
        assert!(short.starts_with('…') && short.ends_with("Pictures/OpenCircle"));
        assert_eq!(super::short_path(std::path::Path::new("/tmp/x")), "/tmp/x");
    }

    #[test]
    fn the_default_folder_is_pictures_opencircle() {
        if let Some(p) = super::default_folder() {
            assert!(p.ends_with("OpenCircle"));
            let own = dirs::picture_dir().or_else(|| dirs::home_dir().map(|h| h.join("Pictures")));
            assert_eq!(p.parent(), own.as_deref());
        }
    }

    #[test]
    fn save_scales_unless_the_original_size_is_asked_for() {
        use crate::shared::config::{Format, SnipConfig};
        let crop = || super::Crop {
            width: 3000,
            height: 1000,
            rgba: vec![9; 3000 * 1000 * 4],
        };
        let mut snip = SnipConfig::default();
        let (c, _) = super::export(crop(), &snip);
        assert_eq!((c.width, c.height), (3000, 1000), "full size by default");
        snip.max_edge = 1568;
        let (c, f) = super::export(crop(), &snip);
        assert_eq!((c.width, c.height, f), (1568, 523, Format::Png));
        snip.max_edge = 0; // F11: the one Picture size (Original) is Save's too
        snip.format = Format::Jpeg;
        let (c, f) = super::export(crop(), &snip);
        assert_eq!((c.width, c.height, f), (3000, 1000, Format::Jpeg));
    }

    #[test]
    fn timestamp_is_a_date_and_time() {
        let t = super::timestamp();
        let b = t.as_bytes();
        assert_eq!(b.len(), 19, "{t}");
        assert!(t.starts_with("20"), "{t}");
        for (i, c) in t.char_indices() {
            match i {
                4 | 7 | 13 | 16 => assert_eq!(c, '-', "{t}"),
                10 => assert_eq!(c, '_', "{t}"),
                _ => assert!(c.is_ascii_digit(), "{t}"),
            }
        }
    }
}
