//! `button(content, Kind, on_press)`: every text button, one look per kind.
//! States change colour only (the layout is the same in every state, so a
//! hover redraws the button alone). No `on_press` = disabled.
//!
//! Sizes join with their first user: today the filled kinds are the design's
//! call to action (44 px across, radius 12), `Elevated` the small `.oc-btn`
//! (4x8, radius 9), `Quiet` bare text.
use super::scale::{half, len};
use super::tile;
use iced::font::Weight;
use iced::widget::{button as iced_button, container, row, text};
use iced::{Background, Border, Center, Color, Element, Fill};

use super::text::{mono, weight};
use super::themes::c;
use super::tokens::{fixed, radius, size, widget_e};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `.oc-btn`: `--ui-elevated-bg`, lighter under the cursor.
    Elevated,
    /// The call to action in the theme's accent.
    Accent,
    /// The call to action in `SUCCESS` (done: Launch).
    Success,
    /// The call to action in `DANGER` (Uninstall).
    Danger,
    /// Text that acts: `text_sub`, `text` under the cursor, no fill.
    Quiet,
    /// Quiet text that removes (History's Clear all): `DANGER` under the cursor.
    Remove,
}

impl Kind {
    #[cfg(test)]
    pub const ALL: [Kind; 6] = [
        Kind::Elevated,
        Kind::Accent,
        Kind::Success,
        Kind::Danger,
        Kind::Quiet,
        Kind::Remove,
    ];

    /// A call to action's fill.
    fn fill(self) -> Option<Color> {
        match self {
            Kind::Accent => Some(c().accent),
            Kind::Success => Some(fixed::SUCCESS),
            Kind::Danger => Some(fixed::DANGER),
            Kind::Elevated | Kind::Quiet | Kind::Remove => None,
        }
    }
}

pub fn button<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    kind: Kind,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    button_stop(content, kind, on_press, radius::CONTROL).into()
}

/// `Elevated` as a pill: the small word button of a floating bar or header.
pub fn pill<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    button_stop(content, Kind::Elevated, on_press, radius::FULL).into()
}

/// A question's Cancel (`kind`'s look): focused when the question opens, by
/// its id (`focus::CANCEL`), so Enter cancels.
pub fn cancel<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    kind: Kind,
    on_press: Message,
) -> Element<'a, Message> {
    (button_stop(content, kind, Some(on_press), radius::CONTROL).id(super::focus::CANCEL)).into()
}

fn button_stop<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    kind: Kind,
    on_press: Option<Message>,
    corner: f32,
) -> super::focus::Stop<'a, Message> {
    use iced_button::Status;
    let hot = |status| matches!(status, Status::Hovered | Status::Pressed);
    let enabled = on_press.is_some();
    let b =
        match kind.fill() {
            // `brightness(1.1)` on hover; `scale(.99)` while pressed, drawn as a 2 px
            // edge of the window's colour taking the fill in (.99 of 370 px)
            Some(fill) => super::tile::button(container(content).center(Fill))
                .width(Fill)
                .height(size::CTA_H)
                .padding(0)
                .style(move |_, status| iced_button::Style {
                    // dimmed when off (the design has none); a status not yet
                    // known (before the first redraw) counts as at rest
                    background: Some(Background::Color(match status {
                        _ if !enabled => faded(fill, 0.45),
                        Status::Hovered | Status::Pressed => brighter(fill),
                        _ => fill,
                    })),
                    text_color: super::themes::on(fill),
                    border: Border::default()
                        .rounded(radius::CARD)
                        .width(if status == Status::Pressed { 2 } else { 0 })
                        .color(c().bg),
                    ..iced_button::Style::default()
                }),
            None if kind == Kind::Elevated => super::tile::button(content)
                .padding([4.0, 8.0])
                .style(move |_, status| {
                    let (bg, fg) = elevated_colours(hot(status), enabled);
                    iced_button::Style {
                        background: Some(bg.into()),
                        text_color: fg,
                        border: Border::default().rounded(corner),
                        ..iced_button::Style::default()
                    }
                }),
            None => super::tile::button(content)
                .padding(0)
                .style(move |_, status| iced_button::Style {
                    text_color: match status {
                        _ if !enabled => c().text_muted,
                        Status::Hovered | Status::Pressed if kind == Kind::Remove => {
                            super::glass::danger()
                        }
                        Status::Hovered | Status::Pressed => c().text,
                        _ => c().text_sub,
                    },
                    ..iced_button::Style::default()
                }),
        };
    match kind.fill() {
        Some(fill) => super::focus::press(b, radius::CARD, on_press).on_fill(fill),
        None => super::focus::press(b, corner, on_press),
    }
}

