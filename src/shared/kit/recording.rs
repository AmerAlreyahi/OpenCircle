//! The recording widgets' parts (R1 bar, S2 thumbnail; style E, approved
//! design `widgets.py` "rec" group): the pill, the red dot, the timer, the Stop
//! button, the device button, the size and fps readout, level and waveform
//! bars, the thumbnail frame with its duration chip and actions, the audio
//! chip. Screens only compose them; nothing here reads the config or a clock.
use super::scale::{half, len};
use iced::font::Weight;
use iced::widget::{Row, Space, button, column, container, image, row, stack};
use iced::{Border, Center, Color, ContentFit, Element, Fill, Length};

use super::button::faded;
use super::dir;
use super::focus;
use super::icon::{FONT, Icon, icon};
use super::surface::{Join, centred_pad_y, segment, segment_card, tray};
use super::text;
use super::themes::{c, current};
use super::tile;
use super::tokens::{Role, fixed, radius, size, space, widget_e};

/// The recording red (`--rec`) and the paused amber (`--amber`) of the design.
pub fn red() -> Color {
    let (light, dark) = fixed::REC;
    if current().light { light } else { dark }
}

pub fn amber() -> Color {
    let (light, dark) = fixed::AMBER;
    if current().light { light } else { dark }
}

/// The bar's height and the buttons' side (`.rec` 52, `.ib` 34).
pub const BAR_H: f32 = 52.0;
pub const SIDE: f32 = 34.0;
/// What `bar` adds past its tray padding at the end, so the last element keeps `END_PAD` (as the
/// first does) -- the callers' window is this much wider.
pub const END_EXTRA: f32 = widget_e::END_PAD - widget_e::TRAY_PAD_X;
/// The gap between the bar and what hangs under it.
pub const GAP: f32 = 8.0;

const fn mono(size: f32, weight: Weight) -> Role {
    Role {
        size,
        weight,
        mono: true,
    }
}

fn hot(status: button::Status) -> bool {
    matches!(status, button::Status::Hovered | button::Status::Pressed)
}

/// The Hide button's zone count: its face and the gap after the icon.
const HIDE_COUNT: Role = mono(11.0, Weight::Semibold);
const HIDE_COUNT_GAP: f32 = 4.0;

/// The width of `words` as the size and fps readout draws them (mono, 11 px at M).
#[cfg(test)]
pub fn meta_width(words: &str) -> f32 {
    let role = mono(11.0, Weight::Medium);
    text::width(words, text::size(role), text::font(role))
}

/// The width `bar` takes with what it holds: its window is that wide, so no empty tray follows
/// the last group.
pub fn natural_width<M>(bar: Element<'_, M>) -> f32 {
    natural_size(bar).width.ceil()
}

/// The height `card` takes with what it holds: a window too low squeezes its buttons.
pub fn natural_height<M>(card: Element<'_, M>) -> f32 {
    natural_size(card).height.ceil()
}

fn natural_size<M>(mut view: Element<'_, M>) -> iced::Size {
    use iced::advanced::{layout::Limits, widget::Tree};
    super::text::load();
    let renderer = iced::Renderer::new(super::text::ui_font(), iced::Pixels(16.0));
    let mut tree = Tree::new(view.as_widget());
    let limits = Limits::new(iced::Size::ZERO, iced::Size::INFINITE);
    let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
    node.size()
}

/// The bar: a pill of `items` (in the reading direction), 4 px apart, as wide as they are.
pub fn bar<'a, M: 'a>(
    corners: f32,
    held: bool,
    lead: Option<Element<'a, M>>,
    segments: Vec<Vec<Element<'a, M>>>,
) -> Element<'a, M> {
    let mut parts: Vec<Element<'a, M>> = Vec::with_capacity(segments.len() + 1);
    if let Some(l) = lead {
        parts.push(l);
    }
    for group in segments {
        if !group.is_empty() {
            // a readout's group is as tall as the buttons' ones: one look (F-04)
            let row = dir::row(group).spacing(len(widget_e::SEGMENT_GAP));
            parts.push(segment(row.align_y(Center).height(len(SIDE))).into());
        }
    }
    // the end keeps the room the start has (the grip's): one kit token, both ends
    parts.push(Space::new().width(len(END_EXTRA - space::GAP)).into());
    let content = dir::row(parts).spacing(len(space::GAP)).align_y(Center);
    tray(held, corners, Join::None, content)
        .padding([
            centred_pad_y(len(BAR_H), len(SIDE) + 2.0 * len(widget_e::ROOM)),
            len(widget_e::TRAY_PAD_X),
        ])
        .height(len(BAR_H))
        .center_y(len(BAR_H))
        .into()
}

/// The bar with `under` hung below it (the device list, a card), centred; above it when `above`.
pub fn hung<'a, M: 'a>(
    bar: Element<'a, M>,
    under: Option<Element<'a, M>>,
    above: bool,
) -> Element<'a, M> {
    let mut stack = column![].spacing(len(GAP)).align_x(Center);
    match (under, above) {
        // on the bar's other side when the screen has no room under it (`kit::popover`)
        (Some(under), true) => stack = stack.push(under).push(bar),
        (Some(under), false) => stack = stack.push(bar).push(under),
        (None, _) => stack = stack.push(bar),
    }
    container(stack).width(Fill).height(Fill).into()
}

/// A card under the bar, `width` wide.
pub fn card_under<'a, M: 'a>(width: f32, content: Element<'a, M>) -> Element<'a, M> {
    let body = segment_card(radius::TRACK, content)
        .padding(len(12.0))
        .width(Fill);
    tray(false, radius::DROPDOWN, Join::None, body)
        .padding([len(widget_e::TRAY_PAD_Y), len(widget_e::TRAY_PAD_X)])
        .width(width)
        .into()
}

/// A zone hidden in the recording (R-06), drawn on screen over what it hides: a soft outline with a
/// faint tint, in the theme's accent. Click-through, out of captures (or, where the OS cannot keep
/// it out, inside the zone, which the recording paints over).
pub fn zone_outline<'a, M: 'a>(corners: f32) -> Element<'a, M> {
    let accent = current().c.accent;
    container(Space::new())
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(faded(accent, 0.12).into()),
            border: Border {
                color: faded(accent, 0.7),
                width: 2.0,
                radius: corners.into(),
            },
            ..container::Style::default()
        })
        .into()
}

/// A piece of the ring, window px: x, y, width, height.
type Piece = (i32, i32, u32, u32);

/// R-19: the recorded area's ring: only its `pieces` (window px at `scale`) are painted, the
/// rest of the window stays clear (per-pixel alpha), so the ring shows whether or not the window
/// is also cut to it. The theme's accent, a thin line of its background round it (`edge`); while paused the accent mixed 40 % into
/// the surface tone (dimmed, not darker; its pieces are dashes as well).
pub fn area_border<'a, M: 'a>(
    paused: bool,
    (pieces, edge): (&[Piece], &[Piece]),
    scale: f32,
) -> Element<'a, M> {
    let accent = current().c.accent;
    let colour = if paused {
        super::colour::mix(c().bg, accent, 0.4)
    } else {
        accent
    };
    let s = scale.max(0.01);
    let all = (pieces.iter().map(|p| (p, colour))).chain(edge.iter().map(|p| (p, c().bg)));
    let layers = all.map(|(&(x, y, w, h), colour)| {
        let piece = container(Space::new())
            .width(w as f32 / s)
            .height(h as f32 / s)
            .style(move |_| container::Style {
                background: Some(colour.into()),
                ..container::Style::default()
            });
        container(piece)
            .padding(iced::Padding {
                top: y as f32 / s,
                left: x as f32 / s,
                ..iced::Padding::ZERO
            })
            .width(Fill)
            .height(Fill)
            .into()
    });
    stack(layers).width(Fill).height(Fill).into()
}

/// A group heading of the device list.
pub fn heading<'a, M: 'a>(words: &'a str) -> Element<'a, M> {
    container(super::text::muted(Role::SECTION, words))
        .padding([len(6.0), len(10.0)])
        .into()
}

/// The live dot: 10 px with a 4 px halo, breathing while it records (amber and still while
/// paused).
pub fn dot<'a, M: 'a>(paused: bool) -> Element<'a, M> {
    let tone = if paused { amber() } else { red() };
    let inner = container(Space::new())
        .width(len(10.0))
        .height(len(10.0))
        .style(move |_| container::Style {
            background: Some(tone.into()),
            border: Border::default().rounded(half(5.0)),
            ..container::Style::default()
        });
    super::motion::breathing(container(inner).center(len(18.0)), tone, half(9.0), !paused)
}

/// A readout's room before and after it in its group (as the meta button's).
const READOUT_PAD: f32 = 8.0;

/// `00:12` in mono.
pub fn timer<'a, M: 'a>(words: &str) -> Element<'a, M> {
    let role = mono(14.0, Weight::Semibold);
    container(text::text(role, words.to_string()).wrapping(iced::widget::text::Wrapping::None))
        .padding([0.0, len(6.0)])
        .into()
}

/// The time with its dot, centred in a room as wide as they get at `1:00:00`: the bar never
/// breathes as it counts.
pub fn status<'a, M: 'a>(paused: bool, words: &str) -> Element<'a, M> {
    let role = mono(14.0, Weight::Semibold);
    let widest = text::width("0:00:00", text::size(role), text::font(role)).ceil();
    let room = len(18.0) + widest + 2.0 * len(6.0) + 2.0 * len(READOUT_PAD);
    container(dir::row(vec![dot(paused), timer(words)]).align_y(Center))
        .center_x(room)
        .into()
}

