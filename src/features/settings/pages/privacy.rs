//! Privacy (`settings-window.js` "PRIVACY"): what leaves this PC, for each
//! feature, and where it goes, as a card with three columns; what is true
//! today (docs/privacy.md), Labs features only while on.
use iced::widget::{column, container};
use iced::{Element, Fill, Length};

use super::super::state::{Message, State};
use crate::features::settings::labs::Feature;
use crate::shared::app_language::{S, tr};
use crate::shared::kit::dir;
use crate::shared::kit::divider::divider;
use crate::shared::kit::section::section;
use crate::shared::kit::setting_row;
use crate::shared::kit::text::{sub, text};
use crate::shared::kit::tokens::{Role, space};
use crate::t;

/// (feature, what leaves your PC, where it goes). Ask AI with no key sends
/// the circled part too (owner, 2026-11-08): the browser posts the crop.
const ROWS: [(S, S, S); 7] = [
    (S::p_r1a, S::p_r1b, S::p_r1c),
    (S::p_r2a, S::p_r3b, S::p_r2c),
    (S::p_r3a, S::p_r3b, S::p_r3c),
    (S::p_r4a, S::p_r4b, S::p_r4c),
    (S::p_r5a, S::p_nothing, S::p_here),
    (S::p_r6a, S::p_nothing, S::p_here),
    (S::p_r7a, S::p_r7b, S::p_r7c),
];

const SONG: (S, S, S) = (S::p_song_a, S::p_song_b, S::p_song_c);
const ONLINE: (S, S, S) = (S::p_online_a, S::p_online_b, S::p_online_c);
/// Ask AI's web search, while it is on (`ai.web_search`).
const WEB: (S, S, S) = (S::p_web_a, S::p_web_b, S::p_web_c);

pub fn view(state: &State) -> Element<'_, Message> {
    // the search finds every line, also those this state hides
    for (feature, leaves, goes) in ROWS.iter().chain([&SONG, &ONLINE, &WEB]) {
        setting_row::indexed(tr(*feature), &format!("{} {}", tr(*leaves), tr(*goes)));
    }
    let mut lines = ROWS.to_vec();
    if state.draft.labs.has(Feature::Song) {
        lines.insert(lines.len() - 1, SONG);
    }
    lines.insert(lines.len() - 1, ONLINE);
    if state.draft.ai.web_search == Some(true) {
        lines.insert(lines.len() - 1, WEB);
    }
    let cells = |a: Element<'static, Message>, b, c| {
        container(
            crate::dir_row![
                container(a)
                    .width(Length::FillPortion(3))
                    .align_x(dir::start()),
                container(b)
                    .width(Length::FillPortion(4))
                    .align_x(dir::start()),
                container(c)
                    .width(Length::FillPortion(4))
                    .align_x(dir::start()),
            ]
            .spacing(space::GAP),
        )
        .padding([space::ROW_Y, 0.0])
    };
    let head = |s| sub(Role::CARD_TITLE, s).into();
    // (a hit on a line this state hides marks the table's head)
    let hidden: Vec<&str> = [SONG, ONLINE, WEB]
        .iter()
        .filter(|line| !lines.contains(line))
        .map(|line| tr(line.0))
        .collect();
    let mut table = column![setting_row::found(
        &hidden,
        cells(head(t!(p_h1)), head(t!(p_h2)), head(t!(p_h3)))
    )];
    for (feature, leaves, goes) in lines {
        table = table.push(divider()).push(setting_row::found(
            &[tr(feature)],
            cells(
                text(Role::CONTROL, tr(feature)).into(),
                sub(Role::NOTE, tr(leaves)).into(),
                sub(Role::NOTE, tr(goes)).into(),
            ),
        ));
    }
    column![
        section(Some(t!(p_h2)), None, || vec![table.width(Fill).into()]),
        section(Some(t!(pv_kept)), None, || super::history::kept(state)),
        section(None, None, || vec![super::history::clear_all(state)]),
    ]
    .spacing(crate::shared::kit::tokens::settings::SECTION_GAP)
    .into()
}
