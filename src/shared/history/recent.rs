//! Recent captures (snip): the newest `HISTORY` PNGs, only with `snip.history` on and
//! only in the user's data dir (`paths::recent`). Off = nothing on disk: the next
//! read deletes what an earlier "on" left.

use std::path::{Path, PathBuf};

use iced::widget::image;

use crate::shared::picture::Crop;

/// The strip's thumbnails by file (a kept capture never changes: its name is its time stamp),
/// so a strip opens without decoding a PNG after the first time; `keep` fills it for a new one.
static THUMBS: std::sync::Mutex<Vec<(PathBuf, image::Handle)>> = std::sync::Mutex::new(Vec::new());

/// Tests: the files `thumb` had to decode.
#[cfg(test)]
static DECODED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// Serializes tests that touch the shared `THUMBS` cache.
#[cfg(test)]
static CACHE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
pub(super) fn cache_lock() -> std::sync::MutexGuard<'static, ()> {
    CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn thumbs() -> std::sync::MutexGuard<'static, Vec<(PathBuf, image::Handle)>> {
    THUMBS.lock().unwrap_or_else(|e| e.into_inner())
}

fn small(crop: &Crop) -> Option<image::Handle> {
    let small = crate::shared::picture::thumbnail_long_edge(crop, 96)?;
    Some(image::Handle::from_rgba(
        small.width,
        small.height,
        small.rgba,
    ))
}

/// Caches `handle` for `path` under one lock: an entry for the path is replaced (never two), a
/// path pruned meanwhile is not added, and at most `2 * HISTORY` stay (the oldest cached go).
fn cache(path: &Path, handle: image::Handle) {
    let mut t = thumbs();
    t.retain(|(p, _)| p != path);
    if path.exists() {
        t.push((path.to_path_buf(), handle));
    }
    let extra = t.len().saturating_sub(2 * HISTORY);
    t.drain(..extra);
}

/// `path`'s thumbnail: the cached one, else decoded and cached (a worker thread).
fn thumb(path: &Path) -> Option<image::Handle> {
    if let Some((_, h)) = thumbs().iter().find(|(p, _)| p == path) {
        return Some(h.clone());
    }
    #[cfg(test)]
    DECODED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(path.to_path_buf());
    let frame = crate::shared::platform::capture::from_png(path.as_os_str()).ok()?;
    let crop = Crop {
        width: frame.width,
        height: frame.height,
        rgba: frame.rgba,
    };
    let handle = small(&crop)?;
    cache(path, handle.clone());
    Some(handle)
}

/// Captures kept on disk, and shown in the strip.
pub(crate) const HISTORY: usize = 20;
const STRIP: usize = 8;

/// `<user data dir>/opencircle/recent` (Windows: %LOCALAPPDATA%).
pub fn dir() -> Option<PathBuf> {
    crate::shared::paths::recent()
}

/// Keeps `crop` in Recent (on a thread) if the user turned history on.
pub fn remember(crop: &Crop) {
    if !crate::shared::config::current().snip.history {
        return;
    }
    let (Some(dir), crop) = (dir(), crop.clone()) else {
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("recent".into())
        .spawn(move || {
            if let Err(e) = keep(&dir, &crop, HISTORY) {
                crate::log!("[opencircle] recent capture not kept: {e}");
            }
        });
    if let Err(e) = spawned {
        crate::log!("[opencircle] recent capture not kept: {e}");
    }
}

/// Writes `crop` into `dir` as the newest PNG, then drops all but the newest `limit`.
pub(super) fn keep(dir: &Path, crop: &Crop, limit: usize) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    // Fixed-width names sort by time. Always after the newest kept one: a stamp freed
    // by pruning must not be reused (it would sort as the oldest).
    let newest = list(dir)
        .first()
        .and_then(|p| p.file_stem()?.to_str()?.parse::<u128>().ok());
    let stamp = newest.map_or(now, |n| now.max(n + 1));
    let path = dir.join(format!("{stamp:016}.png"));
    crate::shared::picture::write_png(&path, crop.width, crop.height, &crop.rgba)?;
    // (the strip's next opening finds its thumbnail ready)
    if let Some(h) = small(crop) {
        cache(&path, h);
    }
    for old in list(dir).into_iter().skip(limit) {
        thumbs().retain(|(p, _)| *p != old);
        let _ = std::fs::remove_file(old);
    }
    // the same pass keeps the recordings (`<dir>/recordings`) to the same count
    prune_recordings(&recordings_in(dir), limit);
    Ok(path)
}

