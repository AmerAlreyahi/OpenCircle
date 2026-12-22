//! Your language (step 1, owner 2026-11-10): the language picker's list
//! (search, Suggested, A-Z; the OS language preselected; each language in
//! its own name, its name in the app's language beside it) beside what the
//! pick means: text is translated into it, and which local model the first
//! translation downloads (nothing is downloaded before that, nothing is
//! sent). The pick is the app language too when the app speaks it (picking
//! Arabic or German turns onboarding into it at once).
use iced::Element;
use iced::widget::{Space, column};

use super::super::flow::{Message, State};
use crate::features::text_reading::screens::model_download::mb;
use crate::features::translate::lang::{self, AUTO};
use crate::features::translate::mt;
use crate::shared::app_language::{S, fmt, name_in_sentence};
use crate::shared::kit::card::card;
use crate::shared::kit::dir;
use crate::shared::kit::text::{paragraph, sub, text};
use crate::shared::kit::tokens::{Role, space};
use crate::t;

pub fn view(state: &State) -> Element<'_, Message> {
    let target = &state.settings.draft().translate.target;
    let words = column![
        card(
            column![
                text(Role::ROW_TITLE, t!(o_lang)),
                paragraph(sub(Role::ROW_DESC, t!(o_lang_desc)).line_height(dir::line(1.5))),
            ]
            .spacing(space::GAP / 2.0)
            .align_x(dir::start())
        ),
        card(paragraph(
            sub(Role::ROW_DESC, model_note(target)).line_height(dir::line(1.5))
        )),
    ]
    .spacing(space::GAP)
    .width(iced::Fill);
    let mut parts = vec![words.into(), Space::new().width(space::GAP).into()];
    parts.extend(state.picker.list().map(|l| l.map(Message::Language)));
    dir::row(parts).width(iced::Fill).into()
}

/// Which local model translating into `target` downloads the first time,
/// and its size (English text: the most common source).
pub(crate) fn model_note(target: &str) -> String {
    let name = name_in_sentence(target);
    if lang::find(target).is_some_and(|l| l.code == "en") {
        return t!(o_model_en).into();
    }
    let label = |p: &mt::Pair| {
        fmt(
            S::o_model_pair,
            &[&name_in_sentence(p.source), &name_in_sentence(p.target)],
        )
    };
    match mt::next("en", target) {
        Some(p) if p.missing_bytes() == 0 => fmt(S::o_model_here, &[&label(p)]),
        Some(p) => fmt(S::o_model_dl, &[&label(p), &mb(p.missing_bytes())]),
        None if mt::available(AUTO, target) => fmt(S::o_model_into, &[&name]),
        None => fmt(S::o_model_none, &[&name]),
    }
}
