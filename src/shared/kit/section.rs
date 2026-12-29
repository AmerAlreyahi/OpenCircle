//! A page's section: a soft box on the page card (`themes::soft`: its fill alone, no outline and no
//! lines between rows; owner, 2026-12-28) with a small upper-case label over its rows.
use iced::widget::{Space, column, container};
use iced::{Border, Element, Fill};

use super::text::muted;
use super::themes::soft;
use super::tokens::{Role, settings};

/// `rows` under `label` (`None`: no label); `after` sits at the label's end ("See how it works").
pub fn section<'a, Message: 'a>(
    label: Option<&'a str>,
    after: Option<Element<'a, Message>>,
    rows: impl FnOnce() -> Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut list = column![];
    if label.is_some() || after.is_some() {
        let head = container(
            super::dir::row([
                muted(Role::SECTION, label.unwrap_or("")).into(),
                Space::new().width(Fill).into(),
            ])
            .push(after)
            .align_y(iced::Center),
        )
        .padding(
            iced::Padding::ZERO
                .top(settings::SECTION_HEAD_TOP)
                .bottom(settings::SECTION_HEAD_BOTTOM),
        );
        list = list.push(head);
    }
    for row in rows() {
        list = list.push(row);
    }
    container(list)
        .padding(settings::SECTION_PAD)
        .width(Fill)
        .style(|_| container::Style {
            background: Some(soft().into()),
            border: Border::default().rounded(settings::SECTION_RADIUS),
            ..container::Style::default()
        })
        .into()
}

/// `content` (rows that rule themselves) in the section box, no label: a page not yet laid out in
/// sections.
pub fn framed<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    section(None, None, || vec![content.into()])
}