/// The red Stop button (`.stopb`): a 14 px square on 34 px, 10 px corners.
pub fn stop<'a, M: Clone + 'a>(on_press: Option<M>) -> Element<'a, M> {
    let face = container(icon(Icon::Stop, 14.0).color(Color::WHITE)).center(Fill);
    focus::press(
        super::tile::button(face)
            .width(len(SIDE))
            .height(len(SIDE))
            .padding(0)
            .style(|_, status| button::Style {
                background: Some(
                    red()
                        .scale_alpha(if hot(status) { 0.86 } else { 1.0 })
                        .into(),
                ),
                text_color: Color::WHITE,
                border: Border::default().rounded(half(radius::FULL)),
                ..button::Style::default()
            }),
        half(radius::FULL),
        on_press,
    )
    .into()
}

/// The "Record" call to action of the ready bar: red, with its white dot.
pub fn record_button<'a, M: Clone + 'a>(
    label: &'a str,
    widest: &str,
    on_press: M,
) -> Element<'a, M> {
    // one slot for the words and the countdown's digits: the button never changes width
    let (size, font) = (text::size(Role::CONTROL), text::font(Role::CONTROL));
    let slot = [label, widest]
        .map(|l| text::width(l, size, font))
        .into_iter()
        .fold(0.0, f32::max);
    let dot = container(Space::new())
        .width(len(8.0))
        .height(len(8.0))
        .style(|_| container::Style {
            background: Some(Color::WHITE.into()),
            border: Border::default().rounded(half(4.0)),
            ..container::Style::default()
        });
    let face = container(
        row![dot, text::text(Role::CONTROL, label).color(Color::WHITE)]
            .spacing(len(7.0))
            .align_y(Center),
    )
    .center(Fill);
    focus::press(
        super::tile::button(face)
            .width(len(2.0 * 14.0 + 8.0 + 7.0) + slot.ceil())
            .height(len(SIDE))
            .padding([0.0, len(14.0)])
            .style(|_, status| button::Style {
                background: Some(
                    red()
                        .scale_alpha(if hot(status) { 0.86 } else { 1.0 })
                        .into(),
                ),
                text_color: Color::WHITE,
                border: Border::default().rounded(half(radius::FULL)),
                ..button::Style::default()
            }),
        half(radius::FULL),
        Some(on_press),
    )
    .on_fill(red())
    .into()
}

/// "Paused" (`.stag`): outlined in amber.
#[allow(dead_code)] // gallery only
pub fn paused_tag<'a, M: 'a>(label: &'a str) -> Element<'a, M> {
    container(text::text(
        Role {
            size: 10.5,
            ..Role::CONTROL
        },
        label,
    ))
    .height(len(22.0))
    .padding([0.0, len(8.0)])
    .center_y(len(22.0))
    .style(|_| container::Style {
        text_color: Some(amber()),
        border: Border::default()
            .rounded(half(11.0))
            .width(len(1.0))
            .color(amber()),
        ..container::Style::default()
    })
    .into()
}

/// The device button (`.dev`): the mic (or the muted mic, danger-toned), its
/// name, a chevron; the open one carries the `hover` tint.
#[cfg(test)]
pub fn device<'a, M: Clone + 'a>(
    muted: bool,
    label: &str,
    open: bool,
    on_press: M,
) -> Element<'a, M> {
    let tone = |sub: Color| if muted { fixed::DANGER } else { sub };
    let glyph = if muted { Icon::MicOff } else { Icon::Mic };
    let shown = text::cut(label, 12.0, text::font(Role::CONTROL), 120.0);
    let face = row![
        icon(glyph, size::ICON_SMALL).color(tone(c().text_sub)),
        text::text(Role::CONTROL, shown).color(tone(c().text)),
        icon(Icon::ChevronDown, size::ICON_SMALL).color(c().text_sub),
    ]
    .spacing(len(7.0))
    .align_y(Center);
    // (a button puts its content at the top: centred in the 34 px, like every other item)
    focus::press(
        super::tile::button(container(face).center_y(Fill))
            .height(len(SIDE))
            .padding([0.0, len(10.0)])
            .style(move |_, status| {
                tile::plain(
                    tile::State {
                        open,
                        ..tile::State::default()
                    },
                    half(radius::FULL),
                    c().text,
                    status,
                )
            }),
        half(radius::FULL),
        Some(on_press),
    )
    .into()
}

/// `1920×1080 • 30 fps` (`.meta`): mono, always left to right.
fn meta_face<'a, M: 'a>(width: u32, height: u32, fps: String) -> Row<'a, M> {
    let part = |s: String| {
        text::text(mono(11.0, Weight::Medium), s)
            .color(c().text_sub)
            .wrapping(iced::widget::text::Wrapping::None)
    };
    let sep = container(Space::new())
        .width(len(3.0))
        .height(len(3.0))
        .style(|_| container::Style {
            background: Some(c().text_muted.into()),
            border: Border::default().rounded(half(2.0)),
            ..container::Style::default()
        });
    row![part(format!("{width}×{height}")), sep, part(fps)]
        .spacing(len(6.0))
        .align_y(Center)
}

/// The size and fps as a readout: the button's look without its chevron and its hover.
pub fn meta<'a, M: 'a>(width: u32, height: u32, fps: String) -> Element<'a, M> {
    container(meta_face(width, height, fps))
        .padding([0.0, len(READOUT_PAD)])
        .into()
}

/// Level bars (`.lvl`): heights 0..1 of 16 px, accent.
pub fn levels<'a, M: 'a>(heights: &[f32]) -> Element<'a, M> {
    let bars = heights.iter().map(|h| {
        container(Space::new())
            .width(len(3.0))
            .height((h.clamp(0.0, 1.0) * 14.0).max(2.0))
            .style(|_| container::Style {
                background: Some(c().accent.into()),
                border: Border::default().rounded(half(2.0)),
                ..container::Style::default()
            })
            .into()
    });
    container(row(bars).spacing(len(2.0)).align_y(Center))
        .padding([0.0, len(10.0)])
        .center_y(len(16.0))
        .into()
}

/// Interactive audio waveform (`.wave`): fills the full available width, `height` tall; bars up
/// to `progress` (0..1) are full accent, the rest grey. Click or drag anywhere to seek (`on_seek`
/// receives per-mille 0..=1000); the pointer over it shows a ghost playhead.
pub fn wave<'a, M: Clone + 'a>(
    heights: &[f32],
    progress: f32,
    height: f32,
    on_seek: fn(u16) -> M,
) -> Element<'a, M> {
    let bars = if heights.is_empty() {
        vec![0.18; 30]
    } else {
        heights.to_vec()
    };
    let prog = WaveCanvas {
        bars,
        progress: progress.clamp(0.0, 1.0),
        rtl: dir::rtl(),
        on_seek,
    };
    iced::widget::canvas(prog).width(Fill).height(height).into()
}

struct WaveCanvas<M> {
    bars: Vec<f32>,
    progress: f32,
    rtl: bool,
    on_seek: fn(u16) -> M,
}

impl<M: Clone> WaveCanvas<M> {
    fn frac_at(&self, rel_x: f32, width: f32) -> u16 {
        let vf = if width <= 1.0 {
            0.0
        } else {
            (rel_x / width).clamp(0.0, 1.0)
        };
        let f = if self.rtl { 1.0 - vf } else { vf };
        (f * 1000.0).round().clamp(0.0, 1000.0) as u16
    }
}

impl<M: Clone> iced::widget::canvas::Program<M> for WaveCanvas<M> {
    type State = bool;

    fn update(
        &self,
        dragging: &mut Self::State,
        event: &iced::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::canvas::Action<M>> {
        match event {
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) => {
                let pos = cursor.position_in(bounds)?;
                *dragging = true;
                let mille = self.frac_at(pos.x, bounds.width);
                Some(iced::widget::canvas::Action::publish((self.on_seek)(mille)).and_capture())
            }
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. }) if *dragging => {
                let pos = cursor.position()?;
                let mille = self.frac_at(pos.x - bounds.x, bounds.width);
                Some(iced::widget::canvas::Action::publish((self.on_seek)(mille)).and_capture())
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left))
                if *dragging =>
            {
                *dragging = false;
                Some(iced::widget::canvas::Action::capture())
            }
            _ => None,
        }
    }

    fn mouse_interaction(
        &self,
        dragging: &Self::State,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> iced::mouse::Interaction {
        if *dragging {
            iced::mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            iced::mouse::Interaction::Pointer
        } else {
            iced::mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path};
        let mut frame = Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let h = bounds.height;
        // thin bars (3 px, 2 px apart): as many as fit, taken from the stored levels
        let gap = 2.0_f32;
        let bar_w = 3.0_f32;
        let n = (((w + gap) / (bar_w + gap)) as usize).max(1);
        let step = if n > 1 {
            (w - bar_w) / (n - 1) as f32
        } else {
            0.0
        };
        let accent = c().accent;
        let grey = c().text_muted;
        for i in 0..n {
            let src = (i * self.bars.len() / n).min(self.bars.len() - 1);
            let amp = self.bars[src];
            let vi = if self.rtl { n - 1 - i } else { i };
            let x = vi as f32 * step;
            let bh = (amp.clamp(0.0, 1.0) * h).max(3.0);
            let y = (h - bh) / 2.0;
            let bar_frac = (i as f32 + 0.5) / n as f32;
            let played = self.progress > 0.0 && bar_frac <= self.progress;
            let rect = Path::rounded_rectangle(
                iced::Point::new(x, y),
                iced::Size::new(bar_w, bh),
                1.5.into(),
            );
            frame.fill(&rect, if played { accent } else { faded(grey, 0.5) });
        }
        // the playhead (accent, a dot on top) and, under the pointer, the ghost (grey)
        let mut head = |vx: f32, colour: Color| {
            let px = (vx * w).clamp(1.0, (w - 1.0).max(1.0));
            let line = Path::rounded_rectangle(
                iced::Point::new(px - 1.0, 4.0),
                iced::Size::new(2.0, (h - 4.0).max(2.0)),
                1.0.into(),
            );
            frame.fill(&line, colour);
            frame.fill(&Path::circle(iced::Point::new(px, 4.0), 4.0), colour);
        };
        if let Some(at) = cursor.position_in(bounds) {
            let vf = (at.x / w.max(1.0)).clamp(0.0, 1.0);
            head(vf, faded(grey, 0.9));
        }
        if self.progress > 0.0 {
            head(
                if self.rtl {
                    1.0 - self.progress
                } else {
                    self.progress
                },
                accent,
            );
        }
        vec![frame.into_geometry()]
    }
}

