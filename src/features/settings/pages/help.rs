//! Help (F1; design approved by the owner, 2026-12-28): the one search (what you want to do, and
//! every setting), the popular tasks, and beside them the chosen one's steps with its clip, Try it
//! now and the common problems. Nothing here needs the internet but a clip's first download.
use iced::Element;
use iced::widget::{Space, column, container};

use super::super::previews::{self, player};
use super::super::state::{Message, Section, State, key_labels};
use crate::shared::app_language::{S, fmt, fold, tr};
use crate::shared::config::Config;
use crate::shared::kit::button::{Kind, button, label};
use crate::shared::kit::icon::Icon;
use crate::shared::kit::text::{muted, sub};
use crate::shared::kit::tokens::{Role, settings as size, space};
use crate::shared::kit::{guide, hero, page_head, section, setting_row};
use crate::shared::platform::tray::Entry;
use crate::t;

/// One thing people come to do.
pub struct Task {
    glyph: Icon,
    title: S,
    line: S,
    /// What Try it now starts; its key is the first step's and the heading's.
    pub entry: Entry,
    /// The preview whose clips show it (`previews::HEROES`), and which of them.
    pub hero: &'static str,
    clip: &'static str,
    /// The steps after "Press <key>".
    steps: &'static [S],
    questions: [(S, S); 2],
}

/// Most wanted first.
pub const TASKS: [Task; 6] = [
    Task {
        glyph: Icon::CircleArrowOut,
        title: S::hs_t,
        line: S::hs_d,
        entry: Entry::Circle,
        hero: "look",
        clip: "circle-1",
        steps: &[S::hs_2, S::hs_3],
        questions: [(S::hs_q1, S::hs_a1), (S::hs_q2, S::hs_a2)],
    },
    Task {
        glyph: Icon::Scissors,
        title: S::hp_t,
        line: S::hp_d,
        entry: Entry::Snip,
        hero: "snip",
        clip: "snip-long",
        steps: &[S::hp_2, S::hp_3, S::hp_4],
        questions: [(S::hp_q1, S::hp_a1), (S::hp_q2, S::hp_a2)],
    },
    Task {
        glyph: Icon::Table,
        title: S::hx_t,
        line: S::hx_d,
        entry: Entry::Circle,
        hero: "ai",
        clip: "ai-chat",
        steps: &[S::hx_2, S::hx_3, S::hx_4],
        questions: [(S::hx_q1, S::hx_a1), (S::hx_q2, S::hx_a2)],
    },
    Task {
        glyph: Icon::Translate,
        title: S::ht_t,
        line: S::ht_d,
        entry: Entry::Translate,
        hero: "translate",
        clip: "translate-page",
        steps: &[S::ht_2, S::ht_3],
        questions: [(S::ht_q1, S::ht_a1), (S::ht_q2, S::ht_a2)],
    },
    Task {
        glyph: Icon::Video,
        title: S::hr_t,
        line: S::hr_d,
        entry: Entry::RecordVideo,
        hero: "snip",
        clip: "snip-blur",
        steps: &[S::hr_2, S::hr_3],
        questions: [(S::hr_q1, S::hr_a1), (S::hr_q2, S::hr_a2)],
    },
    Task {
        glyph: Icon::Text,
        title: S::hc_t,
        line: S::hc_d,
        entry: Entry::Circle,
        hero: "text_reading",
        clip: "text",
        steps: &[S::hc_2, S::hc_3],
        questions: [(S::hc_q1, S::hc_a1), (S::hc_q2, S::hc_a2)],
    },
];

/// The task whose steps show.
pub fn chosen(state: &State) -> &'static Task {
    &TASKS[state.help_task.min(TASKS.len() - 1)]
}

fn keys(task: &Task, config: &Config) -> Vec<String> {
    key_labels(&task.entry.shortcut(config).unwrap_or_default())
}

/// The tasks a query asks for: every word of it in the task's words.
fn tasks(query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(fold).collect();
    (0..TASKS.len())
        .filter(|&i| {
            let t = &TASKS[i];
            let own = [t.title, t.line];
            let all: Vec<String> = (own.iter().chain(t.steps)).map(|s| fold(tr(*s))).collect();
            words
                .iter()
                .all(|w| all.iter().any(|s| s.contains(w.as_str())))
        })
        .collect()
}

pub fn view(state: &State) -> Element<'_, Message> {
    let query = state.search.as_ref().map_or("", |s| s.query.as_str());
    let field = crate::shared::kit::field::big_search(t!(he_ph), query)
        .id(super::super::search::FIELD)
        .on_input(Message::SearchInput)
        .on_submit(Message::SearchGo);
    let both = crate::dir_row![
        container(list(state, query)).width(size::HELP_LIST),
        super::under_tabs(state, steps(state))
    ]
    .spacing(size::SECTION_GAP);
    let stuck = section::section(None, None, || {
        vec![setting_row::row(
            setting_row::title(t!(he_stuck)),
            t!(he_stuck_d),
            setting_row::action(t!(ab_report), Kind::Elevated, Some(Message::ReportOpen)),
        )]
    });
    column![field, both, stuck]
        .spacing(size::SECTION_GAP)
        .into()
}

