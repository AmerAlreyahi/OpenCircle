//! A line of an answer in the chat's text size, for its setting (AI and Search).
use iced::widget::container;
use iced::{Border, Element, Fill};

use super::text::text;
use super::themes::c;
use super::tokens::{Role, radius, space};

/// `words` at `zoom` (1.0 = the chat's own size) on a well, as an answer stands in the chat.
pub fn line<'a, Message: 'a>(words: &'a str, zoom: f32) -> Element<'a, Message> {
    let size = super::text::size(Role::CHAT) * zoom;
    container(text(Role::CHAT, words).size(size))
        .padding([space::PAGE[1] * 0.7, space::PAGE[1] * 0.8])
        .width(Fill)
        .align_x(super::dir::start())
        .style(|_| container::Style {
            background: Some(c().card_idle.into()),
            border: Border::default().rounded(radius::CARD),
            ..container::Style::default()
        })
        .into()
}
