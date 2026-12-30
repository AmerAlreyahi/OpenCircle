//! General (`settings-window.js` "GENERAL"): what Enter does, start with the
//! OS, the save folder, updates.
use crate::shared::app_language::{S, count, fmt, tr};
use crate::t;
use iced::widget::tooltip::Position;
use iced::widget::{column, container};
use iced::{Center, Element, Fill};

use super::super::state::{Message, State, UpdateLine, issue};
use crate::shared::config::{DefaultAction, TouchButton};
use crate::shared::kit::button::{Kind, button, label, labelled, labelled_width};
use crate::shared::kit::choice_card::{Choice, Mark, choice_cards};
use crate::shared::kit::field::field;
use crate::shared::kit::icon::Icon;
use crate::shared::kit::section::section;
use crate::shared::kit::segmented::{boolean, boolean_with};
use crate::shared::kit::setting_row::{self, title};
use crate::shared::kit::slider::sizes;
use crate::shared::kit::text::error;
use crate::shared::kit::tokens::{Role, space};
use crate::shared::kit::tooltip::{Why, hint, tip};

fn off_on() -> [&'static str; 2] {
    [t!(c_off), t!(c_on)]
}

pub fn view(state: &State) -> Element<'_, Message> {
    let general = &state.draft.general;
    let actions = [
        (
            DefaultAction::Lens,
            Mark::Glyph(Icon::Search.glyph()),
            t!(g_default_search),
            t!(g_default_search_d),
        ),
        (
            DefaultAction::Ai,
            Mark::Logo,
            t!(g_default_ai),
            t!(g_default_ai_d),
        ),
    ];
    let cards: Vec<_> = (actions.iter())
        .map(|&(_, mark, title, desc)| Choice { mark, title, desc })
        .collect();
    // (Copy text and Copy image are offered no more: whoever has one keeps it until they pick)
    let chosen = (actions.iter())
        .position(|a| a.0 == general.default_action)
        .unwrap_or(usize::MAX);
    let default = setting_row::block(
        title(t!(g_default)),
        t!(g_default_desc),
        choice_cards(&cards, chosen, move |i| {
            Message::DefaultAction(actions[i].0)
        }),
    );
    let basics = section(Some(t!(gp_basics)), None, || {
        vec![language_row(state), start_row(state), default]
    });
    // A-01: Wayland has no button (an app can't place a window there)
    let quick = (!state.wayland).then(|| {
        section(Some(t!(l_touch)), None, || {
            let key = state.slots().find(|slot| match slot {
                super::super::state::Slot::Quick(i) => {
                    state.draft.quick_actions[*i].action == "quick-button"
                }
                super::super::state::Slot::Capture => false,
            });
            let mut rows = vec![touch_button_row(state), touch_size_row(state)];
            rows.extend(key.map(|slot| super::shortcuts::row(state, slot)));
            rows
        })
    });
    let updates = section(Some(t!(us_updates)), None, || {
        // the Store copy has no switch: the Store updates it
        let mut rows = vec![updates_row(state)];
        if !crate::shared::platform::package::packaged() {
            rows.push(update_row(state));
        }
        rows
    });
    column![basics]
        .push(quick)
        .push(updates)
        .push(tips_card(state))
        .spacing(crate::shared::kit::tokens::settings::SECTION_GAP)
        .into()
}

/// Tips (R-17): "Show tips", and the welcome tour again.
fn tips_card(state: &State) -> Element<'_, Message> {
    section(Some(t!(gp_tips)), None, || {
        vec![
            setting_row::row(
                title(t!(g_tips_show)),
                t!(g_tips_show_d),
                switch(t!(g_tips_show), state.draft.tips.show, Message::ShowTips),
            ),
            welcome_row(),
        ]
    })
}

/// F11: after the migration replaced a Studio folder: one line, dismissible (Capture's Saving).
pub(super) fn folder_note_row(state: &State) -> Element<'_, Message> {
    let folder = state.draft.general.save_folder.as_str();
    let old = state.draft.general.folder_note.as_str();
    setting_row::row(
        title(crate::shared::app_language::fmt(
            S::g_folder_note,
            &[&folder],
        )),
        crate::shared::app_language::fmt(S::g_folder_note_d, &[&old]),
        setting_row::action(
            t!(g_folder_note_ok),
            crate::shared::kit::button::Kind::Elevated,
            Some(Message::DismissFolderNote),
        ),
    )
}

