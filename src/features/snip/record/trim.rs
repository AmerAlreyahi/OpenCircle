//! Pure trim logic (C-03): range clamping, minimum length, keyboard nudging,
//! copy naming, and replace-only-after-write file commit.
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// Minimum kept clip length so the two handles can never cross or collapse to 0.
pub const MIN_LEN: Duration = Duration::from_secs(1);

/// Standard keyboard nudge step for a focused trim handle.
pub const NUDGE: Duration = Duration::from_secs(1);

/// Coarse keyboard nudge step (Shift + Arrow).
pub const NUDGE_COARSE: Duration = Duration::from_secs(5);

/// Internal error label when the background trim worker channel disconnects.
pub const WORKER_STOPPED: &str = "trim worker stopped";

/// The words of a save that was stopped (never shown as a failure).
pub const CANCELLED: &str = "cancelled";

/// The commit step of a save: refuses (and `run_safe_commit` removes the temp file) when `stop`
/// is set by then, so Stop after the encoding never replaces the file.
pub fn commit_unless_stopped(
    stop: &std::sync::atomic::AtomicBool,
) -> impl FnMut(&Path, &Path) -> io::Result<()> + '_ {
    move |tmp, target| match stop.load(Ordering::Relaxed) {
        true => Err(io::Error::from(io::ErrorKind::Interrupted)),
        false => commit_replace(tmp, target),
    }
}

/// Formats the trim player's subtitle (`Recording · 1:20 · 1920×1080` or `Audio recording · 1:20`).
pub fn subtitle(kind: &str, dur: &str, resolution: Option<(u32, u32)>) -> String {
    match resolution {
        Some((w, h)) => format!("{kind} · {dur} · {w}×{h}"),
        None => format!("{kind} · {dur}"),
    }
}

/// Which trim handle currently has keyboard focus or is being dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    Start,
    End,
}

/// Pure trim state for a recording of total length `duration`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrimRange {
    pub duration: Duration,
    pub start: Duration,
    pub end: Duration,
    pub playhead: Duration,
}

impl TrimRange {
    /// Opens at the full recording `[0, duration]` with the playhead at `0`.
    pub fn full(duration: Duration) -> Self {
        Self {
            duration,
            start: Duration::ZERO,
            end: duration,
            playhead: Duration::ZERO,
        }
    }

    /// Effective minimum kept length: `MIN_LEN`, or `duration` when the clip is shorter.
    pub fn min_len(&self) -> Duration {
        self.duration.min(MIN_LEN)
    }

    /// Kept duration (`end - start`).
    pub fn keeping(&self) -> Duration {
        self.end.saturating_sub(self.start)
    }

    /// Nothing trimmed: both handles still at the ends of the recording.
    pub fn is_full(&self) -> bool {
        self.start.is_zero() && self.end >= self.duration
    }

    /// Sets the start handle, clamped to `[0, end - min_len]`, and keeps the playhead inside.
    pub fn set_start(&mut self, to: Duration) {
        let max_start = self.end.saturating_sub(self.min_len());
        self.start = to.min(max_start);
        if self.playhead < self.start {
            self.playhead = self.start;
        }
    }

    /// Sets the end handle, clamped to `[start + min_len, duration]`, and keeps the playhead inside.
    pub fn set_end(&mut self, to: Duration) {
        let min_end = (self.start + self.min_len()).min(self.duration);
        self.end = to.clamp(min_end, self.duration);
        if self.playhead > self.end {
            self.playhead = self.end;
        }
    }

    /// Sets either handle by `Handle`.
    pub fn set_handle(&mut self, handle: Handle, to: Duration) {
        match handle {
            Handle::Start => self.set_start(to),
            Handle::End => self.set_end(to),
        }
    }

    /// Sets the playhead, clamped to `[start, end]`.
    pub fn set_playhead(&mut self, to: Duration) {
        self.playhead = to.clamp(self.start, self.end);
    }

    /// Nudges `handle` visually right (`visual_right == true`) or visually left by `step`.
    /// In RTL (Arabic), the timeline runs right-to-left, so visual right is earlier in time.
    pub fn nudge(&mut self, handle: Handle, visual_right: bool, rtl: bool, step: Duration) {
        let forward = visual_right ^ rtl;
        let cur = match handle {
            Handle::Start => self.start,
            Handle::End => self.end,
        };
        let next = if forward {
            cur.saturating_add(step)
        } else {
            cur.saturating_sub(step)
        };
        self.set_handle(handle, next);
    }

