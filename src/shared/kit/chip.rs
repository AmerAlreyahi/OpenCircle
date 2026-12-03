//! A chip: a short label on a tint. `chip` (mono on `accent_soft`), `tag`
//! (Labs' "Experimental"), `badge` (the sidebar's "Exp") and `status` (a
//! header pill with a dot: Settings' auto-save), `pill` (a round label).
use iced::font::Weight;
use iced::widget::{Space, container, row, text};
use iced::{Border, Center, Color, Element};

use super::button::faded;
use super::text::{mono, weight};
use super::themes::c;
use super::tokens::{fixed, radius, size, space, widget_e};

/// The design's `rounded` (4 px): a tag's and a badge's corners.
const SMALL: f32 = 4.0;

/// Mono on `accent_soft` (the setup's version): 10.5 px / 500, 2x8 px, 20 px tall.
pub fn chip<'a, Message: 'a>(label: String) -> Element<'a, Message> {
    container(
        text(label)
            .size(10.5)
            .font(mono(Weight::Medium))
            .color(c().accent),
    )
    .padding([2, 8])
    .height(20)
    .center_y(20)
    .style(|_| container::Style {
        background: Some(c().accent_soft.into()),
        border: Border::default().rounded(radius::FULL),
        ..container::Style::default()
    })
    .into()
}

/// 10 px `text_sub` on `hover` with a divider edge, 2x6 px (a Labs row's
/// "Experimental").
pub fn tag<'a, Message: 'a>(label: &'a str) -> Element<'a, Message> {
    container(text(label).size(10).font(weight(Weight::Normal)))
        .padding([2, 6])
        .style(|_| container::Style {
            background: Some(c().hover.into()),
            text_color: Some(c().text_sub),
            border: Border::default().rounded(SMALL).width(1).color(c().divider),
            ..container::Style::default()
        })
        .into()
}

/// 9.5 px `text_muted` on `hover`, 2x6 px, no edge (a sidebar item's "Exp").
pub fn badge<'a, Message: 'a>(
    label: impl iced::widget::text::IntoFragment<'a>,
) -> Element<'a, Message> {
    container(text(label).size(9.5).font(weight(Weight::Normal)))
        .padding([2, 6])
        .style(|_| container::Style {
            background: Some(c().hover.into()),
            text_color: Some(c().text_muted),
            border: Border::default().rounded(SMALL),
            ..container::Style::default()
        })
        .into()
}

/// A small accent disc with a count (the glossary button's names to
/// review): 9 px / 600 in the window's colour on `accent`, round.
pub fn count<'a, Message: 'a>(n: usize) -> Element<'a, Message> {
    container(
        text(n.min(9).to_string())
            .size(9)
            .font(weight(Weight::Semibold)),
    )
    .padding([1, 5])
    .style(|_| container::Style {
        background: Some(c().accent.into()),
        text_color: Some(super::themes::on(c().accent)),
        border: Border::default().rounded(radius::FULL),
        ..container::Style::default()
    })
    .into()
}

/// A round pill: 10.5 px `text_sub` (`mono`: 11 px mono) on `hover` with a
/// divider edge, 2x8 px; `width` = fixed, the label centred (the About page's
/// "MIT", its licence pills).
pub fn pill<'a, Message: 'a>(
    label: &'a str,
    mono: bool,
    width: Option<f32>,
) -> Element<'a, Message> {
    let line = match mono {
        true => text(label).size(11).font(super::text::mono(Weight::Normal)),
        false => text(label).size(10.5).font(weight(Weight::Normal)),
    };
    let mut pill = container(line).padding([2, 8]);
    if let Some(w) = width {
        pill = pill.center_x(w);
    }
    pill.style(|_| container::Style {
        background: Some(c().hover.into()),
        text_color: Some(c().text_sub),
        border: Border::default()
            .rounded(radius::FULL)
            .width(1)
            .color(c().divider),
        ..container::Style::default()
    })
    .into()
}

/// What a status pill's dot says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Done, all is well (`SUCCESS`).
    Ok,
    /// On its way (`accent`).
    Busy,
    /// Needs attention (`WARN`).
    Warn,
    /// Failed, or held back (`DANGER`).
    Error,
}