/// F6: the welcome tour again.
fn welcome_row<'a>() -> Element<'a, Message> {
    setting_row::row(
        title(t!(g_welcome)),
        t!(g_welcome_desc),
        setting_row::action(
            t!(g_welcome_again),
            crate::shared::kit::button::Kind::Elevated,
            Some(Message::ShowWelcome),
        ),
    )
}

/// App language (owner, 2026-11-11): "Your language (…)" (follows the
/// onboarding pick; the default), then each language in its own name. A
/// pick speaks at once in every window (no restart).
fn language_row(state: &State) -> Element<'_, Message> {
    use crate::shared::app_language::{CHOICES, Choice};
    let now = CHOICES
        .into_iter()
        .find(|c| c.0 == state.draft.general.app_language)
        .unwrap_or(Choice(""));
    setting_row::row(
        title(t!(g_lang)),
        t!(g_lang_desc),
        crate::shared::kit::dropdown::dropdown(&CHOICES, Some(now), "", Message::AppLanguage),
    )
}

/// A-01: the floating touch button, Off | On.
fn touch_button_row(state: &State) -> Element<'_, Message> {
    let on = state.draft.general.touch_button == TouchButton::On;
    setting_row::row(
        title(t!(l_touch_show)),
        t!(l_touch_d),
        boolean(t!(l_touch_show), off_on(), on, Message::TouchButton),
    )
}

/// The four sizes, smallest first, and their names (Latin letters in every language).
const SIZES: [crate::shared::config::WidgetSize; 4] = {
    use crate::shared::config::WidgetSize::{L, M, S, Xl};
    [S, M, L, Xl]
};

fn size_names() -> &'static [&'static str] {
    thread_local!(static NAMES: std::cell::OnceCell<&'static [&'static str]> = const { std::cell::OnceCell::new() });
    // (the same words in every language: read once)
    NAMES.with(|n| {
        *n.get_or_init(|| {
            Box::leak(Box::new([
                t!(g_size_s),
                t!(g_size_m),
                t!(g_size_l),
                t!(g_size_xl),
            ]))
        })
    })
}

fn size_at(size: crate::shared::config::WidgetSize) -> usize {
    SIZES.iter().position(|s| *s == size).unwrap_or(1)
}

/// A-02: the Quick button's size, S to XL or Auto (by the screen it is on).
pub(in crate::features::settings) fn touch_size_row(state: &State) -> Element<'_, Message> {
    let now = state.draft.general.touch_button_size;
    let at = size_at(now.unwrap_or_default());
    // Auto pressed again keeps the size it stands on
    let auto = match now {
        None => Message::TouchButtonSize(Some(SIZES[at])),
        Some(_) => Message::TouchButtonSize(None),
    };
    setting_row::row(
        title(t!(l_touch_size)),
        t!(l_touch_size_d),
        sizes(
            size_names(),
            at,
            Some((t!(t_auto), now.is_none(), auto)),
            |i| Message::TouchButtonSize(Some(SIZES[i.min(3)])),
        ),
    )
}

/// Widget size (W-02): S to XL for every floating widget (Appearance).
pub(in crate::features::settings) fn widget_size_row(state: &State) -> Element<'_, Message> {
    let at = size_at(state.draft.general.widget_size);
    setting_row::row(
        title(t!(g_widget_size)),
        t!(g_widget_size_d),
        sizes(size_names(), at, None, |i| {
            Message::WidgetSize(SIZES[i.min(3)])
        }),
    )
}