    /// Converts a normalised visual x coordinate `0..=1` (left-to-right on screen) to a `Duration`,
    /// mirroring in RTL so `0` is at the right edge and `duration` is at the left edge.
    pub fn time_at(&self, visual_frac: f32, rtl: bool) -> Duration {
        let f = visual_frac.clamp(0.0, 1.0);
        let logical = if rtl { 1.0 - f } else { f };
        Duration::from_secs_f64(self.duration.as_secs_f64() * f64::from(logical))
    }

    /// Normalised logical fraction `0..=1` for `t`.
    pub fn frac(&self, t: Duration) -> f32 {
        if self.duration.is_zero() {
            return 0.0;
        }
        (t.as_secs_f64() / self.duration.as_secs_f64()).clamp(0.0, 1.0) as f32
    }
}

/// Creates a unique temp file path in the SAME folder as `target`, keeping `target`'s extension
/// so the encoder picks the same container/muxer.
pub fn temp_beside(target: &Path) -> PathBuf {
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let dir = target.parent().unwrap_or_else(|| Path::new("."));
    let ext = target.extension().and_then(|e| e.to_str()).unwrap_or("mp4");
    let pid = std::process::id();
    loop {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!(".trim-{pid}-{n}.{ext}"));
        if !path.exists() {
            return path;
        }
    }
}

/// True when `name` is exactly what `temp_beside` makes: `.trim-<pid>-<n>.<ext>`, and nothing
/// else (the user's own files are never taken for one).
pub fn is_trim_temp(name: &str) -> bool {
    let Some(rest) = name.strip_prefix(".trim-") else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let Some((pid, rest)) = rest.split_once('-') else {
        return false;
    };
    let Some((n, ext)) = rest.split_once('.') else {
        return false;
    };
    digits(pid)
        && digits(n)
        && (1..=5).contains(&ext.len())
        && ext.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// A save's temp file untouched this long belongs to a process that is gone.
const STALE: std::time::Duration = std::time::Duration::from_secs(120);

/// At start: the `.trim-<pid>-<n>.<ext>` files a quit, a crash or a power cut left in `dir` (a
/// save folder or the temp folder) are deleted (logged). Only files of exactly that name, and
/// only ones nobody has written for `STALE` (one app runs at a time; an older one that is still
/// leaving is not touched).
pub fn sweep_stale(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = e
            .metadata()
            .ok()
            .filter(|m| m.is_file())
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= STALE);
        if old && is_trim_temp(&e.file_name().to_string_lossy()) {
            crate::log!(
                "[opencircle] an unfinished save was left over: deleting {}",
                e.path().display()
            );
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Replaces `target` with `tmp` ONLY after `tmp` has been fully written.
/// Uses `rename_fn` (injectable for tests). On failure, removes `tmp` and leaves `target` intact.
pub fn commit_replace_with<F>(tmp: &Path, target: &Path, mut rename_fn: F) -> io::Result<()>
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
{
    if !tmp.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "trimmed output file was not created",
        ));
    }
    match rename_fn(tmp, target) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(tmp);
            Err(e)
        }
    }
}

/// Replaces `target` with `tmp` in the same folder. On Unix `rename` is atomic; on Windows
/// `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` replaces an existing target
/// without losing `target` if the call fails.
pub fn commit_replace(tmp: &Path, target: &Path) -> io::Result<()> {
    commit_replace_with(tmp, target, platform_replace)
}

#[cfg(not(windows))]
fn platform_replace(tmp: &Path, target: &Path) -> io::Result<()> {
    std::fs::rename(tmp, target)
}