/// A header pill (`#autoSaveStatusPill`): a 6 px dot of `tone` and an 11 px
/// line at 85 %, on `hover` with a divider edge, round, 2x10 px.
pub fn status<'a, Message: 'a>(label: impl Into<String>, tone: Tone) -> Element<'a, Message> {
    let dot: Color = match tone {
        Tone::Ok => fixed::SUCCESS,
        Tone::Busy => c().accent,
        Tone::Warn => fixed::WARN,
        Tone::Error => fixed::DANGER,
    };
    marked(self::dot(dot), label)
}

/// The status pill with the OpenCircle `logo` (14 px) for its dot: an AI
/// marker ("Thought for 1.2 s"); never a generic AI glyph.
pub fn logo<'a, Message: 'a>(
    label: impl Into<String>,
    logo: iced::widget::image::Handle,
) -> Element<'a, Message> {
    let mark = iced::widget::image(logo)
        .width(size::ICON_SMALL)
        .height(size::ICON_SMALL);
    marked(mark, label)
}

fn marked<'a, Message: 'a>(
    mark: impl Into<Element<'a, Message>>,
    label: impl Into<String>,
) -> Element<'a, Message> {
    let line = text(label.into())
        .size(11)
        .font(weight(Weight::Normal))
        .color(faded(c().text, 0.85));
    container(
        crate::dir_row![mark.into(), line]
            .spacing(space::GAP)
            .align_y(Center),
    )
    .padding([2, 10])
    .style(|_| container::Style {
        background: Some(c().hover.into()),
        border: Border::default()
            .rounded(radius::FULL)
            .width(1)
            .color(c().divider),
        ..container::Style::default()
    })
    .into()
}

/// A 6 px round dot of `colour` (a status: the setup's "for everyone").
pub fn dot<'a, Message: 'a>(colour: Color) -> Element<'a, Message> {
    container(Space::new().width(size::DOT).height(size::DOT))
        .style(move |_| container::Style {
            background: Some(colour.into()),
            border: Border::default().rounded(radius::FULL),
            ..container::Style::default()
        })
        .into()
}

/// The done badge: a mono 600 ✓ on a 20 px `SUCCESS` disc (the setup's
/// emblem once installed).
pub fn done<'a, Message: 'a>() -> Element<'a, Message> {
    const D: f32 = 20.0;
    container(
        text("✓")
            .font(mono(Weight::Semibold))
            .size(11)
            .color(fixed::ON_ACCENT),
    )
    .center(D)
    .style(|_| container::Style {
        background: Some(fixed::SUCCESS.into()),
        border: Border::default().rounded(D / 2.0),
        ..container::Style::default()
    })
    .into()
}

/// The composer's attachment line (`#aiAttachedScreenChip`): a mono `mark`
/// ("UI", 9 px / 600 `accent` on a 20x16 `accent_soft` tile, radius 4), the
/// 11 px / 500 `label` and the mono `detail` in `text_muted` ("420×260 px"),
/// across its row on `hover`, 6x10 px, radius 12.
pub fn attached<'a, Message: 'a>(
    mark: &'a str,
    label: &'a str,
    detail: String,
) -> Element<'a, Message> {
    const TILE: (f32, f32) = (20.0, 16.0);
    let tile = container(text(mark).size(9).font(mono(Weight::Semibold)))
        .center_x(TILE.0)
        .center_y(TILE.1)
        .style(|_| container::Style {
            background: Some(c().accent_soft.into()),
            text_color: Some(c().accent),
            border: Border::default().rounded(SMALL),
            ..container::Style::default()
        });
    let line = crate::dir_row![
        tile,
        text(label)
            .size(11)
            .font(weight(Weight::Medium))
            .color(c().text),
        text(detail)
            .size(11)
            .font(mono(Weight::Normal))
            .color(c().text_muted),
    ]
    .spacing(8)
    .align_y(Center);
    container(line)
        .padding([6, 10])
        .width(iced::Fill)
        .style(|_| container::Style {
            background: Some(c().hover.into()),
            border: Border::default().rounded(radius::CARD),
            ..container::Style::default()
        })
        .into()
}

