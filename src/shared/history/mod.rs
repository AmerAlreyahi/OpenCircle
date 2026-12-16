//! What the app remembers on this PC, each only when the user turned it on:
//! recent songs, recent snip captures, and
//! (in `store::chats`) AI chats. Settings > History counts and clears the
//! kinds it lists through `tidy`, from where each one lives.
use std::path::Path;

pub mod recent;

/// A kind of record Settings > History lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Snip's recent captures (`recent`, PNG files).
    Captures,
    /// Saved AI chats (`store::chats`, opencircle.db).
    Chats,
}

impl Kind {
    pub const ALL: [Kind; 2] = [Kind::Captures, Kind::Chats];
}

/// How many of each kind are kept now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    pub captures: usize,
    pub chats: usize,
    /// Unsaved recordings waiting in Recent (they go with Recent's Clear).
    pub recordings: usize,
}

impl Counts {
    pub fn of(&self, kind: Kind) -> usize {
        match kind {
            Kind::Captures => self.captures,
            Kind::Chats => self.chats,
        }
    }
}

/// The unsaved recordings the History page's Clear moved aside: its Undo pill puts them back
/// (`undo`), and when the pill is over they go (`delete`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aside {
    recordings: std::path::PathBuf,
    held: std::path::PathBuf,
    /// How many recordings wait (the pill says so).
    pub count: usize,
}

impl Aside {
    /// Back where they were.
    pub fn undo(&self) {
        recent::move_files(&self.held, &self.recordings);
        self.tidy_up();
    }

    /// For good.
    pub fn delete(&self) {
        if let Err(e) = std::fs::remove_dir_all(&self.held) {
            crate::log!("[opencircle] cleared recordings not deleted: {e}");
        }
        self.tidy_up();
    }

    /// The folder all the Clears share goes when the last one is settled.
    fn tidy_up(&self) {
        if let Some(base) = self.held.parent() {
            let _ = std::fs::remove_dir(base);
        }
    }
}

/// At start: recordings a Clear moved aside whose pill never ended (a quit) come back.
pub fn restore_cleared() {
    if let Some(dir) = recent::dir() {
        restore_in(&dir);
    }
}

fn restore_in(dir: &Path) {
    let base = recent::held_in(dir);
    for batch in std::fs::read_dir(&base).into_iter().flatten().flatten() {
        recent::move_files(&batch.path(), &recent::recordings_in(dir));
    }
    let _ = std::fs::remove_dir(&base);
}

/// Blocking (call it on a thread): deletes every record of the kinds in
/// `clear` (the unsaved recordings are moved aside: the `Aside` is for the Undo pill), then
/// counts what is kept.
pub fn tidy(clear: &[Kind]) -> (Counts, Option<Aside>) {
    tidy_in(
        recent::dir().as_deref(),
        crate::shared::store::path().as_deref(),
        clear,
    )
}

pub(crate) fn tidy_in(
    captures: Option<&Path>,
    db: Option<&Path>,
    clear: &[Kind],
) -> (Counts, Option<Aside>) {
    let mut aside = None;
    if clear.contains(&Kind::Captures)
        && let Some(dir) = captures
    {
        aside = recent::set_recordings_aside(dir); // (the owner's explicit, counted Clear)
        recent::clear_dir(dir);
    }
    if clear.contains(&Kind::Chats)
        && let Some(db) = db
    {
        crate::features::ask_ai::chats::forget(db);
    }
    let counts = Counts {
        captures: captures.map_or(0, |d| recent::list(d).len()),
        chats: db.map_or(0, |db| crate::features::ask_ai::chats::list(db, "").len()),
        recordings: captures.map_or(0, recent::count_recordings),
    };
    (counts, aside)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::ask_ai::chats::{self, Saved, Turn};

    /// A quit with pills pending: every batch a Clear set aside comes back.
    #[test]
    fn a_start_restores_every_batch_a_clear_set_aside() {
        let dir = crate::shared::paths::test_dir("history-restore").join("recent");
        let base = recent::held_in(&dir);
        for (batch, file) in [("1", "rec-a.mp4"), ("2", "rec-b.mp4")] {
            std::fs::create_dir_all(base.join(batch)).unwrap();
            std::fs::write(base.join(batch).join(file), b"x").unwrap();
        }
        restore_in(&dir);
        assert!(
            dir.join("recordings/rec-a.mp4").exists() && dir.join("recordings/rec-b.mp4").exists()
        );
        assert!(!base.exists());
    }

    #[test]
    fn tidy_counts_each_kind_and_clears_only_what_it_is_asked() {
        let _cache = recent::cache_lock();
        let root = std::env::temp_dir().join(format!("oc-history-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (dir, db) = (root.join("recent"), root.join("opencircle.db"));
        let shot = crate::shared::picture::Crop {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        };
        for _ in 0..3 {
            recent::keep(&dir, &shot, 20).unwrap();
        }
        for i in 0..2 {
            let chat = Saved {
                id: format!("chat-{i}"),
                updated: 1,
                turns: vec![Turn {
                    question: "hello".into(),
                    answer: "hi".into(),
                    screen: false,
                }],
                ..Saved::default()
            };
            chats::save(&db, &chat, chats::generation()).unwrap();
        }
        // two unsaved recordings wait in Recent: counted, and Clear takes them with the captures
        std::fs::create_dir_all(dir.join("recordings")).unwrap();
        for n in 0..2 {
            std::fs::write(dir.join("recordings").join(format!("rec-{n}.mp4")), b"x").unwrap();
        }
        let (d, b) = (Some(dir.as_path()), Some(db.as_path()));
        let both = Counts {
            captures: 3,
            chats: 2,
            recordings: 2,
        };
        assert_eq!(tidy_in(d, b, &[]).0, both);
        assert_eq!(both.of(Kind::Chats), 2);
        let chats_only = Counts {
            captures: 0,
            chats: 2,
            recordings: 0, // (cleared with Recent)
        };
        let (kept, aside) = tidy_in(d, b, &[Kind::Captures]);
        assert_eq!(kept, chats_only);
        aside.expect("the recordings wait behind the Undo").delete();
        assert_eq!(tidy_in(d, b, &Kind::ALL).0, Counts::default());
        // a chat save that began before the clear writes nothing
        let late = Saved {
            id: "late".into(),
            ..Saved::default()
        };
        chats::save(&db, &late, chats::generation() - 1).unwrap();
        assert_eq!(tidy_in(d, b, &[]).0, Counts::default());
        // nothing kept anywhere yet: nothing to count
        assert_eq!(tidy_in(None, None, &Kind::ALL).0, Counts::default());
        let _ = std::fs::remove_dir_all(&root);
    }
}
