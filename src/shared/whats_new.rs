//! What a version changed, as the app itself tells it (owner, 2026-12-30: design 7, "dots where
//! things changed"): after an update a small pill says so, each page of the main window with
//! something new has a dot, and on the page a card says what. It is the new version's own list, in
//! the app's language, so it needs no internet and works for every kind of install.
//!
//! A release replaces `CHANGES` and `VERSION` (docs/RELEASING.md); nothing else changes for it.
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use crate::shared::app_language::S;

/// The version `CHANGES` is about.
pub const VERSION: &str = "1.2.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    New,
    Better,
    Fixed,
}

/// A page of the main window (`settings::Section`, as it is kept).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Page {
    General,
    Appearance,
    Circle,
    Ai,
    Translate,
    Capture,
    Help,
}

impl Page {
    fn id(self) -> &'static str {
        match self {
            Page::General => "general",
            Page::Appearance => "appearance",
            Page::Circle => "circle",
            Page::Ai => "ai",
            Page::Translate => "translate",
            Page::Capture => "capture",
            Page::Help => "help",
        }
    }
}

pub struct Change {
    pub page: Page,
    pub kind: Kind,
    pub words: S,
}

const fn change(page: Page, kind: Kind, words: S) -> Change {
    Change { page, kind, words }
}

/// The most important page first: "What's new" opens it.
pub const CHANGES: &[Change] = &[
    change(Page::Ai, Kind::New, S::wn_ai_files),
    change(Page::Ai, Kind::New, S::wn_ai_table),
    change(Page::Ai, Kind::New, S::wn_ai_maths),
    change(Page::Capture, Kind::New, S::wn_cap_glow),
    change(Page::Capture, Kind::Better, S::wn_cap_drag),
    change(Page::Capture, Kind::Fixed, S::wn_cap_stop),
    change(Page::Capture, Kind::Fixed, S::wn_cap_long),
    change(Page::Appearance, Kind::New, S::wn_app_themes),
    change(Page::Appearance, Kind::Better, S::wn_app_glass),
    change(Page::General, Kind::New, S::wn_gen_quick),
    change(Page::General, Kind::New, S::wn_gen_languages),
    change(Page::General, Kind::Fixed, S::wn_gen_close),
    change(Page::Circle, Kind::Better, S::wn_circle_box),
    change(Page::Translate, Kind::New, S::wn_tr_bangla),
    change(Page::Help, Kind::New, S::wn_help),
];

/// What this version changed on `page`.
pub fn on(page: Page) -> impl Iterator<Item = &'static Change> {
    CHANGES.iter().filter(move |c| c.page == page)
}

/// The pages still to look at. Empty until `start`.
fn left() -> std::sync::MutexGuard<'static, BTreeSet<Page>> {
    #[cfg(not(test))]
    static LEFT: Mutex<BTreeSet<Page>> = Mutex::new(BTreeSet::new());
    // (tests run side by side: each thread its own)
    #[cfg(test)]
    thread_local!(static OWN: &'static Mutex<BTreeSet<Page>> = Box::leak(Box::default()));
    #[cfg(test)]
    let left = OWN.with(|own| *own);
    #[cfg(not(test))]
    let left = &LEFT;
    left.lock().unwrap_or_else(PoisonError::into_inner)
}

/// At start; `new_user`: this PC never had the app, so nothing is new. Whether the app was updated
/// to `VERSION` since it last ran (the pill, once).
pub fn start(new_user: bool) -> bool {
    let Some(file) = crate::shared::paths::whats_new() else {
        return false;
    };
    let (updated, pages) = start_in(&file, new_user);
    *left() = pages;
    updated
}

/// The file: the version, then a line a page looked at.
fn start_in(file: &Path, new_user: bool) -> (bool, BTreeSet<Page>) {
    let all: BTreeSet<Page> = CHANGES.iter().map(|c| c.page).collect();
    let kept = std::fs::read_to_string(file).unwrap_or_default();
    let mut lines = kept.lines();
    if lines.next() == Some(VERSION) {
        let seen: Vec<&str> = lines.collect();
        let left = all.into_iter().filter(|p| !seen.contains(&p.id()));
        return (false, left.collect());
    }
    let left = if new_user { BTreeSet::new() } else { all };
    keep(file, &left);
    (!new_user, left)
}

fn keep(file: &Path, left: &BTreeSet<Page>) {
    let mut text = format!("{VERSION}\n");
    for page in CHANGES.iter().map(|c| c.page).collect::<BTreeSet<_>>() {
        if !left.contains(&page) {
            text += page.id();
            text.push('\n');
        }
    }
    if let Err(e) = std::fs::write(file, text) {
        crate::log!("[opencircle] what's new was not kept: {e}");
    }
}

/// `page` has something the user has not looked at.
pub fn waits(page: Page) -> bool {
    left().contains(&page)
}

/// The page "What's new" opens: the first with something to look at, else the first of all.
pub fn first() -> Option<Page> {
    let pages = || CHANGES.iter().map(|c| c.page);
    let left = left();
    (pages().find(|p| left.contains(p))).or_else(|| pages().next())
}

/// `page` was looked at.
pub fn seen(page: Page) {
    let mut left = left();
    if left.remove(&page)
        && let Some(file) = crate::shared::paths::whats_new().filter(|_| !cfg!(test))
    {
        keep(&file, &left);
    }
}

/// Everything new again, or nothing.
#[cfg(test)]
pub fn all_wait(wait: bool) {
    *left() = match wait {
        true => CHANGES.iter().map(|c| c.page).collect(),
        false => BTreeSet::new(),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Told once after an update, never to someone new; a page looked at stays so, and the next
    /// version starts over.
    #[test]
    fn an_update_is_told_once_and_each_page_until_it_is_looked_at() {
        let dir = crate::shared::paths::test_dir("whats-new");
        let file = dir.join("whats-new");
        let all: BTreeSet<Page> = CHANGES.iter().map(|c| c.page).collect();
        assert_eq!(start_in(&file, true), (false, BTreeSet::new()), "new here");
        assert_eq!(start_in(&file, false), (false, BTreeSet::new()), "still");
        std::fs::write(&file, "1.1.0\nai\n").unwrap();
        assert_eq!(start_in(&file, false), (true, all.clone()), "updated");
        assert_eq!(start_in(&file, false), (false, all.clone()), "told once");
        let mut left = all;
        left.remove(&Page::Ai);
        keep(&file, &left);
        assert_eq!(start_in(&file, false), (false, left));
        std::fs::remove_file(&file).unwrap();
        assert!(start_in(&file, false).0, "from a version that kept none");
        let _ = std::fs::remove_dir_all(dir);
    }
}
