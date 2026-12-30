//! The main window's shell (called OpenCircle; design approved by the owner, 2026-12-28): our own title
//! bar (logo, name, version; at the right the pill when something needs the user, the bell, Report a
//! problem and the caption buttons), the sidebar of `PAGES` with Help at its foot, and the page on the
//! one card. No lines: a fill or a gap parts things.
use crate::shared::kit::icon::Icon;
use crate::shared::whats_new;
use iced::widget::tooltip::Position;
use iced::widget::{Space, column, container, row};
use iced::{Center, Element, Fill, Padding};

use super::news;
use super::state::{Message, Panel, Section, State};
use super::{notices, pages, previews};
use crate::shared::app_language::{S, count, tr};
use crate::shared::kit::button::{Kind, button, cancel, label};
use crate::shared::kit::chip::{Tone, status, tag};
use crate::shared::kit::crossfade;
use crate::shared::kit::floating_card::floating_card;
use crate::shared::kit::header::{regular_with_chip, tools};
use crate::shared::kit::icon_button::{State as Look, icon_button};
use crate::shared::kit::modal;
use crate::shared::kit::motion;
use crate::shared::kit::nav_card::{Between, Entry, Foot, nav_card};
use crate::shared::kit::notice_panel::{self, bell};
use crate::shared::kit::page_head::page_head;
use crate::shared::kit::scroll::{floating, quiet};
use crate::shared::kit::text::sub;
use crate::shared::kit::tokens::settings::{self, CONTENT_MAX, CONTENT_PAD, GUTTER};
use crate::shared::kit::tokens::{Role, space};
use crate::shared::kit::tooltip::{Why, hint};
use crate::t;

/// The window's 1 px rim (none when maximised: the screen's edge is the edge).
const RIM: f32 = 1.0;
/// The longest the header pill's line gets (characters), before "…".
const PILL_MAX: usize = 22;

/// The page's content box (the tests find its width by this id).
pub(super) const PAGE_ID: &str = "settings-page";
/// The wide-window preview column beside the content (tests check the centred group).
pub(super) const PREVIEW_COL_ID: &str = "settings-preview-col";
/// The page's first content card (the preview column's card starts level with it).
pub(super) const CONTENT_CARD_ID: &str = "settings-content-card";

/// The title bar's chip: this version.
const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

pub fn view(state: &State, maximised: bool) -> Element<'_, Message> {
    // the whole window in the app's language and direction (the title bar below is never mirrored)
    let _dir = crate::shared::kit::dir::scope(crate::shared::app_language::rtl());
    let logo = crate::shared::kit::logo::logo(16);
    // (what they opened says its name: no tooltip over it)
    let report = icon_button(
        Icon::Flag.glyph(),
        Look {
            active: state.reporting,
            focused: false,
        },
        Some(Message::ReportOpen),
    );
    let header = regular_with_chip(
        logo,
        crate::shared::APP,
        tag(VERSION),
        row![
            pill(state),
            tools(vec![
                match state.notices_open {
                    true => bell(0, true, Message::Notices),
                    false => hint(
                        bell(notices::unseen(state), false, Message::Notices),
                        t!(no_title),
                        Why::Icon,
                        Position::Bottom,
                    ),
                },
                match state.reporting {
                    true => report,
                    false => hint(report, t!(ab_report), Why::Icon, Position::Bottom),
                },
            ]),
        ]
        .spacing(space::GAP)
        .align_y(Center),
        Some(maximised),
        Message::Caption,
    );
    // on the calm pane: the sidebar, and the page on its card
    let cards = crate::dir_row![nav(state), page(state)]
        .spacing(GUTTER)
        .height(Fill);
    // (the page's end side is the floating scrollbar's lane: `scroll::LANE` instead of the gutter)
    let pad = Padding::new(GUTTER).top(0.0);
    let pad = match crate::shared::kit::dir::rtl() {
        true => pad.left(0.0),
        false => pad.right(0.0),
    };
    let body: Element<'_, Message> = container(cards).padding(pad).height(Fill).into();
    // the bell's or the flag's panel hangs over the page, in one place (owner, 2026-12-30); a press
    // anywhere else closes it
    let panel = state.panel().map(|(which, open)| {
        let panel = match which {
            Panel::Notices => notices::view(state),
            Panel::Report => notices::hang(report_panel()),
        };
        crossfade::dropping(panel, open, state.scale)
    });
    // (always a stack: a page that changes its place in the tree is scrolled back to its top)
    let mut layers = iced::widget::stack![body];
    if let Some(panel) = panel {
        let away = Space::new().width(Fill).height(Fill);
        // (on its way out it holds nothing back any more)
        let away: Element<'_, Message> = match state.notices_open || state.reporting {
            true => iced::widget::mouse_area(away)
                .on_press(Message::Dismiss)
                .into(),
            false => away.into(),
        };
        layers = layers.push(away).push(panel);
    }
    let body = layers;
    let mut main = column![body];
    if state.asking_close {
        main = main.push(close_question());
    }
    let rim = if maximised { 0.0 } else { RIM };
    // Tab / Shift+Tab walk the sidebar, then the page (`kit::focus`)
    crate::shared::kit::focus::scope(
        crate::shared::kit::floating_card::pane(column![header, main], 0.0)
            .padding(rim)
            .width(Fill)
            .height(Fill),
    )
}