/// `.oc-btn` across its share of a row (`grid` buttons, 8x13 px): `content`
/// centred.
pub fn fill<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    use iced_button::Status;
    let enabled = on_press.is_some();
    super::focus::press(
        super::tile::button(container(content).center_x(Fill))
            .width(Fill)
            .padding([8.0, 13.0])
            .style(move |_, status| iced_button::Style {
                background: Some(
                    match status {
                        Status::Hovered | Status::Pressed => tile::raised_hover(),
                        _ => tile::raised(),
                    }
                    .into(),
                ),
                text_color: match enabled {
                    false => c().text_muted,
                    true => c().text,
                },
                border: Border::default().rounded(radius::CONTROL),
                ..iced_button::Style::default()
            }),
        radius::CONTROL,
        on_press,
    )
    .into()
}

/// A setting row's one button (`setting_row::action`): `Elevated` fills its
/// share of the control column, `height` tall, its content centred. The same
/// look as the small `Elevated`, only wider.
pub fn control<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    height: f32,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    control_stop(content, height, on_press).into()
}

/// `control` as its focus stop (a question's Cancel gets its id).
pub fn control_stop<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    height: f32,
    on_press: Option<Message>,
) -> super::focus::Stop<'a, Message> {
    let enabled = on_press.is_some();
    super::focus::press(
        super::tile::button(container(content).center(Fill))
            .width(Fill)
            .height(height)
            .padding([0.0, 8.0])
            .style(move |_, status| iced_button::Style {
                background: Some(
                    match status {
                        iced_button::Status::Hovered | iced_button::Status::Pressed => {
                            tile::raised_hover()
                        }
                        _ => tile::raised(),
                    }
                    .into(),
                ),
                text_color: match enabled {
                    false => c().text_muted,
                    true => c().text,
                },
                // the edge the dropdown's opener has: on a card the fill alone reads as bare text
                border: Border::default()
                    .rounded(radius::CONTROL)
                    .width(1)
                    .color(c().elevated_border),
                ..iced_button::Style::default()
            }),
        radius::CONTROL,
        on_press,
    )
}

/// A call to action's label: 13 px / 600, and an optional mono note at 75 %
/// (" · 19 MB"; full where 75 % would not read), in the ink its button gives it (`themes::on`).
pub fn cta_label<'a, Message: 'a>(label: &'a str, note: Option<String>) -> Element<'a, Message> {
    let mut line = row![text(label).size(13).font(weight(Weight::Semibold))]
        .spacing(8)
        .align_y(Center);
    if let Some(note) = note {
        let (fill, ink) = (c().accent, super::themes::on(c().accent));
        let quiet = super::colour::mix(fill, ink, 0.75);
        let reads = super::themes::contrast(quiet, fill) >= 4.5;
        line = line.push(
            text(note)
                .size(11)
                .font(mono(Weight::Normal))
                .color(if reads { faded(ink, 0.75) } else { ink }),
        );
    }
    line.into()
}

/// `.oc-btn`'s label: 12 px / 500 (the button gives the colour).
pub fn label<'a>(label: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    use super::tokens::Role;
    text(label)
        .size(super::text::size(Role::CONTROL))
        .font(super::text::font(Role::CONTROL))
        .line_height(1.5)
}

/// `regular` with round ends, in a floating bar's group.
pub fn regular_round<'a, Message: Clone + 'a>(
    label: &'a str,
    accent: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    regular_at(label, accent, radius::FULL, None, on_press)
}

/// `.oc-btn` at its own size (6x13 px, radius 9, `label`'s 12 px / 500):
/// `elevated` with its edge, lighter under the cursor; `accent` (a card's
/// primary action, `.oc-model-primary`) the accent with the window's colour
/// as text, 600, brighter under the cursor. A 2 px inset edge while pressed;
/// no `on_press` = dimmed (`opacity .45`), same size and place.
pub fn regular<'a, Message: Clone + 'a>(
    label: &'a str,
    accent: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    regular_at(label, accent, radius::CONTROL, None, on_press)
}

/// `regular_round` as wide as `width`, its word centred (a group of equal buttons).
pub fn regular_round_in<'a, Message: Clone + 'a>(
    label: &'a str,
    width: f32,
    on_press: Message,
) -> Element<'a, Message> {
    regular_at(label, false, radius::FULL, Some(width), Some(on_press))
}

