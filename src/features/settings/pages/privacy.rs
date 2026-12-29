//! Privacy (design approved by the owner, 2026-12-28): the answer first, links to the documents that
//! say it in full, what never leaves this PC, what is sent and only when, and what is kept here with
//! its switches. What is true today (docs/privacy.md); Labs features only while on.
use iced::widget::{column, container};
use iced::{Center, Element, Fill, Length};

use super::super::state::{Message, State};
use crate::features::settings::labs::Feature;
use crate::shared::app_language::{S, tr};
use crate::shared::kit::icon::Icon;
use crate::shared::kit::section::section;
use crate::shared::kit::text::{sub, text};
use crate::shared::kit::tokens::{Role, settings, space};
use crate::shared::kit::{card, dir, page_head, setting_row};
use crate::t;

const DOCS: &str = "https://github.com/AmerAlreyahi/OpenCircle/blob/main/docs";
const SOURCE: &str = "https://github.com/AmerAlreyahi/OpenCircle";

/// What stays: a name and one line.
const NEVER: [(S, S); 3] = [
    (S::pv_n1, S::pv_n1d),
    (S::pv_n2, S::pv_n2d),
    (S::pv_n3, S::pv_n3d),
];

/// What is sent: its icon, the feature, what goes, where. Ask AI sends the circled part (owner,
/// 2026-11-08), in the browser too.
type Sent = (Icon, S, S, S);
const SENT: [Sent; 6] = [
    (Icon::Search, S::pv_s1, S::pv_s1b, S::pv_s1c),
    (Icon::Chat, S::pv_s2, S::pv_s2b, S::pv_s2c),
    (Icon::Globe, S::pv_s3, S::pv_s3b, S::pv_s3c),
    (Icon::Translate, S::pv_s4, S::pv_s4b, S::pv_s4c),
    (Icon::Download, S::pv_s5, S::pv_s5b, S::pv_s5c),
    (Icon::Refresh, S::pv_s6, S::pv_s6b, S::pv_s6c),
];
/// Song search, while its Labs switch is on.
const SONG: Sent = (Icon::Music, S::p_song_a, S::p_song_b, S::p_song_c);

pub fn view(state: &State) -> Element<'_, Message> {
    // the search finds every line, also the one this state hides
    for (_, feature, what, to) in SENT.iter().chain([&SONG]) {
        setting_row::indexed(tr(*feature), &format!("{} {}", tr(*what), tr(*to)));
    }
    let link = |mark, words, url: String| page_head::hero_link(mark, words, Message::OpenLink(url));
    let links = crate::dir_row![
        link(Icon::FileText, t!(pv_detail), format!("{DOCS}/privacy.md")),
        link(Icon::Lock, t!(pv_security), format!("{DOCS}/SECURITY.md")),
        link(Icon::Code, t!(ab_src), SOURCE.to_string()),
    ]
    .spacing(space::PAGE[0]);
    let never = card::grid_spaced(
        NEVER.len(),
        settings::CARD_GAP,
        NEVER
            .iter()
            .map(|(name, line)| card::kept(tr(*name), tr(*line))),
    );
    let mut sent = SENT.to_vec();
    if state.draft.labs.has(Feature::Song) {
        sent.push(SONG);
    }
    column![
        page_head::hero(Icon::Shield, t!(pv_head), t!(pv_line), links.into()),
        section(Some(t!(pv_never)), None, || {
            vec![container(never).padding([settings::ROW_PAD_Y, 0.0]).into()]
        }),
        section(Some(t!(pv_sent)), None, || {
            sent.into_iter().map(line).collect()
        }),
        section(Some(t!(pv_kept)), None, || super::history::kept(state)),
    ]
    .spacing(settings::SECTION_GAP)
    .into()
}

/// One thing that is sent: what it is, what goes, and to whom.
fn line<'a>((mark, name, what, to): Sent) -> Element<'a, Message> {
    let part = |e: Element<'a, Message>, share| {
        container(e)
            .width(Length::FillPortion(share))
            .align_x(dir::start())
    };
    let named = crate::dir_row![
        crate::shared::kit::icon::icon(mark, crate::shared::kit::tokens::size::ICON)
            .color(crate::shared::kit::themes::c().accent),
        text(Role::ROW_TITLE, tr(name))
    ]
    .spacing(space::PAGE[0] * 0.75)
    .align_y(Center);
    let row = crate::dir_row![
        part(named.into(), 5),
        part(text(Role::NOTE, tr(what)).into(), 7),
        part(sub(Role::NOTE, tr(to)).into(), 6),
    ]
    .spacing(space::PAGE[0])
    .align_y(Center);
    setting_row::found(
        &[tr(name)],
        container(row)
            .padding([settings::ROW_PAD_Y, 0.0])
            .width(Fill),
    )
}