/// A small mono readout (the chip's time).
pub fn time<'a, M: 'a>(words: String) -> Element<'a, M> {
    text::text(mono(11.0, Weight::Normal), words)
        .color(c().text_sub)
        .into()
}

/// The duration chip on a thumbnail (`.dur`): dark glass, white mono 10.5.
pub fn duration<'a, M: 'a>(glyph: Icon, words: &str) -> Element<'a, M> {
    container(
        dir::row(vec![
            icon(glyph, 12.0).color(Color::WHITE).into(),
            text::text(mono(10.5, Weight::Semibold), words.to_string())
                .color(Color::WHITE)
                .into(),
        ])
        .spacing(len(5.0))
        .align_y(Center),
    )
    .height(len(22.0))
    .padding([0.0, len(8.0)])
    .center_y(len(22.0))
    .style(|_| container::Style {
        background: Some(fixed::GLASS.into()),
        border: Border::default().rounded(half(11.0)),
        ..container::Style::default()
    })
    .into()
}

/// A result widget's action (`.acts2 span`): 30 px, `widget` fill; the primary one in the accent.
pub fn action<'a, M: Clone + 'a>(glyph: char, primary: bool, on_press: M) -> Element<'a, M> {
    action_as(glyph, primary, false, on_press)
}

/// The Delete action: like `action`, its glyph turns red under the pointer.
pub fn danger_action<'a, M: Clone + 'a>(glyph: char, on_press: M) -> Element<'a, M> {
    action_as(glyph, false, true, on_press)
}

fn action_as<'a, M: Clone + 'a>(
    glyph: char,
    primary: bool,
    danger: bool,
    on_press: M,
) -> Element<'a, M> {
    let face = container(
        iced::widget::text(glyph)
            .font(FONT)
            .size(len(size::ICON_SMALL) + 2.0),
    )
    .center(Fill);
    focus::press(
        super::tile::button(face)
            .width(len(30.0))
            .height(len(30.0))
            .padding(0)
            .style(move |_, status| {
                if primary {
                    button::Style {
                        background: Some(
                            c().accent
                                .scale_alpha(if hot(status) { 0.88 } else { 1.0 })
                                .into(),
                        ),
                        text_color: Color::WHITE,
                        border: Border::default().rounded(half(radius::FULL)),
                        ..button::Style::default()
                    }
                } else {
                    let mut st = tile::plain(
                        tile::State::default(),
                        half(radius::FULL),
                        c().text_sub,
                        status,
                    );
                    if danger && hot(status) {
                        st.text_color = red();
                    }
                    st
                }
            }),
        half(radius::FULL),
        Some(on_press),
    )
    .into()
}

/// The actions in a row (in the reading direction), centred by the caller, 16 px apart.
pub fn actions<'a, M: 'a>(items: Vec<Element<'a, M>>) -> Element<'a, M> {
    dir::row(items).spacing(len(16.0)).into()
}

/// The video thumbnail (`.thumb`): the picture (or a flat tile), the duration
/// chip at the start of the foot, `actions` at the end of the top (on hover),
/// and the timer line along the foot (`left`: 0..1 of it).
/// The grip and the close button of a result widget, on dark glass squares so they read over a
/// picture or a light card alike; `grip` moves the window.
pub fn corner_tools<'a, M: Clone + 'a>(grab: M, close: M) -> Element<'a, M> {
    let glass = |face: Element<'a, M>| -> Element<'a, M> {
        container(face)
            .width(len(24.0))
            .height(len(24.0))
            .center(len(24.0))
            .style(|_| container::Style {
                background: Some(fixed::GLASS.into()),
                border: Border::default().rounded(half(radius::FULL)),
                ..container::Style::default()
            })
            .into()
    };
    let dots = container(
        iced::widget::text('\u{e0ee}')
            .font(FONT)
            .size(len(14.0))
            .color(Color::WHITE),
    )
    .center(len(24.0));
    let grip = iced::widget::mouse_area(glass(dots.into()))
        .on_press(grab) // mouse only: drags the widget
        .interaction(iced::mouse::Interaction::Grab);
    let x = focus::press(
        super::tile::button(glass(
            iced::widget::text(Icon::Close.glyph())
                .font(FONT)
                .size(len(14.0))
                .color(Color::WHITE)
                .into(),
        ))
        .padding(0)
        .style(|_, _| button::Style::default()),
        half(radius::FULL),
        Some(close),
    );
    dir::row(vec![grip.into(), Space::new().width(Fill).into(), x.into()])
        .align_y(Center)
        .into()
}

/// The big round Play over a video poster (58 px, dark glass; 66 px and accent while the widget
/// is hovered), drawn in a 66 px room so the widget never shifts.
pub fn play_circle<'a, M: Clone + 'a>(hover: bool, on_press: M) -> Element<'a, M> {
    let d = if hover { 66.0 } else { 58.0 };
    let face = container(icon(Icon::Play, if hover { 26.0 } else { 22.0 }).color(Color::WHITE))
        .center(Fill);
    let disc = focus::press(
        super::tile::button(face)
            .width(d)
            .height(d)
            .padding(0)
            .style(move |_, status| button::Style {
                background: Some(
                    if hover {
                        c().accent.scale_alpha(if hot(status) { 0.88 } else { 1.0 })
                    } else {
                        fixed::GLASS.scale_alpha(if hot(status) { 0.95 } else { 0.78 })
                    }
                    .into(),
                ),
                text_color: Color::WHITE,
                border: Border::default().rounded(d / 2.0),
                ..button::Style::default()
            }),
        d / 2.0,
        Some(on_press),
    );
    container(disc).center(len(66.0)).into()
}

/// The audio card's round Play / Pause (48 px, accent).
pub fn play_round<'a, M: Clone + 'a>(glyph: char, on_press: M) -> Element<'a, M> {
    let face = container(
        iced::widget::text(glyph)
            .font(FONT)
            .size(len(20.0))
            .color(Color::WHITE),
    )
    .center(Fill);
    focus::press(
        super::tile::button(face)
            .width(len(48.0))
            .height(len(48.0))
            .padding(0)
            .style(|_, status| button::Style {
                background: Some(
                    c().accent
                        .scale_alpha(if hot(status) { 0.88 } else { 1.0 })
                        .into(),
                ),
                text_color: Color::WHITE,
                border: Border::default().rounded(half(24.0)),
                ..button::Style::default()
            }),
        24.0,
        Some(on_press),
    )
    .into()
}

/// The status line of a result that is busy and has nothing to press ("Saving…"): `text_sub`.
pub fn result_note<'a, M: 'a>(label: &'a str) -> Element<'a, M> {
    text::text(Role::NOTE, label).color(c().text_sub).into()
}

/// The status line of a saved result: the folder mark and "Saved to ..." in `text_sub`, accent
/// under the pointer; a click shows the folder. Centred by the caller.
pub fn result_link<'a, M: Clone + 'a>(label: String, on_press: M) -> Element<'a, M> {
    let shown = text::cut(&label, 12.0, text::font(Role::NOTE), 300.0);
    let face = |ink: Color| {
        row![
            iced::widget::text('\u{e246}')
                .font(FONT)
                .size(len(13.0))
                .color(ink),
            text::text(Role::NOTE, shown.clone())
                .color(ink)
                .wrapping(iced::widget::text::Wrapping::None),
        ]
        .spacing(len(6.0))
        .align_y(Center)
    };
    focus::press(
        super::tile::button(face(c().text_sub))
            .padding([len(2.0), len(4.0)])
            .style(|_, status| button::Style {
                background: None,
                text_color: if hot(status) {
                    c().accent
                } else {
                    c().text_sub
                },
                ..button::Style::default()
            }),
        6.0,
        Some(on_press),
    )
    .into()
}

