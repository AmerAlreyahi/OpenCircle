//! The Help page's parts (owner's design, 2026-12-28): a task in the list, a numbered step, and a
//! question that opens its answer in place.
use iced::widget::{Space, button, column, container};
use iced::{Border, Center, Element, Fill};

use super::icon::{Icon, glyph as icon_glyph};
use super::text::{sub, text};
use super::themes::c;
use super::tokens::{Role, radius, settings, size, space};
use super::{dir, tile};

/// The number's disc.
const DISC: f32 = 24.0;
/// A task row's padding, and between its icon, words and chevron.
const PAD: [f32; 2] = [10.0, 12.0];
const GAP: f32 = 12.0;

fn bare(status: button::Status, chosen: bool, rounded: f32) -> button::Style {
    let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: match (chosen, hot) {
            (true, _) => Some(tile::tint().into()),
            (false, true) => Some(tile::hover().into()),
            _ => None,
        },
        border: Border::default().rounded(rounded),
        ..button::Style::default()
    }
}

/// One thing to do: its icon, name, one line, and a chevron towards the steps; `chosen`: they show.
pub fn task<'a, Message: Clone + 'a>(
    glyph: char,
    title: impl iced::widget::text::IntoFragment<'a>,
    line: impl iced::widget::text::IntoFragment<'a>,
    chosen: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let words = column![
        text(Role::ROW_TITLE, title),
        sub(Role::ROW_DESC, line).line_height(1.5)
    ]
    .spacing(2)
    .align_x(dir::start());
    let on = match dir::rtl() {
        true => Icon::ChevronLeft,
        false => Icon::ChevronRight,
    };
    let row = dir::row([
        icon_glyph(glyph, size::ICON).color(c().accent).into(),
        container(words).width(Fill).align_x(dir::start()).into(),
        icon_glyph(on.glyph(), size::ICON_SMALL)
            .color(c().text_sub)
            .into(),
    ])
    .spacing(GAP)
    .align_y(Center);
    let body = tile::button(row)
        .chosen(chosen)
        .width(Fill)
        .padding(PAD)
        .style(move |_, status| bare(status, chosen, radius::CARD));
    super::focus::press(body, radius::CARD, Some(on_press)).into()
}

/// Step number `n` (from 1) of a task.
pub fn step<'a, Message: 'a>(n: usize, words: String) -> Element<'a, Message> {
    let disc = container(text(Role::META, n.to_string()))
        .center(DISC)
        .style(|_| container::Style {
            background: Some(tile::raised().into()),
            border: Border::default().rounded(DISC / 2.0),
            ..container::Style::default()
        });
    dir::row([
        disc.into(),
        container(text(Role::MENU, words).line_height(1.5))
            .width(Fill)
            .align_x(dir::start())
            .into(),
    ])
    .spacing(GAP)
    .align_y(Center)
    .into()
}

/// A question; `open` shows its answer under it.
pub fn question<'a, Message: Clone + 'a>(
    title: &'a str,
    answer: impl iced::widget::text::IntoFragment<'a>,
    open: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let mark = match open {
        true => Icon::ChevronUp,
        false => Icon::ChevronDown,
    };
    let line = dir::row([
        container(text(Role::MENU, title))
            .width(Fill)
            .align_x(dir::start())
            .into(),
        icon_glyph(mark.glyph(), size::ICON_SMALL)
            .color(c().text_sub)
            .into(),
    ])
    .spacing(GAP)
    .align_y(Center);
    let head = tile::button(line)
        .width(Fill)
        .padding([PAD[0], 0.0])
        .style(|_, status| bare(status, false, radius::CONTROL));
    let head = super::focus::press(head, radius::CONTROL, Some(on_press));
    let answer = open.then(|| {
        container(sub(Role::ROW_DESC, answer).line_height(dir::line(1.6)))
            .width(Fill)
            .align_x(dir::start())
            .padding(iced::Padding::ZERO.bottom(PAD[0]))
    });
    column![Element::from(head)].push(answer).into()
}

/// A soft box round a task's steps (`themes::soft`, as a section's, padded all round).
pub fn panel<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .padding(settings::SECTION_PAD[1])
        .width(Fill)
        .style(|_| container::Style {
            background: Some(super::themes::soft().into()),
            border: Border::default().rounded(settings::SECTION_RADIUS),
            ..container::Style::default()
        })
        .into()
}

/// A task's name with its keys at the end.
pub fn heading<'a, Message: 'a>(title: &'a str, keys: Vec<String>) -> Element<'a, Message> {
    let caps = iced::widget::Row::with_children(keys.into_iter().map(|k| {
        let w = 8.0 + 7.0 * k.chars().count().max(2) as f32;
        Element::from(container(super::keycap::keycap(k)).width(w))
    }))
    .spacing(space::TRACK_GAP);
    dir::row([
        text(Role::CONCARD_OK_HEAD, title).into(),
        Space::new().width(Fill).into(),
        caps.into(),
    ])
    .align_y(Center)
    .into()
}