/// "Report a problem" (owner, 2026-11-18): copy the diagnostics (the accent: the report
/// needs them), then report; nothing is sent.
fn report_panel<'a>() -> Element<'a, Message> {
    let body = column![
        sub(Role::ROW_DESC, t!(ab_trouble_desc)).line_height(1.5),
        // the buttons sit in the middle of the popup (owner, 2026-11-25)
        modal::buttons(vec![
            crate::shared::kit::button::regular(t!(ab_diag), true, Some(Message::CopyDiagnostics)),
            crate::shared::kit::button::regular(t!(ab_report), false, Some(Message::ReportProblem)),
        ]),
    ]
    .spacing(space::PAGE[1])
    .align_x(crate::shared::kit::dir::start());
    notice_panel::framed(Icon::Flag, t!(ab_trouble), None, body)
}

/// The header pill, only when something needs the user (owner, 2026-10-29:
/// changes save by themselves, so "Auto-save active" / "Saved" say nothing).
fn pill_line(state: &State) -> Option<(String, Tone)> {
    let n = state.problems.len();
    let (line, tone) = if n > 0 {
        let forms = [
            S::win_pill_one,
            S::win_pill_two,
            S::win_pill_few,
            S::win_pill_many,
        ];
        (count(n, forms), Tone::Error)
    } else if let Some(notice) = &state.notice {
        (notice.clone(), Tone::Error)
    } else if state.asking_close {
        (t!(win_ask_close).into(), Tone::Error)
    } else {
        return None;
    };
    Some((cut(&line), tone))
}

fn pill(state: &State) -> Element<'_, Message> {
    match pill_line(state) {
        Some((line, tone)) => status(line, tone),
        None => Space::new().into(),
    }
}

fn cut(line: &str) -> String {
    match line.chars().count() > PILL_MAX {
        true => line.chars().take(PILL_MAX - 1).chain(['…']).collect(),
        false => line.to_string(),
    }
}

fn nav(state: &State) -> Element<'_, Message> {
    let shown: Vec<_> = pages::visible(&state.draft.labs).collect();
    let items: Vec<Entry<'static>> = (shown.iter())
        .map(|p| Entry {
            label: tr(p.title),
            glyph: p.glyph,
            tail: p.badge.map(tr),
            dot: news::page(p.id).is_some_and(whats_new::waits),
            group: p.group,
        })
        .collect();
    // (a page with no row of its own highlights the row its content lives in)
    let home = |id| match id {
        Section::TextReading => Section::Look,
        Section::History => Section::Privacy,
        id => id,
    };
    let active = shown.iter().position(|p| p.id == home(state.section));
    let ids: Vec<_> = shown.iter().map(|p| p.id).collect();
    let names = [t!(gr_app), t!(gr_tools), t!(gr_you)];
    let between = match state.draft.appearance.sidebar_names {
        true => Between::Names(names),
        false => Between::Gap,
    };
    nav_card(
        &items,
        active,
        between,
        move |i| Message::Section(ids[i]),
        Foot {
            label: t!(nav_help),
            glyph: Icon::Help.glyph(),
            keys: &["F1"],
            dot: whats_new::waits(whats_new::Page::Help),
            active: state.section == Section::Help,
            on_press: Message::Section(Section::Help),
        },
    )
}