/// The status line of an unsaved result: "Not saved" in `text_sub`, then "Save" bold in the accent
/// (the button). `label` is the whole words ("Not saved . Save"): its last part is the button.
pub fn result_button<'a, M: Clone + 'a>(label: String, on_press: M) -> Element<'a, M> {
    let (lead, save) = match label.rsplit_once(" \u{b7} ") {
        Some((lead, save)) => (Some(lead.to_string()), save.to_string()),
        None => (None, label),
    };
    let save = focus::press(
        super::tile::button(
            text::text(Role::NOTE, save)
                .color(super::glass::word())
                .font(text::font(Role::NOTE))
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .padding([len(2.0), len(4.0)])
        .style(|_, status| tile::plain(tile::State::default(), 6.0, c().accent, status)),
        6.0,
        Some(on_press),
    );
    let mut items: Vec<Element<'a, M>> = Vec::new();
    if let Some(mut lead) = lead {
        lead.push_str(" \u{b7}");
        items.push(text::text(Role::NOTE, lead).color(c().text_sub).into());
    }
    items.push(save.into());
    dir::row(items).spacing(len(2.0)).align_y(Center).into()
}

/// Thin 3 px auto-dismiss timer line (0..1 left).
pub fn timer_line<'a, M: 'a>(left: f32) -> Element<'a, M> {
    let rest = fixed::GLASS_LINE;
    container(
        container(Space::new())
            .width(Length::FillPortion(
                (left.clamp(0.0, 1.0) * 1000.0) as u16 + 1,
            ))
            .height(len(3.0))
            .style(|_| container::Style::default().background(c().accent)),
    )
    .width(Fill)
    .height(len(3.0))
    .style(move |_| container::Style::default().background(rest))
    .into()
}

/// A result widget's body (video 380x295, audio 380x204): a recessed tray with `corners`, no
/// padding of its own; `left` is the timer line (0..1 of it) along the foot.
fn result_tray<'a, M: 'a>(corners: f32, body: Element<'a, M>) -> Element<'a, M> {
    tray(false, corners, Join::None, body)
        .width(Fill)
        .height(Fill)
        .into()
}

/// Style E video result widget: the poster edge to edge (grip and close on it), the actions
/// centred under it, a centred status line, and the timer line along the foot.
pub fn video_result<'a, M: 'a>(
    corners: f32,
    poster_area: Element<'a, M>,
    action_bar: Element<'a, M>,
    status: Element<'a, M>,
    left: f32,
) -> Element<'a, M> {
    let body = column![
        poster_area,
        container(action_bar)
            .center_x(Fill)
            .height(VIDEO_ACTIONS_H)
            .center_y(VIDEO_ACTIONS_H),
        container(status).center_x(Fill).height(Fill).center_y(Fill),
        container(timer_line(left)).padding([0.0, len(8.0)]),
    ];
    result_tray(corners, body.into())
}

/// The actions row's room under the poster and the poster's height (380 x 214, 16:9).
const VIDEO_ACTIONS_H: f32 = 40.0;

/// Poster surface inside video_result: the full width, the cover-cropped image (or a flat tile),
/// the centred Play, the duration chip at the foot and `corner_tools` over the top. Its top
/// corners follow the widget's.
pub fn poster<'a, M: 'a>(
    image_handle: Option<&image::Handle>,
    size: iced::Size,
    corners: f32,
    play_btn: Element<'a, M>,
    chip: Element<'a, M>,
    tools: Element<'a, M>,
) -> Element<'a, M> {
    let top = iced::border::Radius::from(corners).bottom(0.0);
    let picture: Element<'a, M> = match image_handle {
        Some(handle) => image(handle.clone())
            .width(Fill)
            .height(Fill)
            .content_fit(ContentFit::Cover)
            .border_radius(top)
            .into(),
        None => container(Space::new())
            .width(Fill)
            .height(Fill)
            .style(move |_| container::Style {
                background: Some(c().track.into()),
                border: Border::default().rounded(top),
                ..container::Style::default()
            })
            .into(),
    };
    let mid = container(play_btn).center(Fill);
    // the chip sits at the start edge: bottom left, bottom right in Arabic
    let foot = container(chip).padding(len(8.0)).align_bottom(Fill);
    let foot = match dir::rtl() {
        true => foot.align_right(Fill),
        false => foot.align_left(Fill),
    };
    let head = container(tools).padding(len(8.0)).width(Fill);
    container(stack![picture, mid, foot, head])
        .width(Fill)
        .height(size.height)
        .into()
}

/// Style E audio result chip: grip and close on top, the player card (Play + waveform), the
/// times under it, the actions centred, a centred status line, and the timer line.
pub fn audio_result<'a, M: 'a>(
    corners: f32,
    header: Element<'a, M>,
    player: Element<'a, M>,
    times: Element<'a, M>,
    action_bar: Element<'a, M>,
    status: Element<'a, M>,
    left: f32,
) -> Element<'a, M> {
    let card = audio_card(player);
    let body = column![
        header,
        card,
        container(times)
            .padding([len(2.0), len(6.0)])
            .height(len(18.0)),
        container(action_bar)
            .center_x(Fill)
            .height(len(36.0))
            .center_y(len(36.0)),
        container(status).center_x(Fill).height(Fill).center_y(Fill),
        timer_line(left),
    ];
    result_tray(
        corners,
        container(body)
            .padding([len(widget_e::TRAY_PAD_Y), len(widget_e::TRAY_PAD_X)])
            .into(),
    )
}

/// The audio card: its row (Play + waveform) centred on the card's middle line.
fn audio_card<'a, M: 'a>(player: Element<'a, M>) -> iced::widget::Container<'a, M> {
    segment_card(radius::TRACK, player)
        .padding([0.0, len(12.0)])
        .width(Fill)
        .center_y(AUDIO_CARD_H)
}

/// The audio card's height (the waveform's room).
pub const AUDIO_CARD_H: f32 = 80.0;

/// Compact live level meter: five small bars that follow `level` (0..1); at rest (or off) they
/// stay low and quiet, so they read as a meter and not as dots.
pub fn mini_meter<'a, M: 'a>(level: f32, active: bool) -> Element<'a, M> {
    let lv = if active { level.clamp(0.0, 1.0) } else { 0.0 };
    let weights = [0.5f32, 0.8, 1.0, 0.7, 0.45];
    let bars = weights.into_iter().map(|w| {
        let rest = 4.0 + w * 5.0;
        let h = (rest + (lv * 1.5).min(1.0) * w * 8.0).clamp(rest, 16.0);
        let fill = match (active, lv > 0.01) {
            (true, true) => c().accent,
            (true, false) => faded(c().text_sub, 0.55),
            _ => faded(c().text_muted, 0.45),
        };
        container(Space::new())
            .width(len(3.0))
            .height(h)
            .style(move |_| container::Style {
                background: Some(fill.into()),
                border: Border::default().rounded(half(2.0)),
                ..container::Style::default()
            })
            .into()
    });
    container(row(bars).spacing(len(2.0)).align_y(Center))
        .center_y(len(16.0))
        .into()
}

/// Split Mic control: left icon toggles mute immediately; right live meter + chevron opens
/// the Audio device picker.
pub fn mic_control<'a, M: Clone + 'a>(
    muted: bool,
    level: f32,
    open: bool,
    on_toggle: M,
    on_menu: M,
) -> Element<'a, M> {
    let glyph = if muted { Icon::MicOff } else { Icon::Mic };
    let ink = if muted { fixed::DANGER } else { c().text };
    let toggle = focus::press(
        super::tile::button(container(icon(glyph, size::ICON_SMALL).color(ink)).center(Fill))
            .width(len(SIDE))
            .height(len(SIDE))
            .padding(0)
            .style(move |_, status| {
                let mut st = tile::plain(tile::State::default(), half(radius::FULL), ink, status);
                if muted {
                    st.text_color = fixed::DANGER;
                }
                st
            }),
        half(radius::FULL),
        Some(on_toggle),
    );
    let pick_face = row![
        mini_meter(level, !muted),
        icon(Icon::ChevronDown, size::ICON_SMALL - 2.0).color(c().text_sub),
    ]
    .spacing(len(4.0))
    .align_y(Center);
    let pick = focus::press(
        super::tile::button(container(pick_face).center_y(Fill))
            .height(len(SIDE))
            .padding([0.0, len(6.0)])
            .style(move |_, status| {
                tile::plain(
                    tile::State {
                        open,
                        ..tile::State::default()
                    },
                    half(radius::FULL),
                    c().text_sub,
                    status,
                )
            }),
        half(radius::FULL),
        Some(on_menu),
    );
    dir::row(vec![toggle.into(), pick.into()])
        .spacing(len(1.0))
        .align_y(Center)
        .into()
}

/// Dedicated PC sound button: icon + live 4-bar loopback meter; click toggles PC sound on/off.
pub fn sound_control<'a, M: Clone + 'a>(on: bool, level: f32, on_toggle: M) -> Element<'a, M> {
    let ink = if on { c().accent } else { c().text_muted };
    let glyph = if on { Icon::Volume2 } else { Icon::VolumeX };
    let face = row![
        icon(glyph, size::ICON_SMALL).color(ink),
        mini_meter(level, on),
    ]
    .spacing(len(5.0))
    .align_y(Center);
    focus::press(
        super::tile::button(container(face).center_y(Fill))
            .height(len(SIDE))
            .padding([0.0, len(8.0)])
            .style(move |_, status| {
                tile::plain(
                    tile::State {
                        on,
                        ..tile::State::default()
                    },
                    half(radius::FULL),
                    ink,
                    status,
                )
            }),
        half(radius::FULL),
        Some(on_toggle),
    )
    .into()
}