/// An emblem: `icon` (20 px, `accent`) centred on a 42 px `accent_soft`
/// tile, radius 13 (the model download card's heading).
pub fn emblem<'a, Message: 'a>(icon: super::icon::Icon) -> Element<'a, Message> {
    const SIZE: f32 = 42.0;
    const GLYPH: f32 = 20.0;
    const CORNER: f32 = 13.0;
    container(super::icon::icon(icon, GLYPH).color(c().accent))
        .center(SIZE)
        .style(|_| container::Style {
            background: Some(c().accent_soft.into()),
            border: Border::default().rounded(CORNER),
            ..container::Style::default()
        })
        .into()
}

/// A chip that acts (a QR code's "QR code: …" and "Open link · host"): a
/// 12 px line in `text` on `hover`, a divider edge, round, 6x12 px; lighter
/// under the cursor.
pub fn action<'a, Message: Clone + 'a>(label: String, on_press: Message) -> Element<'a, Message> {
    use iced::widget::button;
    super::focus::press(
        button(text(label).size(12).font(weight(Weight::Normal)))
            .padding([6, 12])
            .style(|_, status| button::Style {
                background: Some(
                    match status {
                        button::Status::Hovered | button::Status::Pressed => c().elevated_hover,
                        _ => c().hover,
                    }
                    .into(),
                ),
                text_color: c().text,
                border: Border::default()
                    .rounded(radius::FULL)
                    .width(1)
                    .color(c().divider),
                ..button::Style::default()
            }),
        radius::FULL,
        Some(on_press),
    )
    .into()
}

/// A chip floating over the screen on its own (a selection's Select text or
/// link): ONE pill on the widget surface, `height` tall, never a pill inside
/// another frame.
pub fn floating<'a, Message: Clone + 'a>(
    label: String,
    on_press: Message,
    height: f32,
    pad: f32,
) -> Element<'a, Message> {
    use iced::widget::button;
    super::focus::press(
        button(container(text(label).size(12).font(weight(Weight::Normal))).center_y(iced::Fill))
            .height(height)
            .padding([0.0, pad])
            .style(|_, status| button::Style {
                background: Some(
                    match status {
                        button::Status::Hovered | button::Status::Pressed => c().widget,
                        _ => c().track,
                    }
                    .into(),
                ),
                text_color: c().text,
                border: Border::default()
                    .rounded(radius::FULL)
                    .width(1)
                    .color(c().rim),
                ..button::Style::default()
            }),
        radius::FULL,
        Some(on_press),
    )
    .into()
}

/// The editing toolbar's Drag chip (`SnipDragHandle`: `.oc-btn`, 63x30, radius
/// 12): the grip dots in `accent` and "Drag". A press starts the OS drag of the
/// image (a button reacts on release, too late); the edge turns `accent`
/// under the cursor.
pub fn drag_out<'a, Message: Clone + 'a>(on_down: Message, word: &'a str) -> Element<'a, Message> {
    use iced::widget::{hover, mouse_area};
    let look = |edge: Color, ink: Color| {
        let dots = text(super::icon::Icon::Grip.glyph())
            .font(super::icon::FONT)
            .size(14)
            .color(c().accent);
        let label = text(word).size(11).font(weight(Weight::Medium)).color(ink);
        container(row![dots, label].spacing(space::GAP).align_y(Center))
            .center_x(63)
            .center_y(30)
            .style(move |_| container::Style {
                background: Some(c().elevated.into()),
                border: Border::default().rounded(12).width(1).color(edge),
                ..container::Style::default()
            })
    };
    mouse_area(hover(
        look(c().elevated_border, c().text_sub),
        look(c().accent, c().text),
    ))
    .on_press(on_down) // mouse only: drags the picture out
    .interaction(iced::mouse::Interaction::Grab)
    .into()
}

/// A readout's height (Snip's size chip; the toolbar's is the same).
pub const READOUT_H: f32 = 26.0;

/// A size or position readout (Snip: `688 × 360`, `x 89  y 150`): mono 11.5 /
/// 500 on `track` with a `divider` edge, radius 7.5, `READOUT_H` tall, in an
/// LTR run; `live` (changing under a drag) in `accent`; `note` after a dot in
/// `accent` ("Snapped").
pub fn readout<'a, Message: 'a>(
    label: String,
    live: bool,
    note: Option<&'a str>,
) -> Element<'a, Message> {
    let colour = if live { c().accent } else { c().text };
    let mut line = row![
        text(label)
            .size(11.5)
            .font(mono(Weight::Medium))
            .color(colour)
    ]
    .spacing(space::GAP)
    .align_y(Center);
    if let Some(note) = note {
        line = line.push(dot(c().accent)).push(
            text(note)
                .size(11.5)
                .font(weight(Weight::Medium))
                .color(c().accent),
        );
    }
    container(line)
        .padding([0, 8])
        .height(READOUT_H)
        .center_y(READOUT_H)
        .style(|_| container::Style {
            background: Some(c().track.into()),
            border: Border::default()
                .rounded(radius::PILL)
                .width(1)
                .color(c().divider),
            ..container::Style::default()
        })
        .into()
}