fn regular_at<'a, Message: Clone + 'a>(
    label: &'a str,
    accent: bool,
    corner: f32,
    width: Option<f32>,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    use super::tokens::Role;
    use iced_button::Status;
    let live = on_press.is_some();
    let font = match accent {
        true => weight(Weight::Semibold),
        false => super::text::font(Role::CONTROL),
    };
    let words = text(label)
        .size(super::text::size(Role::CONTROL))
        .font(font);
    // a floating bar's pill is as tall as the round buttons beside it
    let b = match corner == radius::FULL {
        true => match width {
            Some(w) => super::tile::button(container(words).center(Fill))
                .width(w)
                .padding(0),
            None => super::tile::button(container(words).center_y(Fill)).padding([0.0, 13.0]),
        }
        .height(super::scale::len(size::ICON_BUTTON)),
        false => super::tile::button(words).padding([6.0, 13.0]),
    };
    super::focus::press(
        b.style(move |_, status| {
            let hot = live && matches!(status, Status::Hovered | Status::Pressed);
            let (fill, ink, edge) = match accent {
                true => (c().accent, c().bg, c().accent),
                false => (tile::raised(), c().text, c().elevated_border),
            };
            let fill = match () {
                _ if hot && accent => brighter(fill),
                _ if hot => tile::raised_hover(),
                _ => fill,
            };
            let dim = |v: Color| if live { v } else { faded(v, 0.45) };
            let (width, edge) = match () {
                _ if live && status == Status::Pressed => (2.0, c().widget),
                _ => (1.0, edge),
            };
            iced_button::Style {
                background: Some(dim(fill).into()),
                text_color: dim(ink),
                border: Border::default()
                    .rounded(corner)
                    .width(width)
                    .color(dim(edge)),
                ..iced_button::Style::default()
            }
        }),
        corner,
        on_press,
    )
    .into()
}

/// An on / off pill (the composer's Include screen, `#aiIncludeScreenToggle`):
/// `.oc-btn`'s look at 4x10 px, radius 8, a 6 px dot (`accent` while `on`,
/// `text_muted` while off) and the 11 px label; lighter under the cursor, a 2
/// px inset edge while pressed.
pub fn switch<'a, Message: Clone + 'a>(
    label: &'a str,
    on: bool,
    on_press: Message,
) -> Element<'a, Message> {
    use super::tokens::{Role, space};
    use iced_button::Status;
    let dot = super::chip::dot(if on { c().accent } else { c().text_muted });
    let line = crate::dir_row![
        dot,
        text(label)
            .size(super::text::size(Role::META))
            .font(super::text::font(Role::META))
    ]
    .spacing(space::GAP)
    .align_y(Center);
    super::focus::press(
        super::tile::button(line)
            .padding([4.0, 10.0])
            .style(|_, status| {
                let (fill, width, edge) = match status {
                    Status::Pressed => (tile::raised_hover(), 1.0, c().rim),
                    Status::Hovered => (tile::raised_hover(), 1.0, c().divider),
                    _ => (tile::veil(), 1.0, c().divider),
                };
                iced_button::Style {
                    background: Some(fill.into()),
                    text_color: c().text,
                    border: Border::default()
                        .rounded(radius::FULL)
                        .width(width)
                        .color(super::glass::edge(edge)),
                    ..iced_button::Style::default()
                }
            }),
        radius::FULL,
        Some(on_press),
    )
    .into()
}

/// An on / off switch (Snip's toolbar panels: Outline, Fill, Bold, Line
/// help; every Off / On setting, `segmented::boolean`): a 32x18 pill, `accent` with its knob right
/// while on, `track` with a `text_sub` edge and the knob left while off; the knob 12 px, white (`fixed::HANDLE`)
/// on / `text_sub` off. No `on_press` = dimmed (an option that does not
/// apply, e.g. Fill for a line). Lighter under the cursor.
pub fn toggle<'a, Message: Clone + 'a>(
    on: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    use iced::alignment::Horizontal;
    use iced_button::Status;
    let live = on_press.is_some();
    let knob_ink = match on {
        true => fixed::HANDLE,
        false => c().text_sub,
    };
    // (the chosen side of its `tile::glide`: the knob glides over)
    let knob = super::tile::button(iced::widget::Space::new())
        .width(TOGGLE_KNOB)
        .height(TOGGLE_KNOB)
        .padding(0)
        .chosen(true)
        .style(move |_, _| iced_button::Style {
            background: Some(knob_ink.into()),
            border: Border::default().rounded(radius::FULL),
            ..iced_button::Style::default()
        });
    // right to left: "on" is the knob at the left
    let side = if on != super::dir::rtl() {
        Horizontal::Right
    } else {
        Horizontal::Left
    };
    let switch = super::focus::press(
        super::tile::button(container(knob).align_x(side).center_y(Fill).width(Fill))
            .width(TOGGLE.width)
            .height(TOGGLE.height)
            .padding(3)
            .style(move |_, status| {
                let hot = live && matches!(status, Status::Hovered | Status::Pressed);
                let fill = match (on, hot) {
                    (true, false) => c().accent,
                    (true, true) => brighter(c().accent),
                    (false, false) => c().track,
                    (false, true) => tile::veil(),
                };
                let alpha = if live { 1.0 } else { 0.4 };
                iced_button::Style {
                    background: Some(faded(fill, alpha).into()),
                    border: Border::default()
                        .rounded(radius::FULL)
                        .width(if on { 0 } else { 1 })
                        // (the off edge is the text colour's, so the switch reads in a light theme)
                        .color(faded(c().text_sub, 0.5 * alpha)),
                    ..iced_button::Style::default()
                }
            }),
        radius::FULL,
        on_press.clone(),
    )
    // the arrows: toward the end turns it on, the other way off (a press flips it)
    .steps(move |step| match (step, on) {
        (super::focus::Step::On, false) | (super::focus::Step::Back, true) => on_press.clone(),
        _ => None,
    });
    let pill = super::tile::Pill {
        fill: match on {
            true => || fixed::HANDLE,
            false => || c().text_sub,
        },
        edge: || Color::TRANSPARENT,
        radius: radius::FULL,
        bar: None,
    };
    super::tile::glide(switch, Some(usize::from(on)), pill)
}

