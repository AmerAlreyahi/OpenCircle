//! The main window's sidebar (owner, 2026-12-28: open, no card behind it and no lines): the pages as
//! icon + label rows, a gap between their groups (or the group's name over it), the open one a soft
//! accent fill with a thin accent bar at its start edge; Help with its key alone at the foot.
//! `entry_list` is also a dialog's own page list, on a card, its groups parted by hairlines.
use super::tile;
use iced::widget::{Space, button, column, container};
use iced::{Border, Center, Element, Fill, Padding};

use super::divider::divider;
use super::icon::glyph as icon_glyph;
use super::keycap::keycap;
use super::scroll::scroll;
use super::text::{muted, sub, text};
use super::themes::c;
use super::tokens::settings::NAV;
use super::tokens::{Role, radius, size};

/// One page in the list.
#[derive(Debug, Clone, Copy)]
pub struct Entry<'a> {
    pub label: &'a str,
    /// A lucide glyph.
    pub glyph: char,
    /// A small chip at the row's end: a count, "Exp".
    pub tail: Option<&'a str>,
    /// An accent dot at its end: something new on its page.
    pub dot: bool,
    /// Rows of one group sit together.
    pub group: u8,
}

/// What parts two groups.
#[derive(Debug, Clone, Copy)]
pub enum Between<'a> {
    Line,
    Gap,
    /// Each group's name over it, by its number.
    Names([&'a str; 3]),
}

/// The foot's item: its glyph and name, its keys, whether it is the open one, what a press sends.
pub struct Foot<'a, Message> {
    pub label: &'a str,
    pub glyph: char,
    pub keys: &'a [&'a str],
    pub dot: bool,
    pub active: bool,
    pub on_press: Message,
}

/// The list's vertical padding, the room of a hairline and of a gap between two groups, a group's
/// name, the gap between rows and the rows' height: what a caller sums to size a window for its rows.
pub const CARD_PAD_V: f32 = 10.0;
pub const SEPARATOR: f32 = 13.0;
pub const GROUP_GAP: f32 = 20.0;
pub const GROUP_NAME: f32 = 30.0;
pub const ROW_GAP: f32 = 2.0;
/// The card's horizontal padding.
pub const CARD_PAD_H: f32 = 8.0;
pub const ITEM: f32 = size::NAV_ITEM;

const BAR_W: f32 = 3.0;
const BAR_H: f32 = 18.0;
const ICON_GAP: f32 = 12.0;
const PAD: f32 = 8.0;

#[allow(clippy::too_many_arguments)]
fn item<'a, Message: Clone + 'a>(
    glyph: char,
    label: &'a str,
    tail: Option<&'a str>,
    dot: bool,
    keys: &'a [&'a str],
    active: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let tint = match active {
        true => c().accent,
        false => c().text_sub,
    };
    let bar = container(Space::new())
        .width(BAR_W)
        .height(BAR_H)
        .style(move |_| container::Style {
            // (the glide draws it while it travels)
            background: (active && !tile::gliding()).then(|| c().accent.into()),
            border: Border::default().rounded(BAR_W),
            ..container::Style::default()
        });
    let name = match active {
        true => text(Role::NAV, label),
        false => sub(Role::NAV, label),
    };
    let icon = icon_glyph(glyph, size::ICON).color(tint);
    let mut parts: Vec<Element<'a, Message>> = vec![
        bar.into(),
        icon.into(),
        name.into(),
        Space::new().width(Fill).into(),
    ];
    parts.extend(tail.map(super::chip::badge));
    parts.extend(dot.then(|| super::news_card::dot(c().accent)));
    // (a plain row: keys read left to right in every language)
    if !keys.is_empty() {
        parts.push(
            iced::widget::Row::with_children(keys.iter().map(|key| {
                let w = 8.0 + 7.0 * key.chars().count().max(2) as f32;
                Element::from(container(keycap(*key)).width(w))
            }))
            .spacing(2)
            .into(),
        );
    }
    let line = super::dir::row(parts)
        .spacing(ICON_GAP)
        .height(Fill)
        .align_y(Center);
    let body = super::tile::button(line)
        .chosen(active)
        .width(Fill)
        .height(ITEM)
        .padding(super::dir::pad(Padding {
            left: PAD - 4.0,
            right: PAD + 2.0,
            ..Padding::ZERO
        }))
        .style(move |_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: match (active, hot) {
                    (true, _) => Some(tile::tint().into()),
                    (false, true) => Some(tile::hover().into()),
                    _ => None,
                },
                border: Border::default().rounded(radius::TRACK),
                ..button::Style::default()
            }
        });
    super::focus::press(body, radius::TRACK, Some(on_press)).into()
}