/// Dedicated Hide button (out of the mic picker): Shield icon + optional zone count badge.
pub fn hide_button<'a, M: Clone + 'a>(zones: usize, open: bool, on_press: M) -> Element<'a, M> {
    let active = zones > 0 || open;
    let ink = if active { c().accent } else { c().text_sub };
    let mut parts_row: Vec<Element<'a, M>> =
        vec![icon(Icon::Shield, size::ICON_SMALL).color(ink).into()];
    if zones > 0 {
        parts_row.push(
            text::text(HIDE_COUNT, zones.to_string())
                .color(super::glass::word())
                .into(),
        );
    }
    let face = dir::row(parts_row)
        .spacing(len(HIDE_COUNT_GAP))
        .align_y(Center);
    focus::press(
        super::tile::button(container(face).center_y(Fill))
            .height(len(SIDE))
            .padding([0.0, len(8.0)])
            .style(move |_, status| {
                tile::plain(
                    tile::State {
                        on: active,
                        ..tile::State::default()
                    },
                    half(radius::FULL),
                    c().text_sub,
                    status,
                )
            }),
        half(radius::FULL),
        Some(on_press),
    )
    .into()
}

/// Clickable size + fps readout (opens the Options popover when on_press is Some).
pub fn meta_button<'a, M: Clone + 'a>(
    width: u32,
    height: u32,
    fps: String,
    open: bool,
    on_press: Option<M>,
) -> Element<'a, M> {
    let Some(msg) = on_press else {
        return meta(width, height, fps);
    };
    let chevron = icon(Icon::ChevronDown, size::ICON_SMALL - 2.0).color(c().text_sub);
    let face = meta_face(width, height, fps).push(chevron);
    focus::press(
        super::tile::button(container(face).center_y(Fill))
            .height(len(SIDE))
            .padding([0.0, len(READOUT_PAD)])
            .style(move |_, status| {
                tile::plain(
                    tile::State {
                        open,
                        ..tile::State::default()
                    },
                    half(radius::FULL),
                    c().text_sub,
                    status,
                )
            }),
        half(radius::FULL),
        Some(msg),
    )
    .into()
}

/// The audio card's row: Play / Pause, then the waveform filling the rest.
pub fn audio_player<'a, M: 'a>(
    play_btn: Element<'a, M>,
    wave_el: Element<'a, M>,
) -> Element<'a, M> {
    dir::row(vec![play_btn, wave_el])
        .spacing(len(14.0))
        .align_y(Center)
        .into()
}

/// The two time readouts under the audio card: where the player is, and the total.
pub fn times<'a, M: 'a>(now: String, total: Element<'a, M>) -> Element<'a, M> {
    dir::row(vec![time(now), Space::new().width(Fill).into(), total])
        .align_y(Center)
        .into()
}

// ---------------- Simple trim player (D-07 B) ----------------

/// Which trim handle or playhead is being interacted with on the trim timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrimTarget {
    Start,
    End,
    Playhead,
}

/// Outer dark panel for the simple trim player (matches Settings preview popup look).
pub fn trim_panel<'a, M: 'a>(
    corners: f32,
    header: Element<'a, M>,
    media: Element<'a, M>,
    controls: Element<'a, M>,
    info: Element<'a, M>,
    actions: Element<'a, M>,
) -> Element<'a, M> {
    let body = column![header, media, controls, info, actions].spacing(len(16.0));
    let grad = iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
        .add_stop(0.0, fixed::TRIM_PANEL_TOP)
        .add_stop(1.0, fixed::TRIM_PANEL_BOT);
    container(body)
        .width(Fill)
        .height(Fill)
        .padding(iced::Padding {
            top: 20.0,
            right: 24.0,
            bottom: 22.0,
            left: 24.0,
        })
        .style(move |_| container::Style {
            background: Some(iced::Background::Gradient(iced::Gradient::Linear(grad))),
            text_color: Some(fixed::TRIM_TEXT),
            border: Border {
                color: fixed::TRIM_BORDER,
                width: 1.0,
                radius: corners.into(),
            },
            ..container::Style::default()
        })
        .into()
}

/// Header of the trim player: eyebrow, title, subtitle, and (always on the right) Esc keycap + round close.
pub fn trim_header<'a, M: Clone + 'a>(
    eyebrow: &'a str,
    title: &'a str,
    subtitle: String,
    on_close: M,
    on_drag: M,
) -> Element<'a, M> {
    let rtl = dir::rtl();
    let eye_text = if rtl {
        eyebrow.to_string()
    } else {
        eyebrow.to_uppercase()
    };
    let title_col = column![
        iced::widget::text(eye_text)
            .size(if rtl { 11.5 } else { 10.5 })
            .font(text::font(Role::SECTION))
            .color(fixed::PREVIEW_EYEBROW),
        iced::widget::text(title)
            .size(half(20.0))
            .font(text::font(Role::PREVIEW_MAX_TITLE))
            .color(fixed::TRIM_TEXT),
        iced::widget::text(subtitle)
            .size(half(12.5))
            .font(text::font(Role::ROW_DESC))
            .color(fixed::TRIM_SUB),
    ]
    .spacing(len(3.0))
    .width(Fill)
    .align_x(dir::start());

    let close_btn = focus::press(
        super::tile::button(
            container(icon(Icon::Close, 16.0).color(fixed::TRIM_TEXT)).center(Fill),
        )
        .width(len(34.0))
        .height(len(34.0))
        .padding(0)
        .style(|_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(
                    if hot {
                        fixed::TRIM_LINE
                    } else {
                        Color::TRANSPARENT
                    }
                    .into(),
                ),
                text_color: fixed::TRIM_TEXT,
                border: Border::default()
                    .rounded(half(17.0))
                    .width(len(1.0))
                    .color(fixed::TRIM_RING),
                ..button::Style::default()
            }
        }),
        17.0,
        Some(on_close),
    );

    // Title bars are never mirrored: close stays on the right. The empty space of the header is
    // the window's grip (mouse only, like the update card's heading); the close button keeps its press.
    iced::widget::mouse_area(
        row![title_col, close_btn]
            .spacing(len(12.0))
            .align_y(iced::Alignment::Start),
    )
    .on_press(on_drag) // mouse only: drags the window
    .into()
}

/// Video viewport (340 px tall, 14 px rounded) with centred 64x64 translucent Play button when paused.
pub fn trim_video_stage<'a, M: Clone + 'a>(
    frame: Option<&image::Handle>,
    playing: bool,
    locked: bool,
    on_toggle: M,
) -> Element<'a, M> {
    let media: Element<'a, M> = match frame {
        Some(handle) => container(
            image(handle.clone())
                .width(Fill)
                .height(Fill)
                .content_fit(ContentFit::Contain),
        )
        .width(Fill)
        .height(Fill)
        .center(Fill)
        .style(|_| container::Style {
            background: Some(fixed::TRIM_PLAY_INK.into()),
            border: Border::default().rounded(half(14.0)),
            ..container::Style::default()
        })
        .into(),
        None => {
            let grad = iced::gradient::Linear::new(iced::Radians(2.35))
                .add_stop(0.0, fixed::TRIM_MEDIA_TOP)
                .add_stop(1.0, fixed::TRIM_MEDIA_BOT);
            container(Space::new().width(Fill).height(Fill))
                .width(Fill)
                .height(Fill)
                .style(move |_| container::Style {
                    background: Some(iced::Background::Gradient(iced::Gradient::Linear(grad))),
                    border: Border::default().rounded(half(14.0)),
                    ..container::Style::default()
                })
                .into()
        }
    };

    let content: Element<'a, M> = if !playing {
        let alpha = if locked { 0.4 } else { 1.0 };
        let big_play = focus::press(
            super::tile::button(
                container(icon(Icon::Play, 28.0).color(Color::WHITE.scale_alpha(alpha)))
                    .center(Fill),
            )
            .width(len(64.0))
            .height(len(64.0))
            .padding(0)
            .style(move |_, status| {
                let hot =
                    !locked && matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: Some(
                        fixed::TRIM_PLAY_OVERLAY
                            .scale_alpha(if hot { 0.85 } else { 1.0 })
                            .into(),
                    ),
                    border: Border::default().rounded(half(32.0)),
                    ..button::Style::default()
                }
            }),
            32.0,
            (!locked).then_some(on_toggle),
        );
        stack![media, container(big_play).center(Fill)].into()
    } else if !locked {
        iced::widget::mouse_area(media).on_press(on_toggle).into() // mouse only: Space toggles play/pause
    } else {
        media
    };

    container(content)
        .width(Fill)
        .height(len(340.0))
        .clip(true)
        .style(|_| container::Style {
            border: Border::default().rounded(half(14.0)),
            ..container::Style::default()
        })
        .into()
}

