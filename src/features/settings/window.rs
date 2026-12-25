//! The Settings window's shell (`settings-window.js`): our own header (logo,
//! title, the pill when something needs the user, the caption buttons) across the window, the
//! one hairline under it (the sidebar's edge, also `kit::divider`, starts
//! there; owner, 2026-10-28), the sidebar of `PAGES`
//! with its gliding highlight, and the page. The page switches at once: the
//! design's rise (the whole page moving 14 px over 190 ms) redrew the whole
//! window every frame on the CPU renderer (laggy on a 4K screen); it returns
//! with the GPU renderer.
use crate::shared::kit::icon::Icon;
use iced::widget::{Space, column, container, mouse_area, row};
use iced::{Center, Element, Fill, Padding};

use super::state::{Message, State};
use super::{pages, previews};
use crate::shared::app_language::{S, count, fmt, tr};
use crate::shared::kit::button::{Kind, button, cancel, label};
use crate::shared::kit::chip::{Tone, status, tag};
use crate::shared::kit::floating_card::floating_card;
use crate::shared::kit::header::regular_with_chip;
use crate::shared::kit::modal;
use crate::shared::kit::motion;
use crate::shared::kit::nav_card::{Entry, Foot, nav_card};
use crate::shared::kit::page_head::page_head;
use crate::shared::kit::scroll::{floating, quiet};
use crate::shared::kit::search_card::{Hit, search_card};
use crate::shared::kit::text::sub;
use crate::shared::kit::tokens::settings::{self, CONTENT_MAX, CONTENT_PAD, GUTTER, SEARCH_W};
use crate::shared::kit::tokens::{Role, space};
use crate::shared::kit::tooltip::{Why, hint};
use crate::t;

/// The window's 1 px rim (none when maximised: the screen's edge is the edge).
const RIM: f32 = 1.0;
/// The longest the header pill's line gets (characters), before "…".
const PILL_MAX: usize = 22;
/// About how wide a header pill is per character, and its dot and padding (the search keeps clear of it).
const PILL_CHAR: f32 = 7.0;
const PILL_PAD: f32 = 28.0;
/// The caption buttons and the gap before them.
const BUTTONS: f32 = 3.0 * 46.0 + 8.0;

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
    let header = regular_with_chip(
        logo,
        t!(win_title),
        tag(VERSION),
        pill(state),
        Some(maximised),
        Message::Caption,
    );
    // the search sits EXACTLY on the window's middle (W107): a layer over the whole header, kept clear
    // of the title and of the buttons by the same margin on both sides, narrower when the window is
    let header = crate::shared::kit::header::with_centre(
        header,
        search_field(state),
        SEARCH_W,
        search_margin(state),
    );
    // two floating cards on the calm pane: the sidebar and the page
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
    // F13: the card hangs from the field, over the page
    let body = match search_hits(state) {
        // a click anywhere else (the page, the sidebar, empty space) closes the menu: a scrim
        // between them (the field is in the header, the card takes its own presses)
        Some(hits) if state.search.is_some() => {
            let away =
                mouse_area(Space::new().width(Fill).height(Fill)).on_press(Message::SearchClose);
            iced::widget::stack![body, away, hits].into()
        }
        // (folding back: the page is live under it at once)
        Some(hits) => iced::widget::stack![body, hits].into(),
        None => body,
    };
    let mut main = column![body];
    if state.asking_close {
        main = main.push(close_question());
    }
    let rim = if maximised { 0.0 } else { RIM };
    // Tab / Shift+Tab walk the sidebar, then the page (`kit::focus`)
    let window = crate::shared::kit::focus::scope(
        crate::shared::kit::floating_card::pane(column![header, main], 0.0)
            .padding(rim)
            .width(Fill)
            .height(Fill),
    );
    match state.reporting {
        true => modal::over(
            window,
            report_dialog(),
            settings::REPORT_W,
            Message::Dismiss,
        ),
        false => window,
    }
}

/// The header's search (Ctrl+K, or Ctrl+F, focuses it), centred on the window: a click or typing opens
/// it; no keys drawn in it (the tooltip names them).
fn search_field(state: &State) -> Element<'_, Message> {
    let query = state.search.as_ref().map_or("", |s| s.query.as_str());
    let field = crate::shared::kit::field::big_search(t!(win_search_ph), query)
        .id(super::search::FIELD)
        .on_input(Message::SearchInput)
        .on_submit(Message::SearchGo);
    // Closed: a click anywhere on the field opens the results at once (the field itself would eat
    // the press, so a layer over it takes it and `SearchOpen` focuses the field) and no tooltip
    // stays; open: the bare field takes the caret and the selection.
    if state.search.is_some() {
        return field.into();
    }
    let layer = mouse_area(Space::new().width(Fill).height(Fill)).on_press(Message::SearchOpen);
    hint(
        iced::widget::stack![field, layer],
        t!(win_search_ph),
        Why::Keys("Ctrl+K"),
        iced::widget::tooltip::Position::Bottom,
    )
}