/// `toggle`'s size and its knob's.
pub const TOGGLE: iced::Size = iced::Size::new(32.0, 18.0);
const TOGGLE_KNOB: f32 = 12.0;

/// A round button in the accent with nothing on it, `side` across (a control
/// minimised to a dot: the live controller); brighter under the cursor, a
/// 2 px inset edge of the widget colour while pressed.
pub fn dot<'a, Message: Clone + 'a>(side: f32, on_press: Message) -> Element<'a, Message> {
    use iced_button::Status;
    super::focus::press(
        super::tile::button(iced::widget::Space::new())
            .width(side)
            .height(side)
            .padding(0)
            .style(|_, status| iced_button::Style {
                background: Some(
                    match status {
                        Status::Hovered | Status::Pressed => brighter(c().accent),
                        _ => c().accent,
                    }
                    .into(),
                ),
                border: Border::default()
                    .rounded(radius::FULL)
                    .width(if status == Status::Pressed { 2 } else { 0 })
                    .color(c().widget),
                ..iced_button::Style::default()
            }),
        radius::FULL,
        Some(on_press),
    )
    .into()
}

/// `c` as CSS `brightness(1.1)` draws it.
fn brighter(c: Color) -> Color {
    let up = |v: f32| (v * 1.1).min(1.0);
    Color {
        r: up(c.r),
        g: up(c.g),
        b: up(c.b),
        a: c.a,
    }
}

/// `c` at `alpha` of its opacity.
pub(super) fn faded(c: Color, alpha: f32) -> Color {
    Color {
        a: c.a * alpha,
        ..c
    }
}

/// A compact pill's height inside a style E segment (`.pl`).
pub const COMPACT_H: f32 = widget_e::PILL_H;

/// The compact pill (the bar's Search in browser, Copy text, Translate): a
/// 14 px glyph and an 11.5 px label (`label: None` = the glyph alone, narrow
/// screens), centred in `width` x `COMPACT_H`, radius 12. `.oc-btn`'s look:
/// `elevated` with its edge, lighter under the cursor, a 2 px inset edge while
/// pressed. `active` (the current choice) is `accent_soft` with `accent` text;
/// Tab's focus an `accent` edge; no `on_press` = dimmed, same size and place.
pub fn compact<'a, Message: Clone + 'a>(
    glyph: char,
    label: Option<&'a str>,
    width: f32,
    state: (bool, bool),
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let glyph = text(glyph)
        .font(super::icon::FONT)
        .size(super::scale::len(size::ICON_SMALL));
    compact_with(
        glyph.into(),
        label,
        (width, len(COMPACT_H)),
        state,
        on_press,
    )
}

/// The chat composer's round send / stop button (design `.send`): `side` px across, the accent
/// fill with an on-accent glyph while it can act (`on_press`), the `hover` fill with a muted glyph
/// while it cannot (`.send.dis`).
pub fn compact_round<'a, Message: Clone + 'a>(
    glyph: char,
    side: f32,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    use iced_button::Status;
    let live = on_press.is_some();
    let glyph = text(glyph)
        .font(super::icon::FONT)
        .size(super::scale::len(size::ICON_SMALL));
    super::focus::press(
        super::tile::button(container(glyph).center(Fill))
            .width(side)
            .height(side)
            .padding(0)
            .style(move |_, status| {
                let (fill, ink) = match live {
                    true => (c().accent, super::themes::on(c().accent)),
                    false => (tile::veil(), c().text_muted),
                };
                let fill = match status {
                    Status::Hovered | Status::Pressed if live => brighter(fill),
                    _ => fill,
                };
                iced_button::Style {
                    background: Some(fill.into()),
                    text_color: ink,
                    border: Border::default().rounded(radius::FULL),
                    ..iced_button::Style::default()
                }
            }),
        radius::FULL,
        on_press,
    )
    .into()
}

