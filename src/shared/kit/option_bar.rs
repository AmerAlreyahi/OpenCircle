//! An options bar's controls (Studio v3, board 10): ONE control height, 32 = a
//! group container (`track` fill, radius 9, 2 px padding) holding 28 px cells
//! (the pills' radius, 2 px apart); groups are split by a 1 x 20 hairline.
//! Colours, size dots, toggles, values and buttons are all cells; only the
//! Done group is filled with the accent.
use super::scale::{half, len};
use iced::widget::{Space, button, container, text};
use iced::{Border, Center, Color, Element, Fill, Length};

use super::dir;
use super::themes::{c, on};
use super::tokens::{Role, radius};

/// What a Snip options row records while it is built (`scope`): every live cell in order, as the
/// keyboard's stops, and which one the focus is on (a ring round it).
struct Rec {
    stops: Vec<Box<dyn std::any::Any>>,
    focus: Option<usize>,
    light: bool,
}

thread_local! {
    /// Where the tooltips of the row being built open (the host sets it: away from its toolbar).
    static TIPS: std::cell::Cell<iced::widget::tooltip::Position> =
        const { std::cell::Cell::new(iced::widget::tooltip::Position::Bottom) };
    static REC: std::cell::RefCell<Option<Rec>> = const { std::cell::RefCell::new(None) };
}

/// Runs `build` with the focus ring on stop number `focus`; returns what it built and every live
/// cell's message, in build order (reading order: right to left in Arabic). `light`: only the
/// stops are wanted (`lightly` tells the builder to skip costly pictures).
pub fn scope<R>(
    focus: Option<usize>,
    light: bool,
    build: impl FnOnce() -> R,
) -> (R, Vec<Box<dyn std::any::Any>>) {
    let before = REC.with(|r| {
        r.replace(Some(Rec {
            stops: Vec::new(),
            focus,
            light,
        }))
    });
    let built = build();
    let rec = REC.with(|r| r.replace(before));
    (built, rec.map(|r| r.stops).unwrap_or_default())
}

/// A `scope` that wants only the stops is running.
pub fn lightly() -> bool {
    REC.with(|r| r.borrow().as_ref().is_some_and(|r| r.light))
}

/// True while building Snip's floating options row (`scope`): groups sit on a
/// style E `track` tray and raise to `widget` (Studio's bar stays `track`).
fn in_scope() -> bool {
    REC.with(|r| r.borrow().is_some())
}

/// Notes a live cell's `press`; true when the focus is on it.
fn note<Message: Clone + 'static>(press: &Message) -> bool {
    REC.with(|r| match r.borrow_mut().as_mut() {
        Some(rec) => {
            rec.stops.push(Box::new(press.clone()));
            rec.focus == Some(rec.stops.len() - 1)
        }
        None => false,
    })
}

/// The control height (a group) and its cells' (the group less its padding).
pub const HEIGHT: f32 = 32.0;
pub const CELL: f32 = 28.0;
const PAD: f32 = 2.0;
const GAP: f32 = 2.0;
/// The gap between groups.
pub const GROUP_GAP: f32 = 8.0;
const HAIR_H: f32 = 20.0;
/// A swatch dot, and the size dots' diameters (small, medium, large).
const SWATCH: f32 = 16.0;
pub const DOTS: [f32; 3] = [4.0, 8.0, 12.0];
/// A cell's padding when it is as wide as its words.
const WORDS_PAD: f32 = 10.0;

/// `cells` in a group: 32 tall, whatever they hold. `accent`: the Done group.
pub fn group<'a, Message: 'a>(
    cells: Vec<Element<'a, Message>>,
    accent: bool,
) -> Element<'a, Message> {
    let row = dir::row(cells).spacing(len(GAP)).align_y(Center);
    let raised = in_scope();
    let group = match (raised, accent) {
        // style E: a raised segment on the row's tray (the Done group stays `accent`)
        (true, false) => super::surface::segment_card(radius::CARD, row),
        _ => container(row).style(move |_| container::Style {
            background: Some(if accent { c().accent } else { c().track }.into()),
            border: Border::default().rounded(if raised {
                half(radius::CARD)
            } else {
                half(radius::CONTROL)
            }),
            ..container::Style::default()
        }),
    };
    group
        .padding(len(PAD))
        .height(len(HEIGHT))
        .center_y(len(HEIGHT))
        .into()
}

/// The hairline between two groups (hidden in style E floating rows where
/// raised segments separate groups on their own).
pub fn hairline<'a, Message: 'a>() -> Element<'a, Message> {
    if in_scope() {
        return Space::new().width(0.0).height(0.0).into();
    }
    container(Space::new().width(len(1.0)).height(len(HAIR_H)))
        .style(|_| container::Style {
            background: Some(c().divider.into()),
            ..container::Style::default()
        })
        .into()
}