/// The face of Snip's size chip: an `image` glyph and the size, mono, `live`
/// in `accent`; `hot` (under the cursor) raised (`elevated`, its edge). A
/// `SIZE_PILL_H` capsule (`.szc`) on `hover` inside a raised segment (Snip
/// toolbar, Studio's bottom-start pill).
fn size_face<'a, Message: 'a>(
    label: &str,
    live: bool,
    hot: bool,
) -> container::Container<'a, Message> {
    let ink = if live { c().accent } else { c().text };
    let (glyph, pad, height, corner) = (
        super::scale::len(13.0),
        super::scale::len(10.0),
        super::scale::len(widget_e::SIZE_PILL_H),
        super::scale::half(radius::FULL),
    );
    let picture = text(super::icon::Icon::Picture.glyph())
        .font(super::icon::FONT)
        .size(glyph)
        .color(if hot { c().text } else { c().text_sub });
    // one line always (the design's `.szc`), however wide the pixels are
    let size = text(label.to_string())
        .size(super::scale::half(11.5))
        .font(mono(Weight::Medium))
        .wrapping(iced::widget::text::Wrapping::None)
        .color(ink);
    container(
        row![picture, size]
            .spacing(super::scale::len(space::GAP))
            .align_y(Center),
    )
    .padding([0.0, pad])
    .height(height)
    .center_y(height)
    .style(move |_| {
        let (fill, width, edge) = match hot {
            true => (c().elevated, 1, c().elevated_border),
            false => (c().hover, 0, c().hover),
        };
        container::Style {
            background: Some(fill.into()),
            border: Border::default().rounded(corner).width(width).color(edge),
            ..container::Style::default()
        }
    })
}

/// The size chip, the picture's drag handle (owner, 2026-11-02): an `image` glyph and
/// the size in mono (`live` in `accent`), on a raised pill (Snip toolbar, Studio's pill);
/// under the cursor raised with the open hand. A press starts the drag (`on_down`).
pub fn size_pill<'a, Message: Clone + 'a>(
    label: String,
    live: bool,
    on_down: Message,
) -> Element<'a, Message> {
    grab(label, live, on_down)
}

/// `size_pill` at rest, no drag (OS drag-out unavailable, or capturing).
pub fn size_pill_static<'a, Message: 'a>(label: String, live: bool) -> Element<'a, Message> {
    size_face(&label, live, false).into()
}

fn grab<'a, Message: Clone + 'a>(
    label: String,
    live: bool,
    on_down: Message,
) -> Element<'a, Message> {
    use iced::widget::{hover, mouse_area};
    mouse_area(hover(
        size_face(&label, live, false),
        size_face(&label, live, true),
    ))
    .on_press(on_down) // mouse only: drags the picture out
    .interaction(iced::mouse::Interaction::Grab)
    .into()
}