/// The card under the field: the typed query's hits, or (open, nothing typed) "Most used" with the
/// current values; the chosen row marked, a hint line at its foot.
fn search_hits(state: &State) -> Option<Element<'_, Message>> {
    // (just closed: the card is still folding back, and takes no click)
    let live = state.search.is_some();
    let search = state.search.as_ref().or(state.folding.as_ref())?;
    let open = state
        .unfold
        .map_or(1.0, |s| s.at(std::time::Instant::now()));
    let typed = !search.query.trim().is_empty();
    let glyph_of = |s| pages::of(s).glyph;
    let (head, rows, total): (_, Vec<Hit<Message>>, usize) = match typed {
        false => (
            Some((t!(win_search_most), t!(win_search_type))),
            super::search::most_used(state)
                .into_iter()
                .enumerate()
                .map(|(i, q)| Hit {
                    glyph: q.glyph,
                    title: q.title,
                    marks: Vec::new(),
                    crumb: q.crumb,
                    value: q.value,
                    selected: i == search.at,
                    on_press: Message::QuickPick(i),
                })
                .collect(),
            0,
        ),
        true => {
            let all = search.all_hits().len();
            (
                None,
                search
                    .hits()
                    .iter()
                    .enumerate()
                    .map(|(i, e)| Hit {
                        glyph: glyph_of(e.section),
                        marks: search.marks(&e.title),
                        title: e.title.clone(),
                        crumb: match e.is_page {
                            true => String::new(),
                            false => e.page.to_string(),
                        },
                        value: None,
                        selected: i == search.at,
                        on_press: Message::SearchPick(i),
                    })
                    .collect(),
                all,
            )
        }
    };
    let count_text = match typed {
        true => fmt(S::win_search_count, &[&total]),
        false => String::new(),
    };
    let card = search_card(
        head,
        rows,
        t!(win_search_none),
        (t!(win_search_keys), count_text),
    );
    let card = motion::unfold(card, open, live);
    // under the field, as wide as it (it narrows with the window as the field does)
    let layer = container(iced::widget::opaque(
        container(card).max_width(SEARCH_W).width(Fill),
    ))
    .padding(Padding::from([0.0, search_margin(state)]).top(0.0))
    .width(Fill)
    .center_x(Fill);
    Some(layer.into())
}

/// "Report a problem" (owner, 2026-11-18): copy the diagnostics (the accent: the report
/// needs them), then report; nothing is sent.
fn report_dialog<'a>() -> Element<'a, Message> {
    modal::pad(vec![
        // the flag, then the title and the x (never mirrored, like the header)
        row![
            crate::shared::kit::icon::glyph(Icon::Flag.glyph(), settings::FLAG)
                .color(crate::shared::kit::themes::c().accent),
            modal::header(t!(ab_trouble), None, Message::Dismiss),
        ]
        .spacing(space::GAP)
        .align_y(Center)
        .into(),
        sub(Role::ROW_DESC, t!(ab_trouble_desc)).into(),
        // the buttons sit in the middle of the popup (owner, 2026-11-25)
        modal::buttons(vec![
            crate::shared::kit::button::regular(t!(ab_diag), true, Some(Message::CopyDiagnostics)),
            crate::shared::kit::button::regular(t!(ab_report), false, Some(Message::ReportProblem)),
        ]),
    ])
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

/// What the search keeps clear on each side of the window's middle: the title (left) and the buttons
/// with a shown pill (right), the same on both sides so it stays centred; the pill wins (the field
/// narrows, down to its icon and keys).
fn search_margin(state: &State) -> f32 {
    let pill = pill_line(state).map_or(0.0, |(line, _)| {
        line.chars().count() as f32 * PILL_CHAR + PILL_PAD
    });
    crate::shared::kit::header::CENTRE_MARGIN.max(BUTTONS + pill)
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
            group: p.group,
        })
        .collect();
    // (a page with no row of its own highlights the row its content lives in)
    let home = |id| match id {
        super::state::Section::TextReading => super::state::Section::Look,
        super::state::Section::History => super::state::Section::Privacy,
        id => id,
    };
    let active = shown
        .iter()
        .position(|p| p.id == home(state.section))
        .unwrap_or(0);
    let ids: Vec<_> = shown.iter().map(|p| p.id).collect();
    nav_card(
        &items,
        active,
        state.nav_open(),
        move |i| Message::Section(ids[i]),
        Foot {
            label: t!(ab_report),
            glyph: Icon::Flag.glyph(),
            keys: &[],
            on_press: Message::ReportOpen,
        },
        Foot {
            label: t!(win_collapse),
            glyph: Icon::PanelLeft.glyph(),
            keys: &["Ctrl", "B"],
            on_press: Message::ToggleNav,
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
    // (a new page: its head rises into place)
    let head = motion::rise(
        page_head(page.glyph, tr(page.title), tr(page.line), see),
        state.page_rise(),
    );
    // (the wide window's preview column starts as far down as the first card: as tall as this)
    let head_twin = page_head(page.glyph, tr(page.title), tr(page.line), None);
    let editing =
        state.section == super::state::Section::Translate && state.glossaries.is_editing();
    // (the glossary editor is a sub-page: no preview over it)
    let clip = previews::view(state, wide).filter(|_| !editing);
    let (above, beside) = match wide {
        true => (None, clip),
        false => (clip, None),
    };
    let body = column![]
        .push((!page.splash).then_some(head))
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
        .spacing(settings::SECTION_GAP);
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
    let content: Element<'_, Message> = match previews::maximised(state) {
        Some(ov) => iced::widget::stack![inside, ov]
            .width(Fill)
            .height(Fill)
            .into(),
        None => inside,
    };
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
