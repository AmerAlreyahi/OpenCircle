//! A list of options and its opener (the design's `.oc-dropdown-item` rows
//! and the live controller's language buttons): `opener` shows the current
//! choice with a ▾ (`accent` = the target: `accent_soft` with `accent` text),
//! `option` is one row of the open list: 12 px / 500 `text`, 6.5x10 px in,
//! radius 8, `hover` under the cursor, `active` (the current one) raised on
//! `elevated` with its edge; a `badge` at its end. States change colour only.
//! A menu (`menu`, `item`, `separator`: the tray menu) is the same kind of
//! list: plain rows with a shortcut hint.
use super::scale::{half, len};
use super::tile;
use iced::advanced::layout::Layout;
use iced::advanced::widget::Tree;
use iced::advanced::{Clipboard, Shell, mouse};
use iced::keyboard::key::Named;
use iced::widget::{Space, button, column, container, row, text};
use iced::{Border, Center, Color, Element, Fill, Padding};

use super::button::faded;
use super::chip::badge as tag;
use super::divider::divider;
use super::glass;
use super::icon::{Icon, icon};
use super::surface::{Material, Tray, hanging, surface};
use super::text::font;
use super::themes::c;
use super::tokens::{Role, radius, size, space, widget_e};
use super::wrap::{Hook, wrap};

/// A row's corners (`rounded-lg`) and its room.
const ROW_RADIUS: f32 = 8.0;
const ROW_PAD: [f32; 2] = [6.5, 10.0];
/// The opener's room (`px-2.5`).
const OPENER_PAD: f32 = 10.0;

/// The opener of a list (the translate pill's language chips): `label` and
/// a chevron, `width` x `height`, round ends, 12 px; `accent` = the target's
/// look (600, `accent` on `accent_soft`), else 500 `text` on `hover`. `open`:
/// its list shows (an up chevron, a 2 px focus ring, a stronger fill). In a
/// right-to-left view (`kit::dir`) it is mirrored (the label at the right,
/// the chevron at the left).
pub fn opener<'a, Message: Clone + 'a>(
    label: String,
    accent: bool,
    open: bool,
    (width, height): (f32, f32),
    on_press: Message,
) -> Element<'a, Message> {
    let rtl = super::dir::rtl();
    let role = match accent {
        true => Role {
            weight: iced::font::Weight::Semibold,
            ..Role::CONTROL
        },
        false => Role::CONTROL,
    };
    let name = text(label).size(super::text::size(role)).font(font(role));
    let name = match rtl {
        true => container(name).align_right(Fill),
        false => container(name).width(Fill),
    };
    let chevron = icon(
        if open {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        },
        len(size::ICON_SMALL),
    );
    let content = match rtl {
        true => row![chevron, name],
        false => row![name, chevron],
    }
    .spacing(len(space::GAP))
    .align_y(Center);
    super::focus::press(
        super::tile::button(container(content).center_y(Fill))
            .width(width)
            .height(height)
            .padding([0.0, OPENER_PAD])
            .style(move |_, status| {
                let hot = open || tile::hot(status);
                let (fill, colour) = match (accent, hot) {
                    // (glass: the target is the chosen one, the other bare on its group)
                    (true, false) if glass::on() => (tile::chosen(), c().text),
                    (true, true) if glass::on() => (tile::chosen_hover(), c().text),
                    (true, false) => (tile::tint(), c().accent),
                    (true, true) => (tile::tint_hover(), c().accent),
                    (false, false) if glass::on() => (Color::TRANSPARENT, c().text),
                    (false, false) => (tile::veil(), c().text),
                    (false, true) => (tile::hover(), c().text),
                };
                let ring = match open && !glass::on() {
                    true => Border::default()
                        .rounded(half(radius::FULL))
                        .width(len(1.5))
                        .color(c().accent),
                    false => Border::default().rounded(half(radius::FULL)),
                };
                button::Style {
                    background: Some(fill.into()),
                    text_color: colour,
                    border: ring,
                    ..button::Style::default()
                }
            }),
        half(radius::FULL),
        Some(on_press),
    )
    .into()
}

/// An open list's frame (the dropdown's menu, the language lists): the
/// `dropdown` material, a `rim` edge, radius 14.
pub fn frame<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Tray<'a, Message> {
    hanging(Material::Menu, radius::DROPDOWN, content)
}

/// How a `choice` row shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Look {
    /// The current choice: raised on `elevated`, an accent check at its end.
    pub current: bool,
    /// The keyboard's row: `hover` with a focus ring.
    pub ringed: bool,
    /// Under the pointer.
    pub hovered: bool,
    /// Needs AI: the quiet `needs_ai` ring at its end.
    pub needs_ai: bool,
    /// A second, muted name after the label (a language in its own name,
    /// then its name in the app's language).
    pub aside: Option<&'static str>,
}

/// A star at a row's end: whether it is on (the accent), what a press on it sends, and what its
/// tooltip says while on and off.
pub type Star<'a, Message> = (bool, Message, [&'a str; 2]);