/// The info chip over what a click would capture (Snip's hover): `kind`
/// (12 / 600) · `title` (`text_sub`, cut at 190 px) · the `size` readout
/// text (mono) | the wheel's ladder (`steps`, the `at` one raised as a
/// segment), on the widget surface, radius 10.
pub fn info<'a, Message: 'a>(
    kind: &'a str,
    title: Option<String>,
    size_label: String,
    steps: &[&'a str],
    at: usize,
) -> Element<'a, Message> {
    use super::tokens::Role;
    let sub = |s: String| {
        text(s)
            .size(super::text::size(Role::CONTROL))
            .font(weight(Weight::Normal))
            .color(c().text_sub)
    };
    let mut line = row![
        text(kind)
            .size(super::text::size(Role::CONTROL))
            .font(weight(Weight::Semibold))
            .color(c().text)
    ]
    .spacing(8)
    .align_y(Center);
    if let Some(title) = title.filter(|t| !t.is_empty()) {
        let font = weight(Weight::Normal);
        line = line.push(sub(super::text::cut(
            &title,
            super::text::size(Role::CONTROL),
            font,
            190.0,
        )));
    }
    line = line
        .push(
            text(size_label)
                .size(11.5)
                .font(mono(Weight::Medium))
                .color(c().text_sub),
        )
        .push(super::divider::vertical(14));
    let ladder = steps.iter().enumerate().map(|(i, step)| {
        let on = i == at;
        container(
            text(*step)
                .size(super::text::size(Role::LABEL))
                .font(weight(Weight::Medium))
                .color(if on { c().text } else { c().text_muted }),
        )
        .padding([2, 7])
        .style(move |_| container::Style {
            background: on.then(|| c().elevated.into()),
            border: Border::default()
                .rounded(radius::KEYCAP)
                .width(if on { 1 } else { 0 })
                .color(c().elevated_border),
            ..container::Style::default()
        })
        .into()
    });
    let ladder = super::surface::segment(row(ladder).spacing(2).align_y(Center)).padding([2, 4]);
    line = line.push(ladder);
    super::surface::tray(false, radius::FULL, super::surface::Join::None, line)
        .padding([4, 10])
        .into()
}

/// A clickable icon link chip (About page variant A): 26 px tall, 8 px
/// corners, leading 13 px icon, 12 px Medium label, trailing External icon
/// (11 px), on hover tint with divider border (elevated on hover).
pub fn link<'a, Message: Clone + 'a>(
    leading: super::icon::Icon,
    label: &'a str,
    on_press: Message,
) -> Element<'a, Message> {
    use iced::widget::button as iced_button;
    let body = super::dir::row(vec![
        super::icon::icon(leading, 13.0)
            .color(c().text_muted)
            .into(),
        text(label)
            .size(12.0)
            .font(weight(Weight::Medium))
            .wrapping(iced::widget::text::Wrapping::None)
            .color(c().text)
            .into(),
        super::icon::icon(super::icon::Icon::External, 11.0)
            .color(c().text_muted)
            .into(),
    ])
    .spacing(space::GAP)
    .align_y(Center);
    let b = iced_button(container(body).center_y(26.0))
        .height(26.0)
        .padding([0.0, 10.0])
        .style(|_, status| {
            let hot = matches!(
                status,
                iced_button::Status::Hovered | iced_button::Status::Pressed
            );
            iced_button::Style {
                background: Some(if hot { c().elevated } else { c().hover }.into()),
                text_color: c().text,
                border: Border::default()
                    .rounded(radius::MENU)
                    .width(1)
                    .color(if hot {
                        c().elevated_border
                    } else {
                        c().divider
                    }),
                ..iced_button::Style::default()
            }
        });
    super::focus::press(b, radius::MENU, Some(on_press)).into()
}

/// A circular avatar with a 2 px card-colour gap and an accent ring (About
/// page variant A). Expects a pre-masked round image so corners stay clear on
/// the CPU renderer.
pub fn avatar_ring<'a, Message: 'a>(
    handle: iced::widget::image::Handle,
    diameter: f32,
) -> Element<'a, Message> {
    let photo = iced::widget::image(handle)
        .width(diameter)
        .height(diameter)
        .content_fit(iced::ContentFit::Cover)
        .border_radius(radius::FULL);
    container(photo)
        .padding(2.0)
        .style(|_| container::Style {
            border: Border::default()
                .rounded(radius::FULL)
                .width(2.0)
                .color(c().accent),
            ..container::Style::default()
        })
        .into()
}