/// 44x44 round white Play/Pause button (dimmed while saving).
pub fn trim_play_button<'a, M: Clone + 'a>(
    playing: bool,
    locked: bool,
    on_press: M,
) -> Element<'a, M> {
    let alpha = if locked { 0.4 } else { 1.0 };
    let glyph = if playing { Icon::Pause } else { Icon::Play };
    focus::press(
        super::tile::button(container(icon(glyph, 20.0).color(fixed::TRIM_PLAY_INK)).center(Fill))
            .width(len(44.0))
            .height(len(44.0))
            .padding(0)
            .style(move |_, status| {
                let hot =
                    !locked && matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: Some(
                        Color::WHITE
                            .scale_alpha(if hot { 0.92 } else { alpha })
                            .into(),
                    ),
                    border: Border::default().rounded(half(22.0)),
                    ..button::Style::default()
                }
            }),
        22.0,
        (!locked).then_some(on_press),
    )
    .into()
}

/// LTR mono time readout: `0:20 / 1:20` (Western digits always, never mirrored).
pub fn trim_time_readout<'a, M: 'a>(current: String, total: String) -> Element<'a, M> {
    row![
        iced::widget::text(current)
            .size(half(12.5))
            .font(iced::Font {
                weight: Weight::Semibold,
                ..text::MONO
            })
            .color(fixed::TRIM_TEXT),
        iced::widget::text(format!(" / {total}"))
            .size(half(12.5))
            .font(text::MONO)
            .color(fixed::TRIM_SUB),
    ]
    .align_y(Center)
    .into()
}

/// Controls row: Play/Pause button, time readout, and (for video) the slim timeline.
pub fn trim_controls_row<'a, M: 'a>(
    play: Element<'a, M>,
    time: Element<'a, M>,
    timeline: Option<Element<'a, M>>,
) -> Element<'a, M> {
    let mut items = vec![play, time];
    if let Some(tl) = timeline {
        items.push(tl);
    }
    dir::row(items).spacing(len(14.0)).align_y(Center).into()
}

/// Data for the interactive trim timeline (slim bar for video, 150 px waveform for audio).
pub struct TrimTimeline<'a, M> {
    pub wave: Option<&'a [f32]>,
    pub start_frac: f32,
    pub end_frac: f32,
    pub playhead_frac: f32,
    pub focused_start: bool,
    pub dragging: Option<TrimTarget>,
    pub bubble: Option<String>,
    pub locked: bool,
    pub on_press: fn(TrimTarget, f32) -> M,
    pub on_move: fn(f32) -> M,
    pub on_release: M,
}

/// Interactive timeline canvas (video slim track or audio waveform-as-timeline).
pub fn trim_timeline<'a, M: Clone + 'a>(spec: TrimTimeline<'a, M>) -> Element<'a, M> {
    let audio = spec.wave.is_some();
    let h = if audio { 150.0 } else { 34.0 };
    let prog = TrimTimelineCanvas {
        wave: spec.wave.map(|w| w.to_vec()),
        start_frac: spec.start_frac,
        end_frac: spec.end_frac,
        playhead_frac: spec.playhead_frac,
        focused_start: spec.focused_start,
        dragging: spec.dragging,
        bubble: spec.bubble,
        locked: spec.locked,
        rtl: dir::rtl(),
        on_press: spec.on_press,
        on_move: spec.on_move,
        on_release: spec.on_release,
    };
    iced::widget::canvas(prog).width(Fill).height(h).into()
}

struct TrimTimelineCanvas<M> {
    wave: Option<Vec<f32>>,
    start_frac: f32,
    end_frac: f32,
    playhead_frac: f32,
    focused_start: bool,
    dragging: Option<TrimTarget>,
    bubble: Option<String>,
    locked: bool,
    rtl: bool,
    on_press: fn(TrimTarget, f32) -> M,
    on_move: fn(f32) -> M,
    on_release: M,
}

impl<M: Clone> TrimTimelineCanvas<M> {
    fn visual_x(&self, frac: f32, pad: f32, span: f32) -> f32 {
        let f = frac.clamp(0.0, 1.0);
        let vx = if self.rtl { 1.0 - f } else { f };
        pad + vx * span
    }

    fn visual_frac(&self, x: f32, pad: f32, span: f32) -> f32 {
        if span <= 1.0 {
            return 0.0;
        }
        ((x - pad) / span).clamp(0.0, 1.0)
    }
}

impl<M: Clone> iced::widget::canvas::Program<M> for TrimTimelineCanvas<M> {
    type State = ();

    fn update(
        &self,
        _state: &mut Self::State,
        event: &iced::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::canvas::Action<M>> {
        if self.locked {
            return None;
        }
        let pad = 10.0;
        let span = (bounds.width - pad * 2.0).max(1.0);
        match event {
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) => {
                let pos = cursor.position_in(bounds)?;
                let sx = self.visual_x(self.start_frac, pad, span);
                let ex = self.visual_x(self.end_frac, pad, span);
                let ds = (pos.x - sx).abs();
                let de = (pos.x - ex).abs();
                let target = if ds <= 14.0 && ds <= de {
                    TrimTarget::Start
                } else if de <= 14.0 {
                    TrimTarget::End
                } else {
                    TrimTarget::Playhead
                };
                let vf = self.visual_frac(pos.x, pad, span);
                Some(
                    iced::widget::canvas::Action::publish((self.on_press)(target, vf))
                        .and_capture(),
                )
            }
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. })
                if self.dragging.is_some() =>
            {
                let pos = cursor.position()?;
                let rel_x = pos.x - bounds.x;
                let vf = self.visual_frac(rel_x, pad, span);
                Some(iced::widget::canvas::Action::publish((self.on_move)(vf)).and_capture())
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left))
                if self.dragging.is_some() =>
            {
                Some(iced::widget::canvas::Action::publish(self.on_release.clone()).and_capture())
            }
            _ => None,
        }
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> iced::mouse::Interaction {
        if self.locked {
            return iced::mouse::Interaction::default();
        }
        if self.dragging.is_some() {
            return iced::mouse::Interaction::Grabbing;
        }
        if let Some(pos) = cursor.position_in(bounds) {
            let pad = 10.0;
            let span = (bounds.width - pad * 2.0).max(1.0);
            let sx = self.visual_x(self.start_frac, pad, span);
            let ex = self.visual_x(self.end_frac, pad, span);
            if (pos.x - sx).abs() <= 14.0 || (pos.x - ex).abs() <= 14.0 {
                return iced::mouse::Interaction::ResizingHorizontally;
            }
            return iced::mouse::Interaction::Pointer;
        }
        iced::mouse::Interaction::default()
    }

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path};
        let mut frame = Frame::new(renderer, bounds.size());
        let pad = 10.0;
        let span = (bounds.width - pad * 2.0).max(1.0);
        let sx = self.visual_x(self.start_frac, pad, span);
        let ex = self.visual_x(self.end_frac, pad, span);
        let px = self.visual_x(self.playhead_frac, pad, span);
        let (lo_x, hi_x) = if sx <= ex { (sx, ex) } else { (ex, sx) };

        if let Some(wave) = &self.wave {
            // Audio waveform-as-timeline (150 px)
            let bg = Path::rounded_rectangle(iced::Point::ORIGIN, bounds.size(), 14.0.into());
            frame.fill(&bg, fixed::TRIM_WAVE_BG);

            let n = wave.len().max(1);
            let gap = 2.0;
            let bar_w = ((span - gap * (n.saturating_sub(1) as f32)) / n as f32).max(2.0);
            let mid_y = bounds.height * 0.5;
            let max_h = bounds.height - 28.0;
            for (i, &lv) in wave.iter().enumerate() {
                let frac = (i as f32 + 0.5) / n as f32;
                let inside = frac >= self.start_frac && frac <= self.end_frac;
                let bx = if self.rtl {
                    pad + span - (i as f32 + 1.0) * bar_w - i as f32 * gap
                } else {
                    pad + i as f32 * (bar_w + gap)
                };
                let bh = (lv.clamp(0.08, 1.0) * max_h).max(8.0);
                let rect = Path::rounded_rectangle(
                    iced::Point::new(bx, mid_y - bh * 0.5),
                    iced::Size::new(bar_w, bh),
                    2.0.into(),
                );
                frame.fill(
                    &rect,
                    if inside {
                        fixed::TRIM_ACCENT
                    } else {
                        fixed::PREVIEW_WHITE_20
                    },
                );
            }

            // Cut-off part dim overlays
            if lo_x > 0.0 {
                let left_shade =
                    Path::rectangle(iced::Point::ORIGIN, iced::Size::new(lo_x, bounds.height));
                frame.fill(&left_shade, fixed::TRIM_SHADE);
            }
            if hi_x < bounds.width {
                let right_shade = Path::rectangle(
                    iced::Point::new(hi_x, 0.0),
                    iced::Size::new(bounds.width - hi_x, bounds.height),
                );
                frame.fill(&right_shade, fixed::TRIM_SHADE);
            }
        } else {
            // Video slim timeline (34 px)
            let track = Path::rounded_rectangle(
                iced::Point::new(pad, 12.0),
                iced::Size::new(span, 10.0),
                5.0.into(),
            );
            frame.fill(&track, fixed::TRIM_LINE);

            let rng = Path::rounded_rectangle(
                iced::Point::new(lo_x, 12.0),
                iced::Size::new((hi_x - lo_x).max(2.0), 10.0),
                2.0.into(),
            );
            frame.fill(&rng, fixed::TRIM_ACCENT);
        }

        // Playhead
        let (ph_top, ph_h) = if self.wave.is_some() {
            (10.0, bounds.height - 20.0)
        } else {
            (6.0, 22.0)
        };
        let ph_line = Path::rounded_rectangle(
            iced::Point::new(px - 1.0, ph_top),
            iced::Size::new(2.0, ph_h),
            1.0.into(),
        );
        frame.fill(&ph_line, Color::WHITE);
        let ph_dot = Path::circle(iced::Point::new(px, ph_top), 4.0);
        frame.fill(&ph_dot, Color::WHITE);

        // Handles (Start and End)
        let (hd_top, hd_h) = if self.wave.is_some() {
            (8.0, bounds.height - 16.0)
        } else {
            (2.0, 30.0)
        };
        let alpha = if self.locked { 0.45 } else { 1.0 };
        for (is_start, hx) in [(true, sx), (false, ex)] {
            let active =
                match self.dragging {
                    Some(TrimTarget::Start) => is_start,
                    Some(TrimTarget::End) => !is_start,
                    _ => false,
                } || (self.dragging.is_none() && self.focused_start == is_start && !self.locked);
            if active && self.dragging.is_some() {
                let glow = Path::rounded_rectangle(
                    iced::Point::new(hx - 10.0, hd_top - 3.0),
                    iced::Size::new(20.0, hd_h + 6.0),
                    8.0.into(),
                );
                frame.fill(&glow, fixed::TRIM_ACCENT_GLOW);
            }
            let body = Path::rounded_rectangle(
                iced::Point::new(hx - 7.0, hd_top),
                iced::Size::new(14.0, hd_h),
                6.0.into(),
            );
            frame.fill(&body, Color::WHITE.scale_alpha(alpha));
            let grip = Path::rounded_rectangle(
                iced::Point::new(hx - 1.0, hd_top + (hd_h - 12.0) * 0.5),
                iced::Size::new(2.0, 12.0),
                1.0.into(),
            );
            frame.fill(&grip, fixed::TRIM_GRIP.scale_alpha(alpha));
        }

        // Time bubble while dragging a handle
        if let (Some(target), Some(label)) = (self.dragging, &self.bubble) {
            let bx_center = match target {
                TrimTarget::Start => sx,
                TrimTarget::End => ex,
                TrimTarget::Playhead => px,
            };
            let bw = (label.len() as f32 * 7.5 + 18.0).max(46.0);
            let bh = 22.0;
            let bx = (bx_center - bw * 0.5).clamp(2.0, (bounds.width - bw - 2.0).max(2.0));
            let by = if self.wave.is_some() { 14.0 } else { 0.0 };
            let pill = Path::rounded_rectangle(
                iced::Point::new(bx, by),
                iced::Size::new(bw, bh),
                8.0.into(),
            );
            frame.fill(&pill, Color::WHITE);
            frame.fill_text(iced::widget::canvas::Text {
                content: label.clone(),
                position: iced::Point::new(bx + bw * 0.5, by + bh * 0.5),
                color: fixed::TRIM_PLAY_INK,
                size: 11.5.into(),
                font: iced::Font {
                    weight: Weight::Semibold,
                    ..text::MONO
                },
                align_x: iced::alignment::Horizontal::Center.into(),
                align_y: iced::alignment::Vertical::Center,
                ..iced::widget::canvas::Text::default()
            });
        }

        vec![frame.into_geometry()]
    }
}

