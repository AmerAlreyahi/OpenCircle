//! Settings round 2: the sidebar card. Pages as icon + label rows in hairline-separated groups, the open
//! one a soft accent fill with a thin accent bar at its start edge; a tail (a count, "Exp") at the row's
//! end; at the foot "Report a problem" and "Collapse" with its keys. Collapsed it is icons only
//! (`tokens::settings::NAV_THIN`), each with its name as a tooltip.
use super::tile;
use iced::widget::{Space, button, column, container};
use iced::{Border, Center, Element, Fill, Padding};

use super::divider::divider;
use super::floating_card::floating_card;
use super::icon::glyph as icon_glyph;
use super::keycap::keycap;
use super::scroll::scroll;
use super::text::{sub, text};
use super::themes::c;
use super::tokens::settings::{NAV, NAV_THIN};
use super::tokens::{Role, radius, size};
use super::tooltip::{Why, hint};

/// One page in the list.
#[derive(Debug, Clone, Copy)]
pub struct Entry<'a> {
    pub label: &'a str,
    /// A lucide glyph.
    pub glyph: char,
    /// A small chip at the row's end: a count, "Exp".
    pub tail: Option<&'a str>,
    /// Rows of one group sit together; a hairline lies between groups.
    pub group: u8,
}

/// A foot item: its glyph and name, what pressing it sends, and its keys (Collapse: "Ctrl", "B").
pub struct Foot<'a, Message> {
    pub label: &'a str,
    pub glyph: char,
    pub keys: &'a [&'a str],
    pub on_press: Message,
}

/// The card's vertical padding, a hairline's room (its padding and the line), the gap between
/// rows and the rows' height: what a caller sums to size a card for its rows.
pub const CARD_PAD_V: f32 = 10.0;
pub const SEPARATOR: f32 = 13.0;
pub const ROW_GAP: f32 = 2.0;
/// The card's horizontal padding.
pub const CARD_PAD_H: f32 = 8.0;
pub const ITEM: f32 = size::NAV_ITEM;

const BAR_W: f32 = 3.0;
const BAR_H: f32 = 18.0;
const ICON_GAP: f32 = 12.0;
const PAD: f32 = 8.0;

fn item<'a, Message: Clone + 'a>(
    glyph: char,
    label: &'a str,
    tail: Option<&'a str>,
    keys: &'a [&'a str],
    active: bool,
    open: f32,
    on_press: Message,
) -> Element<'a, Message> {
    // 0 = icons only; between, the wide row cut at the card's width, its words fading
    let collapsed = open <= 0.0;
    let moving = !collapsed && open < 1.0;
    let tint = match active {
        true => c().accent,
        false => c().text_sub,
    };
    let icon = icon_glyph(glyph, size::ICON).color(tint);
    let line: Element<'a, Message> = if collapsed {
        container(icon).center(Fill).into()
    } else {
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
        let name = match moving {
            true => {
                let ink = if active { c().text } else { c().text_sub };
                // anchored beside its icon (right to left: at the right), so the card
                // cuts its far end and it never runs over the icon
                let side = match super::dir::rtl() {
                    true => iced::widget::text::Alignment::Right,
                    false => iced::widget::text::Alignment::Left,
                };
                name.color(ink.scale_alpha(open))
                    .wrapping(iced::widget::text::Wrapping::None)
                    .width(Fill)
                    .align_x(side)
            }
            false => name,
        };
        let mut parts: Vec<Element<'a, Message>> = vec![bar.into(), icon.into(), name.into()];
        if !moving {
            parts.push(Space::new().width(Fill).into());
        }
        if let Some(tail) = tail.filter(|_| !moving) {
            parts.push(super::chip::badge(tail));
        }
        // (a plain row: the keys read "Ctrl B" in every language)
        if !keys.is_empty() && !moving {
            parts.push(
                iced::widget::Row::with_children(keys.iter().map(|key| {
                    let w = 8.0 + 7.0 * key.chars().count().max(2) as f32;
                    Element::from(container(keycap(*key)).width(w))
                }))
                .spacing(2)
                .into(),
            );
        }
        super::dir::row(parts)
            // (narrowing, the gap closes on where the icon stands alone: it stays put)
            .spacing(ICON_GAP - 5.0 * (1.0 - open))
            .height(Fill)
            .align_y(Center)
            .into()
    };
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
    let pressed = super::focus::press(body, radius::TRACK, Some(on_press));
    let marked: Element<'a, Message> = pressed.into();
    match collapsed {
        true => hint(
            marked,
            label,
            Why::Icon,
            iced::widget::tooltip::Position::Right,
        ),
        false => marked,
    }
}

/// The entries alone (grouped by hairlines, the open one marked): what `nav_card` lists, for a
/// dialog's own page list.
pub fn entry_list<'a, Message: Clone + 'a>(
    entries: &[Entry<'a>],
    active: usize,
    open: f32,
    on: impl Fn(usize) -> Message,
) -> iced::widget::Column<'a, Message> {
    let mut list = column![].spacing(ROW_GAP);
    for (i, e) in entries.iter().enumerate() {
        if i > 0 && entries[i - 1].group != e.group {
            list = list.push(container(divider()).padding([(SEPARATOR - 1.0) / 2.0, 4.0]));
        }
        list = list.push(item(
            e.glyph,
            e.label,
            e.tail,
            &[],
            i == active,
            open,
            on(i),
        ));
    }
    list
}

/// The card, as tall as its room: `entries` (the scrolling list), the open one `active`, `foot` under a hairline.
pub fn nav_card<'a, Message: Clone + 'a>(
    entries: &[Entry<'a>],
    active: usize,
    open: f32,
    on: impl Fn(usize) -> Message,
    report: Foot<'a, Message>,
    collapse: Foot<'a, Message>,
) -> Element<'a, Message> {
    let pill = tile::Pill {
        fill: tile::tint,
        edge: || iced::Color::TRANSPARENT,
        radius: radius::TRACK,
        bar: (open > 0.0).then_some(tile::Bar {
            colour: || c().accent,
            size: iced::Size::new(BAR_W, BAR_H),
            inset: PAD - 4.0,
            rtl: super::dir::rtl(),
        }),
    };
    let list = tile::glide(entry_list(entries, active, open, on), Some(active), pill);
    let foot = |f: Foot<'a, Message>| item(f.glyph, f.label, None, f.keys, false, open, f.on_press);
    let body = column![
        scroll(list).height(Fill),
        container(divider()).padding([(SEPARATOR - 1.0) / 2.0, 4.0]),
        foot(report),
        foot(collapse),
    ]
    .spacing(ROW_GAP);
    floating_card(body)
        .padding([CARD_PAD_V, CARD_PAD_H])
        .width(NAV_THIN + (NAV - NAV_THIN) * open)
        .clip(open > 0.0 && open < 1.0)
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
            group: 0,
        };
        let view = |active| {
            let entries = [entry("One"), entry("Two"), entry("Three")];
            let foot = || Foot {
                label: "Foot",
                glyph: '\u{e0a2}',
                keys: &[],
                on_press: (),
            };
            nav_card(&entries, active, 1.0, |_| (), foot(), foot())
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
