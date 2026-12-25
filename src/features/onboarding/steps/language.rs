//! Your language (step 1, owner 2026-11-10): the language picker's list
//! (search, Suggested, A-Z; the OS language preselected; each language in
//! its own name, its name in the app's language beside it) beside two cards
//! (owner, 2026-12-25): "Your language" (the app's too when it speaks it:
//! picking Arabic or German turns onboarding into it at once) and "Translate
//! into", which follows it until picked by itself. The list is the chosen
//! card's. Under them, which local model the first translation downloads
//! (nothing is downloaded before that, nothing is sent).
use iced::Element;
use iced::widget::{Space, column};

use super::super::flow::{Message, State};
use crate::features::text_reading::screens::model_download::mb;
use crate::features::translate::lang::{self, AUTO};
use crate::features::translate::mt;
use crate::shared::app_language::{S, fmt, language_name, name_in_sentence};
use crate::shared::kit::card::{card, value_card};
use crate::shared::kit::dir;
use crate::shared::kit::text::{paragraph, sub};
use crate::shared::kit::tokens::{Role, space};
use crate::t;

pub fn view(state: &State) -> Element<'_, Message> {
    let draft = state.settings.draft();
    let target = &draft.translate.target;
    let pick = |into: bool, title, code: &str, desc| {
        let name = lang::find(code).map_or(language_name(code), |l| l.native);
        value_card(title, name, desc, state.into == into, Message::Into(into))
    };
    let words = column![
        pick(false, t!(o_lang), &draft.general.language, t!(o_lang_desc)),
        pick(true, t!(o_into), target, t!(o_into_desc)),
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