/// A row of a list with a search (the language lists): `label` (12 px /
/// 500, the `bold` byte range of it in 700: what was typed), `width` x
/// `CHOICE_H`, radius 8, 10 px in; `look` says the rest. Mirrored in a
/// right-to-left view (`kit::dir`).
/// A press on its `star` (before its check) is the star's own, not the row's.
pub fn choice<'a, Message: Clone + 'a>(
    (label, bold): (&str, Option<(usize, usize)>),
    look: Look,
    width: f32,
    on_press: Message,
    star: Option<Star<'a, Message>>,
) -> Element<'a, Message> {
    let rtl = super::dir::rtl();
    let role = Role::CONTROL;
    let strong = Role {
        weight: iced::font::Weight::Bold,
        ..role
    };
    let name: Element<'a, Message> = match bold {
        Some((a, b)) => {
            // three texts: one shaped run takes one weight per word
            let part = |s: &str, r: Role| {
                text(s.to_string())
                    .size(r.size)
                    .font(font(r))
                    .color(c().text)
            };
            row![
                part(&label[..a], role),
                part(&label[a..b], strong),
                part(&label[b..], role)
            ]
            .into()
        }
        None => text(label.to_string())
            .size(super::text::size(role))
            .font(font(role))
            .color(c().text)
            .into(),
    };
    let name: Element<'a, Message> = match look.aside {
        None => name,
        Some(aside) => {
            let aside = text(aside)
                .size(super::text::size(role))
                .font(font(role))
                .color(c().text_muted);
            let mut parts = vec![name, aside.into()];
            if rtl {
                parts.reverse();
            }
            row(parts).spacing(len(space::GAP) + 2.0).into()
        }
    };
    let name: Element<'a, Message> = match rtl {
        true => container(name).align_right(Fill).into(),
        false => container(name).width(Fill).into(),
    };

    let mut ends: Vec<Element<'a, Message>> = Vec::new();
    if look.needs_ai {
        ends.push(needs_ai(look.hovered || look.ringed));
    }
    if let Some((on, press, [is, make])) = star {
        let star = icon(Icon::Star, len(size::ICON_SMALL));
        let star = super::tile::button(container(star).center(Fill))
            .width(CHOICE_H - 4.0)
            .height(CHOICE_H - 4.0)
            .padding(0.0)
            .on_press(press) // mouse only: a side action of the row (Settings > Translate has it too)
            .style(move |_, status| button::Style {
                text_color: match on || matches!(status, button::Status::Hovered) {
                    true => c().accent,
                    false => c().text_sub,
                },
                ..button::Style::default()
            });
        let tip = if on { is } else { make };
        let below = iced::widget::tooltip::Position::Bottom;
        ends.push(super::tooltip::hint(
            star,
            tip,
            super::tooltip::Why::Icon,
            below,
        ));
    }
    if look.current {
        ends.push(
            icon(Icon::Check, len(size::ICON_SMALL))
                .color(c().accent)
                .into(),
        );
    }
    let mut parts: Vec<Element<'a, Message>> = Vec::new();
    if look.current {
        parts.push(current_bar());
    }
    parts.push(name);
    parts.extend(ends);
    if rtl {
        parts.reverse();
    }
    let content = row(parts).spacing(len(space::GAP) + 2.0).align_y(Center);
    super::focus::press(
        super::tile::button(container(content).center_y(Fill))
            .width(width)
            .height(CHOICE_H)
            .padding([0.0, OPENER_PAD])
            .style(move |_, status| {
                let hot = look.hovered || matches!(status, button::Status::Hovered);
                let (fill, edge) = match () {
                    _ if look.current => (Some(tile::chosen()), tile::chosen_edge()),
                    _ if look.ringed => (Some(tile::veil()), faded(c().accent, 0.32)),
                    _ if hot => (Some(tile::hover()), iced::Color::TRANSPARENT),
                    _ => (None, iced::Color::TRANSPARENT),
                };
                button::Style {
                    background: fill.map(Into::into),
                    text_color: c().text,
                    border: Border::default()
                        .rounded(half(radius::MENU))
                        .width(len(1.0))
                        .color(edge),
                    ..button::Style::default()
                }
            }),
        half(radius::MENU),
        Some(on_press),
    )
    .into()
}

/// A `choice` row's height.
pub const CHOICE_H: f32 = 28.0;
/// The needs-AI mark: a 12 px ring (the OpenCircle logo's circle).
const MARK: f32 = 12.0;
const MARK_EDGE: f32 = 1.5;

/// The quiet needs-AI mark: a 12 px `text_muted` ring (`text_sub` when
/// `loud`: its row is hovered or ringed). Never a badge or an AI glyph.
pub fn needs_ai<'a, Message: 'a>(loud: bool) -> Element<'a, Message> {
    container(Space::new())
        .width(MARK)
        .height(MARK)
        .style(move |_| container::Style {
            border: Border::default()
                .rounded(half(radius::FULL))
                .width(MARK_EDGE)
                .color(if loud { c().text_sub } else { c().text_muted }),
            ..container::Style::default()
        })
        .into()
}

/// A list's group heading ("Recent", "All languages"): 10.5 px / 600
/// `text_muted`, 10 px in, at the bottom of its `height`; at the right in a
/// right-to-left view (`kit::dir`).
pub fn group<'a, Message: 'a>(label: &'a str, height: f32) -> Element<'a, Message> {
    let rtl = super::dir::rtl();
    let role = Role::SECTION;
    let line = text(label)
        .size(super::text::size(role))
        .font(font(role))
        .color(c().text_muted);
    let line = container(line).padding(Padding {
        left: OPENER_PAD,
        right: OPENER_PAD,
        bottom: 4.0,
        top: 0.0,
    });
    let line = match rtl {
        true => line.align_right(Fill),
        false => line.width(Fill),
    };
    line.align_bottom(height).into()
}

/// The 3x16 start-side accent bar on a current menu/list row (`.mr.cur::before`).
fn current_bar<'a, Message: 'a>() -> Element<'a, Message> {
    container(
        Space::new()
            .width(len(widget_e::CURRENT_BAR_W))
            .height(len(widget_e::CURRENT_BAR_H)),
    )
    .style(|_| container::Style {
        background: Some(c().accent.into()),
        border: Border::default().rounded(half(2.0)),
        ..container::Style::default()
    })
    .into()
}