/// `compact` with the kit spinner (`spinner::spinner`, `turn` of the way
/// round; `still` = reduced motion) in its glyph's place: the pill's work
/// goes on (main mode's Copy text while the screen's text is read, #169).
pub fn compact_spinning<'a, Message: Clone + 'a>(
    (turn, still): (f32, bool),
    label: Option<&'a str>,
    width: f32,
    state: (bool, bool),
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let logo = super::logo::logo(size::ICON_SMALL as u32);
    let glyph = super::spinner::spinner(logo, size::ICON_SMALL, turn, still);
    compact_with(glyph, label, (width, len(COMPACT_H)), state, on_press)
}

fn compact_with<'a, Message: Clone + 'a>(
    glyph: Element<'a, Message>,
    label: Option<&'a str>,
    (width, height): (f32, f32),
    (active, focused): (bool, bool),
    on_press: Option<Message>,
) -> Element<'a, Message> {
    use super::tokens::{Role, space};
    let live = on_press.is_some();
    let content = row![glyph]
        .push(label.map(|l| {
            text(l)
                .size(super::text::size(Role::BAR_PILL))
                .font(super::text::font(Role::BAR_PILL))
        }))
        .spacing(len(space::GAP))
        .align_y(Center);
    super::focus::press(
        super::tile::button(container(content).center(Fill))
            .width(width)
            .height(height)
            .padding(0)
            .style(move |_, status| {
                let state = tile::State {
                    on: active && live,
                    off: !live,
                    focused,
                    ..tile::State::default()
                };
                tile::plain(state, half(radius::FULL), c().text, status)
            }),
        half(radius::FULL),
        on_press,
    )
    .into()
}

/// A toolbar's action (Snip's Copy and Save, icon-only, owner 2026-11-02): a
/// 16 px glyph, `size::ICON_BUTTON` square, radius 9. `Accent` = the primary
/// (accent fill, `themes::on` glyph), else `Elevated` (`elevated`, its edge).
/// Tab's `focused`: `tile::focus` (Elevated) or `tile::focus_on` (Accent); never a ring.
pub fn tool<'a, Message: Clone + 'a>(
    glyph: char,
    kind: Kind,
    focused: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    tool_sized(glyph, size::ICON, kind, focused, on_press)
}

/// `tool` with its glyph at `px` (the Snip bar's Copy).
pub fn tool_sized<'a, Message: Clone + 'a>(
    glyph: char,
    px: f32,
    kind: Kind,
    focused: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let content = super::icon::glyph(glyph, px);
    let side = super::scale::len(size::ICON_BUTTON);
    tooled_box(
        content,
        side,
        (side, super::scale::half(radius::FULL)),
        kind,
        false,
        focused,
        on_press,
    )
}

/// Style E full-width strip action button (`.btnw.acc` / `.btnw.q`): 36 px tall,
/// 11 px corners, 14 px glyph + 12 px label in reading order (`dir_row!`).
/// `Kind::Accent` = accent fill; `Kind::Quiet` = a borderless `hover` veil over the widget (only here: Quiet elsewhere is unchanged).
pub fn strip_action<'a, Message: Clone + 'a>(
    glyph: char,
    label: impl text::IntoFragment<'a>,
    width: f32,
    kind: Kind,
    focused: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    use super::tokens::{Role, space};
    let label_role = match kind {
        Kind::Accent => Role::CTA,
        _ => Role::CONTROL,
    };
    let content = crate::dir_row![
        text(glyph)
            .font(super::icon::FONT)
            .size(super::scale::len(size::ICON_SMALL)),
        text(label)
            .size(super::text::size(Role::CONTROL))
            .font(super::text::font(label_role))
            .wrapping(text::Wrapping::None),
    ]
    .spacing(space::GAP)
    .align_y(Center);
    tooled_box(
        content,
        width,
        (widget_e::STRIP_BTN_H, radius::FULL),
        kind,
        kind == Kind::Quiet,
        focused,
        on_press,
    )
}

/// `tool` with a label after its glyph, `width` wide (the Steps strip's Copy
/// all, Snip's "Add step N" in Copy's place). No `on_press` = dimmed (.45).
pub fn labelled<'a, Message: Clone + 'a>(
    glyph: char,
    label: impl text::IntoFragment<'a>,
    width: f32,
    kind: Kind,
    focused: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    labelled_sized(
        glyph,
        label,
        width,
        (size::ICON_BUTTON, radius::CONTROL),
        kind,
        focused,
        on_press,
    )
}