/// A 28 px cell around `content`, raised while `on`, shaded under the pointer;
/// no `press` = dimmed to 38 %. `width` None = as wide as its content.
fn cell<'a, Message: Clone + 'static>(
    content: Element<'a, Message>,
    width: Option<f32>,
    on_: bool,
    in_accent: bool,
    press: Option<Message>,
) -> Element<'a, Message> {
    let live = press.is_some();
    let raised = in_scope();
    let cell_r = if raised {
        half(radius::TRACK)
    } else {
        half(radius::PILL)
    };
    let ring = press.as_ref().is_some_and(note);
    let pad = if width.is_some() { 0.0 } else { len(WORDS_PAD) };
    let body = container(content).center_y(Fill).padding([0.0, pad]);
    let b = button(body)
        .height(len(CELL))
        .width(width.map_or(Length::Shrink, Length::Fixed))
        .padding(0.0)
        .style(move |_, status| {
            let hot = live && matches!(status, button::Status::Hovered | button::Status::Pressed);
            let (fill, edge) = match () {
                _ if on_ => (Some(c().elevated), c().elevated_border),
                _ if hot && !in_accent => (Some(c().hover), Color::TRANSPARENT),
                _ => (None, Color::TRANSPARENT),
            };
            let ink = match () {
                _ if in_accent => on(c().accent),
                _ if on_ || hot => c().text,
                _ => c().text_sub,
            };
            let ink = if live {
                ink
            } else {
                Color {
                    a: ink.a * 0.38,
                    ..ink
                }
            };
            button::Style {
                background: fill.map(Into::into),
                text_color: ink,
                border: match ring {
                    true => Border::default()
                        .rounded(cell_r)
                        .width(len(2.0))
                        .color(c().accent),
                    false => Border::default()
                        .rounded(half(radius::PILL))
                        .width(len(1.0))
                        .color(edge),
                },
                ..button::Style::default()
            }
        });
    super::focus::press(b, cell_r, press).into()
}

fn label<'a, Message: 'a>(words: &'a str, strong: bool) -> Element<'a, Message> {
    let role = if strong { Role::CTA } else { Role::CONTROL };
    text(words)
        .size(12)
        .font(super::text::font(role))
        .wrapping(text::Wrapping::None)
        .into()
}

/// A text cell (Outline, Fill, Bold ...): `on` raises it.
pub fn text_cell<'a, Message: Clone + 'static>(
    words: &'a str,
    on: bool,
    press: Option<Message>,
) -> Element<'a, Message> {
    cell(label(words, false), None, on, false, press)
}

/// A square cell around a glyph of the icon font.
pub fn glyph_cell<'a, Message: Clone + 'static>(
    glyph: char,
    on: bool,
    press: Option<Message>,
) -> Element<'a, Message> {
    let g = text(glyph).font(super::icon::FONT).size(14);
    cell(
        container(g).center_x(len(CELL)).into(),
        Some(len(CELL)),
        on,
        false,
        press,
    )
}

/// The Done group's cell: words on the accent fill.
pub fn accent_cell<'a, Message: Clone + 'static>(
    words: &'a str,
    press: Option<Message>,
) -> Element<'a, Message> {
    cell(label(words, true), None, false, true, press)
}

/// A colour: a 16 px dot, ringed and raised while picked.
pub fn swatch<'a, Message: Clone + 'static>(
    colour: Color,
    picked: bool,
    press: Option<Message>,
) -> Element<'a, Message> {
    // no press: dimmed to 38 %, the dot too
    let colour = match press.is_some() {
        true => colour,
        false => Color {
            a: colour.a * 0.38,
            ..colour
        },
    };
    let dot = container(Space::new().width(len(SWATCH)).height(len(SWATCH))).style(move |_| {
        container::Style {
            background: Some(colour.into()),
            border: Border::default()
                .rounded(half(radius::FULL))
                .width(if picked { 2.0 } else { 1.5 })
                .color(if picked {
                    c().text
                } else {
                    Color {
                        a: 0.4,
                        ..c().text_sub
                    }
                }),
            ..container::Style::default()
        }
    });
    cell(
        container(dot).center_x(len(CELL)).into(),
        Some(len(CELL)),
        picked,
        false,
        press,
    )
}

/// A swatch of an RGBA colour (grey when the selection mixes colours).
pub fn swatch_of<'a, Message: Clone + 'static>(
    rgba: Option<[u8; 4]>,
    picked: bool,
    press: Option<Message>,
) -> Element<'a, Message> {
    let colour = rgba.map_or(Color::from_rgb8(128, 128, 128), |c| {
        Color::from_rgba8(c[0], c[1], c[2], f32::from(c[3]) / 255.0)
    });
    swatch(colour, picked, press)
}

/// A size dot (`DOTS[i]` px across), raised while picked.
pub fn dot<'a, Message: Clone + 'static>(
    i: usize,
    picked: bool,
    press: Option<Message>,
) -> Element<'a, Message> {
    let d = DOTS[i.min(2)];
    let dot = container(Space::new().width(d).height(d)).style(move |_| container::Style {
        background: Some(if picked { c().text } else { c().text_sub }.into()),
        border: Border::default().rounded(half(radius::FULL)),
        ..container::Style::default()
    });
    cell(
        container(dot).center_x(len(CELL)).into(),
        Some(len(CELL)),
        picked,
        false,
        press,
    )
}