/// Where recordings that nobody saved wait in Recent: `<recent>/recordings`.
pub fn recordings_dir() -> Option<PathBuf> {
    dir().map(|d| recordings_in(&d))
}

pub(super) fn recordings_in(dir: &Path) -> PathBuf {
    dir.join("recordings")
}

/// Keeps the newest `limit` files of `dir` (by their time, then name), oldest first out: the same
/// rule as the captures, so recordings never grow without a bound.
pub fn prune_recordings(dir: &Path, limit: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    files.reverse(); // newest first
    for (_, old) in files.into_iter().skip(limit) {
        let _ = std::fs::remove_file(old);
    }
}

/// How many recordings wait in the Recent folder `dir`.
pub fn count_recordings(dir: &Path) -> usize {
    std::fs::read_dir(recordings_in(dir))
        .map_or(0, |d| d.flatten().filter(|e| e.path().is_file()).count())
}

/// Recent is on and recordings wait in it (the Studio's "Show recordings" row).
pub fn has_recordings() -> bool {
    crate::shared::config::current().snip.history
        && recordings_dir()
            .and_then(|d| std::fs::read_dir(d).ok())
            .is_some_and(|mut d| d.any(|e| e.is_ok_and(|e| e.path().is_file())))
}

/// The kept captures, newest first.
pub(crate) fn list(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = (entries.flatten())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "png"))
        .collect();
    out.sort();
    out.reverse();
    out
}

/// Blocking: the Recent strip (newest `STRIP`, as thumbnails). With history off,
/// whatever an earlier "on" left is deleted instead (the pictures and the thumbnail cache; the
/// unsaved recordings in `recordings` stay, owner 2026-12-13): off = no pictures on disk.
pub fn load() -> Vec<(PathBuf, image::Handle)> {
    let Some(dir) = dir() else {
        return Vec::new();
    };
    if !crate::shared::config::current().snip.history {
        clear_dir(&dir);
        return Vec::new();
    }
    load_from(&dir)
}

/// The newest `STRIP` captures of `dir` as thumbnails: cached ones as they are, the others
/// decoded on all cores.
fn load_from(dir: &Path) -> Vec<(PathBuf, image::Handle)> {
    let paths: Vec<PathBuf> = list(dir).into_iter().take(STRIP).collect();
    crate::shared::picture::par_filter_map(&paths, |p| Some((p.clone(), thumb(p)?)))
}

/// Blocking: a recent capture, full size.
pub fn open(path: &Path) -> Result<Crop, String> {
    let frame = crate::shared::platform::capture::from_png(path.as_os_str())?;
    Ok(Crop {
        width: frame.width,
        height: frame.height,
        rgba: frame.rgba,
    })
}

/// The Clear button: every kept capture goes.
pub fn clear() {
    if let Some(dir) = dir() {
        clear_dir(&dir);
    }
}

/// The folder beside `dir` where the recordings of the History page's Clear wait for its Undo,
/// each Clear in a folder of its own (a second Clear never touches the first one's).
pub(super) fn held_in(dir: &Path) -> PathBuf {
    dir.with_file_name("recent-cleared")
}

/// Moves every file of `from` into `to` (made if needed); `from` goes when it is empty. A name
/// already there is kept as it is (a recording is never written over). How many moved.
pub(super) fn move_files(from: &Path, to: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(from) else {
        return 0;
    };
    let _ = std::fs::create_dir_all(to);
    let mut moved = 0;
    for e in entries.flatten() {
        let target = to.join(e.file_name());
        if !target.exists() && std::fs::rename(e.path(), &target).is_ok() {
            moved += 1;
        }
    }
    let _ = std::fs::remove_dir(from);
    moved
}