/// `labelled` with its own `(height, corner)` (the Studio's floating pills: 32 px, pill corners).
pub fn labelled_sized<'a, Message: Clone + 'a>(
    glyph: char,
    label: impl text::IntoFragment<'a>,
    width: f32,
    (height, corner): (f32, f32),
    kind: Kind,
    focused: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    use super::tokens::{Role, space};
    let content = row![
        text(glyph)
            .font(super::icon::FONT)
            .size(super::scale::len(size::ICON_SMALL)),
        text(label)
            .size(super::text::size(Role::CONTROL))
            .font(super::text::font(Role::CTA))
            .wrapping(text::Wrapping::None),
    ]
    .spacing(space::GAP)
    .align_y(Center);
    tooled_box(
        content,
        width,
        (height, corner),
        kind,
        false,
        focused,
        on_press,
    )
}

/// A dialog's button: `label` only, centred, `width` wide, the kit's tool height, the same
/// for every `kind` (Elevated beside Accent were two heights). `dialog_width` sizes a row of
/// them.
pub fn dialog<'a, Message: Clone + 'a>(
    label: &'a str,
    width: f32,
    kind: Kind,
    on_press: Message,
) -> Element<'a, Message> {
    use super::tokens::Role;
    let content = text(label)
        .size(super::text::size(Role::CONTROL))
        .font(super::text::font(Role::CTA))
        .wrapping(text::Wrapping::None);
    tooled(content, width, kind, false, Some(on_press))
}

/// The one width for a row of dialog buttons: the longest label and 14 px each side (96 at least).
pub fn dialog_width(labels: &[&str]) -> f32 {
    use super::tokens::Role;
    let longest = (labels.iter())
        .map(|l| {
            super::text::width(
                l,
                super::text::size(Role::CONTROL),
                super::text::font(Role::CTA),
            )
        })
        .fold(0.0, f32::max);
    (longest + 28.0).ceil().max(96.0)
}

/// The width `labelled` needs for `label` (its glyph, the gap, 14 px each side).
pub fn labelled_width(label: &str) -> f32 {
    labelled_width_padded(label, 14.0)
}

/// `labelled_width` with `side` px of padding each side (the Studio's 12 px pill buttons).
pub fn labelled_width_padded(label: &str, side: f32) -> f32 {
    use super::tokens::{Role, space};
    let words = super::text::width(
        label,
        super::text::size(Role::CONTROL),
        super::text::font(Role::CTA),
    );
    let len = super::scale::len;
    (2.0 * len(side) + len(size::ICON_SMALL) + space::GAP + words).ceil()
}

/// A section that opens in place (the What's new card's Fixes): a chevron
/// (`ChevronDown` closed, `ChevronUp` open), `title` (13 px / 600) and `count`
/// (muted), across the row on `hover`, radius 9, 36 px tall.
pub fn fold<'a, Message: Clone + 'a>(
    title: &'a str,
    count: usize,
    open: bool,
    on_press: Message,
) -> Element<'a, Message> {
    use super::icon::{Icon, icon};
    use super::tokens::Role;
    use iced_button::Status;
    let chevron = match open {
        true => Icon::ChevronUp,
        false => Icon::ChevronDown,
    };
    let content = crate::dir_row![
        icon(chevron, size::ICON_SMALL).color(c().text_sub),
        super::text::text(Role::CTA, title),
        super::text::muted(Role::ROW_DESC, count.to_string()),
    ]
    .spacing(8)
    .align_y(Center);
    // at the start edge (right to left: the right)
    let content = container(content)
        .center_y(Fill)
        .width(Fill)
        .align_x(super::dir::start());
    super::focus::press(
        super::tile::button(content)
            .width(Fill)
            .height(FOLD_H)
            .padding([0.0, 10.0])
            .style(|_, status| iced_button::Style {
                background: Some(
                    match status {
                        Status::Hovered | Status::Pressed => tile::raised_hover(),
                        _ => tile::veil(),
                    }
                    .into(),
                ),
                text_color: c().text,
                border: Border::default().rounded(radius::CARD),
                ..iced_button::Style::default()
            }),
        radius::CARD,
        Some(on_press),
    )
    .into()
}

/// `fold`'s height.
pub const FOLD_H: f32 = 36.0;

fn tooled<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    width: f32,
    kind: Kind,
    focused: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    tooled_corner(content, width, kind, focused, radius::CONTROL, on_press)
}

fn tooled_corner<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    width: f32,
    kind: Kind,
    focused: bool,
    corner: f32,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    tooled_box(
        content,
        width,
        (size::ICON_BUTTON, corner),
        kind,
        false,
        focused,
        on_press,
    )
}