/// Updates: what waits and when GitHub last answered; Check now, or the
/// waiting update's What's new and Restart now (Get it where the user installs it).
pub(in crate::features::settings) fn updates_words(state: &State) -> (String, String) {
    let waiting = (state.update_waiting.as_ref()).map(|(v, how)| (v.as_str(), *how));
    use crate::shared::update::{Head, Say};
    let last = match &state.update_status {
        Some(UpdateLine::Answer(a)) => Some(a),
        _ => None,
    };
    let (head, line) = crate::shared::update::status(
        waiting,
        env!("CARGO_PKG_VERSION"),
        state.update_checked,
        last,
        std::time::SystemTime::now(),
    );
    let head = match head {
        Head::Out(v) => fmt(S::up_out, &[&v]),
        Head::Ready(v) => fmt(S::up_ready, &[&v]),
        Head::Updates => t!(us_updates).to_string(),
    };
    let line = match (&state.update_status, line) {
        (Some(UpdateLine::Checking), _) => t!(key_checking).to_string(),
        _ if matches!(
            &state.update_waiting,
            Some((_, crate::shared::update::How::Store))
        ) =>
        {
            t!(up_line_store).to_string()
        }
        // a package manager owns this copy: say who updates it (added for stores)
        (_, Say::GetIt | Say::Have(..)) if crate::shared::update::managed_by().is_some() => {
            managed_words(crate::shared::update::managed_by()).to_string()
        }
        (_, Say::GetIt) => t!(up_line_getit).to_string(),
        (_, Say::Have(v, when)) => fmt(S::us_have, &[&v, &when_words(when)]),
        (_, Say::Answer(a)) => answer_words(&a),
    };
    (head, line)
}

fn updates_row(state: &State) -> Element<'_, Message> {
    use crate::shared::update::How;
    let waiting = (state.update_waiting.as_ref()).map(|(v, how)| (v.as_str(), *how));
    let (head, line) = updates_words(state);
    let control: Element<'_, Message> = match waiting {
        // the Store copy has nothing to check (the Store updates it): no button
        None if crate::shared::platform::package::packaged() => iced::widget::Space::new().into(),
        None => setting_row::action(
            t!(g_updates_check),
            Kind::Elevated,
            Some(Message::CheckUpdate),
        ),
        Some((_, how)) => {
            let (glyph, words) = match how {
                How::Restart => (Icon::Restart, t!(g_restart_now)),
                How::Setup => (Icon::Shield, t!(g_restart_now)),
                How::GetIt => (Icon::External, t!(g_get_it)),
                How::Store => (Icon::External, t!(up_open_store)),
            };
            let main = labelled(
                glyph.glyph(),
                words,
                labelled_width(words),
                Kind::Accent,
                false,
                Some(Message::RestartToUpdate),
            );
            // (the Store gives no notes)
            let notes = (how != How::Store)
                .then(|| button(label(t!(g_whats_new)), Kind::Quiet, Some(Message::WhatsNew)));
            container(
                crate::dir_row![]
                    .push(notes)
                    .push(main)
                    .spacing(space::GAP * 2.0)
                    .align_y(Center),
            )
            .align_right(Fill)
            .into()
        }
    };
    setting_row::row(title(head), line, control)
}

/// "Updates are managed by <who>" (added for stores).
fn managed_words(by: Option<crate::shared::update::Manager>) -> &'static str {
    use crate::shared::update::Manager;
    match by {
        Some(Manager::Winget) => t!(up_managed_winget),
        Some(Manager::Scoop) => t!(up_managed_scoop),
        Some(Manager::Store) => t!(up_managed_store),
        _ => t!(up_managed_other),
    }
}

/// When the last check was, in the app's language.
fn when_words(when: crate::shared::update::When) -> String {
    use crate::shared::update::When;
    match when {
        When::Never => t!(us_never).into(),
        When::JustNow => t!(us_just).into(),
        When::Minutes(n) => fmt(S::us_min, &[&n]),
        When::Hours(n) => fmt(S::us_hours, &[&n]),
        When::Yesterday => t!(us_yesterday).into(),
        When::Days(n) => count(
            n as usize,
            [
                S::us_days_one,
                S::us_days_two,
                S::us_days_few,
                S::us_days_many,
            ],
        ),
    }
}

/// What a check found, in the app's language.
fn answer_words(a: &crate::shared::update::Answer) -> String {
    use crate::shared::update::Answer;
    match a {
        Answer::Wait(s) => fmt(S::ua_wait, &[&s.div_ceil(60)]),
        Answer::Unreachable => t!(ua_unreachable).into(),
        Answer::Out(v) => fmt(S::ua_out, &[v]),
        Answer::Ready(v) => fmt(S::ua_ready, &[v]),
        Answer::UpToDate(v) => fmt(S::ua_current, &[v]),
        Answer::DevBuild => t!(ua_dev).into(),
        Answer::Store => t!(up_managed_store).into(),
        Answer::NoFolder => t!(ua_nofolder).into(),
        Answer::Unverified(v) => fmt(S::ua_unverified, &[v]),
    }
}

