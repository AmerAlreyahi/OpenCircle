//! `.oc-input`: a one-line text field. `input` is the design's (Settings'
//! URL, model and key fields), `field` the installer's small mono one, `slots`
//! the bar's AI field.
use super::scale::{half, len};
use super::tile;
use iced::font::Weight;
use iced::widget::text::LineHeight;
use iced::widget::text_input;
use iced::{Border, Element};

use super::button::faded;
use super::text::mono;
use super::themes::c;
use super::tokens::radius;

/// `.oc-input`: 12 px (`mono`: the mono font) on `track`, 6x11 px, radius 10,
/// a `rim` edge that turns `accent` while focused and `DANGER` when `invalid`
/// (the design's 2 px focus ring is left out: a text field can't draw outside
/// itself). The caller adds `on_input`, `secure`, `on_submit` and its width.
pub fn input<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
    mono_font: bool,
    invalid: bool,
) -> text_input::TextInput<'a, Message> {
    use super::tokens::{Role, fixed};
    let role = Role::NOTE;
    let font = match mono_font {
        true => mono(role.weight),
        false => super::text::font(role),
    };
    text_input(placeholder, value)
        .font(font)
        .size(super::text::size(role))
        .line_height(1.5)
        .padding([len(6.0), len(11.0)])
        .style(move |_, status| text_input::Style {
            background: super::glass::well(c().track).into(),
            border: Border::default()
                .rounded(half(radius::TRACK))
                .width(len(1.0))
                .color(match status {
                    _ if invalid => fixed::DANGER,
                    text_input::Status::Focused { .. } if !super::glass::on() => c().accent,
                    _ => c().rim,
                }),
            icon: c().text_sub,
            placeholder: c().text_muted,
            value: c().text,
            selection: tile::tint(),
        })
}

/// A list's search field: `input` with the search glyph (`text_muted`) at
/// its start: in a right-to-left view (`kit::dir`) the glyph and the text are
/// at the right.
pub fn search<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
) -> text_input::TextInput<'a, Message> {
    use super::icon::{FONT, Icon};
    use super::tokens::size;
    let rtl = super::dir::rtl();
    let side = match rtl {
        true => text_input::Side::Right,
        false => text_input::Side::Left,
    };
    let align = match rtl {
        true => iced::alignment::Horizontal::Right,
        false => iced::alignment::Horizontal::Left,
    };
    input(placeholder, value, false, false)
        .icon(text_input::Icon {
            font: FONT,
            code_point: Icon::Search.glyph(),
            size: Some(len(size::ICON_SMALL).into()),
            spacing: 8.0,
            side,
        })
        .align_x(align)
}

/// A window's own search (Settings' title bar; owner, 2026-12-25: as in Nyra): bigger, filled and
/// with no edge, its corners the app's cards'. While it has the keyboard its fill is a step
/// stronger.
pub fn big_search<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
) -> text_input::TextInput<'a, Message> {
    use super::text::LINE;
    use super::tokens::{Role, settings::SEARCH_H, size};
    let role = Role::ROW_TITLE;
    let pad = (SEARCH_H - role.size * LINE) / 2.0;
    search(placeholder, value)
        .icon(text_input::Icon {
            font: super::icon::FONT,
            code_point: super::icon::Icon::Search.glyph(),
            size: Some(size::ICON.into()),
            spacing: 10.0,
            side: match super::dir::rtl() {
                true => text_input::Side::Right,
                false => text_input::Side::Left,
            },
        })
        .font(super::text::font(role))
        .size(super::text::size(role))
        .line_height(LINE)
        .padding([pad, 14.0])
        .style(|_, status| text_input::Style {
            background: match status {
                text_input::Status::Focused { .. } | text_input::Status::Hovered => tile::hover(),
                _ => tile::veil(),
            }
            .into(),
            border: Border::default().rounded(radius::CARD),
            icon: c().text_sub,
            placeholder: c().text_sub,
            value: c().text,
            selection: tile::tint(),
        })
}