/// The tray menu's rows (owner's design 2 "Round icons", 2026-12-23): a tool's row is 42 px
/// with a round 32 px icon, the others 34 px with a plain small one; a pill under the pointer
/// (the round icon then in the accent), the keyboard's soft fill. Mirrored right to left.
const TRAY_ROW: f32 = 42.0;
const TRAY_SMALL: f32 = 34.0;
const TRAY_DISC: f32 = 32.0;
const TRAY_GAP: f32 = 11.0;
/// Before a round icon, before a small one (which sits under the discs' centres), at the end.
const TRAY_START: f32 = 6.0;
const TRAY_SMALL_START: f32 = 12.0;
const TRAY_END: f32 = 10.0;
const TRAY_SMALL_ICON: f32 = 20.0;

/// One row of the tray menu.
pub struct TrayRow<'a> {
    pub lead: char,
    pub label: &'a str,
    /// A tool (and the switch): the tall row with the round icon.
    pub tool: bool,
    /// The tool's row as low as the others (a screen too low for the menu).
    pub short: bool,
    pub checked: bool,
    pub hint: Option<String>,
    /// The touch button's switch at the row's end, on or off.
    pub switch: Option<bool>,
}

impl TrayRow<'_> {
    pub fn height(&self) -> f32 {
        len(match self.tool && !self.short {
            true => TRAY_ROW,
            false => TRAY_SMALL,
        })
    }

    fn lead_room(&self) -> f32 {
        match self.tool {
            true => len(TRAY_START) + len(TRAY_DISC),
            false => len(TRAY_SMALL_START) + len(TRAY_SMALL_ICON),
        }
    }

    /// The width its words, key and switch need.
    fn width(&self) -> f32 {
        let (role, small) = (Role::MENU, Role::MENU_HINT);
        let mut w = self.lead_room() + len(TRAY_GAP) + len(TRAY_END);
        w += super::text::width(self.label, super::text::size(role), font(role));
        if self.checked {
            w += check_room();
        }
        if let Some(h) = &self.hint {
            w += len(TRAY_GAP) + super::text::width(h, super::text::size(small), font(small));
        }
        if self.switch.is_some() {
            w += len(TRAY_GAP) + super::button::TOGGLE.width;
        }
        w
    }
}

/// The tray menu's width: the design's, more only where a row's words need it.
pub fn tray_width<'a>(rows: impl IntoIterator<Item = &'a TrayRow<'a>>) -> f32 {
    let widest = rows.into_iter().map(TrayRow::width).fold(0.0, f32::max);
    len(widget_e::MENU_W_MORE).max((widest + 2.0 * len(widget_e::MENU_PAD)).ceil())
}

/// The tray menu's height for `rows` and `separators`.
pub fn tray_height<'a>(rows: impl IntoIterator<Item = &'a TrayRow<'a>>, separators: usize) -> f32 {
    let rows: f32 = rows.into_iter().map(TrayRow::height).sum();
    2.0 * len(widget_e::MENU_PAD) + rows + separators as f32 * len(widget_e::MENU_SEP_H)
}

/// One row, drawn. `hot`: the pointer is on it. `press` is the row's and its switch's.
pub fn tray_row<'a, Message: Clone + 'a>(
    r: TrayRow<'a>,
    hot: bool,
    focused: bool,
    press: Message,
) -> Element<'a, Message> {
    let height = r.height();
    let (role, small) = (Role::MENU, Role::MENU_HINT);
    let lead_ink = match (r.tool, hot) {
        (true, true) => super::themes::on(c().accent),
        (true, false) => c().text,
        (false, _) => c().text_sub,
    };
    let (box_side, glyph_side) = match r.tool {
        true => (len(TRAY_DISC), len(size::ICON)),
        false => (len(TRAY_SMALL_ICON), len(size::ICON)),
    };
    let lead = container(
        text(r.lead)
            .font(super::icon::FONT)
            .size(glyph_side)
            .color(lead_ink),
    )
    .center_x(box_side)
    .center_y(box_side);
    let lead = match r.tool {
        true => lead.style(move |_| container::Style {
            background: Some(if hot { c().accent } else { tile::chosen() }.into()),
            border: Border::default().rounded(radius::FULL),
            ..container::Style::default()
        }),
        false => lead,
    };
    let room = |w: f32| Space::new().width(len(w));
    let label = text(r.label)
        .size(super::text::size(role))
        .font(font(role))
        .color(c().text);
    let check = r.checked.then(|| {
        container(icon(Icon::Check, CHECK).color(c().text_muted)).padding(super::dir::pad(
            Padding {
                left: CHECK_GAP,
                ..Padding::ZERO
            },
        ))
    });
    let hint = r.hint.map(|h| {
        text(h)
            .size(super::text::size(small))
            .font(font(small))
            .color(c().text_muted)
    });
    let switch = r
        .switch
        .map(|on| super::button::toggle(on, Some(press.clone())));
    let content = crate::dir_row![]
        .push(lead)
        .push(room(TRAY_GAP))
        .push(label)
        .push(check)
        .push(Space::new().width(Fill))
        .push(hint)
        .push(switch)
        .width(Fill)
        .align_y(Center);
    let start = if r.tool { TRAY_START } else { TRAY_SMALL_START };
    let pad = super::dir::pad(Padding {
        left: len(start),
        right: len(TRAY_END),
        ..Padding::ZERO
    });
    super::focus::press(
        super::tile::button(container(content).center_y(Fill))
            .width(Fill)
            .height(height)
            .padding(pad)
            .style(move |_, status| {
                let fill = match () {
                    _ if focused => Some(tile::focus()),
                    _ if hot || matches!(status, button::Status::Pressed) => Some(tile::hover()),
                    _ => None,
                };
                button::Style {
                    background: fill.map(Into::into),
                    text_color: c().text,
                    border: Border::default().rounded(radius::FULL),
                    ..button::Style::default()
                }
            }),
        radius::FULL,
        Some(press),
    )
    .into()
}