/// Start / End pills + "Keeping 0:54 of 1:20" readout row.
#[allow(clippy::too_many_arguments)]
pub fn trim_info_row<'a, M: Clone + 'a>(
    start_label: &'a str,
    start_val: String,
    end_label: &'a str,
    end_val: String,
    locked: bool,
    keeping_prefix: &'a str,
    keeping_val: String,
    keeping_of: &'a str,
    total_val: String,
    on_focus_start: M,
    on_focus_end: M,
) -> Element<'a, M> {
    let field_pill = |label: &'a str, val: String, msg: M| -> Element<'a, M> {
        let inner = dir::row(vec![
            iced::widget::text(label)
                .size(half(12.0))
                .font(text::font(Role::ROW_DESC))
                .color(fixed::TRIM_SUB)
                .into(),
            iced::widget::text(val)
                .size(half(12.5))
                .font(iced::Font {
                    weight: Weight::Semibold,
                    ..text::MONO
                })
                .color(fixed::TRIM_TEXT)
                .into(),
        ])
        .spacing(len(8.0))
        .align_y(Center);
        // (centred in the chip, as the design: the content is not left at the chip's top)
        focus::press(
            super::tile::button(container(inner).center_y(Fill))
                .height(len(32.0))
                .padding([0.0, len(12.0)])
                .style(move |_, status| {
                    let hot = !locked
                        && matches!(status, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: Some(
                            if hot {
                                fixed::TRIM_LINE
                            } else {
                                fixed::TRIM_BORDER
                            }
                            .into(),
                        ),
                        text_color: fixed::TRIM_TEXT,
                        border: Border::default().rounded(half(10.0)),
                        ..button::Style::default()
                    }
                }),
            10.0,
            (!locked).then_some(msg),
        )
        .into()
    };

    let keep = dir::row(vec![
        iced::widget::text(keeping_prefix)
            .size(half(12.5))
            .font(text::font(Role::ROW_DESC))
            .color(fixed::TRIM_SUB)
            .into(),
        iced::widget::text(keeping_val)
            .size(half(12.5))
            .font(iced::Font {
                weight: Weight::Semibold,
                ..text::MONO
            })
            .color(fixed::TRIM_TEXT)
            .into(),
        iced::widget::text(keeping_of)
            .size(half(12.5))
            .font(text::font(Role::ROW_DESC))
            .color(fixed::TRIM_SUB)
            .into(),
        iced::widget::text(total_val)
            .size(half(12.5))
            .font(text::MONO)
            .color(fixed::TRIM_SUB)
            .into(),
    ])
    .spacing(len(5.0))
    .align_y(Center);

    dir::row(vec![
        field_pill(start_label, start_val, on_focus_start),
        field_pill(end_label, end_val, on_focus_end),
        Space::new().width(Fill).into(),
        keep.into(),
    ])
    .spacing(len(12.0))
    .align_y(Center)
    .into()
}

/// Action row: Cancel | Save as copy | Save trimmed | (v).
/// `copy`: the Save as copy button (none while the trim player asks to discard); `question`: a
/// line at the start edge (the discard question); `more`: the export menu's opener, a chevron
/// joined to Save (R-18; none for audio and while the discard question shows).
pub fn trim_actions<'a, M: Clone + 'a>(
    cancel_label: &'a str,
    copy: Option<(&'a str, M)>,
    save_label: &'a str,
    question: Option<&'a str>,
    on_cancel: M,
    on_save: Option<M>,
    more: Option<M>,
) -> Element<'a, M> {
    let enabled = on_save.is_some();
    let cancel = focus::press(
        super::tile::button(
            container(
                iced::widget::text(cancel_label)
                    .size(half(13.0))
                    .font(text::font(Role::ROW_TITLE))
                    .color(fixed::TRIM_SUB),
            )
            .center_y(Fill),
        )
        .height(len(40.0))
        .padding([0.0, len(18.0)])
        .style(|_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(
                    if hot {
                        fixed::TRIM_BORDER
                    } else {
                        Color::TRANSPARENT
                    }
                    .into(),
                ),
                text_color: fixed::TRIM_SUB,
                border: Border::default().rounded(half(12.0)),
                ..button::Style::default()
            }
        }),
        12.0,
        Some(on_cancel),
    );

    let copy = copy.map(|(copy_label, on_copy)| {
        focus::press(
            super::tile::button(
                container(
                    dir::row(vec![
                        iced::widget::text('\u{e0a2}')
                            .font(FONT)
                            .size(half(16.0))
                            .color(fixed::TRIM_TEXT)
                            .into(),
                        iced::widget::text(copy_label)
                            .size(half(13.0))
                            .font(text::font(Role::CHOICE_TITLE))
                            .color(fixed::TRIM_TEXT)
                            .into(),
                    ])
                    .spacing(len(8.0))
                    .align_y(Center),
                )
                .center_y(Fill),
            )
            .height(len(40.0))
            .padding([0.0, len(18.0)])
            .style(|_, status| {
                let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: Some(
                        if hot {
                            fixed::TRIM_RING
                        } else {
                            fixed::TRIM_LINE
                        }
                        .into(),
                    ),
                    text_color: fixed::TRIM_TEXT,
                    border: Border::default().rounded(half(12.0)),
                    ..button::Style::default()
                }
            }),
            12.0,
            Some(on_copy),
        )
    });

    let ink = fixed::TRIM_ACCENT_TEXT.scale_alpha(if enabled { 1.0 } else { 0.4 });
    let save = focus::press(
        super::tile::button(
            container(
                dir::row(vec![
                    icon(Icon::Check, 16.0).color(ink).into(),
                    iced::widget::text(save_label)
                        .size(half(13.0))
                        .font(text::font(Role::CHOICE_TITLE))
                        .color(ink)
                        .into(),
                ])
                .spacing(len(8.0))
                .align_y(Center),
            )
            .center_y(Fill),
        )
        .height(len(40.0))
        .padding([0.0, len(18.0)])
        .style(move |_, status| {
            let hot =
                enabled && matches!(status, button::Status::Hovered | button::Status::Pressed);
            // off (nothing trimmed yet): the same button, faded, that does not answer
            let fade = if enabled { 1.0 } else { 0.4 };
            button::Style {
                background: Some(
                    fixed::TRIM_ACCENT
                        .scale_alpha(if hot { 0.9 } else { 1.0 } * fade)
                        .into(),
                ),
                text_color: ink,
                border: Border::default().rounded(half(12.0)),
                ..button::Style::default()
            }
        }),
        12.0,
        on_save,
    );

    let ask: Option<Element<'a, M>> = question.map(|q| {
        iced::widget::text(q)
            .size(half(13.0))
            .font(text::font(Role::CHOICE_TITLE))
            .color(fixed::TRIM_TEXT)
            .into()
    });
    let mut items: Vec<Element<'a, M>> = ask.into_iter().collect();
    items.extend([Space::new().width(Fill).into(), cancel.into()]);
    items.extend(copy.map(Into::into));
    items.push(save.into());
    items.extend(more.map(|on_more| {
        let chevron: Element<'a, M> = focus::press(
            super::tile::button(
                container(icon(Icon::ChevronDown, 16.0).color(fixed::TRIM_TEXT))
                    .center_x(Fill)
                    .center_y(Fill),
            )
            .width(len(40.0))
            .height(len(40.0))
            .padding(0)
            .style(|_, status| {
                let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: Some(
                        if hot {
                            fixed::TRIM_RING
                        } else {
                            fixed::TRIM_LINE
                        }
                        .into(),
                    ),
                    text_color: fixed::TRIM_TEXT,
                    border: Border::default().rounded(half(12.0)),
                    ..button::Style::default()
                }
            }),
            12.0,
            Some(on_more),
        )
        .into();
        chevron
    }));
    dir::row(items).spacing(len(10.0)).align_y(Center).into()
}