/// Mono 10.5 px on `track`, a rim edge that turns `accent` while focused. No
/// `on_input` = read-only.
pub fn field<'a, Message: Clone + 'a>(
    value: &str,
    on_input: Option<impl Fn(String) -> Message + 'a>,
    on_submit: Message,
) -> Element<'a, Message> {
    let mut input = text_input("", value)
        .font(mono(Weight::Normal))
        .size(10.5)
        .line_height(LineHeight::Absolute(16.into()))
        .padding([len(4.0), len(8.0)])
        .on_submit(on_submit)
        .style(|_, status| text_input::Style {
            background: super::glass::well(c().track).into(),
            border: Border::default()
                .rounded(half(radius::TRACK))
                .width(len(1.0))
                .color(match status {
                    text_input::Status::Focused { .. } if !super::glass::on() => c().accent,
                    _ => c().rim,
                }),
            icon: c().text_sub,
            placeholder: c().text_muted,
            value: match status {
                text_input::Status::Disabled => c().text_sub,
                _ => c().text,
            },
            selection: tile::tint(),
        });
    if let Some(on_input) = on_input {
        input = input.on_input(on_input);
    }
    input.into()
}

/// The slotted field's height, the focus ring round it, and its text's room
/// left and right of the slots (`pl-8`; right: the Include screen switch and
/// the badge).
pub const SLOTS_H: f32 = 36.0;
pub const RING: f32 = 2.0;
pub const SLOTS_LEFT: f32 = 32.0;
pub const SLOTS_RIGHT: f32 = 80.0;
/// Its text size.
pub const SLOTS_TEXT: f32 = 12.0;

/// The field with slots (the bar's AI field, `.oc-input` in the bar): 12 px
/// text on `track`, a rim edge, radius 12, `width` wide with its ring (the
/// field itself `2 * RING` less), `SLOTS_H` tall; `left` and `right` (a logo
/// button, a badge) sit on it, 8 and 6 px in from its ends. `focused` (or iced's
/// own focus) = an `accent` edge and a 2 px `accent_soft` ring round it; the
/// ring's room is kept at rest, so focus never moves anything.
#[allow(clippy::too_many_arguments)]
pub fn slots<'a, Message: Clone + 'a>(
    id: &'static str,
    placeholder: &str,
    value: &str,
    on_input: impl Fn(String) -> Message + 'a,
    on_submit: Message,
    width: f32,
    focused: bool,
    (left, right): (Element<'a, Message>, Element<'a, Message>),
) -> Element<'a, Message> {
    use super::text::LINE;
    use iced::widget::{container, space, stack};
    use iced::{Center, Padding};
    let inner = width - 2.0 * len(RING);
    let input = text_input(placeholder, value)
        .id(id)
        .on_input(on_input)
        .on_submit(on_submit)
        .size(half(SLOTS_TEXT))
        .font(super::text::weight(Weight::Normal))
        .line_height(LINE)
        .width(inner)
        .align_x(super::dir::start())
        .padding(super::dir::pad(
            Padding::new((len(SLOTS_H) - half(SLOTS_TEXT) * LINE) / 2.0)
                .left(len(SLOTS_LEFT))
                .right(len(SLOTS_RIGHT)),
        ))
        .style(move |_, status| {
            let on = focused || matches!(status, text_input::Status::Focused { .. });
            text_input::Style {
                background: c().widget.into(),
                border: Border::default()
                    .rounded(half(radius::FULL))
                    .width(len(1.0))
                    // (no edges on glass: the caret says it is on)
                    .color(match on && !super::glass::on() {
                        true => c().accent,
                        false => c().rim,
                    }),
                icon: c().text_sub,
                placeholder: c().text_muted,
                value: c().text,
                selection: tile::tint(),
            }
        });
    let over = crate::dir_row![left, space::horizontal(), right]
        .padding(super::dir::pad(
            Padding::ZERO.left(len(8.0)).right(len(6.0)),
        ))
        .width(inner)
        .height(len(SLOTS_H))
        .align_y(Center);
    container(stack![input, over])
        .padding(len(RING))
        .style(move |_| container::Style {
            border: Border::default()
                .rounded(half(radius::FULL))
                .width(len(RING))
                .color(match focused {
                    true => tile::tint(),
                    false => iced::Color::TRANSPARENT,
                }),
            ..container::Style::default()
        })
        .into()
}