/// The tray menu's surface around its `rows` and `floating_separator`s, `width` wide.
pub fn tray_surface<'a, Message: 'a>(
    width: f32,
    rows: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    surface(Material::Widget, half(radius::DROPDOWN), column(rows))
        .padding(len(widget_e::MENU_PAD))
        .width(width)
        .into()
}

/// A menu (the design's tray menu): `widget_e::MENU_W` wide, its `items` and
/// `separator`s on the widget surface with `radius::MENU` corners, 4 px in
/// (`p-1`, inside the 1 px edge). As tall as `menu_height` says.
pub fn menu<'a, Message: 'a>(items: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    menu_width(widget_e::MENU_W, items)
}

/// `menu` of a given `width` (`menu_fit`).
pub fn menu_width<'a, Message: 'a>(
    width: f32,
    items: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    hanging(Material::Widget, radius::MENU, column(items))
        .padding(MENU_PAD)
        .width(width)
        .into()
}

/// Style E floating menu (right-click context menu, glossary menu): `dropdown`
/// surface, `rim` border, 14 px corners, 7 px padding (6 + the rim).
#[cfg(test)]
pub fn floating_menu<'a, Message: 'a>(items: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    floating_menu_width(widget_e::MENU_W, items)
}

/// Style E floating menu of a given `width`.
pub fn floating_menu_width<'a, Message: 'a>(
    width: f32,
    items: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    floating_menu_fitted(len(width), items)
}

/// `floating_menu_width` of a width already at the widget size (`menu_fit` of
/// `len(base)`), which must not be scaled a second time.
pub fn floating_menu_fitted<'a, Message: 'a>(
    width: f32,
    items: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    frame(column(items))
        .padding(len(widget_e::MENU_PAD))
        .width(width)
        .into()
}

/// Height of a `floating_menu` with `items` rows and `separators` dividers.
pub fn floating_menu_height(items: usize, separators: usize) -> f32 {
    2.0 * len(widget_e::MENU_PAD)
        + items as f32 * len(widget_e::MENU_ITEM_H)
        + separators as f32 * len(widget_e::MENU_SEP_H)
}

/// A floating menu's hairline (`.mhr`: 5 px above and below, 6 px in from the rows' edge: it starts
/// 13 px from the menu's outer edge).
pub fn floating_separator<'a, Message: 'a>() -> Element<'a, Message> {
    container(divider()).padding([len(5.0), len(6.0)]).into()
}

/// Style E floating menu row (`.mr`): `item` at 34 px with 10 px corners; the
/// `current` one is `accent_soft` with a start accent bar and an accent check.
pub fn floating_item<'a, Message: Clone + 'a>(
    label: &'a str,
    checked: bool,
    hint: Option<String>,
    focused: bool,
    current: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let row = RowStyle {
        height: len(widget_e::MENU_ITEM_H),
        pad: OPENER_PAD,
        corner: half(radius::MENU),
        check: len(size::ICON_SMALL),
    };
    menu_row(row, label, checked, hint, focused, current, Some(on_press))
}

/// A floating menu row that may be off (`on_press` `None`: dimmed, no press): the Snip area
/// menu's rows.
pub fn floating_item_when<'a, Message: Clone + 'a>(
    label: &'a str,
    hint: Option<String>,
    focused: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let row = RowStyle {
        height: len(widget_e::MENU_ITEM_H),
        pad: OPENER_PAD,
        corner: half(radius::MENU),
        check: len(size::ICON_SMALL),
    };
    menu_row(row, label, false, hint, focused, false, on_press)
}

/// A row's height, the room around the rows (edge + `p-1`)
/// and a separator's height (1 px, `my-1`).
pub const ITEM_H: f32 = 32.0;
const MENU_PAD: f32 = 5.0;
const SEPARATOR_PAD: [f32; 2] = [4.0, 8.0];
const SEPARATOR_H: f32 = 9.0;
/// The room before the check mark (`ml-1`), before the hint (`pl-2`) and in a
/// row (`px-2`); the check's size (`w-3`).
const CHECK_GAP: f32 = 4.0;
const HINT_GAP: f32 = 8.0;
const ITEM_PAD: f32 = 8.0;
const CHECK: f32 = 12.0;

/// A menu of `items` rows and `separators` lines: its height.
pub fn menu_height(items: usize, separators: usize) -> f32 {
    2.0 * MENU_PAD + items as f32 * ITEM_H + separators as f32 * SEPARATOR_H
}

/// Where a menu of `menu` size opens for a pointer at `at`: there, kept `edge` px inside `room`.
pub fn place(at: iced::Point, menu: iced::Size, room: iced::Size, edge: f32) -> iced::Point {
    iced::Point::new(
        at.x.min(room.width - menu.width - edge).max(0.0),
        at.y.min(room.height - menu.height - edge).max(0.0),
    )
}

/// What a checked row's mark takes beside its words.
pub fn check_room() -> f32 {
    CHECK + CHECK_GAP
}

/// How wide a menu must be so no row's words or key are squeezed: `base` (the
/// design's width), more only when a longer language needs it. `rows` = (label,
/// hint); `floating` = a style E menu's row (`floating_item`), else `item`'s.
pub fn menu_fit<'a>(
    base: f32,
    rows: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
    floating: bool,
) -> f32 {
    let (role, small) = (Role::MENU, Role::MENU_HINT);
    let (pad, menu_pad) = match floating {
        true => (OPENER_PAD, len(widget_e::MENU_PAD)),
        false => (ITEM_PAD, MENU_PAD),
    };
    let widest = (rows.into_iter())
        .map(|(label, hint)| {
            let label = super::text::width(label, super::text::size(role), font(role));
            let hint = hint.map_or(0.0, |h| {
                HINT_GAP + super::text::width(h, small.size, font(small))
            });
            label + hint
        })
        .fold(0.0, f32::max);
    base.max((widest + 2.0 * (pad + menu_pad + 1.0)).ceil())
}