#[cfg(windows)]
fn platform_replace(tmp: &Path, target: &Path) -> io::Result<()> {
    use windows::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    use windows::core::HSTRING;
    let src = HSTRING::from(tmp.as_os_str());
    let dst = HSTRING::from(target.as_os_str());
    // SAFETY: both HSTRINGs are valid null-terminated UTF-16 paths for the duration of the call.
    unsafe {
        MoveFileExW(
            &src,
            &dst,
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|e| io::Error::other(e.to_string()))
}

/// Runs `write_fn(tmp)` to produce the trimmed file in `target`'s folder, then atomically commits
/// it to `target` (either replacing the original or moving into the copy's free name).
/// Any failure in `write_fn` or `rename_fn` cleans up `tmp` and leaves `target` untouched.
pub fn run_safe_commit<W, R>(target: &Path, write_fn: W, rename_fn: R) -> Result<PathBuf, String>
where
    W: FnOnce(&Path) -> Result<(), String>,
    R: FnMut(&Path, &Path) -> io::Result<()>,
{
    let tmp = temp_beside(target);
    if let Err(e) = write_fn(&tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = commit_replace_with(&tmp, target, rename_fn) {
        return Err(match e.kind() {
            io::ErrorKind::Interrupted => CANCELLED.into(),
            _ => format!("could not save trimmed recording: {e}"),
        });
    }
    Ok(target.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir(tag: &str) -> PathBuf {
        let d = crate::shared::paths::test_dir(tag);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// M8: only the exact name a save's temp file has is swept, and only when it is old.
    #[test]
    fn m8_stale_save_temp_files_are_swept_by_their_exact_name() {
        for yes in [
            ".trim-734409-3.mp4",
            ".trim-1-0.webm",
            ".trim-42-17.gif",
            ".trim-9-9.ogg",
        ] {
            assert!(is_trim_temp(yes), "{yes}");
        }
        for no in [
            ".trim-",
            ".trim-1-2",
            ".trim-a-2.mp4",
            ".trim-1-b.mp4",
            ".trim-1-2.",
            ".trim-1-2.mp4.part",
            "trim-1-2.mp4",
            ".trim--2.mp4",
            ".trim-1-2.toolongext",
            "x.trim-1-2.mp4",
            ".trim-1-2-3.mp4",
        ] {
            assert!(!is_trim_temp(no), "{no}");
        }
        let d = test_dir("m8-sweep");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        let make = |name: &str, age: Option<std::time::SystemTime>| {
            std::fs::write(d.join(name), b"x").unwrap();
            if let Some(t) = age {
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(d.join(name))
                    .unwrap()
                    .set_modified(t)
                    .unwrap();
            }
        };
        make(".trim-5-1.mp4", Some(old)); // left by a dead process
        make(".trim-5-2.mp4", None); // written just now: not touched
        make("holiday.mp4", Some(old));
        make(".trim-keep.mp4", Some(old));
        sweep_stale(&d);
        assert!(!d.join(".trim-5-1.mp4").exists(), "swept");
        assert!(d.join(".trim-5-2.mp4").exists(), "too young");
        assert!(
            d.join("holiday.mp4").exists() && d.join(".trim-keep.mp4").exists(),
            "not ours"
        );
        sweep_stale(&d.join("missing")); // no folder: nothing happens
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn trim_range_clamps_handles_and_enforces_min_length() {
        let mut r = TrimRange::full(Duration::from_secs(80));
        assert_eq!(r.keeping(), Duration::from_secs(80));
        r.set_start(Duration::from_secs(10));
        r.set_end(Duration::from_secs(60));
        assert_eq!(r.keeping(), Duration::from_secs(50));
        assert_eq!(
            r.playhead,
            Duration::from_secs(10),
            "playhead follows start"
        );

        // Start cannot pass end - MIN_LEN
        r.set_start(Duration::from_secs(75));
        assert_eq!(r.start, Duration::from_secs(59));
        assert_eq!(r.keeping(), MIN_LEN);

        // End cannot go before start + MIN_LEN, nor past duration
        r.set_end(Duration::from_secs(20));
        assert_eq!(r.end, Duration::from_secs(60));
        r.set_end(Duration::from_secs(200));
        assert_eq!(r.end, Duration::from_secs(80));

        // Playhead clamps inside [start, end]
        r.set_playhead(Duration::from_secs(70));
        r.set_end(Duration::from_secs(65));
        assert_eq!(r.playhead, Duration::from_secs(65));
    }

    /// P-10: only a range with both handles at the ends is "nothing trimmed".
    #[test]
    fn p10_a_range_is_full_only_while_both_handles_sit_at_the_ends() {
        let mut r = TrimRange::full(Duration::from_secs(3471));
        assert!(r.is_full());
        r.set_start(Duration::from_secs(1));
        assert!(!r.is_full());
        r.set_start(Duration::ZERO);
        r.set_end(Duration::from_secs(3470));
        assert!(!r.is_full());
        r.set_end(Duration::from_secs(3471));
        assert!(r.is_full());
    }

    #[test]
    fn trim_range_handles_short_clips_under_min_len() {
        let mut r = TrimRange::full(Duration::from_millis(400));
        assert_eq!(r.min_len(), Duration::from_millis(400));
        r.set_start(Duration::from_millis(200));
        assert_eq!(r.start, Duration::ZERO);
        r.set_end(Duration::from_millis(100));
        assert_eq!(r.end, Duration::from_millis(400));
    }

    #[test]
    fn nudge_respects_ltr_and_rtl_direction() {
        let mut r = TrimRange::full(Duration::from_secs(30));
        r.set_start(Duration::from_secs(5));
        // LTR: visual right moves start forward (+1s)
        r.nudge(Handle::Start, true, false, NUDGE);
        assert_eq!(r.start, Duration::from_secs(6));
        r.nudge(Handle::Start, false, false, NUDGE);
        assert_eq!(r.start, Duration::from_secs(5));

        // RTL: visual right moves start earlier (-1s), visual left moves later (+1s)
        r.nudge(Handle::Start, true, true, NUDGE);
        assert_eq!(r.start, Duration::from_secs(4));
        r.nudge(Handle::Start, false, true, NUDGE);
        assert_eq!(r.start, Duration::from_secs(5));

        // time_at mirrors in RTL
        assert_eq!(r.time_at(0.25, false), Duration::from_millis(7500));
        assert_eq!(r.time_at(0.25, true), Duration::from_millis(22500));
    }

    /// Stop after the encoding finished but before the commit: nothing is replaced.
    #[test]
    fn stop_after_encoding_never_replaces_the_file() {
        let d = test_dir("trim-stop-before-commit");
        let orig = d.join("rec-1.mp4");
        std::fs::write(&orig, b"original-bytes").unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let mut seen_tmp = None;
        let res = run_safe_commit(
            &orig,
            |tmp| {
                std::fs::write(tmp, b"trimmed-bytes").unwrap();
                seen_tmp = Some(tmp.to_path_buf());
                stop.store(true, Ordering::Relaxed); // Stop, just as the encoder finishes
                Ok(())
            },
            commit_unless_stopped(&stop),
        );
        assert_eq!(res, Err(CANCELLED.to_string()));
        assert_eq!(std::fs::read(&orig).unwrap(), b"original-bytes");
        assert!(!seen_tmp.unwrap().exists());
    }

    #[test]
    fn replace_only_after_write_keeps_original_on_write_or_rename_failure() {
        let d = test_dir("trim-replace");
        let orig = d.join("rec-1.mp4");
        std::fs::write(&orig, b"original-bytes").unwrap();

        // 1. Write failure: original stays untouched, temp file is cleaned up
        let mut seen_tmp = None;
        let err = run_safe_commit(
            &orig,
            |tmp| {
                seen_tmp = Some(tmp.to_path_buf());
                std::fs::write(tmp, b"partial").unwrap();
                Err("encoder failed".into())
            },
            |a, b| std::fs::rename(a, b),
        );
        assert!(err.is_err());
        assert_eq!(std::fs::read(&orig).unwrap(), b"original-bytes");
        assert!(!seen_tmp.unwrap().exists(), "partial temp file removed");

        // 2. Rename failure: original stays untouched, temp file is cleaned up
        let mut seen_tmp2 = None;
        let err2 = run_safe_commit(
            &orig,
            |tmp| {
                seen_tmp2 = Some(tmp.to_path_buf());
                std::fs::write(tmp, b"new-complete").unwrap();
                Ok(())
            },
            |_, _| Err(io::Error::other("disk busy")),
        );
        assert!(err2.is_err());
        assert_eq!(std::fs::read(&orig).unwrap(), b"original-bytes");
        assert!(
            !seen_tmp2.unwrap().exists(),
            "temp file removed on rename failure"
        );

        // 3. Success: original is replaced with the newly written bytes
        let ok = run_safe_commit(
            &orig,
            |tmp| {
                assert_eq!(tmp.parent(), orig.parent(), "temp file in same folder");
                std::fs::write(tmp, b"trimmed-bytes").unwrap();
                Ok(())
            },
            |a, b| std::fs::rename(a, b),
        );
        assert_eq!(ok.unwrap(), orig);
        assert_eq!(std::fs::read(&orig).unwrap(), b"trimmed-bytes");
    }
}
