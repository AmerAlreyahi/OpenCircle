//! Replacing a file only after the new one is fully written: a temp file beside the target, then
//! a rename over it. A failure at any step leaves the original untouched and no temp behind.
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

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

/// Replaces `target` with `tmp` ONLY after `tmp` has been fully written.
/// Uses `rename_fn` (injectable for tests). On failure, removes `tmp` and leaves `target` intact.
pub fn commit_replace_with<F>(tmp: &Path, target: &Path, mut rename_fn: F) -> io::Result<()>
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
{
    if !tmp.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the new file was not created",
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

/// Replaces `path` (or creates it) with what `put` writes: written to a unique temp file in the
/// same folder, flushed to disk, then renamed over `path` (write-through on Windows). If `put`,
/// the flush or the rename fails the temp file is removed and `path` is exactly as it was.
pub fn replace_file(
    path: &Path,
    put: impl FnOnce(&mut std::fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let tmp = temp_beside(path);
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut file| {
            put(&mut file)?;
            file.sync_all()
        });
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    commit_replace(&tmp, path) // (removes the temp file itself when the rename fails)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = crate::shared::paths::test_dir(tag);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// H-01: a write that fails part way leaves the original whole and no temp file.
    #[test]
    fn a_write_that_fails_part_way_keeps_the_original_and_leaves_no_temp() {
        use std::io::Write;
        let d = dir("replace-fail");
        let path = d.join("a.toml");
        std::fs::write(&path, "original").unwrap();
        let r = replace_file(&path, |f| {
            f.write_all(b"half of the new")?;
            Err(io::Error::other("disk full"))
        });
        assert!(r.is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no temp left");
    }

    #[test]
    fn a_good_write_replaces_or_creates_and_leaves_no_temp() {
        use std::io::Write;
        let d = dir("replace-ok");
        let path = d.join("a.toml");
        replace_file(&path, |f| f.write_all(b"one")).unwrap();
        replace_file(&path, |f| f.write_all(b"two")).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        // a folder that is not there: an error, nothing made
        assert!(replace_file(&d.join("no").join("b.toml"), |_| Ok(())).is_err());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
    }
}