/// `menu_fit` for an action menu's rows (`action`): (label, external mark, caps). Their
/// labels may wrap to two lines, so only a label's longest word and the keys count.
pub fn action_fit<'a>(
    base: f32,
    rows: impl IntoIterator<Item = (&'a str, bool, &'a [String])>,
) -> f32 {
    let role = Role::CONTROL;
    let widest = (rows.into_iter())
        .map(|(label, external, caps)| {
            let label = (label.split(' '))
                .map(|w| super::text::width(w, super::text::size(role), font(role)))
                .fold(0.0, f32::max);
            let external = match external {
                true => EXTERNAL + len(ACTION_SPACE),
                false => 0.0,
            };
            let keys: f32 = caps.iter().map(|k| cap_width(k)).sum();
            let keys = keys + len(CAP_GAP) * caps.len().saturating_sub(1) as f32;
            // the lead mark, the label and the keys, a gap after and before them
            len(16.0) + label + external + keys + 2.0 * len(ACTION_SPACE)
        })
        .fold(0.0, f32::max);
    let around = 2.0 * (len(widget_e::MENU_PAD) + len(ACTION_PAD[1]) + 1.0);
    base.max((widest + around).ceil())
}

/// A menu's hairline between groups (`h-px my-1 mx-2`).
pub fn separator<'a, Message: 'a>() -> Element<'a, Message> {
    container(divider()).padding(SEPARATOR_PAD).into()
}

/// A menu row: `label` (13 px `text`), a muted ✓ after it when `checked`
/// (a toggle that is on), the muted `hint` (its shortcut) at the end; the
/// whole menu wide, `ITEM_H` tall, `hover` under the cursor or when
/// `focused` (the keyboard's row). Quit is no different (not red).
pub fn item<'a, Message: Clone + 'a>(
    label: &'a str,
    checked: bool,
    hint: Option<String>,
    focused: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let row = RowStyle {
        height: ITEM_H,
        pad: ITEM_PAD,
        corner: half(radius::MENU_ITEM),
        check: CHECK,
    };
    menu_row(row, label, checked, hint, focused, false, Some(on_press))
}

/// A menu row's measures: what `item` (the tray and Settings menus) and
/// `floating_item` (style E) differ in.
#[derive(Clone, Copy)]
struct RowStyle {
    height: f32,
    pad: f32,
    corner: f32,
    check: f32,
}

/// The row both menus draw. `current`: `accent_soft`, a start accent bar, an accent check.
fn menu_row<'a, Message: Clone + 'a>(
    row: RowStyle,
    label: &'a str,
    checked: bool,
    hint: Option<String>,
    focused: bool,
    current: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    use button::Status;
    let (role, small) = (Role::MENU, Role::MENU_HINT);
    // no press = a dimmed row (38 %), as More's rows
    let live = on_press.is_some();
    let ink = move |colour: iced::Color| if live { colour } else { faded(colour, 0.38) };
    let check = (checked || current).then(|| {
        let tick = icon(Icon::Check, row.check).color(match current {
            true => c().accent,
            false => c().text_muted,
        });
        container(tick).padding(super::dir::pad(Padding {
            left: CHECK_GAP,
            ..Padding::ZERO
        }))
    });
    let hint = hint.map(|h| {
        container(
            text(h)
                .size(small.size)
                .font(font(small))
                .color(ink(c().text_muted)),
        )
        .padding(super::dir::pad(Padding {
            left: HINT_GAP,
            ..Padding::ZERO
        }))
    });
    let bar = current.then(|| {
        container(current_bar()).padding(super::dir::pad(Padding {
            right: len(space::GAP),
            ..Padding::ZERO
        }))
    });
    // the current row's check ends the row (`.ck`), a toggle's follows its label
    let (check, last) = if current {
        (None, check)
    } else {
        (check, None)
    };
    // (right to left: the label at the right, its key at the left)
    let content = crate::dir_row![]
        .push(bar)
        .push(
            text(label)
                .size(super::text::size(role))
                .font(font(role))
                .color(ink(c().text)),
        )
        .push(check)
        .push(Space::new().width(Fill))
        .push(hint)
        .push(last)
        .width(Fill)
        .align_y(Center);
    let corner = row.corner;
    super::focus::press(
        super::tile::button(container(content).center_y(Fill))
            .width(Fill)
            .height(row.height)
            .padding([0.0, row.pad])
            .style(move |_, status| {
                let hot = focused || (live && matches!(status, Status::Hovered | Status::Pressed));
                let fill = match () {
                    _ if focused => Some(tile::focus()),
                    _ if current => Some(tile::tint()),
                    _ if hot => Some(tile::hover()),
                    _ => None,
                };
                button::Style {
                    background: fill.map(Into::into),
                    text_color: c().text,
                    border: Border::default().rounded(corner),
                    ..button::Style::default()
                }
            }),
        corner,
        on_press,
    )
    .into()
}

/// A glyph of the icon font as a row's lead: 16 px, `text_sub` (`text` when
/// `hot`).
pub fn glyph<'a, Message: 'a>(glyph: char, hot: bool) -> Element<'a, Message> {
    text(glyph)
        .font(super::icon::FONT)
        .size(len(size::ICON))
        .color(if hot { c().text } else { c().text_sub })
        .into()
}

/// The OpenCircle logo as a row's lead, `px` square (Ask AI: never sparkles).
pub fn logo_mark<'a, Message: 'a>(px: u32) -> Element<'a, Message> {
    iced::widget::image(super::logo::logo(px))
        .width(px as f32)
        .height(px as f32)
        .into()
}

