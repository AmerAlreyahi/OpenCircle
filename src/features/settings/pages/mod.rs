//! Settings' pages, one list: the sidebar, the page shown and the Labs rule
//! (a page of a Labs feature is listed only while its switch is on) all read
//! `PAGES`. A new page = one entry here + one view file.
use crate::shared::kit::icon::Icon;
use iced::Element;

use super::state::{CaptureTab, LookTab, Message, Section, State};
use crate::features::settings::labs::{Feature, Labs};
use crate::shared::app_language::S;

pub mod about;
pub(super) mod ai;
pub(super) mod appearance;
pub mod capture;
mod custom;
mod extensions;
pub(super) mod general;
pub(in crate::features::settings) use general::updates_words;
pub(crate) mod glossaries;
pub(super) mod help;
pub(super) mod history;
mod labs;
pub(super) mod look;
mod privacy;
mod shortcuts;
mod song;
pub mod text_reading;
pub mod translate;

#[cfg(test)]
pub use appearance::picks as look_picks;
#[cfg(test)]
pub use general::START_LABEL;
#[cfg(test)]
pub(in crate::features::settings) use general::{touch_size_row, widget_size_row};

/// The rows onboarding shows: the same functions as Settings' pages (one
/// source of truth for every setting's words and control).
pub mod rows {
    pub use super::ai::{key_row, keyed, preset_row, provider_row, url_row};
    pub use super::appearance::themes_row;
    pub use super::general::{start_row, update_row};
}
#[cfg(test)]
pub use song::SONG_PRIVACY;

pub struct Page {
    pub id: Section,
    pub title: S,
    /// The sidebar item's badge.
    pub badge: Option<S>,
    /// Listed only while this Labs feature is on.
    pub lab: Option<Feature>,
    /// The page under its title.
    pub view: for<'a> fn(&'a State) -> Element<'a, Message>,
    /// Settings round 2: the sidebar icon (also the page header's tile), the group (a hairline
    /// between groups) and the ONE line under the title. A page with no sidebar row (`nav` false:
    /// its content lives on another page) is still found by `of`.
    pub glyph: char,
    pub group: u8,
    pub line: S,
    pub nav: bool,
    /// The view lays out its own `section`s (the default); false = the shell frames its rows in one (a
    /// page not yet rebuilt into sections: Appearance, AI and Search, Translate, Song search, About).
    pub sectioned: bool,
    /// The page opens with its own statement: no header over it (Privacy).
    pub own_head: bool,
    /// A splash page (About): no header over it, the look's glow behind it.
    pub splash: bool,
}

const fn page(
    id: Section,
    title: S,
    glyph: char,
    group: u8,
    line: S,
    view: for<'a> fn(&'a State) -> Element<'a, Message>,
) -> Page {
    Page {
        id,
        title,
        badge: None,
        lab: None,
        view,
        glyph,
        group,
        line,
        nav: true,
        sectioned: true,
        own_head: false,
        splash: false,
    }
}

