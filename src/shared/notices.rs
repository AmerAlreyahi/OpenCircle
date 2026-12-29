//! What happened that the user may want to find again (the title bar's bell; owner, 2026-12-28): files
//! saved since the app started, newest first. In memory only: never written, never sent. What goes on
//! now (an update waiting, a download) is not kept here: the bell's panel reads it where it lives.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// What was saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Picture,
    Video,
    Audio,
    /// Anything else (a steps file, a sheet).
    File,
}

impl What {
    /// By the file's extension.
    pub fn of(path: &std::path::Path) -> What {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        match ext.to_ascii_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "webp" => What::Picture,
            "mp4" | "mkv" | "webm" | "gif" => What::Video,
            "m4a" | "mp3" | "wav" | "ogg" | "opus" => What::Audio,
            _ => What::File,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub what: What,
    pub path: PathBuf,
    pub at: Instant,
    /// The panel has not been opened since.
    pub new: bool,
}

#[derive(Debug, Default)]
struct Kept {
    saved: Vec<Saved>,
    /// The waiting update whose notice was seen (its version).
    update: Option<String>,
}

/// The most files listed.
const MOST: usize = 20;

fn kept() -> MutexGuard<'static, Kept> {
    #[cfg(not(test))]
    let kept = {
        static KEPT: Mutex<Kept> = Mutex::new(Kept {
            saved: Vec::new(),
            update: None,
        });
        &KEPT
    };
    // (each test has a list of its own)
    #[cfg(test)]
    let kept = {
        thread_local!(static KEPT: &'static Mutex<Kept> = Box::leak(Box::default()));
        KEPT.with(|k| *k)
    };
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `path` was just written for the user (once: a file saved again moves to the top).
pub fn saved(path: PathBuf) {
    let mut kept = kept();
    kept.saved.retain(|s| s.path != path);
    let one = Saved {
        what: What::of(&path),
        path,
        at: Instant::now(),
        new: true,
    };
    kept.saved.insert(0, one);
    kept.saved.truncate(MOST);
}

/// Every kept file, newest first.
pub fn all() -> Vec<Saved> {
    kept().saved.clone()
}

/// How many the user has not seen: files, and `update` (the waiting one's version).
pub fn unseen(update: Option<&str>) -> usize {
    let kept = kept();
    let update = update.is_some_and(|v| kept.update.as_deref() != Some(v));
    kept.saved.iter().filter(|s| s.new).count() + usize::from(update)
}

/// The panel opened: everything in it is seen.
pub fn seen(update: Option<&str>) {
    let mut kept = kept();
    kept.saved.iter_mut().for_each(|s| s.new = false);
    if let Some(v) = update {
        kept.update = Some(v.to_string());
    }
}

/// Clear all: the files stay on disk, only the list goes.
pub fn clear() {
    kept().saved.clear();
}

#[test]
fn a_file_is_listed_once_new_until_seen_and_an_update_counts_once() {
    saved("/a/one.png".into());
    saved("/a/film.mp4".into());
    saved("/a/one.png".into());
    let names: Vec<_> = all().iter().map(|s| (s.what, s.path.clone())).collect();
    assert_eq!(
        names,
        [
            (What::Picture, "/a/one.png".into()),
            (What::Video, "/a/film.mp4".into())
        ]
    );
    assert_eq!((unseen(None), unseen(Some("1.3.0"))), (2, 3));
    seen(Some("1.3.0"));
    assert_eq!((unseen(Some("1.3.0")), unseen(Some("1.4.0"))), (0, 1));
    clear();
    assert!(all().is_empty());
}