fn page(state: &State) -> Element<'_, Message> {
    let wide = state.win_w >= settings::WIDE;
    let page = pages::of(state.section);
    // A3+: "See how it works" / "Hide the demo" accent link with chevron (wide window shows clip in a column)
    let see = previews::opener(state)
        .filter(|_| !wide)
        .map(|(key, open)| {
            let text = if open { t!(c_hide_demo) } else { t!(c_see_how) };
            crate::shared::kit::page_head::link_chevron(text, Message::Preview(key, !open))
        });
    let head = page_head(page.glyph, tr(page.title), tr(page.line), see);
    // (the wide window's preview column starts as far down as the first card: as tall as this)
    let head_twin = page_head(page.glyph, tr(page.title), tr(page.line), None);
    let editing = state.section == Section::Translate && state.glossaries.is_editing();
    // (the glossary editor is a sub-page: no preview over it)
    let clip = previews::view(state, wide).filter(|_| !editing);
    let (above, beside) = match wide {
        true => (None, clip),
        false => (clip, None),
    };
    let body = column![]
        .push((!page.splash && !page.own_head).then_some(head))
        .push(news::card(state))
        .push(column![
            // (with its gap, so what is under it moves in one go)
            above.map(|clip| {
                let clip = container(clip).padding(Padding::ZERO.bottom(settings::SECTION_GAP));
                motion::fold(clip, state.demo_open())
            }),
            container(crate::shared::kit::setting_row::highlighting(
                state.marked.as_deref(),
                || match page.sectioned {
                    true => (page.view)(state),
                    false => crate::shared::kit::section::framed((page.view)(state)),
                },
            ))
            .id(CONTENT_CARD_ID),
        ])
        .spacing(settings::SECTION_GAP)
        .align_x(crate::shared::kit::dir::start());
    // Content and (on wide windows) the preview column form ONE horizontally centred group. Only
    // the content scrolls: the preview column stays put beside it (sticky, design A5).
    // (the scroll area is `CARD_INSET` clear of the card's edge: that much less padding in it)
    let inset = crate::shared::kit::scroll::CARD_INSET;
    let top = CONTENT_PAD[0] - inset;
    let pad = Padding::from([top, CONTENT_PAD[1]]).bottom(settings::CONTENT_PAD_BOTTOM - inset);
    let page_col = container(body).id(PAGE_ID).width(Fill);
    let inside: Element<'_, Message> = match beside {
        Some(clip) => {
            let page_w = CONTENT_MAX - 2.0 * CONTENT_PAD[1];
            let clip_w = settings::CLIP_COLUMN - 2.0 * settings::CLIP_PAD_X;
            // side padding only on the outer side: the side facing the preview is the 24 px gap
            let side = CONTENT_PAD[1];
            let pad_beside = if crate::shared::kit::dir::rtl() {
                pad.left(0.0)
            } else {
                pad.right(0.0)
            };
            let page = quiet(container(page_col).padding(pad_beside).width(Fill))
                .id(super::search::PAGE)
                .shows(state.section as u64)
                .width(page_w + side)
                .height(Fill);
            let group = crate::dir_row![
                page,
                // the same outer side padding as the content, so the group stays centred
                container(
                    column![
                        crate::shared::kit::height_of::height_of(head_twin, page_w),
                        container(clip).id(PREVIEW_COL_ID).width(clip_w)
                    ]
                    .spacing(settings::SECTION_GAP)
                )
                .padding(if crate::shared::kit::dir::rtl() {
                    Padding::ZERO.top(top).left(side)
                } else {
                    Padding::ZERO.top(top).right(side)
                }),
            ]
            .spacing(settings::CLIP_GAP)
            .height(Fill);
            container(group)
                .center_x(Fill)
                .width(Fill)
                .height(Fill)
                .into()
        }
        None => {
            let centered = container(
                container(page_col)
                    .padding(pad)
                    .max_width(CONTENT_MAX)
                    .width(Fill),
            )
            .center_x(Fill)
            .width(Fill);
            quiet(centered)
                .id(super::search::PAGE)
                .shows(state.section as u64)
                .width(Fill)
                .height(Fill)
                .into()
        }
    };
    let inside: Element<'_, Message> = crate::shared::kit::scroll::inset(inside).into();
    // (a splash page: the glow behind, the scroll over it)
    let inside = match page.splash {
        true => iced::widget::stack![super::pages::about::glow(), inside].into(),
        false => inside,
    };
    // (another page: it comes in from its side)
    let turn = crate::shared::kit::page_turn::through(inside, state.turning(false), state.scale);
    let inside: Element<'_, Message> = turn;
    // (always a stack, as above)
    let content = iced::widget::stack![inside]
        .push(previews::maximised(state))
        .width(Fill)
        .height(Fill);
    // the bar floats in the window margin beside the card (`scroll::floating`)
    // the wheel scrolls the page from anywhere in its area: what the scroll area itself
    // doesn't cover (the margins, a wide window's preview column) passes it on
    iced::widget::mouse_area(floating(
        floating_card(content).width(Fill).height(Fill).clip(true),
    ))
    .on_scroll(Message::Wheel)
    .into()
}

/// Closing with changes that can't be saved yet: Save / Discard / Keep editing.
fn close_question<'a>() -> Element<'a, Message> {
    let b = |s, m| button(label(s), Kind::Elevated, Some(m));
    container(
        crate::dir_row![
            Space::new().width(Fill),
            b(t!(win_discard), Message::CloseDiscard),
            cancel(
                label(t!(win_keep_editing)),
                Kind::Elevated,
                Message::CloseKeep
            ),
            b(t!(win_save), Message::CloseSave),
        ]
        .spacing(space::GAP)
        .align_y(Center),
    )
    .padding(Padding::from(space::PAGE))
    .into()
}
