//! The title bar's bell and the panel it opens (owner, 2026-12-28): a floating list under the bell, its
//! top and end edges on the page card's; no lines, a gap parts the entries. "All caught up" when empty.
use iced::widget::{Space, column, container, stack};
use iced::{Border, Center, Element, Fill, Padding};

use super::button::regular_round;
use super::icon::{Icon, glyph as icon_glyph};
use super::icon_button::{State, icon_button};
use super::surface::{Material, surface};
use super::text::{sub, text};
use super::themes::{c, on};
use super::tokens::{Role, radius, settings, size, space};
use super::{chip, dir, page_head, progress};

/// The panel's width, its padding, and between two entries.
pub const WIDTH: f32 = 380.0;
const PAD: f32 = 20.0;
const GAP: f32 = 22.0;
/// The words' start, after the icon.
const ICON_GAP: f32 = 16.0;
/// The disc under the bell while something is new.
const DISC: f32 = 34.0;

/// One entry: what happened, and what can be done about it.
pub struct Notice<'a, Message> {
    pub glyph: Icon,
    pub title: String,
    pub line: String,
    /// A download under way (0..1).
    pub share: Option<f32>,
    /// Its buttons, the first in the accent when `main`.
    pub actions: Vec<(&'a str, Message)>,
    pub main: bool,
}

/// The bell; `new` entries: filled with the accent and their number on it.
pub fn bell<'a, Message: Clone + 'a>(
    new: usize,
    open: bool,
    on_press: Message,
) -> Element<'a, Message> {
    if new == 0 {
        let look = State {
            active: open,
            focused: false,
        };
        return icon_button(Icon::Bell.glyph(), look, Some(on_press));
    }
    let face =
        container(icon_glyph(Icon::Bell.glyph(), size::ICON).color(on(c().accent))).center(DISC);
    let body = super::tile::button(face)
        .padding(0)
        .style(|_, _| iced::widget::button::Style {
            background: Some(c().accent.into()),
            border: Border::default().rounded(DISC / 2.0),
            ..iced::widget::button::Style::default()
        });
    let bell = super::focus::press(body, DISC / 2.0, Some(on_press));
    // (the number stands on the disc's upper edge, never mirrored: the title bar isn't)
    let number = container(chip::count(new)).width(DISC).align_right(DISC);
    stack![Element::from(bell), number].into()
}

fn entry<'a, Message: Clone + 'a>(n: Notice<'a, Message>) -> Element<'a, Message> {
    let mut words = column![
        text(Role::ROW_TITLE, n.title),
        sub(Role::ROW_DESC, n.line).line_height(1.5)
    ]
    .spacing(2)
    .width(Fill)
    .align_x(dir::start());
    if let Some(share) = n.share {
        words = words.push(container(progress::bar(share)).padding(Padding::ZERO.top(8)));
    }
    if !n.actions.is_empty() {
        let main = n.main;
        let buttons = n
            .actions
            .into_iter()
            .enumerate()
            .map(|(i, (word, m))| regular_round(word, main && i == 0, Some(m)));
        let row = dir::row(buttons).spacing(space::GAP);
        words = words.push(container(row).padding(Padding::ZERO.top(8)));
    }
    let tint = if n.main { c().accent } else { c().text_sub };
    dir::row([
        icon_glyph(n.glyph.glyph(), size::ICON).color(tint).into(),
        words.into(),
    ])
    .spacing(ICON_GAP)
    .into()
}

/// The words the panel says itself.
pub struct Words<'a> {
    pub title: &'a str,
    pub clear: &'a str,
    pub none: &'a str,
    pub none_d: &'a str,
}

/// The panel; `clear` empties it (`None`: nothing that can be cleared).
pub fn panel<'a, Message: Clone + 'a>(
    notices: Vec<Notice<'a, Message>>,
    words: Words<'a>,
    clear: Option<Message>,
    most: f32,
) -> Element<'a, Message> {
    let body: Element<'a, Message> = match notices.is_empty() {
        true => container(
            column![
                icon_glyph(Icon::Check.glyph(), settings::EMPTY_GLYPH).color(c().accent),
                text(Role::ROW_TITLE, words.none),
                sub(Role::ROW_DESC, words.none_d),
            ]
            .spacing(space::GAP)
            .align_x(Center),
        )
        .center_x(Fill)
        .padding([settings::EMPTY_PAD_Y, 0.0])
        .into(),
        false => super::scroll::scroll(column(notices.into_iter().map(entry)).spacing(GAP)).into(),
    };
    let clear = clear.map(|m| page_head::link(words.clear, m));
    framed(
        Icon::Bell,
        words.title,
        clear,
        container(body).max_height(most),
    )
}

/// A panel under one of the title bar's icons: its `mark` and `title` (`tail` at the end), then `body`.
pub fn framed<'a, Message: Clone + 'a>(
    mark: Icon,
    title: &'a str,
    tail: Option<Element<'a, Message>>,
    body: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let head = dir::row([
        icon_glyph(mark.glyph(), size::ICON)
            .color(c().text_sub)
            .into(),
        text(Role::ROW_TITLE, title).into(),
        Space::new().width(Fill).into(),
    ])
    .push(tail)
    .height(super::segmented::TRACK_H)
    .spacing(ICON_GAP)
    .align_y(Center);
    let all = column![head, body.into()].spacing(space::PAGE[0].min(12.0));
    iced::widget::opaque(
        surface(Material::Menu, radius::DROPDOWN, all)
            .padding(PAD)
            .width(WIDTH),
    )
}