/// The History page's own Clear (it counts the waiting recordings and asks first): they are
/// moved aside, not deleted, until its Undo pill is over (`Aside`).
pub(super) fn set_recordings_aside(dir: &Path) -> Option<super::Aside> {
    static CLEARS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let n = CLEARS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let held = held_in(dir).join(format!("{nanos}-{}-{n}", std::process::id()));
    let count = move_files(&recordings_in(dir), &held);
    (count > 0).then(|| super::Aside {
        recordings: recordings_in(dir),
        held,
        count,
    })
}

/// Pictures and the thumbnail cache go; `recordings` (unsaved recordings, owner 2026-12-13)
/// never does: only an explicit recordings clear with an Undo removes those.
pub(super) fn clear_dir(dir: &Path) {
    thumbs().retain(|(p, _)| !p.starts_with(dir));
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let keep = recordings_in(dir);
    for e in entries.flatten() {
        let p = e.path();
        if p == keep {
            continue;
        }
        let gone = match p.is_dir() {
            true => std::fs::remove_dir_all(&p),
            false => std::fs::remove_file(&p),
        };
        if let Err(e) = gone {
            crate::log!("[opencircle] recent captures not cleared: {e}");
        }
    }
    let _ = std::fs::remove_dir(dir); // (only when nothing is left in it)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_keeps_the_newest_twenty_and_clears() {
        let _cache = cache_lock();
        let dir = std::env::temp_dir().join(format!("oc-recent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let shot = |v: u8| Crop {
            width: 2,
            height: 2,
            rgba: vec![v; 16],
        };
        let mut kept = Vec::new();
        for i in 0..23 {
            kept.push(keep(&dir, &shot(i), HISTORY).unwrap());
        }
        let now = list(&dir);
        assert_eq!(now.len(), HISTORY);
        // Newest first; the three oldest were dropped.
        assert_eq!(now[0], kept[22]);
        assert_eq!(now[HISTORY - 1], kept[3]);
        assert!(!kept[2].exists());
        assert_eq!(open(&now[0]).unwrap().rgba, vec![22; 16]);
        clear_dir(&dir);
        assert!(!dir.exists() && list(&dir).is_empty());
    }

    /// R04-64: the recordings folder is pruned in the pictures' own pass (same count, oldest
    /// out first), and a clear takes it too.
    #[test]
    fn r04_64_recordings_are_pruned_with_the_pictures() {
        let _cache = cache_lock();
        let dir = std::env::temp_dir().join(format!("oc-recent-rec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rec = recordings_in(&dir);
        std::fs::create_dir_all(&rec).unwrap();
        for n in 0..6 {
            std::fs::write(rec.join(format!("rec-{n}.mp4")), b"x").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let shot = Crop {
            width: 1,
            height: 1,
            rgba: vec![1; 4],
        };
        keep(&dir, &shot, 4).unwrap(); // a picture is kept: the same pass prunes the recordings
        let left: Vec<_> = std::fs::read_dir(&rec).unwrap().flatten().collect();
        assert_eq!(left.len(), 4, "newest 4 stay");
        assert!(!rec.join("rec-0.mp4").exists() && rec.join("rec-5.mp4").exists());
        assert!(
            list(&dir).len() == 1,
            "the recordings folder is not a picture"
        );
        clear_dir(&dir);
        assert!(
            rec.exists(),
            "Clear never takes the unsaved recordings (H-02)"
        );
    }

    #[test]
    fn rapid_captures_with_pruning_stay_newest_first() {
        let _cache = cache_lock();
        let dir = std::env::temp_dir().join(format!("oc-recent-burst-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let shot = |v: u8| Crop {
            width: 1,
            height: 1,
            rgba: vec![v; 4],
        };
        // Many captures within a few ms: pruned stamps must never be reused.
        let kept: Vec<_> = (0..40).map(|i| keep(&dir, &shot(i), 3).unwrap()).collect();
        assert_eq!(
            list(&dir),
            vec![kept[39].clone(), kept[38].clone(), kept[37].clone()]
        );
        clear_dir(&dir);
    }

    #[test]
    fn recent_is_off_by_default_and_never_written_then() {
        let _cache = cache_lock();
        assert!(!crate::shared::config::Config::default().snip.history);
        // Off: `remember` writes nothing (the running config has the default).
        let before = dir().map(|d| list(&d).len());
        remember(&Crop {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        });
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(dir().map(|d| list(&d).len()), before);
    }

    #[test]
    fn thumbnail_cache_caps_at_twice_history_and_matches_exact_path() {
        let _cache = cache_lock();
        let dir = crate::shared::paths::test_dir("recent-cache-cap");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let shot = |v: u8| Crop {
            width: 2,
            height: 2,
            rgba: vec![v; 16],
        };
        thumbs().clear();
        let h = small(&shot(1)).unwrap();
        let cap = 2 * HISTORY;
        let mut files = Vec::new();
        for i in 0..(cap + 4) {
            let f = dir.join(format!("{i:016}.png"));
            std::fs::write(&f, b"x").unwrap();
            cache(&f, h.clone());
            files.push(f);
        }
        assert_eq!(thumbs().len(), cap);
        assert!(!thumbs().iter().any(|(q, _)| q == &files[0]));
        assert!(thumbs().iter().any(|(q, _)| q == files.last().unwrap()));
        clear_dir(&dir);

        // thumb() must decode an uncached path instead of returning another cached entry.
        let a = keep(&dir, &shot(10), HISTORY).unwrap();
        let b = keep(&dir, &shot(20), HISTORY).unwrap();
        thumbs().retain(|(q, _)| q != &b);
        let before = DECODED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|q| *q == &b)
            .count();
        assert!(thumb(&b).is_some());
        let after = DECODED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|q| *q == &b)
            .count();
        assert_eq!(
            after,
            before + 1,
            "uncached path must be decoded instead of matching {a:?}"
        );
        clear_dir(&dir);
    }

    #[test]
    fn pruning_evicts_only_the_dropped_capture_from_thumbnail_cache() {
        let _cache = cache_lock();
        let dir = crate::shared::paths::test_dir("recent-prune-cache");
        let _ = std::fs::remove_dir_all(&dir);
        thumbs().clear();
        let shot = |v: u8| Crop {
            width: 2,
            height: 2,
            rgba: vec![v; 16],
        };
        let p0 = keep(&dir, &shot(1), 2).unwrap();
        let p1 = keep(&dir, &shot(2), 2).unwrap();
        let p2 = keep(&dir, &shot(3), 2).unwrap();
        let t = thumbs();
        assert_eq!(t.len(), 2);
        assert!(!t.iter().any(|(q, _)| q == &p0), "pruned capture evicted");
        assert!(t.iter().any(|(q, _)| q == &p1), "kept capture stays cached");
        assert!(
            t.iter().any(|(q, _)| q == &p2),
            "newest capture stays cached"
        );
        drop(t);
        clear_dir(&dir);
    }

    #[test]
    fn recordings_dir_sits_under_recent_dir_and_history_off_reports_no_recordings() {
        let d = dir().expect("recent dir");
        assert!(!d.as_os_str().is_empty());
        let rec = recordings_dir().expect("recordings dir");
        assert_eq!(rec.parent(), Some(d.as_path()));
        assert_eq!(rec.file_name().and_then(|n| n.to_str()), Some("recordings"));

        let mut off = crate::shared::config::Config::default();
        off.snip.history = false;
        assert!(!crate::shared::config::with_test_config(
            off,
            has_recordings
        ));
    }
}

#[cfg(test)]
mod p2_tests {
    use super::*;

    fn shot(v: u8) -> Crop {
        Crop {
            width: 300,
            height: 200,
            rgba: vec![v; 300 * 200 * 4],
        }
    }

    fn decoded_in(dir: &Path) -> usize {
        let d = DECODED.lock().unwrap_or_else(|e| e.into_inner());
        d.iter().filter(|p| p.starts_with(dir)).count()
    }

    /// P2 review: caching a path twice keeps one entry; a vanished path is not cached; the
    /// cache stays bounded.
    #[test]
    fn p2_6_the_thumbnail_cache_has_one_entry_per_path_and_is_bounded() {
        let _cache = cache_lock();
        let dir = std::env::temp_dir().join(format!("oc-recent-p2c-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = keep(&dir, &shot(1), HISTORY).unwrap();
        let h = small(&shot(1)).unwrap();
        cache(&path, h.clone());
        cache(&path, h.clone());
        let n = |p: &Path| thumbs().iter().filter(|(q, _)| q == p).count();
        assert_eq!(n(&path), 1);
        let gone = dir.join("0000000000000001.png");
        cache(&gone, h);
        assert_eq!(n(&gone), 0, "a path that is not on disk is not cached");
        clear_dir(&dir);
    }

    /// P2 item 6: a strip opens from cached thumbnails (none decoded) once it has seen the files;
    /// a new capture's thumbnail is ready when it is kept; a cold start decodes each file once.
    #[test]
    fn p2_6_the_strip_decodes_each_capture_once_and_scaled() {
        let _cache = cache_lock();
        let dir = std::env::temp_dir().join(format!("oc-recent-p2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for i in 0..3 {
            keep(&dir, &shot(10 + i), HISTORY).unwrap();
        }
        let warm = load_from(&dir);
        assert_eq!(warm.len(), 3);
        assert_eq!(decoded_in(&dir), 0, "kept captures need no decode");
        // a cold start (nothing cached): one decode per file, then none
        thumbs().retain(|(p, _)| !p.starts_with(&dir));
        let cold = load_from(&dir);
        assert_eq!(decoded_in(&dir), 3);
        let again = load_from(&dir);
        assert_eq!(decoded_in(&dir), 3, "the second opening decodes nothing");
        assert_eq!(cold.len(), again.len());
        let order =
            |v: &[(PathBuf, image::Handle)]| v.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>();
        assert_eq!(order(&cold), list(&dir), "newest first");
        clear_dir(&dir);
        assert!(thumbs().iter().all(|(p, _)| !p.starts_with(&dir)));
    }

    #[test]
    fn p2_6_a_thumbnail_is_at_most_96_px_and_keeps_the_colour() {
        let t = crate::shared::picture::thumbnail_long_edge(&shot(77), 96).unwrap();
        assert_eq!((t.width, t.height), (96, 64));
        assert!(t.rgba.iter().all(|&b| b == 77));
    }
}

/// Timings on real-size input (release): `cargo test --release p2_perf -- --ignored --nocapture`.
#[cfg(test)]
mod p2_perf {
    use super::*;

    #[test]
    #[ignore = "timing run"]
    fn p2_perf_recent_strip_and_steps() {
        let dir = std::env::temp_dir().join(format!("oc-recent-perf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut steps = Vec::new();
        for i in 0..10u32 {
            let crop = crate::shared::picture::screenshot_like(2880, 1800, i);
            let png = crate::shared::picture::encode_png(2880, 1800, &crop.rgba).unwrap();
            if i < 8 {
                std::fs::write(dir.join(format!("{:016}.png", i + 1)), &png).unwrap();
            }
            steps.push(std::sync::Arc::new(
                crate::features::snip::screens::steps::Step::new(&crop).unwrap(),
            ));
        }
        let t = std::time::Instant::now();
        let mut old = 0;
        for p in list(&dir) {
            let f = crate::shared::platform::capture::from_png(p.as_os_str()).unwrap();
            let c = Crop {
                width: f.width,
                height: f.height,
                rgba: f.rgba,
            };
            old += crate::shared::picture::fit_long_edge(c, 96).width;
        }
        println!(
            "PERF recent strip OLD (8 x decode + CatmullRom, 1 core): {:?} ({old})",
            t.elapsed()
        );
        let t = std::time::Instant::now();
        let cold = load_from(&dir);
        println!(
            "PERF recent strip cold (parallel decode + box thumbnail): {:?} ({})",
            t.elapsed(),
            cold.len()
        );
        let t = std::time::Instant::now();
        let warm = load_from(&dir);
        println!(
            "PERF recent strip warm (cache): {:?} ({})",
            t.elapsed(),
            warm.len()
        );
        let t = std::time::Instant::now();
        let seq: Vec<_> = steps.iter().filter_map(|s| s.crop()).collect();
        println!(
            "PERF steps decode OLD (10 steps, 1 core): {:?} ({})",
            t.elapsed(),
            seq.len()
        );
        let t = std::time::Instant::now();
        let par = crate::features::snip::screens::steps::decode_all(&steps);
        println!(
            "PERF steps decode all cores: {:?} ({})",
            t.elapsed(),
            par.len()
        );
        let t = std::time::Instant::now();
        let img = crate::features::snip::screens::steps::stack_numbered(&par, [[0; 4]; 3], false)
            .unwrap();
        println!(
            "PERF steps stack_numbered: {:?} ({}x{})",
            t.elapsed(),
            img.width,
            img.height
        );
        // pins / recovery: what the UI thread no longer does
        let crop = crate::shared::picture::screenshot_like(2880, 1800, 3);
        let t = std::time::Instant::now();
        let copy = crop.rgba.to_vec();
        println!(
            "PERF pin pixel copy (was on the UI thread): {:?} ({} B)",
            t.elapsed(),
            copy.len()
        );
        let t = std::time::Instant::now();
        let png = crate::shared::picture::encode_png(2880, 1800, &crop.rgba).unwrap();
        println!(
            "PERF PNG encode default (pin Save/drag-out, was on the UI thread): {:?} ({} B)",
            t.elapsed(),
            png.len()
        );
        let t = std::time::Instant::now();
        let fast =
            crate::shared::picture::encode_png_with(2880, 1800, &crop.rgba, png::Compression::Fast)
                .unwrap();
        println!(
            "PERF PNG encode Fast (drag-out file now): {:?} ({} B)",
            t.elapsed(),
            fast.len()
        );
        let t = std::time::Instant::now();
        let bits = crate::features::snip::annotate::dragout::dib(&crop);
        println!(
            "PERF drag-out DIB bitmap (still built when the OS drag starts): {:?} ({} B)",
            t.elapsed(),
            bits.len()
        );
        let t = std::time::Instant::now();
        let img = ::image::load_from_memory(&png).unwrap();
        println!(
            "PERF recovery: full decode just for the size (was on the UI thread, twice): {:?} ({}x{})",
            t.elapsed(),
            img.width(),
            img.height()
        );
        let t = std::time::Instant::now();
        let dims = ::image::ImageReader::new(std::io::Cursor::new(&png))
            .with_guessed_format()
            .unwrap()
            .into_dimensions()
            .unwrap();
        println!(
            "PERF recovery: size from the header: {:?} ({dims:?})",
            t.elapsed()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// hunt064 (stability pass, 0.6.4): regression proof for H-02.
#[cfg(test)]
mod hunt064 {
    use super::*;

    /// H-02: the Snip strip's "Clear" (and Settings' Recent off, and any `load()` with Recent
    /// off, e.g. opening the Studio) clears the PICTURES strip only: the unsaved screen
    /// recordings waiting in `<recent>/recordings` (the Studio's "Show recordings") stay (they
    /// were once deleted with the folder, with no question and no Undo).
    #[test]
    fn clearing_recent_pictures_keeps_unsaved_recordings() {
        let _cache = cache_lock();
        let dir = crate::shared::paths::test_dir("hunt064-h02");
        let _ = std::fs::remove_dir_all(&dir);
        let shot = Crop {
            width: 2,
            height: 2,
            rgba: vec![9; 16],
        };
        keep(&dir, &shot, HISTORY).unwrap();
        let rec = recordings_in(&dir);
        std::fs::create_dir_all(&rec).unwrap();
        let film = rec.join("rec-1-0.mp4");
        std::fs::write(&film, b"a 20-minute meeting nobody saved yet").unwrap();
        clear_dir(&dir);
        assert!(list(&dir).is_empty(), "the pictures are cleared");
        assert!(
            film.exists(),
            "the unsaved recording was deleted with the pictures"
        );
    }
}