/// The entries alone, the open one marked (`None`: none of them is open).
pub fn entry_list<'a, Message: Clone + 'a>(
    entries: &[Entry<'a>],
    active: Option<usize>,
    between: Between<'a>,
    on: impl Fn(usize) -> Message,
) -> iced::widget::Column<'a, Message> {
    let mut list = column![].spacing(ROW_GAP);
    for (i, e) in entries.iter().enumerate() {
        let first = i == 0;
        if first || entries[i - 1].group != e.group {
            let part: Option<Element<'a, Message>> = match between {
                Between::Line => (!first).then(|| {
                    container(divider())
                        .padding([(SEPARATOR - 1.0) / 2.0, 4.0])
                        .into()
                }),
                Between::Gap => (!first).then(|| Space::new().height(GROUP_GAP - ROW_GAP).into()),
                Between::Names(names) => names.get(e.group as usize).map(|name| {
                    container(muted(Role::META, *name))
                        .width(Fill)
                        .height(GROUP_NAME)
                        .align_x(super::dir::start())
                        .align_bottom(GROUP_NAME)
                        .padding(super::dir::pad(Padding::ZERO.left(PAD + 3.0).bottom(6.0)))
                        .into()
                }),
            };
            list = list.push(part);
        }
        list = list.push(item(
            e.glyph,
            e.label,
            e.tail,
            e.dot,
            &[],
            Some(i) == active,
            on(i),
        ));
    }
    list
}

/// `entry_list`, its chosen row gliding to the next one.
pub fn tools<'a, Message: Clone + 'a>(
    entries: &[Entry<'a>],
    active: Option<usize>,
    between: Between<'a>,
    on: impl Fn(usize) -> Message,
) -> Element<'a, Message> {
    let pill = tile::Pill {
        fill: tile::tint,
        edge: || iced::Color::TRANSPARENT,
        radius: radius::TRACK,
        bar: Some(tile::Bar {
            colour: || c().accent,
            size: iced::Size::new(BAR_W, BAR_H),
            inset: PAD - 4.0,
            rtl: super::dir::rtl(),
        }),
    };
    tile::glide(entry_list(entries, active, between, on), active, pill)
}

/// The sidebar, as tall as its room: `entries` (they scroll where the window is too low), the open
/// one `active`, `foot` at the bottom.
pub fn nav_card<'a, Message: Clone + 'a>(
    entries: &[Entry<'a>],
    active: Option<usize>,
    between: Between<'a>,
    on: impl Fn(usize) -> Message,
    foot: Foot<'a, Message>,
) -> Element<'a, Message> {
    let list = tools(entries, active, between, on);
    let foot = item(
        foot.glyph,
        foot.label,
        None,
        foot.dot,
        foot.keys,
        foot.active,
        foot.on_press,
    );
    container(column![scroll(list).height(Fill), foot].spacing(ROW_GAP))
        .padding(Padding::ZERO.top(CARD_PAD_V).bottom(CARD_PAD_V))
        .width(NAV)
        .height(Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::kit::testing::shot::Window;

    /// M-01: the sidebar's chosen row glides to the new page and the clock stops there.
    #[test]
    fn m01_the_sidebar_highlight_glides() {
        let entry = |label| Entry {
            label,
            glyph: '\u{e0a2}',
            tail: None,
            dot: false,
            group: 0,
        };
        let view = |active| {
            let entries = [entry("One"), entry("Two"), entry("Three")];
            let foot = Foot {
                label: "Foot",
                glyph: '\u{e0a2}',
                keys: &[],
                dot: false,
                active: false,
                on_press: (),
            };
            nav_card(&entries, Some(active), Between::Gap, |_| (), foot)
        };
        let mut w = Window::new(iced::Size::new(260.0, 260.0), 1.0);
        let mut at = |active, ms| w.frame(view(active), ms, None, &[]);
        assert!(!at(0, 0).moving);
        let start = at(2, 1000);
        let mid = at(2, 1060);
        let end = at(2, 1160);
        assert!(start.moving && mid.moving && !end.moving);
        assert!(start.px != mid.px && mid.px != end.px);
    }
}
