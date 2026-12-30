//! What a version changed, as the app itself tells it (owner, 2026-12-30: design 7, a widget of its
//! own, `app::screens::whats_new`): after an update a small pill says so and opens it. It is the new
//! version's own list, in the app's language, so it needs no internet and works for every kind of
//! install.
//!
//! A release replaces `CHANGES` and `VERSION` (docs/RELEASING.md); nothing else changes for it.
use std::path::Path;

use crate::shared::app_language::S;

/// The version `CHANGES` is about.
pub const VERSION: &str = "1.2.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    New,
    Better,
    Fixed,
}

/// A tool, as the main window names its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    General,
    Appearance,
    Circle,
    Ai,
    Translate,
    Capture,
    Help,
}

pub struct Change {
    pub page: Page,
    pub kind: Kind,
    pub words: S,
}

const fn change(page: Page, kind: Kind, words: S) -> Change {
    Change { page, kind, words }
}

/// The most important tool first.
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

/// The tools with changes, in the list's order.
pub fn pages() -> Vec<Page> {
    let mut pages: Vec<Page> = Vec::new();
    for change in CHANGES {
        if !pages.contains(&change.page) {
            pages.push(change.page);
        }
    }
    pages
}

/// At start; `new_user`: this PC never had the app, so nothing is new. Whether the app was updated
/// to `VERSION` since it last ran (the pill, once).
pub fn updated(new_user: bool) -> bool {
    crate::shared::paths::whats_new().is_some_and(|file| updated_in(&file, new_user))
}

/// `file` holds the version last told about.
fn updated_in(file: &Path, new_user: bool) -> bool {
    let told = std::fs::read_to_string(file).unwrap_or_default();
    if told.lines().next() == Some(VERSION) {
        return false;
    }
    // (a fresh Linux profile has no folder yet)
    let folder = file.parent().map_or(Ok(()), std::fs::create_dir_all);
    if let Err(e) = folder.and_then(|()| std::fs::write(file, VERSION)) {
        crate::log!("[opencircle] what's new was not kept: {e}");
    }
    !new_user
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Told once after an update, never to someone new.
    #[test]
    fn an_update_is_told_once() {
        let dir = crate::shared::paths::test_dir("whats-new");
        let file = dir.join("not made yet").join("whats-new");
        assert!(!updated_in(&file, true), "new here");
        assert!(!updated_in(&file, false), "still nothing new");
        std::fs::write(&file, "1.1.0").unwrap();
        assert!(updated_in(&file, false));
        assert!(!updated_in(&file, false), "once");
        std::fs::remove_file(&file).unwrap();
        assert!(updated_in(&file, false), "from a version that kept none");
        let _ = std::fs::remove_dir_all(dir);
    }
}