fn tooled_box<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    width: f32,
    (height, corner): (f32, f32),
    kind: Kind,
    veil: bool,
    focused: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    use iced_button::Status;
    let live = on_press.is_some();
    let stop = super::focus::press(
        super::tile::button(container(content).center(Fill))
            .width(width)
            .height(height)
            .padding(0)
            .style(move |_, status| {
                let hot = live && matches!(status, Status::Hovered | Status::Pressed);
                let accent = kind == Kind::Accent;
                let fill = match () {
                    _ if accent && !live => faded(c().accent, 0.45),
                    _ if accent && focused => tile::focus_on(c().accent),
                    _ if accent && hot => brighter(c().accent),
                    _ if accent => c().accent,
                    _ if focused => tile::focus(),
                    _ if hot => tile::raised_hover(),
                    _ if veil => tile::veil(),
                    _ => tile::raised(),
                };
                let text_color = match () {
                    _ if accent && !live => faded(super::themes::on(c().accent), 0.45),
                    _ if !live => c().text_muted,
                    _ if accent => super::themes::on(c().accent),
                    _ => c().text,
                };
                let (width, edge) = match () {
                    _ if live && status == Status::Pressed => (2.0, c().widget),
                    _ if accent || veil => (0.0, c().accent),
                    _ => (1.0, c().elevated_border),
                };
                iced_button::Style {
                    background: Some(fill.into()),
                    text_color,
                    border: Border::default().rounded(corner).width(width).color(edge),
                    ..iced_button::Style::default()
                }
            }),
        corner,
        on_press,
    );
    match kind {
        Kind::Accent => stop.on_fill(c().accent).into(),
        _ => stop.into(),
    }
}

/// Shared background and foreground colours for elevated buttons (one source of truth).
fn elevated_colours(hot: bool, enabled: bool) -> (Color, Color) {
    let bg = if hot && enabled {
        tile::raised_hover()
    } else {
        tile::raised()
    };
    let fg = if enabled { c().text } else { c().text_muted };
    (bg, fg)
}

/// Compact label-sized accent CTA button (icon + label, 42 px high, 24 px side pad, 11 px corners).
pub fn compact_accent<'a, Message: Clone + 'a>(
    glyph_char: char,
    txt: &'a str,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    use super::tokens::Role;
    use super::tokens::button as tok;
    use iced_button::Status;
    let enabled = on_press.is_some();
    let inner = crate::dir_row![
        super::icon::glyph(glyph_char, size::ICON_SMALL).color(fixed::ON_ACCENT),
        text(txt)
            .size(super::text::size(Role::CONCARD_CTA))
            .font(super::text::font(Role::CONCARD_CTA))
            .color(fixed::ON_ACCENT),
    ]
    .spacing(super::tokens::space::GAP)
    .align_y(Center);
    super::focus::press(
        super::tile::button(container(inner).center_y(Fill))
            .height(tok::COMPACT_ACCENT_H)
            .padding([0.0, tok::COMPACT_ACCENT_PAD_X])
            .style(move |_, status| {
                let hot = matches!(status, Status::Hovered | Status::Pressed);
                let bg = if !enabled {
                    faded(c().accent, 0.45)
                } else if hot {
                    super::colour::mix(c().accent, Color::WHITE, tok::COMPACT_ACCENT_HOVER_MIX)
                } else {
                    c().accent
                };
                iced_button::Style {
                    background: Some(bg.into()),
                    text_color: fixed::ON_ACCENT,
                    border: Border::default().rounded(tok::COMPACT_ACCENT_RADIUS),
                    ..iced_button::Style::default()
                }
            }),
        tok::COMPACT_ACCENT_RADIUS,
        on_press,
    )
    .into()
}

/// Compact elevated action button (38 px high, 20 px side pad, 9 px corners, 1 px rim).
pub fn compact_elevated<'a, Message: Clone + 'a>(
    txt: &'a str,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    use super::tokens::button as tok;
    use iced_button::Status;
    let enabled = on_press.is_some();
    super::focus::press(
        super::tile::button(container(label(txt)).center_y(Fill))
            .height(tok::COMPACT_ELEVATED_H)
            .padding([0.0, tok::COMPACT_ELEVATED_PAD_X])
            .style(move |_, status| {
                let hot = matches!(status, Status::Hovered | Status::Pressed);
                let (bg, fg) = elevated_colours(hot, enabled);
                iced_button::Style {
                    background: Some(bg.into()),
                    text_color: fg,
                    border: Border::default()
                        .rounded(radius::CONTROL)
                        .width(1)
                        .color(c().rim),
                    ..iced_button::Style::default()
                }
            }),
        radius::CONTROL,
        on_press,
    )
    .into()
}

