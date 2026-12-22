//! The recording's files (R-04): the temp file while it is written, what a crash leaves, and
//! what Save does with it. A recording is too big for memory, so it is always a file:
//! `<app data>/recordings-tmp/rec-<time>.<ext>`, never in Pictures until the user saves it.
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

/// The folder temp recordings live in.
pub fn temp_dir() -> PathBuf {
    crate::shared::paths::app_data().join("recordings-tmp")
}

/// A new temp path for a recording `ext` ("mp4", "ogg", ...): the time in ms and a counter, and
/// never one that exists (a Discard still deleting the last recording can not meet this one).
pub fn new_temp(dir: &Path, ext: &str) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    loop {
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let ms = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let path = dir.join(format!("rec-{ms}-{n}.{ext}"));
        if !path.exists() && !marker(&path).exists() {
            return path;
        }
    }
}

/// The note beside `file` that says the user discarded it: if the worker deleting it is killed
/// (quit, crash), the next start deletes it instead of offering it.
fn marker(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_os_string();
    name.push(".discard");
    PathBuf::from(name)
}

/// Marks `file` as discarded (before anything slow runs).
pub fn mark_discarded(file: &Path) {
    let _ = std::fs::write(marker(file), b"");
}

/// The discard finished: the marker goes too.
pub fn unmark(file: &Path) {
    let _ = std::fs::remove_file(marker(file));
}

/// At start: every file the user discarded (a marker beside it) is deleted with its marker, and
/// an "offered" marker whose file is gone (saved, moved) is removed.
pub fn sweep_discarded(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let m = e.path();
        let file = m.with_extension(""); // `a.mp4.discard` -> `a.mp4`
        match m.extension().and_then(|x| x.to_str()) {
            Some("discard") => {
                let _ = std::fs::remove_file(&file);
                let _ = std::fs::remove_file(&m);
            }
            Some("offered" | "live" | "tried") if !file.exists() => {
                let _ = std::fs::remove_file(&m);
            }
            _ => {}
        }
    }
}

/// The `rec-*` files in `dir` that are not marked discarded (finished recordings and crash
/// leftovers alike; `crashed` tells them apart), oldest first, never deleted silently. (One with an "offered" marker was shown once already.)
pub fn leftovers(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("rec-")
                && !name.ends_with(".discard")
                && !name.ends_with(".offered")
                && !name.ends_with(".live")
                && !name.ends_with(".tried")
                && !marker(&e.path()).exists()
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    found.sort();
    found.into_iter().map(|(_, p)| p).collect()
}

/// The note beside `file` that counts the repairs begun: a kill may be nothing to do with the
/// file, so a second try; never more, or one that kills the app would at every start.
fn tried_marker(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_os_string();
    name.push(".tried");
    PathBuf::from(name)
}

fn tries(file: &Path) -> u8 {
    let note = std::fs::read_to_string(tried_marker(file));
    note.ok().and_then(|n| n.parse().ok()).unwrap_or(0)
}

pub fn mark_tried(file: &Path) -> io::Result<()> {
    std::fs::write(tried_marker(file), (tries(file) + 1).to_string())
}

/// The repair worked: the note goes.
pub fn unmark_tried(file: &Path) {
    let _ = std::fs::remove_file(tried_marker(file));
}

pub fn was_tried(file: &Path) -> bool {
    tries(file) >= 2
}

/// The note beside `file` that says its recording session is still open. The recorder writes
/// it when the session starts and removes it when the session ends (Stop, Quit, an update
/// restart). One still there at the next start means the app or PC died while recording: the
/// only kind of leftover that is offered. Files with no note (cleanly ended, or older than
/// this note) are never offered.
fn live_marker(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_os_string();
    name.push(".live");
    PathBuf::from(name)
}

pub fn mark_live(file: &Path) {
    let _ = std::fs::write(live_marker(file), b"");
}

/// The session ended cleanly: the file is a finished recording, not a crash leftover.
pub fn end_live(file: &Path) {
    let _ = std::fs::remove_file(live_marker(file));
}

/// True when `file` still has its session note and was not offered yet: a crash left it, or it
/// was set aside for the next start (a new recording began, or the app quit, with Recent off).
/// Either way the next start offers it once.
pub fn awaiting_offer(file: &Path) -> bool {
    live_marker(file).exists()
}