/// The sidebar's order (owner, 2026-12-28): General, Appearance | Circle to Search (its Text reading section
/// included), AI and Search, Translate, Capture | Shortcuts, Privacy and data (History included), About. Help
/// is the sidebar's foot. Extensions and Labs are hidden until something in them is ready; Song (Labs) and the
/// two pages whose content moved have no sidebar row either.
pub const PAGES: [Page; 15] = [
    Page {
        ..page(
            Section::General,
            S::nav_general,
            Icon::Settings.glyph(),
            0,
            S::pg_general,
            general::view,
        )
    },
    Page {
        ..page(
            Section::Appearance,
            S::nav_appearance,
            Icon::Palette.glyph(),
            0,
            S::pg_appearance,
            appearance::view,
        )
    },
    page(
        Section::Look,
        S::nav_look,
        Icon::CircleArrowOut.glyph(),
        1,
        S::l_hero_desc,
        look::view,
    ),
    Page {
        ..page(
            Section::Ai,
            S::nav_ai_search,
            Icon::Chat.glyph(),
            1,
            S::pg_ai,
            ai::view,
        )
    },
    Page {
        nav: false,
        ..page(
            Section::TextReading,
            S::nav_text,
            Icon::Text.glyph(),
            1,
            S::l_hero_desc,
            text_reading::view,
        )
    },
    Page {
        ..page(
            Section::Translate,
            S::nav_translate,
            Icon::Translate.glyph(),
            1,
            S::tr_hero_desc,
            translate::view,
        )
    },
    page(
        Section::Capture,
        S::sn_capture,
        Icon::Aperture.glyph(),
        1,
        S::s_hero_desc,
        capture::view,
    ),
    Page {
        lab: Some(Feature::Song),
        sectioned: false,
        ..page(
            Section::Song,
            S::lb_song,
            Icon::Music.glyph(),
            1,
            S::lb_song_d,
            song::view,
        )
    },
    Page {
        nav: false,
        ..page(
            Section::History,
            S::nav_history,
            Icon::Shield.glyph(),
            2,
            S::p_note,
            history::view,
        )
    },
    page(
        Section::Shortcuts,
        S::nav_shortcuts,
        Icon::Keyboard.glyph(),
        2,
        S::k_note,
        shortcuts::view,
    ),
    Page {
        own_head: true,
        ..page(
            Section::Privacy,
            S::nav_privacy,
            Icon::Shield.glyph(),
            2,
            S::p_note,
            privacy::view,
        )
    },
    Page {
        nav: false,
        ..page(
            Section::Extensions,
            S::nav_extensions,
            Icon::Puzzle.glyph(),
            3,
            S::pg_extensions,
            extensions::view,
        )
    },
    Page {
        nav: false,
        badge: Some(S::nav_exp),
        ..page(
            Section::Labs,
            S::nav_labs,
            Icon::Flask.glyph(),
            3,
            S::lb_note,
            labs::view,
        )
    },
    Page {
        splash: true,
        ..page(
            Section::About,
            S::nav_about,
            Icon::Info.glyph(),
            2,
            S::pg_about,
            about::view,
        )
    },
    Page {
        nav: false,
        ..page(
            Section::Help,
            S::nav_help,
            Icon::Help.glyph(),
            3,
            S::pg_help,
            help::view,
        )
    },
];

/// The pages the sidebar lists (Text reading: Windows only, Linux has one reader).
pub fn visible(labs: &Labs) -> impl Iterator<Item = &'static Page> {
    let labs = *labs;
    PAGES
        .iter()
        .filter(move |p| p.lab.is_none_or(|f| labs.has(f)))
        .filter(|p| p.nav)
}

/// A page's `n` tabs have no room for their second line in this window (`choice_tabs`).
fn names_only(state: &State, n: usize) -> bool {
    /// What stands beside the tabs (the sidebar and the page's margins), and a tab's least width.
    const BESIDE: f32 = 420.0;
    const LEAST: f32 = 190.0;
    (state.win_w - BESIDE) / (n as f32) < LEAST
}

/// What a page with tabs shows under them now: the page and the option's place.
pub(super) fn tab_at(state: &State) -> Option<(Section, usize)> {
    let at = match state.section {
        Section::Appearance => LookTab::ALL.iter().position(|t| *t == state.look_tab),
        Section::Capture => (CaptureTab::ALL.iter()).position(|t| *t == state.capture_tab),
        Section::Ai => ai::path(&state.draft.ai),
        Section::Help => Some(state.help_task),
        _ => None,
    };
    at.map(|i| (state.section, i))
}

/// `content`, what stands under a page's tabs: another option's comes in by the one motion.
fn under_tabs<'a>(state: &State, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    crate::shared::kit::page_turn::through(content, state.turning(true), state.scale)
}

/// `id`'s page.
pub fn of(id: Section) -> &'static Page {
    PAGES
        .iter()
        .find(|p| p.id == id)
        .expect("every section has a page")
}