/// Compact outlined danger pill button (28 px high, 12 px side pad, red text and thin red border).
pub fn danger_pill<'a, Message: Clone + 'a>(
    txt: &'a str,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    use super::tokens::Role;
    use super::tokens::button as tok;
    use iced_button::Status;
    super::focus::press(
        super::tile::button(
            container(
                text(txt)
                    .size(super::text::size(Role::CONTROL))
                    .font(super::text::font(Role::CONTROL))
                    .color(fixed::DANGER),
            )
            .center_y(Fill),
        )
        .height(tok::COMPACT_PILL_H)
        .padding([0.0, tok::COMPACT_PILL_PAD_X])
        .style(|_, status| {
            let hot = matches!(status, Status::Hovered | Status::Pressed);
            iced_button::Style {
                background: hot.then(|| faded(fixed::DANGER, tok::COMPACT_DANGER_HOVER_A).into()),
                text_color: fixed::DANGER,
                border: Border::default()
                    .rounded(radius::CONTROL)
                    .width(1)
                    .color(faded(fixed::DANGER, tok::COMPACT_DANGER_BORDER_A)),
                ..iced_button::Style::default()
            }
        }),
        radius::CONTROL,
        on_press,
    )
    .into()
}

#[cfg(test)]
mod f04_tests {
    use super::*;
    use crate::shared::kit::testing::shot;

    /// M-01: a switch's knob glides over (the click has flipped it already), then stops;
    /// reduced motion = there at once.
    #[test]
    fn m01_a_switchs_knob_glides_over() {
        let view = |on| super::toggle(on, Some(()));
        let mut w = shot::Window::new(iced::Size::new(60.0, 40.0), 1.0);
        let mut at = |on, ms| w.frame(view(on), ms, None, &[]);
        let off = at(false, 0);
        assert!(!off.moving);
        let start = at(true, 1000);
        let mid = at(true, 1060);
        let end = at(true, 1160);
        assert!(start.moving && mid.moving && !end.moving);
        assert!(start.px != mid.px && mid.px != end.px);
        crate::shared::kit::motion::set_reduced(true);
        let back = at(false, 2000);
        crate::shared::kit::motion::set_reduced(false);
        assert!(!back.moving);
    }

    /// F-04 (design `.send`): the chat's round send button is an accent disc while it can act and the
    /// `hover` disc (`.send.dis`) while it cannot.
    #[test]
    fn f04_the_round_send_button_is_a_disc_accent_when_live_muted_when_not() {
        let colours = crate::shared::kit::themes::c();
        let centre = |live: bool| {
            let px = shot::render(compact_round('\u{e0a2}', 30.0, live.then_some(())), 30, 30);
            let at = |x: usize, y: usize| {
                let i = (y * 30 + x) * 4;
                [px[i], px[i + 1], px[i + 2], px[i + 3]]
            };
            // the disc's edge, clear of the glyph; the window behind it
            (at(3, 15), at(0, 0))
        };
        let over = |fill: Color, back: [u8; 4]| {
            let mix =
                |f: f32, b: u8| (f * fill.a * 255.0 + b as f32 * (1.0 - fill.a)).round() as u8;
            [
                mix(fill.r, back[0]),
                mix(fill.g, back[1]),
                mix(fill.b, back[2]),
                255,
            ]
        };
        let (live, back) = centre(true);
        assert_eq!(live, colours.accent.into_rgba8());
        let (dead, back_dead) = centre(false);
        // `hover` laid over the window, within one level per channel (rounding)
        let want = over(colours.hover, back_dead);
        assert!(dead.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1));
        assert_eq!(back, back_dead); // round: the corner is the window
    }

    /// A call to action's label reads on its fill in every theme, as drawn (the word card's
    /// Explain was dark on Daylight's blue, 3.9:1).
    #[test]
    fn a_call_to_actions_label_reads_in_every_theme() {
        use crate::shared::kit::testing::shot;
        use crate::shared::kit::themes::{self, contrast};
        for theme in themes::THEMES {
            themes::set(theme);
            for kind in [Kind::Accent, Kind::Success, Kind::Danger] {
                let label = cta_label("8888888", Some(" · 88".into()));
                let cta = container(button(label, kind, Some(()))).width(200);
                let px = shot::render(cta.into(), 200, size::CTA_H as u32);
                let at = |i: usize| Color::from_rgb8(px[i], px[i + 1], px[i + 2]);
                // (left of the middle: the label; its fill, beside it)
                let y = size::CTA_H as usize / 2;
                let fill = at((y * 200 + 20) * 4);
                let best = (y - 6..y + 6)
                    .flat_map(|y| (40..100).map(move |x| (y * 200 + x) * 4))
                    .map(|i| contrast(at(i), fill))
                    .fold(0.0, f32::max);
                assert!(best >= 4.5, "{:?}", (theme.id, kind, best));
            }
        }
        themes::set(&themes::SAPPHIRE);
    }
}