/// The note beside `file` that says it was already offered on the thumbnail once.
fn offered_marker(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_os_string();
    name.push(".offered");
    PathBuf::from(name)
}

pub fn mark_offered(file: &Path) {
    let _ = std::fs::write(offered_marker(file), b"");
}

/// The user acted on `file` (played, copied, opened elsewhere): the next start settles it
/// quietly instead of offering it again. Only temp recordings (`rec-*`) get the note: a saved
/// file in the user's folder never gets a marker beside it.
pub fn mark_seen(file: &Path) {
    if file
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with("rec-"))
    {
        mark_offered(file);
    }
}

pub fn was_offered(file: &Path) -> bool {
    offered_marker(file).exists()
}

pub fn unmark_offered(file: &Path) {
    let _ = std::fs::remove_file(offered_marker(file));
}

/// `name` in `dir`, or `name-2`, `name-3` ... (the pictures' rule) when taken: nothing is overwritten.
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map_or(name.into(), |s| s.to_string_lossy());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()));
    (2..)
        .map(|n| {
            let (n, ext) = (
                crate::features::circle::suffix(n),
                ext.as_deref().unwrap_or(""),
            );
            dir.join(format!("{stem}{n}{ext}"))
        })
        .find(|p| !p.exists())
        .expect("a free name")
}

/// Moves `from` into `dir` under a free name: a rename on one volume, else a copy then the
/// original goes. The saved path.
pub fn save(from: &Path, dir: &Path) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = from
        .file_name()
        .ok_or_else(|| io::Error::other("no file name"))?
        .to_string_lossy();
    save_as(from, &free_name(dir, &name))
}

/// Moves `from` to exactly `to` (a free path): a rename, else (another volume) a copy beside the
/// target under a `.part` name, flushed to disk, renamed into place; only then the original goes.
/// A failure removes the partial copy and leaves the original untouched.
pub fn save_as(from: &Path, to: &Path) -> io::Result<PathBuf> {
    save_as_cancellable(from, to, &AtomicBool::new(false))
}

/// `save_as`, but a copy across drives stops when `cancel` is set (the app is quitting): the
/// partial `.part` copy is deleted, the original stays, and the answer is an error.
pub fn save_as_cancellable(from: &Path, to: &Path, cancel: &AtomicBool) -> io::Result<PathBuf> {
    move_with(from, to, &|a, b| std::fs::rename(a, b), cancel)
}

/// `io::copy` in 4 MiB steps, looking at `cancel` between them.
fn copy_until(
    src: &mut impl io::Read,
    dst: &mut impl io::Write,
    cancel: &AtomicBool,
) -> io::Result<()> {
    let mut buf = vec![0u8; 4 << 20];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        match src.read(&mut buf)? {
            0 => return Ok(()),
            n => dst.write_all(&buf[..n])?,
        }
    }
}