/// A slot's logo button (`#mainBarOpenAiBtn`): `logo` at 16 px in 20x20,
/// radius 6, `hover` under the cursor; Tab's focus an `accent` edge.
pub fn logo<'a, Message: Clone + 'a>(
    logo: iced::widget::image::Handle,
    focused: bool,
    on_press: Message,
) -> Element<'a, Message> {
    use iced::widget::{button, container, image};
    let picture = image(logo).width(len(16.0)).height(len(16.0));
    super::focus::press(
        super::tile::button(container(picture).center(len(20.0)))
            .padding(0.0)
            .style(move |_, status| button::Style {
                background: match status {
                    _ if focused => Some(tile::focus().into()),
                    button::Status::Hovered | button::Status::Pressed => Some(tile::hover().into()),
                    _ => None,
                },
                border: slot_corners(),
                ..button::Style::default()
            }),
        half(radius::FULL),
        Some(on_press),
    )
    .into()
}

/// Style E AI field (`#mainBarAiSubmitBadge`) submit chip (`.aich` / `.aich.go`): muted on `hover` while
/// empty, filled with `accent` + `on(accent)` once a question is typed (`ready`).
pub fn badge_ready<'a, Message: Clone + 'a>(
    label: &'a str,
    ready: bool,
    focused: bool,
    on_press: Message,
) -> Element<'a, Message> {
    use iced::widget::{button, row, text};
    let font = mono(Weight::Semibold);
    let enter_colour = match ready {
        true => super::themes::on(c().accent),
        false => c().text_muted,
    };
    let line = row![
        text(label).size(half(10.5)).font(font),
        super::icon::icon(super::icon::Icon::Enter, 10.0).color(enter_colour),
    ]
    .spacing(len(4.0))
    .align_y(iced::Center);
    super::focus::press(
        super::tile::button(line)
            .padding([len(3.0), len(8.0)])
            .style(move |_, status| {
                let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                let (fill, ink) = match (ready, hot) {
                    (true, _) => (c().accent, super::themes::on(c().accent)),
                    (false, true) => (tile::tint(), c().accent),
                    (false, false) => (tile::veil(), c().text_muted),
                };
                let fill = match (focused, ready) {
                    (true, true) => tile::focus_on(c().accent),
                    (true, false) => tile::focus(),
                    (false, _) => fill,
                };
                button::Style {
                    background: Some(fill.into()),
                    text_color: ink,
                    border: slot_corners(),
                    ..button::Style::default()
                }
            }),
        half(radius::FULL),
        Some(on_press),
    )
    .into()
}

/// A slot's switch (the AI field's Include screen): `glyph` at 14 px in 20x20,
/// radius 6; `accent` while `on`, `text_sub` at 45 % while off; `hover`
/// under the cursor; Tab's focus `tile::focus`.
pub fn toggle<'a, Message: Clone + 'a>(
    glyph: super::icon::Icon,
    on: bool,
    focused: bool,
    on_press: Message,
) -> Element<'a, Message> {
    use iced::widget::{button, container};
    let colour = match on {
        true => c().accent,
        false => faded(c().text_sub, 0.45),
    };
    let glyph = super::icon::icon(glyph, super::tokens::size::ICON_SMALL).color(colour);
    super::focus::press(
        super::tile::button(container(glyph).center(len(20.0)))
            .padding(0.0)
            .style(move |_, status| button::Style {
                background: match status {
                    _ if focused => Some(tile::focus().into()),
                    button::Status::Hovered | button::Status::Pressed => Some(tile::hover().into()),
                    _ => None,
                },
                border: slot_corners(),
                ..button::Style::default()
            }),
        half(radius::FULL),
        Some(on_press),
    )
    .into()
}

/// Two slot parts side by side in one slot (the switch, then the badge), 4 px apart.
pub fn pair<'a, Message: 'a>(
    first: Element<'a, Message>,
    second: Element<'a, Message>,
) -> Element<'a, Message> {
    crate::dir_row![first, second]
        .spacing(len(4.0))
        .align_y(iced::Center)
        .into()
}

/// A slot's corners.
fn slot_corners() -> Border {
    Border::default().rounded(half(radius::FULL))
}