/// Saving row: progress spinner + label + percentage + 6 px progress bar + quiet Stop button.
pub fn trim_saving_row<'a, M: Clone + 'a>(
    label: &'a str,
    progress: f32,
    stop_label: &'a str,
    on_stop: M,
) -> Element<'a, M> {
    let pct = (progress.clamp(0.0, 1.0) * 100.0).round() as u32;
    let spinner: Element<'a, M> = iced::widget::canvas(TrimSpinner)
        .width(len(14.0))
        .height(len(14.0))
        .into();
    let top = dir::row(vec![
        spinner,
        iced::widget::text(label)
            .size(half(12.5))
            .font(text::font(Role::ROW_DESC))
            .color(fixed::TRIM_TEXT)
            .into(),
        Space::new().width(Fill).into(),
        iced::widget::text(format!("{pct}%"))
            .size(half(12.0))
            .font(iced::Font {
                weight: Weight::Semibold,
                ..text::MONO
            })
            .color(fixed::TRIM_SUB)
            .into(),
    ])
    .spacing(len(9.0))
    .align_y(Center);

    let bar: Element<'a, M> = iced::widget::canvas(TrimProgressBar {
        progress: progress.clamp(0.0, 1.0),
        rtl: dir::rtl(),
    })
    .width(Fill)
    .height(len(6.0))
    .into();

    let prog_col = column![top, bar].spacing(len(7.0)).width(Fill);

    let stop = focus::press(
        super::tile::button(
            container(
                iced::widget::text(stop_label)
                    .size(half(13.0))
                    .font(text::font(Role::ROW_TITLE))
                    .color(fixed::TRIM_SUB),
            )
            .center_y(Fill),
        )
        .height(len(40.0))
        .padding([0.0, len(18.0)])
        .style(|_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(
                    if hot {
                        fixed::TRIM_BORDER
                    } else {
                        Color::TRANSPARENT
                    }
                    .into(),
                ),
                text_color: fixed::TRIM_SUB,
                border: Border::default().rounded(half(12.0)),
                ..button::Style::default()
            }
        }),
        12.0,
        Some(on_stop),
    );

    dir::row(vec![prog_col.into(), stop.into()])
        .spacing(len(10.0))
        .align_y(Center)
        .into()
}

struct TrimSpinner;

impl<M> iced::widget::canvas::Program<M> for TrimSpinner {
    type State = ();
    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path, Stroke, path::Arc};
        let mut frame = Frame::new(renderer, bounds.size());
        let center = iced::Point::new(bounds.width * 0.5, bounds.height * 0.5);
        let r = (bounds.width.min(bounds.height) * 0.5 - 1.5).max(2.0);
        frame.stroke(
            &Path::circle(center, r),
            Stroke::default()
                .with_width(2.0)
                .with_color(fixed::TRIM_SPINNER_TRACK),
        );
        let arc = Path::new(|b| {
            b.arc(Arc {
                center,
                radius: r,
                start_angle: iced::Radians(-std::f32::consts::FRAC_PI_2),
                end_angle: iced::Radians(0.4),
            });
        });
        frame.stroke(
            &arc,
            Stroke::default()
                .with_width(2.0)
                .with_color(fixed::TRIM_ACCENT),
        );
        vec![frame.into_geometry()]
    }
}

struct TrimProgressBar {
    progress: f32,
    rtl: bool,
}

impl<M> iced::widget::canvas::Program<M> for TrimProgressBar {
    type State = ();
    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path};
        let mut frame = Frame::new(renderer, bounds.size());
        let track = Path::rounded_rectangle(iced::Point::ORIGIN, bounds.size(), 3.0.into());
        frame.fill(&track, fixed::TRIM_LINE);
        let fw = (bounds.width * self.progress).max(0.0);
        if fw > 0.5 {
            let x = if self.rtl { bounds.width - fw } else { 0.0 };
            let fill = Path::rounded_rectangle(
                iced::Point::new(x, 0.0),
                iced::Size::new(fw, bounds.height),
                3.0.into(),
            );
            frame.fill(&fill, fixed::TRIM_ACCENT);
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod audio_card_tests {
    use super::*;
    use crate::shared::kit::testing::shot;

    /// U-06 item 14: the card's row sits on the card's middle line (bars around it), not at
    /// its top.
    #[test]
    fn u06_14_the_audio_row_is_centred_in_its_card() {
        let red = || {
            container(Space::new())
                .width(len(40.0))
                .height(len(20.0))
                .style(|_| container::Style {
                    background: Some(Color::from_rgb(1.0, 0.0, 0.0).into()),
                    ..container::Style::default()
                })
        };
        let (w, h) = (200u32, AUDIO_CARD_H as u32);
        let px = shot::render(Element::<()>::from(audio_card(red().into())), w, h);
        let rows: Vec<u32> = (0..h)
            .filter(|y| {
                (0..w).any(|x| {
                    let i = ((y * w + x) * 4) as usize;
                    px[i] > 200 && px[i + 1] < 60 && px[i + 2] < 60
                })
            })
            .collect();
        let (lo, hi) = (*rows.first().unwrap(), *rows.last().unwrap());
        let mid = (lo + hi) as f32 / 2.0;
        assert!((mid - h as f32 / 2.0).abs() <= 1.5);
    }
}

#[cfg(test)]
mod ring_tests {
    use super::*;
    use crate::shared::kit::testing::shot;

    /// W-F: the ring view paints only its pieces (a 2 px band round a 40 x 30 window); inside it
    /// the window stays clear, so a DirectComposition window needs no cut to show a ring.
    #[test]
    fn w_f_the_ring_paints_its_pieces_and_nothing_inside() {
        let pieces = [(0, 0, 40, 2), (0, 2, 2, 26), (38, 2, 2, 26), (0, 28, 40, 2)];
        let px = shot::render(area_border::<()>(false, (&pieces, &[]), 1.0), 40, 30);
        let at = |x: usize, y: usize| px[(y * 40 + x) * 4..][..4].to_vec();
        let accent = current().c.accent;
        let want = [accent.r, accent.g, accent.b].map(|v| (v * 255.0).round() as u8);
        for (x, y) in [(10, 0), (0, 15), (39, 15), (20, 29)] {
            assert_eq!(at(x, y)[..3], want);
        }
        let inside = at(20, 15);
        assert_ne!(inside[..3], want);
        assert_eq!(inside, at(10, 10));
    }
}

#[cfg(test)]
mod m01_tests {
    use crate::shared::kit::motion;
    use crate::shared::kit::testing::shot::Window;

    /// M-01: the live dot breathes out and back in 2.4 s; paused or with reduced motion it
    /// is still and asks for no frame.
    #[test]
    fn m01_the_record_dot_breathes_while_it_records() {
        motion::set_reduced(false);
        let view = |paused| super::dot::<()>(paused);
        let mut w = Window::new(iced::Size::new(40.0, 40.0), 2.0);
        let mut at = |paused, ms| w.frame(view(paused), ms, None, &[]);
        let start = at(false, 0);
        let half = at(false, 1200);
        let end = at(false, 2400);
        assert!(start.moving && half.moving);
        assert_ne!(start.px, half.px); // breathed out
        assert_eq!(start.px, end.px); // and back
        // interrupted by a pause: still at once
        at(false, 3600);
        let paused = at(true, 3600);
        assert!(!paused.moving);
        assert_eq!(at(true, 5000).px, paused.px);
        motion::set_reduced(true);
        let (a, b) = (at(false, 6000), at(false, 7200));
        motion::set_reduced(false);
        assert!(!a.moving && a.px == b.px && a.px == start.px);
    }
}