fn switch<'a>(name: &str, on: bool, m: fn(bool) -> Message) -> Element<'a, Message> {
    boolean(name, off_on(), on, m)
}

/// Start with the OS (Settings, and onboarding's last step).
pub fn start_row(state: &State) -> Element<'_, Message> {
    // the Store copy: Windows can hold the startup task off (Settings > Apps > Startup)
    use crate::shared::platform::package::{Held, startup_held};
    let held = startup_held();
    setting_row::row(
        title(tr(START_LABEL)),
        match held {
            Held::No => t!(g_start_desc),
            Held::Off => t!(g_start_blocked),
            Held::On => t!(g_start_policy),
        },
        match held {
            Held::No => switch(
                tr(START_LABEL),
                state.draft.general.autostart,
                Message::Autostart,
            ),
            // Windows holds it (the user in Startup settings, or a policy): shown as it is, read-only
            Held::Off => boolean_with(tr(START_LABEL), off_on(), false, None),
            Held::On => boolean_with(tr(START_LABEL), off_on(), true, None),
        },
    )
}

/// Keep OpenCircle up to date (Settings, and onboarding's first step).
pub fn update_row(state: &State) -> Element<'_, Message> {
    setting_row::row(
        title(t!(g_update)),
        t!(g_update_desc),
        switch(
            t!(g_update),
            state.draft.update.auto == Some(true),
            Message::AutoUpdate,
        ),
    )
}

/// Where Save starts (General and Snip: the one folder).
pub(super) fn folder_row(state: &State) -> Element<'_, Message> {
    let folder = state.draft.general.save_folder.as_str();
    setting_row::row(
        title(t!(cap_pictures)),
        t!(cap_pictures_d),
        folder_control(
            state,
            t!(cap_pictures),
            folder,
            crate::features::circle::actions::save::default_folder(),
            "general.save_folder",
            Message::BrowseFolder,
            Message::ClearFolder,
        ),
    )
}

/// A folder field with Browse… and Reset (Capture's three folders); `default` is what an empty one means.
pub(super) fn folder_control<'a>(
    state: &'a State,
    name: &'static str,
    folder: &'a str,
    default: Option<std::path::PathBuf>,
    problem: &str,
    browse_to: Message,
    reset_to: Message,
) -> Element<'a, Message> {
    let shown = match folder.is_empty() {
        true => default.map_or_else(
            || t!(g_folder_system).into(),
            |p| p.to_string_lossy().into_owned(),
        ),
        false => shorten(folder),
    };
    let value = container(field(
        &shown,
        None::<fn(String) -> Message>,
        browse_to.clone(),
    ))
    .width(Fill);
    let value = if folder.is_empty() || shorten(folder) == folder {
        tip(value, name, Position::Top)
    } else {
        hint(value, name, Why::Cut(folder), Position::Top)
    };
    let browse = button(label(t!(c_browse)), Kind::Elevated, Some(browse_to));
    let reset = button(
        label(t!(c_reset)),
        Kind::Elevated,
        (!folder.is_empty()).then_some(reset_to),
    );
    let mut col = column![setting_row::field_with(
        value,
        [
            tip(
                browse,
                format!("{name}: {}", t!(g_folder_tip_browse)),
                Position::Bottom,
            ),
            tip(
                reset,
                format!("{name}: {}", t!(g_folder_tip_reset)),
                Position::Bottom,
            ),
        ],
    )]
    .spacing(space::GAP);
    if let Some(e) = issue(&state.problems, problem) {
        col = col.push(error(Role::ROW_DESC, e));
    }
    col.into()
}

/// A long folder path cut in the middle so it fits its field.
fn shorten(path: &str) -> String {
    // the field beside Browse… and Reset in the control column
    const MAX: usize = 20;
    let n = path.chars().count();
    if n <= MAX {
        return path.to_string();
    }
    let tail: String = path.chars().skip(n - (MAX - 1)).collect();
    format!("…{tail}")
}

/// The Start-with-the-OS switch's label (Settings and onboarding).
pub const START_LABEL: S = if cfg!(windows) {
    S::g_start_win
} else {
    S::g_start_linux
};