/// One row of an action menu (Snip's More): icon 16, label, an optional mark
/// after it (the 12 px external-link of a row that leaves the app), room, then
/// its key caps (one per key) or, while `reading`, the loading mark in their
/// place. 32 px tall, radius 9, 12 px / 500; `hover` under the pointer,
/// `accent_soft` for the keyboard's row; no `press` = dimmed to 38 %.
/// Right to left (`kit::dir`): mirrored (the icon at the right); the caps stay
/// Latin, left to right.
pub struct ActionRow<'a, Message> {
    pub lead: Element<'a, Message>,
    pub label: &'a str,
    pub external: bool,
    pub caps: Vec<String>,
    pub reading: bool,
    pub focused: bool,
    pub press: Option<Message>,
}

/// The row's height (the design's 34 px pitch with the gap).
pub const ACTION_H: f32 = 32.0;
const ACTION_GAP: f32 = 2.0;
/// Room in an action row (`gap-2.5`, `pl-2.5 pr-2`).
const ACTION_SPACE: f32 = 10.0;
const ACTION_PAD: [f32; 2] = [0.0, 8.0];
/// The foot's row, and its hairline's margin.
pub const FOOT_H: f32 = 28.0;
const FOOT_RULE: f32 = 5.0;
/// Between a row's caps (`gap: 4px`).
const CAP_GAP: f32 = 4.0;
/// An external-link mark (`kitIcon('external', 12)`).
const EXTERNAL: f32 = 12.0;

/// How wide a key's cap is: its text and 6 px each side, at least a square.
pub fn cap_width(label: &str) -> f32 {
    let role = Role::KEYCAP;
    (super::text::width(label, super::text::size(role), font(role)) + 12.0).max(len(size::KEYCAP_H))
}

/// A row's caps, one cell per key.
pub fn caps<'a, Message: 'a>(keys: &[String], live: bool) -> Element<'a, Message> {
    row(keys.iter().map(|k| {
        let cap = match live {
            true => super::keycap::keycap(k.clone()),
            false => super::keycap::dimmed(k.clone()),
        };
        container(cap).width(cap_width(k)).into()
    }))
    .spacing(len(CAP_GAP))
    .into()
}

pub fn action<'a, Message: Clone + 'a>(r: ActionRow<'a, Message>) -> Element<'a, Message> {
    let role = Role::CONTROL;
    let live = r.press.is_some();
    let ink = move |colour: iced::Color| if live { colour } else { faded(colour, 0.38) };
    let label = text(r.label)
        .size(super::text::size(role))
        .font(font(role))
        .color(ink(c().text));
    let external = r
        .external
        .then(|| icon(Icon::External, EXTERNAL).color(ink(c().text_muted)));
    let trail: Option<Element<'a, Message>> = match (r.reading, r.caps.is_empty()) {
        (true, _) => Some(logo_mark(14)),
        (false, true) => None,
        (false, false) => Some(caps(&r.caps, live)),
    };
    let mut words: Vec<Element<'a, Message>> = vec![label.into()];
    words.extend(external.map(Element::from));
    let mut parts: Vec<Element<'a, Message>> = vec![r.lead];
    // the caps keep their own order; the row around them mirrors
    if super::dir::rtl() {
        parts.extend(words);
        parts.push(Space::new().width(Fill).into());
        parts.extend(trail);
        parts.reverse();
    } else {
        // the words take what the keys leave, and wrap (laid out first, a long
        // German label squeezed its keys)
        let words = row(words).spacing(len(ACTION_SPACE)).align_y(Center);
        parts.push(container(words).width(Fill).into());
        parts.extend(trail);
    }
    let content = row(parts).spacing(len(ACTION_SPACE)).align_y(Center);
    pick_row(
        content.into(),
        len(ACTION_H),
        r.focused.then_some(Mark::Fill),
        r.press,
    )
}

/// How a menu row shows the keyboard's row: a soft accent fill (More, the area menu) or an accent
/// ring (the Pin drop-down).
#[derive(Clone, Copy)]
enum Mark {
    Fill,
    Ring,
}

/// The one row of every action-style menu: `content` in a full-width `height` button, hover fill,
/// the keyboard's row marked as `focused` says, dimmed rows (no `press`) not reacting.
fn pick_row<'a, Message: Clone + 'a>(
    content: Element<'a, Message>,
    height: f32,
    focused: Option<Mark>,
    press: Option<Message>,
) -> Element<'a, Message> {
    use button::Status;
    let live = press.is_some();
    super::focus::press(
        super::tile::button(container(content).center_y(Fill))
            .width(Fill)
            .height(height)
            .padding([len(ACTION_PAD[0]), len(ACTION_PAD[1])])
            .style(move |_, status| {
                let hovered = live && matches!(status, Status::Hovered | Status::Pressed);
                let fill = match (focused, hovered) {
                    (Some(Mark::Fill), _) => Some(tile::focus()),
                    (_, true) => Some(tile::hover()),
                    _ => None,
                };
                let edge = Border::default().rounded(half(radius::MENU_ITEM));
                button::Style {
                    background: fill.map(Into::into),
                    text_color: c().text,
                    border: match focused {
                        Some(Mark::Ring) => edge.width(len(2.0)).color(c().accent),
                        _ => edge,
                    },
                    ..button::Style::default()
                }
            }),
        half(radius::MENU_ITEM),
        press,
    )
    .into()
}

/// One row of a described menu (the Pin drop-down): icon, a title and one hint line under it.
pub struct DescribedRow<'a, Message> {
    pub glyph: char,
    pub title: &'a str,
    pub hint: &'a str,
    pub focused: bool,
    pub press: Option<Message>,
}

/// A described row's height.
pub const DESCRIBED_H: f32 = 48.0;

