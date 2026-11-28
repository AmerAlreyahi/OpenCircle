//! `.oc-keycap`: one key of a shortcut, 24 px tall, radius 6, `keycap` with a
//! 1 px `keycap_border` edge and a 2 px one under it, mono 11 / 500.
use iced::widget::{container, text};
use iced::{Border, Color, Element, Fill, Padding};

use super::button::faded;
use super::text::font;
use super::themes::c;
use super::tokens::{Role, radius, size};

/// The key's label, filling its cell (`width: 100%`).
pub fn keycap<'a, Message: 'a>(label: impl Into<String>) -> Element<'a, Message> {
    cap(
        label.into(),
        1.0,
        size::KEYCAP_H,
        super::text::size(Role::KEYCAP),
    )
}

/// The small cap inside a pill (a switch's key letter): 16 px tall, 10 px letter, the same
/// edge, face and mono face as `keycap`.
pub fn small<'a, Message: 'a>(label: impl Into<String>) -> Element<'a, Message> {
    cap(label.into(), 1.0, SMALL_H, 10.0)
}

/// The small cap's height.
pub const SMALL_H: f32 = 16.0;

/// A key of a row that is off: the cap at 38 %.
pub fn dimmed<'a, Message: 'a>(label: impl Into<String>) -> Element<'a, Message> {
    cap(
        label.into(),
        0.38,
        size::KEYCAP_H,
        super::text::size(Role::KEYCAP),
    )
}

fn cap<'a, Message: 'a>(label: String, alpha: f32, height: f32, px: f32) -> Element<'a, Message> {
    let fade = move |colour: Color| faded(colour, alpha);
    // the edge is the outer box showing round the face: 1 px, 2 px below
    let face = container(
        text(label)
            .size(px)
            .font(font(Role::KEYCAP))
            .color(fade(c().text)),
    )
    .center(Fill)
    .style(move |_| container::Style {
        background: Some(fade(c().keycap).into()),
        border: Border::default().rounded(radius::KEYCAP - 1.0),
        ..container::Style::default()
    });
    container(face)
        .padding(Padding::new(1.0).bottom(2.0))
        .width(Fill)
        .height(height)
        .style(move |_| container::Style {
            background: Some(fade(c().keycap_border).into()),
            border: Border::default().rounded(radius::KEYCAP),
            ..container::Style::default()
        })
        .into()
}