/// The popular tasks; with a query, the tasks and the settings that match it.
fn list<'a>(state: &'a State, query: &'a str) -> Element<'a, Message> {
    let row = |i: usize| {
        let t = &TASKS[i];
        let on = i == state.help_task;
        guide::task(
            t.glyph.glyph(),
            tr(t.title),
            tr(t.line),
            on,
            Message::HelpTask(i),
        )
    };
    let typed = !query.trim().is_empty();
    let shown: Vec<usize> = match typed {
        true => tasks(query),
        false => (0..TASKS.len()).collect(),
    };
    let hits = state
        .search
        .as_ref()
        .filter(|_| typed)
        .map_or(Vec::new(), |s| s.hits());
    let head =
        |s: &'a str| container(muted(Role::SECTION, s)).padding([space::GAP, size::CARD_GAP]);
    let mut all = column![];
    if !shown.is_empty() {
        all = all.push(head(if typed { t!(nav_help) } else { t!(he_popular) }));
    }
    for i in &shown {
        all = all.push(row(*i));
    }
    if !hits.is_empty() {
        all = all.push(head(t!(he_found)));
    }
    let at = state.search.as_ref().map_or(0, |s| s.at);
    for (i, e) in hits.iter().enumerate() {
        let place = match e.is_page {
            true => String::new(),
            false => e.page.to_string(),
        };
        let glyph = super::of(e.section).glyph;
        all = all.push(guide::task(
            glyph,
            e.title.clone(),
            place,
            i == at,
            Message::SearchPick(i),
        ));
    }
    match (typed, shown.is_empty() && hits.is_empty()) {
        (true, true) => {
            all.push(container(sub(Role::ROW_DESC, t!(he_none))).padding(size::CARD_GAP))
        }
        (true, false) => all,
        _ => all.push(
            container(page_head::link(
                t!(he_keys),
                Message::Section(Section::Shortcuts),
            ))
            .width(iced::Fill)
            .align_x(crate::shared::kit::dir::start())
            .padding([space::GAP, size::CARD_GAP]),
        ),
    }
    .into()
}

/// The chosen task: its name and keys, its clip, the steps, Try it now and the common problems.
fn steps(state: &State) -> Element<'_, Message> {
    let task = chosen(state);
    let keys = keys(task, &state.draft);
    let first = match keys.is_empty() {
        true => t!(he_tray).to_string(),
        false => fmt(S::he_press, &[&keys.join("+")]),
    };
    let lines = std::iter::once(first).chain(task.steps.iter().map(|s| tr(*s).to_string()));
    let mut all = column![guide::heading(tr(task.title), keys), stage(state, task)]
        .spacing(size::SECTION_GAP);
    all =
        all.push(column(lines.enumerate().map(|(i, s)| guide::step(i + 1, s))).spacing(space::GAP));
    all = all.push(button(
        label(t!(he_try)),
        Kind::Accent,
        Some(Message::Try(task.entry)),
    ));
    let mut wrong = column![
        muted(Role::SECTION, t!(he_wrong)),
        Space::new().height(space::GAP)
    ]
    .align_x(crate::shared::kit::dir::start());
    for (i, (q, a)) in task.questions.iter().enumerate() {
        let open = state.help_open == Some(i);
        wrong = wrong.push(guide::question(tr(*q), tr(*a), open, Message::HelpOpen(i)));
    }
    guide::panel(all.push(wrong))
}

/// The clip: playing once it is on this PC, else its still with Watch.
fn stage<'a>(state: &'a State, task: &'static Task) -> Element<'a, Message> {
    let player = (state.players.iter()).find(|(k, _)| *k == task.hero);
    let on_disk = player.is_some_and(|(_, p)| p.on_disk());
    let frame = (player
        .filter(|_| on_disk)
        .and_then(|(_, p)| p.frame().cloned()))
    .or_else(|| player::picture(task.clip));
    let watch = match (on_disk, state.fetching.contains(&task.hero)) {
        (true, _) => None,
        (_, true) => Some((t!(c_downloading), None)),
        _ => Some((t!(he_watch), Some(Message::Fetch(task.hero)))),
    };
    let note = state
        .failed
        .contains(&task.hero)
        .then(|| tr(previews::FAILED));
    hero::stage(
        frame,
        (state.stage.clone(), state.scale, state.win_h),
        watch,
        note,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every task has its clip's still, and a query finds a task by any word of its steps.
    #[test]
    fn tasks_have_their_picture_and_are_found_by_their_words() {
        for t in &TASKS {
            assert!(player::still(t.clip).is_some(), "{}", t.clip);
            assert!(previews::HEROES.iter().any(|h| h.key == t.hero));
        }
        assert_eq!(tasks("mouse wheel"), [1]);
        assert_eq!(tasks("PDF"), [5]);
        assert_eq!(tasks("excel table"), [2]);
        assert!(tasks("zzz").is_empty());
    }
}
