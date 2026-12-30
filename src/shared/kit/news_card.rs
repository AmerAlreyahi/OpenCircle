//! What a version changed for one tool (owner, 2026-12-30: design 7): an accent-toned box, a line a
//! change, new ones with an accent dot. And that dot, for the list of tools.
use super::text::text;
use super::themes::c;
use super::tokens::{Role, radius};
use super::{dir, tile};
use iced::widget::{Space, column, container};
use iced::{Border, Center, Color, Element, Fill};

const DOT: f32 = 8.0;

pub struct Line {
    pub text: &'static str,
    /// New (the accent's dot), or better or fixed (a quiet one).
    pub new: bool,
}

/// A small dot in `colour`.
pub fn dot<'a, Message: 'a>(colour: Color) -> Element<'a, Message> {
    container(Space::new())
        .width(DOT)
        .height(DOT)
        .style(move |_| container::Style {
            background: Some(colour.into()),
            border: Border::default().rounded(DOT / 2.0),
            ..container::Style::default()
        })
        .into()
}

pub fn news_card<'a, Message: 'a>(title: String, lines: &[Line]) -> Element<'a, Message> {
    let head = container(text(Role::ROW_TITLE, title))
        .width(Fill)
        .align_x(dir::start());
    let mut body = column![head].spacing(8.0);
    for line in lines {
        let colour = match line.new {
            true => c().accent,
            false => c().text_muted,
        };
        let words = container(text(Role::ROW_DESC, line.text))
            .width(Fill)
            .align_x(dir::start());
        body = body.push(
            dir::row([dot(colour), words.into()])
                .spacing(10.0)
                .align_y(Center),
        );
    }
    container(body)
        .width(Fill)
        .padding([14.0, 16.0])
        .style(|_| container::Style {
            background: Some(tile::tint().into()),
            border: Border::default().rounded(radius::CARD),
            ..container::Style::default()
        })
        .into()
}