pub fn described<'a, Message: Clone + 'a>(r: DescribedRow<'a, Message>) -> Element<'a, Message> {
    let live = r.press.is_some();
    let ink = move |colour: iced::Color| if live { colour } else { faded(colour, 0.38) };
    let (title_role, hint_role) = (Role::CONTROL, Role::ROW_DESC);
    let bold = iced::Font {
        weight: iced::font::Weight::Bold,
        ..font(title_role)
    };
    let words = column![
        text(r.title)
            .size(super::text::size(title_role))
            .font(bold)
            .color(ink(c().text)),
        text(r.hint)
            .size(super::text::size(hint_role))
            .font(font(hint_role))
            .color(ink(c().text_sub)),
    ]
    .spacing(len(1.0))
    .width(Fill);
    let mut parts: Vec<Element<'a, Message>> = vec![
        container(glyph(r.glyph, live))
            .width(len(20.0))
            .center_x(len(20.0))
            .into(),
        words.into(),
    ];
    if super::dir::rtl() {
        parts.reverse();
    }
    let content = row(parts).spacing(len(ACTION_SPACE)).align_y(Center);
    pick_row(
        content.into(),
        len(DESCRIBED_H),
        r.focused.then_some(Mark::Ring),
        r.press,
    )
}

/// The foot of an action menu: a hairline and one 28 px line of `words` in
/// `text_sub` (11.5 px), like the language picker's hint.
pub fn foot<'a, Message: 'a>(words: &'a str) -> Element<'a, Message> {
    let role = Role::ROW_DESC;
    let line = container(
        text(words)
            .size(super::text::size(role))
            .font(font(role))
            .color(c().text_sub),
    )
    .padding([0.0, len(ACTION_SPACE)])
    .height(len(FOOT_H))
    .center_y(len(FOOT_H));
    let line = match super::dir::rtl() {
        true => line.align_right(Fill),
        false => line.width(Fill),
    };
    column![
        container(divider()).padding(Padding {
            top: len(FOOT_RULE),
            left: 4.0,
            right: 4.0,
            bottom: 0.0,
        }),
        line
    ]
    .into()
}

/// An action menu `width` wide: `items` (rows and `separator`s) 2 px apart on
/// the widget surface, radius 14, and a `foot` when it has something to say.
pub fn action_menu<'a, Message: 'a>(
    width: f32,
    items: Vec<Element<'a, Message>>,
    foot: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let list = column(items).spacing(len(ACTION_GAP));
    frame(column![list].push(foot))
        .padding(len(widget_e::MENU_PAD))
        .width(width)
        .into()
}

/// One option: `label` on one line (cut in the middle with "…" when it does
/// not fit, the whole text in a tooltip), a `badge` at its end in a column of
/// its own, `width` x `height`.
pub fn option<'a, Message: Clone + 'a>(
    label: String,
    badge: Option<String>,
    active: bool,
    size: (f32, f32),
    on_press: Message,
) -> Element<'a, Message> {
    tinted(label, badge, active, size, None, on_press)
}

/// An `option` whose text is `tint` (a menu's Delete in the danger colour).
pub fn tinted<'a, Message: Clone + 'a>(
    label: String,
    badge: Option<String>,
    active: bool,
    (width, height): (f32, f32),
    tint: Option<iced::Color>,
    on_press: Message,
) -> Element<'a, Message> {
    use button::Status;
    let role = Role::CONTROL;
    // the badge's text, its 2x6 px room, the gap, and the row's own room
    let tag_w = badge.as_deref().map_or(0.0, |b| {
        super::text::width(b, 9.5, super::text::weight(iced::font::Weight::Normal))
            + 12.0
            + len(space::GAP)
    });
    let room = width - 2.0 * ROW_PAD[1] - 2.0 - tag_w;
    let shown = super::text::cut_middle(&label, super::text::size(role), font(role), room);
    let line: Element<'a, Message> = text(shown.clone())
        .size(super::text::size(role))
        .font(font(role))
        .wrapping(text::Wrapping::None)
        .into();
    let line = match shown == label {
        true => line,
        false => super::tooltip::cut(line, label),
    };
    let mut content = vec![
        container(line)
            .width(Fill)
            .align_x(super::dir::start())
            .clip(true)
            .into(),
    ];
    content.extend(badge.map(tag));
    let content = super::dir::row(content)
        .spacing(len(space::GAP))
        .align_y(Center);
    super::focus::press(
        super::tile::button(container(content).center_y(Fill))
            .width(width)
            .height(height)
            .padding(ROW_PAD)
            .style(move |_, status| {
                let hot = matches!(status, Status::Hovered | Status::Pressed);
                let (fill, edge) = match () {
                    _ if active => (Some(tile::raised()), c().elevated_border),
                    _ if hot => (Some(tile::hover()), iced::Color::TRANSPARENT),
                    _ => (None, iced::Color::TRANSPARENT),
                };
                button::Style {
                    background: fill.map(Into::into),
                    text_color: tint.unwrap_or(c().text),
                    border: Border::default()
                        .rounded(ROW_RADIUS)
                        .width(len(1.0))
                        .color(edge),
                    ..button::Style::default()
                }
            }),
        ROW_RADIUS,
        Some(on_press),
    )
    .into()
}

/// `content` (a list with a search field) that takes the keys a list walks
/// with before its field sees them: `on_key` maps a named key (with Shift)
/// to a message; those keys are captured, every other event goes on.
pub fn keyed<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    on_key: impl Fn(Named, bool) -> Option<Message> + 'a,
) -> Element<'a, Message> {
    wrap(
        content,
        Keyed {
            on_key: Box::new(on_key),
        },
    )
}

type OnKey<'a, Message> = Box<dyn Fn(Named, bool) -> Option<Message> + 'a>;

struct Keyed<'a, Message> {
    on_key: OnKey<'a, Message>,
}