fn move_with(
    from: &Path,
    to: &Path,
    rename: &dyn Fn(&Path, &Path) -> io::Result<()>,
    cancel: &AtomicBool,
) -> io::Result<PathBuf> {
    if rename(from, to).is_ok() {
        return Ok(to.to_path_buf());
    }
    let mut name = to.as_os_str().to_os_string();
    name.push(".part");
    let part = PathBuf::from(name);
    let copied = (|| {
        let mut src = std::fs::File::open(from)?;
        let mut dst = std::fs::File::create(&part)?;
        copy_until(&mut src, &mut dst, cancel)?;
        dst.sync_all()?; // on the disk before the original can go
        rename(&part, to)
    })();
    match copied {
        Ok(()) => {
            if let Err(e) = std::fs::remove_file(from) {
                crate::log!("[opencircle] recording: the copy is saved, the original stays: {e}");
            }
            Ok(to.to_path_buf())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

/// How old an empty file must be before the start-up sweep takes it: a recording waiting at the
/// screen-share dialog is 0 bytes too (and another process may share the folder).
const EMPTY_GRACE: std::time::Duration = std::time::Duration::from_secs(600);

/// At start: a leftover of 0 bytes (a recording that never got a frame, a cancelled screen-share
/// dialog) that is older than `EMPTY_GRACE` holds nothing: deleted (logged) instead of offered
/// as a "0:00" chip. Anything with content, however small, is kept.
pub fn sweep_empty(dir: &Path) {
    for f in leftovers(dir) {
        let old_empty = |m: std::fs::Metadata| {
            m.len() == 0
                && m.modified()
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age >= EMPTY_GRACE)
        };
        if std::fs::metadata(&f).is_ok_and(old_empty) {
            crate::log!(
                "[opencircle] empty recording left over: deleting {}",
                f.display()
            );
            let _ = std::fs::remove_file(&f);
            unmark_offered(&f);
            end_live(&f);
        }
    }
}

/// With Recent off nothing moves out of the temp folder: it keeps at most `keep` leftovers, the
/// newest; the oldest beyond that are deleted (logged). One that was never offered (it still has
/// its `.live` note and no `.offered` one) is never deleted: the user has not seen it yet.
pub fn cap_leftovers(dir: &Path, keep: usize) {
    // (a file with nothing in it is not one of them: the sweep owns it, and it may be a
    // recording still waiting at a desktop's dialog)
    let all: Vec<PathBuf> = (leftovers(dir).into_iter())
        .filter(|f| std::fs::metadata(f).is_ok_and(|m| m.len() > 0))
        .filter(|f| !awaiting_offer(f) || was_offered(f))
        .collect();
    for old in &all[..all.len().saturating_sub(keep)] {
        crate::log!(
            "[opencircle] too many recordings left over: deleting {}",
            old.display()
        );
        let _ = std::fs::remove_file(old);
        unmark_offered(old);
        end_live(old);
    }
}

/// Sets `file`'s modified time to now (best effort).
pub fn touch(file: &Path) {
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(file) {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// Default OS folder for saved recordings by kind (`paths::recordings_folder`, which Settings shows too).
pub fn default_folder(audio_only: bool) -> Option<PathBuf> {
    crate::shared::paths::recordings_folder(audio_only)
}

/// Resolved recording save folder from config (custom folder if set, else default_folder).
pub fn save_folder(
    audio_only: bool,
    cfg: &crate::shared::config::RecordingConfig,
) -> Option<PathBuf> {
    let custom = match audio_only {
        true => cfg.audio_folder.trim(),
        false => cfg.video_folder.trim(),
    };
    if !custom.is_empty() {
        return Some(PathBuf::from(custom));
    }
    default_folder(audio_only)
}

#[cfg(test)]
mod tests {
    /// P-07 C: an empty leftover is deleted at start, one with any content stays.
    #[test]
    fn p07_c_empty_leftovers_are_deleted_not_offered() {
        let dir = crate::shared::paths::test_dir("rec-empty-sweep");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("rec-0.mp4"), b"").unwrap();
        std::fs::write(dir.join("rec-1.mp4"), b"x").unwrap();
        std::fs::write(dir.join("rec-2.mp4"), b"").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        for n in ["rec-0.mp4", "rec-1.mp4"] {
            let f = std::fs::OpenOptions::new()
                .write(true)
                .open(dir.join(n))
                .unwrap();
            f.set_modified(old).unwrap();
        }
        super::sweep_empty(&dir);
        assert!(!dir.join("rec-0.mp4").exists(), "old and empty");
        assert!(dir.join("rec-1.mp4").exists(), "has content");
        assert!(
            dir.join("rec-2.mp4").exists(),
            "empty but just made: a recording may wait"
        );
    }

    /// P-08: a file with nothing in it is not a leftover for the cap: it neither counts toward
    /// the ones kept nor pushes a real one out.
    #[test]
    fn p08_the_cap_ignores_empty_files() {
        let d = crate::shared::paths::test_dir("rec-cap-empty");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for (n, body) in [
            ("rec-1.mp4", "a"),
            ("rec-2.mp4", "b"),
            ("rec-3.mp4", ""),
            ("rec-4.mp4", ""),
        ] {
            std::fs::write(d.join(n), body).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        super::cap_leftovers(&d, 2);
        assert!(d.join("rec-1.mp4").exists() && d.join("rec-2.mp4").exists());
        assert!(d.join("rec-3.mp4").exists() && d.join("rec-4.mp4").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = crate::shared::paths::test_dir(tag);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    static NEW_TEMP_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// R04-40: temp names are unique even within one millisecond, and never one that exists.
    #[test]
    fn r04_40_temp_names_never_meet() {
        let _guard = NEW_TEMP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = dir("rec-names");
        let first = new_temp(&d, "webm");
        std::fs::write(&first, b"x").unwrap();
        let names: std::collections::HashSet<_> = (0..500).map(|_| new_temp(&d, "webm")).collect();
        assert_eq!(names.len(), 500, "no name twice");
        assert!(!names.contains(&first));
        assert_eq!(first.extension().unwrap(), "webm");
    }

    /// R04-57: a discarded file (marker) is swept at the next start, never offered; an offered
    /// leftover's marker is not a recording, and goes when its file does.
    #[test]
    fn r04_57_discarded_files_are_swept_and_stale_offered_markers_go() {
        let d = dir("rec-sweep");
        let (gone, left, shown) = (
            d.join("rec-1.mp4"),
            d.join("rec-2.mp4"),
            d.join("rec-3.mp4"),
        );
        for f in [&gone, &left, &shown] {
            std::fs::write(f, b"x").unwrap();
        }
        mark_discarded(&gone);
        assert!(
            !leftovers(&d).contains(&gone),
            "a discarded file is not a leftover"
        );
        sweep_discarded(&d);
        assert!(
            !gone.exists() && !marker(&gone).exists(),
            "swept with its marker"
        );
        assert!(left.exists() && shown.exists(), "nothing else is touched");
        mark_offered(&shown);
        assert!(was_offered(&shown));
        let found = leftovers(&d);
        assert_eq!(found.len(), 2, "the markers are not recordings to offer");
        std::fs::remove_file(&shown).unwrap();
        sweep_discarded(&d); // its file is gone: the marker goes
        assert!(!was_offered(&shown), "no marker without its file");
        unmark(&gone);
    }

    /// R04-41: a crash's leftovers are found (only `rec-*`), oldest first, and nothing is deleted.
    #[test]
    fn r04_41_leftovers_are_found_and_kept() {
        let d = dir("rec-left");
        std::fs::write(d.join("rec-1.mp4"), b"a").unwrap();
        std::fs::write(d.join("other.txt"), b"b").unwrap();
        let found = leftovers(&d);
        assert_eq!(found, vec![d.join("rec-1.mp4")]);
        assert!(d.join("rec-1.mp4").exists() && d.join("other.txt").exists());
        assert!(leftovers(&d.join("missing")).is_empty());
    }

    /// R04-42: Save moves the file (the temp one is gone), never overwrites a file of that name.
    #[test]
    fn r04_42_save_moves_and_never_overwrites() {
        let d = dir("rec-save");
        let out = d.join("Videos");
        for i in 0..2 {
            let tmp = d.join("rec-9.mp4");
            std::fs::write(&tmp, format!("take {i}")).unwrap();
            let saved = save(&tmp, &out).unwrap();
            assert!(!tmp.exists(), "moved");
            assert_eq!(std::fs::read_to_string(saved).unwrap(), format!("take {i}"));
        }
        assert!(out.join("rec-9.mp4").exists() && out.join("rec-9-2.mp4").exists());
    }

    /// R04-43: across drives the file is copied beside the target, flushed, renamed; the
    /// original goes only after that; a failure leaves the original and no partial copy.
    #[test]
    fn r04_43_a_move_across_drives_never_loses_the_original() {
        let d = dir("rec-cross");
        let (from, to) = (d.join("rec-5.mp4"), d.join("saved.mp4"));
        let no_same_drive = |a: &Path, b: &Path| match a == from {
            true => Err(io::Error::other("cross-device")),
            false => std::fs::rename(a, b),
        };
        std::fs::write(&from, b"film").unwrap();
        assert_eq!(
            move_with(&from, &to, &no_same_drive, &AtomicBool::new(false)).unwrap(),
            to
        );
        assert_eq!(std::fs::read(&to).unwrap(), b"film");
        assert!(
            !from.exists(),
            "the original goes after the copy is in place"
        );
        assert!(!d.join("saved.mp4.part").exists());
        // the last step fails: the original stays, the partial copy is removed
        let (from2, to2) = (d.join("rec-6.mp4"), d.join("saved2.mp4"));
        std::fs::write(&from2, b"film2").unwrap();
        let never = |_: &Path, _: &Path| Err(io::Error::other("no"));
        assert!(move_with(&from2, &to2, &never, &AtomicBool::new(false)).is_err());
        assert!(from2.exists() && !to2.exists());
        assert!(!d.join("saved2.mp4.part").exists(), "no partial file left");
        // the copy itself fails (no folder): the original stays
        let gone = d.join("missing").join("x.mp4");
        assert!(move_with(&from2, &gone, &never, &AtomicBool::new(false)).is_err());
        assert_eq!(std::fs::read(&from2).unwrap(), b"film2");
    }

    /// A copy across drives that is cancelled (the app quits) deletes its `.part` copy and
    /// leaves the original.
    #[test]
    fn a_cancelled_copy_leaves_no_part_file() {
        let d = dir("rec-cancel");
        let (from, to) = (d.join("rec-7.mp4"), d.join("saved.mp4"));
        std::fs::write(&from, b"film").unwrap();
        let cross = |a: &Path, b: &Path| match a == from {
            true => Err(io::Error::other("cross-device")),
            false => std::fs::rename(a, b),
        };
        let stop = AtomicBool::new(true);
        let e = move_with(&from, &to, &cross, &stop).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Interrupted);
        assert!(from.exists() && !to.exists());
        assert!(!d.join("saved.mp4.part").exists(), "no partial file left");
    }

    #[test]
    fn save_folder_prefers_custom_and_falls_back_to_default_when_blank() {
        let mut cfg = crate::shared::config::RecordingConfig::default();
        for audio_only in [false, true] {
            assert_eq!(save_folder(audio_only, &cfg), default_folder(audio_only));
        }
        cfg.video_folder = "   ".into();
        cfg.audio_folder = "\t\n".into();
        for audio_only in [false, true] {
            assert_eq!(save_folder(audio_only, &cfg), default_folder(audio_only));
        }
        cfg.video_folder = "/custom/video".into();
        cfg.audio_folder = "/custom/audio".into();
        assert_eq!(
            save_folder(false, &cfg),
            Some(PathBuf::from("/custom/video"))
        );
        assert_eq!(
            save_folder(true, &cfg),
            Some(PathBuf::from("/custom/audio"))
        );
    }

    #[test]
    fn unmark_removes_the_discard_marker() {
        let d = dir("rec-unmark");
        let f = d.join("rec-1.mp4");
        std::fs::write(&f, b"x").unwrap();
        mark_discarded(&f);
        assert!(marker(&f).exists());
        unmark(&f);
        assert!(
            !marker(&f).exists(),
            "unmark must delete the discard marker"
        );
    }

    #[test]
    fn new_temp_skips_an_existing_file_without_a_discard_marker() {
        let _guard = NEW_TEMP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = dir("rec-collide");
        let mut collided = false;
        for _ in 0..5 {
            let probe = new_temp(&d, "mp4");
            let stem = probe.file_stem().unwrap().to_str().unwrap();
            let mut parts = stem.split('-');
            let _ = parts.next();
            let ms: u128 = parts.next().unwrap().parse().unwrap();
            let n: u32 = parts.next().unwrap().parse().unwrap();
            let target_n = n.wrapping_add(1);
            for dt in 0..=100u128 {
                let p = d.join(format!("rec-{}-{target_n}.mp4", ms + dt));
                let _ = std::fs::write(&p, b"taken");
            }
            let next = new_temp(&d, "mp4");
            assert!(!next.exists(), "new_temp must not return an existing file");
            assert!(!marker(&next).exists());
            let next_n: u32 = next
                .file_stem()
                .unwrap()
                .to_str()
                .unwrap()
                .rsplit('-')
                .next()
                .unwrap()
                .parse()
                .unwrap();
            if next_n > target_n {
                collided = true;
                break;
            }
        }
        assert!(collided, "expected new_temp to skip pre-created file");
    }
}
