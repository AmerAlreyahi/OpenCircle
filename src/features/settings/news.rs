//! What this version changed on the open page (`shared::whats_new`; owner, 2026-12-30: design 7).
use super::state::{Message, Section, State};
use crate::shared::app_language::{S, fmt, tr};
use crate::shared::kit::news_card::{Line, news_card};
use crate::shared::whats_new::{self, Kind, Page};
use crate::t;
use iced::Element;

/// The page of `section` in the list of changes (a page kept inside another has none of its own).
pub(super) fn page(section: Section) -> Option<Page> {
    Some(match section {
        Section::General => Page::General,
        Section::Appearance => Page::Appearance,
        Section::Look => Page::Circle,
        Section::Ai => Page::Ai,
        Section::Translate => Page::Translate,
        Section::Capture => Page::Capture,
        Section::Help => Page::Help,
        _ => return None,
    })
}

/// The section "What's new" opens.
pub fn first() -> Option<Section> {
    let first = whats_new::first();
    let all = super::pages::PAGES.iter().map(|p| p.id);
    all.chain([Section::Help])
        .find(|s| first.is_some() && page(*s) == first)
}

/// The page came up: its card shows while it is open, its dot goes.
pub(super) fn look(state: &mut State) {
    state.news = page(state.section).filter(|p| whats_new::waits(*p));
    if let Some(page) = state.news {
        whats_new::seen(page);
    }
}

pub(super) fn card(state: &State) -> Option<Element<'_, Message>> {
    let lines: Vec<Line> = whats_new::on(state.news?)
        .map(|c| Line {
            text: tr(c.words),
            new: c.kind == Kind::New,
        })
        .collect();
    let title = fmt(S::wn_here, &[&whats_new::VERSION]);
    Some(news_card(title, &lines, (t!(wn_ok), Message::NewsSeen)))
}