/// The side the row's tooltips open on, and the host's say over it.
pub fn tips() -> iced::widget::tooltip::Position {
    TIPS.get()
}

pub fn set_tips(side: iced::widget::tooltip::Position) {
    TIPS.set(side);
}

/// A cell with a small live picture of what it does (Hide's styles); its name is the tooltip, so
/// the row stays narrow enough for a 1280 px screen.
pub fn picture_cell<'a, Message: Clone + 'static>(
    picture: iced::widget::image::Handle,
    words: &'a str,
    on_: bool,
    press: Option<Message>,
) -> Element<'a, Message> {
    let shown = container(iced::widget::image(picture).content_fit(iced::ContentFit::Cover))
        .width(len(24.0))
        .height(len(16.0))
        .clip(true)
        .style(|_| container::Style {
            border: Border::default()
                .rounded(half(4.0))
                .width(len(1.0))
                .color(c().divider),
            ..container::Style::default()
        });
    let cell = cell(
        container(shown).center_x(len(PICTURE_CELL)).into(),
        Some(len(PICTURE_CELL)),
        on_,
        false,
        press,
    );
    super::tooltip::hint(cell, words, super::tooltip::Why::Icon, tips())
}

/// A picture cell's width.
const PICTURE_CELL: f32 = 36.0;

/// A value read out (mono 11.5): not pressable.
pub fn value<'a, Message: 'a>(words: String) -> Element<'a, Message> {
    let t = text(words)
        .size(11.5)
        .font(super::text::mono(iced::font::Weight::Medium))
        .color(c().text);
    container(t)
        .center_y(len(CELL))
        .padding([0.0, len(8.0)])
        .into()
}

/// A name inside a group ("Size"): muted, not pressable.
pub fn caption<'a, Message: 'a>(words: &'a str) -> Element<'a, Message> {
    let t = text(words)
        .size(12)
        .font(super::text::font(Role::CONTROL))
        .color(c().text_sub);
    container(t)
        .center_y(len(CELL))
        .padding([0.0, len(6.0)])
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tall(e: &Element<'_, ()>) -> Length {
        iced::advanced::Widget::size(e.as_widget()).height
    }

    /// STUDIO_V3 S4 (board 10): every control of the bar is 32 high; the cells
    /// are 28 and, with the group's padding, make 32.
    #[test]
    fn every_control_in_an_options_bar_is_32_high() {
        assert_eq!(CELL + 2.0 * PAD, HEIGHT);
        let cells = vec![
            swatch(Color::WHITE, true, Some(())),
            dot(1, false, Some(())),
            text_cell("Outline", false, Some(())),
            glyph_cell('\u{e140}', false, None),
            value("5 px".into()),
            caption("Size"),
        ];
        assert_eq!(tall(&group(cells, false)), Length::Fixed(HEIGHT));
        let done = group(vec![accent_cell("Done", Some(()))], true);
        assert_eq!(tall(&done), Length::Fixed(HEIGHT));
    }
}

#[cfg(test)]
mod style_e_tests {
    use super::*;
    use crate::shared::kit::testing::shot;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};

    #[test]
    fn style_e_scope_raises_option_groups_without_affecting_studio() {
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            themes::set(theme);
            // a group's first two rows (from the first one that is not the page), down a column
            let bg = {
                let t = theme.c.bg.into_rgba8();
                [t[0], t[1], t[2]]
            };
            let near = |a: [u8; 3], b: [u8; 3]| (0..3).all(|k| a[k].abs_diff(b[k]) <= 3);
            let rows = |px: &[u8]| -> [[u8; 3]; 2] {
                let at = |y: usize| {
                    let i = (y * 100 + 25) * 4;
                    [px[i], px[i + 1], px[i + 2]]
                };
                let top = (0..8).find(|&y| !near(at(y), bg)).unwrap_or(0);
                [at(top), at(top + 1)]
            };
            let rgb = |c: Color| {
                let t = c.into_rgba8();
                [t[0], t[1], t[2]]
            };
            // Studio (outside scope): a flat `track` group, no raised edge
            let studio_px = shot::render(
                group(vec![text_cell("Outline", false, Some(1u8))], false),
                100,
                36,
            );
            let [first, second] = rows(&studio_px);
            assert!(
                near(first, rgb(theme.c.track)) && near(second, rgb(theme.c.track)),
                "{}: studio group must stay a flat track",
                theme.id
            );
            // Snip floating row (inside scope): a raised group, an edge row then `widget`
            let (snip_group, stops) = scope(None, false, || {
                group(vec![text_cell("Outline", false, Some(1u8))], false)
            });
            assert_eq!(stops.len(), 1);
            let snip_px = shot::render(snip_group, 100, 36);
            let [edge, fill] = rows(&snip_px);
            assert!(
                !near(edge, rgb(theme.c.widget)) && near(fill, rgb(theme.c.widget)),
                "{}: snip row group must be a raised `widget` segment with an edge",
                theme.id
            );
        }
        themes::set(&SAPPHIRE);
    }
}