impl<Message> Hook<Message> for Keyed<'_, Message> {
    fn update(
        &mut self,
        content: &mut Element<'_, Message>,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &iced::Rectangle,
    ) {
        use iced::keyboard::{Event, Key};
        if let iced::Event::Keyboard(Event::KeyPressed {
            key: Key::Named(named),
            modifiers,
            ..
        }) = event
            && let Some(message) = (self.on_key)(*named, modifiers.shift())
        {
            shell.publish(message);
            shell.capture_event();
            return;
        }
        content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::kit::testing::shot;
    use iced::advanced::widget::{Id, Operation};
    use iced::{Rectangle, Size};

    /// Every text's bounds in a row, laid out in `size`.
    fn texts(view: Element<'_, ()>, size: Size) -> Vec<(String, Rectangle)> {
        struct Collect(Vec<(String, Rectangle)>);
        impl Operation for Collect {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }
            fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
                self.0.push((text.to_string(), bounds));
            }
        }
        let mut renderer = shot::renderer();
        let mut ui = iced_runtime::user_interface::UserInterface::build(
            view,
            size,
            iced_runtime::user_interface::Cache::default(),
            &mut renderer,
        );
        let mut c = Collect(Vec::new());
        ui.operate(&renderer, &mut c);
        c.0
    }

    /// A 60-character id and its tag in the narrowest list: the id is one
    /// line, cut in the middle with its end kept, and stops before the tag;
    /// the row keeps its height (the Settings list once wrapped long ids onto
    /// the next row and its tag).
    #[test]
    fn a_long_id_stays_on_one_line_clear_of_its_tag() {
        let id = "nvidia/nemotron-3-ultra-550b-a55b-instruct-extra-long-id:free";
        assert!(id.len() >= 60);
        let width = size::CONTROL_COLUMN - 2.0 * 4.0 - 6.0 - 2.0;
        let row = option(
            id.to_string(),
            Some("Free at OpenRouter".to_string()),
            false,
            (width, 30.0),
            (),
        );
        let got = texts(row, Size::new(width, 60.0));
        let (label, at) = got.iter().find(|(t, _)| t.contains('…')).expect("cut");
        let (_, tag) = got.iter().find(|(t, _)| t == "Free at OpenRouter").unwrap();
        assert!(label.ends_with(":free"), "{label}");
        assert!(at.height < 2.0 * Role::CONTROL.size, "one line: {at:?}");
        assert!(at.x + at.width <= tag.x, "{at:?} runs into {tag:?}");
        assert!(at.y + at.height <= 30.0, "{at:?} leaves the row");
    }
}

#[cfg(test)]
mod style_e_tests {
    use super::*;
    use crate::shared::kit::testing::shot;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};

    #[test]
    fn style_e_floating_menu_renders_in_both_themes_and_rtl() {
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            themes::set(theme);
            for ar in [false, true] {
                let _dir = ar.then(crate::shared::kit::testing::arabic);
                let items = vec![
                    floating_item("Copy", false, Some("Ctrl+C".into()), false, false, 1u8),
                    separator(),
                    floating_item("English", true, None, false, true, 2u8),
                ];
                let h = floating_menu_height(2, 1);
                let m = floating_menu(items);
                let texts = shot::texts(m);
                assert!(texts.iter().any(|t| t == "Copy"));
                assert!(texts.iter().any(|t| t == "English"));
                assert!(h > 70.0);
                // AC: the current row's accent bar sits on the START side (left in
                // English, right in Arabic): the accent pixel nearest that edge
                let w = widget_e::MENU_W as u32;
                let one =
                    floating_menu(vec![floating_item("English", true, None, false, true, 2u8)]);
                let hh = floating_menu_height(1, 0) as u32 + 2;
                let px = shot::render(one, w, hh);
                let t = theme.c.accent.into_rgba8();
                let xs: Vec<u32> = px
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| (0..3).all(|k| p[k].abs_diff(t[k]) <= 3))
                    .map(|(i, _)| i as u32 % w)
                    .collect();
                // the bar is the tallest accent column (the check mark is shorter)
                let mut tall = vec![0u32; w as usize];
                xs.iter().for_each(|&x| tall[x as usize] += 1);
                let bar = tall.iter().enumerate().max_by_key(|(_, n)| **n).unwrap().0 as u32;
                if ar {
                    assert!(bar > w - w / 4, "{}: bar not at the right: {bar}", theme.id);
                } else {
                    assert!(bar < w / 4, "{}: bar not at the left: {bar}", theme.id);
                }
            }
        }
        themes::set(&SAPPHIRE);
    }
}

#[cfg(test)]
mod f04_tests {
    use super::*;
    use crate::shared::kit::testing::shot;

    /// F-04: every floating menu takes its width from the one token family (design `.mn` widths).
    #[test]
    fn f04_menus_are_drawn_at_their_token_widths() {
        let drawn = |view: Element<'static, ()>| shot::drawn_width(view, 340, 300);
        let rows = || vec![floating_item("Copy", false, None, false, false, ())];
        assert_eq!(drawn(floating_menu(rows())), 244);
        assert_eq!(drawn(menu(vec![item("Copy", false, None, false, ())])), 244);
        assert_eq!(
            drawn(floating_menu_width(widget_e::MENU_W_GLOSSARY, rows())),
            272
        );
        assert_eq!(
            drawn(floating_menu_width(widget_e::MENU_W_REC, rows())),
            280
        );
        assert_eq!(widget_e::MENU_W, 244.0);
        assert_eq!(widget_e::MENU_W_LANG, 264.0);
        assert_eq!(widget_e::MENU_W_GLOSSARY, 272.0);
        assert_eq!(widget_e::MENU_W_REC, 280.0);
        assert_eq!(widget_e::MENU_W_MORE, 290.0);
    }
}
