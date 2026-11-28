//! The recording widgets' parts (R1 bar, S2 thumbnail; style E, approved
//! design `widgets.py` "rec" group): the pill, the red dot, the timer, the Stop
//! button, the device button, the size and fps readout, level and waveform
//! bars, the thumbnail frame with its duration chip and actions, the audio
//! chip. Screens only compose them; nothing here reads the config or a clock.
use iced::font::Weight;
use iced::widget::{Space, button, column, container, image, row, stack};
use iced::{Border, Center, Color, ContentFit, Element, Fill, Length};

use super::button::faded;
use super::dir;
use super::focus;
use super::icon::{FONT, Icon, icon};
use super::icon_button::quiet_style;
use super::surface::{Join, segment_card, segment_row_pad, tray};
use super::text;
use super::themes::{c, current};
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

/// Extra UI scale (`1.0..=1.5`) for floating recording widgets (R1 bar, video/audio result
/// widgets) based on the monitor they open on (`px`: physical resolution, `dpi_scale`: OS DPI
/// scale factor). On a 1080p 1x display this is `1.0`; on larger or high-DPI monitors (1440p,
/// 4K, 150%-200% DPI) widgets scale up proportionally so they stay comfortable to read and click.
pub fn widget_scale(px: (u32, u32), dpi_scale: f32) -> f32 {
    let dpi = dpi_scale.max(1.0);
    let short_logical = (px.0.min(px.1) as f32) / dpi;
    let area_boost = (short_logical / 1080.0 - 1.0).max(0.0) * 0.55;
    let dpi_boost = (dpi - 1.0).max(0.0) * 0.25;
    let raw = 1.0 + area_boost + dpi_boost;
    ((raw * 20.0).round() / 20.0).clamp(1.0, 1.5)
}

/// The bar's height and the buttons' side (`.rec` 52, `.ib` 34).
pub const BAR_H: f32 = 52.0;
pub const SIDE: f32 = 34.0;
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

/// The bar: a pill `width` wide of `items` (in the reading direction), 4 px apart.
pub fn bar<'a, M: 'a>(
    corners: f32,
    width: f32,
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
            parts.push(segment_row_pad(widget_e::SEGMENT_PAD_Y_SNIP, group));
        }
    }
    let content = dir::row(parts).spacing(space::GAP).align_y(Center);
    tray(held, corners, Join::None, content)
        .padding([widget_e::TRAY_PAD_Y, widget_e::TRAY_PAD_X])
        .width(width)
        .height(BAR_H)
        .center_y(BAR_H)
        .into()
}

/// The bar with `under` hung below it (the device list, a card), centred.
pub fn hung<'a, M: 'a>(bar: Element<'a, M>, under: Option<Element<'a, M>>) -> Element<'a, M> {
    let mut stack = column![bar].spacing(GAP).align_x(Center);
    if let Some(under) = under {
        stack = stack.push(under);
    }
    container(stack).width(Fill).height(Fill).into()
}

/// A card under the bar, `width` wide.
pub fn card_under<'a, M: 'a>(width: f32, content: Element<'a, M>) -> Element<'a, M> {
    let body = segment_card(radius::TRACK, content)
        .padding(12.0)
        .width(Fill);
    tray(false, radius::DROPDOWN, Join::None, body)
        .padding([widget_e::TRAY_PAD_Y, widget_e::TRAY_PAD_X])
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

/// A group heading of the device list.
pub fn heading<'a, M: 'a>(words: &'a str) -> Element<'a, M> {
    container(super::text::muted(Role::SECTION, words))
        .padding([6.0, 10.0])
        .into()
}

/// The live dot: 10 px with a 4 px halo (amber while paused).
pub fn dot<'a, M: 'a>(paused: bool) -> Element<'a, M> {
    let tone = if paused { amber() } else { red() };
    let inner = container(Space::new())
        .width(10)
        .height(10)
        .style(move |_| container::Style {
            background: Some(tone.into()),
            border: Border::default().rounded(5),
            ..container::Style::default()
        });
    container(inner)
        .center(18)
        .style(move |_| container::Style {
            background: Some(faded(tone, 0.22).into()),
            border: Border::default().rounded(9),
            ..container::Style::default()
        })
        .into()
}

/// `00:12` in mono, 56 px wide so the bar does not breathe as it counts.
pub fn timer<'a, M: 'a>(words: &str) -> Element<'a, M> {
    container(text::text(mono(14.0, Weight::Semibold), words.to_string()))
        .width(56)
        .padding([0.0, 6.0])
        .into()
}

/// The red Stop button (`.stopb`): a 14 px square on 34 px, 10 px corners.
pub fn stop<'a, M: Clone + 'a>(on_press: Option<M>) -> Element<'a, M> {
    let face = container(icon(Icon::Stop, 14.0).color(Color::WHITE)).center(Fill);
    focus::press(
        button(face)
            .width(SIDE)
            .height(SIDE)
            .padding(0)
            .style(|_, status| button::Style {
                background: Some(
                    red()
                        .scale_alpha(if hot(status) { 0.86 } else { 1.0 })
                        .into(),
                ),
                text_color: Color::WHITE,
                border: Border::default().rounded(radius::TRACK),
                ..button::Style::default()
            }),
        radius::TRACK,
        on_press,
    )
    .into()
}

/// The "Record" call to action of the ready bar: red, with its white dot.
pub fn record_button<'a, M: Clone + 'a>(label: &'a str, on_press: M) -> Element<'a, M> {
    let dot = container(Space::new())
        .width(8)
        .height(8)
        .style(|_| container::Style {
            background: Some(Color::WHITE.into()),
            border: Border::default().rounded(4),
            ..container::Style::default()
        });
    let face = container(
        row![dot, text::text(Role::CONTROL, label).color(Color::WHITE)]
            .spacing(7)
            .align_y(Center),
    )
    .center_y(Fill);
    focus::press(
        button(face)
            .height(SIDE)
            .padding([0.0, 14.0])
            .style(|_, status| button::Style {
                background: Some(
                    red()
                        .scale_alpha(if hot(status) { 0.86 } else { 1.0 })
                        .into(),
                ),
                text_color: Color::WHITE,
                border: Border::default().rounded(radius::FULL),
                ..button::Style::default()
            }),
        radius::FULL,
        Some(on_press),
    )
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
    .height(22)
    .padding([0.0, 8.0])
    .center_y(22)
    .style(|_| container::Style {
        text_color: Some(amber()),
        border: Border::default().rounded(11).width(1).color(amber()),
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
    .spacing(7)
    .align_y(Center);
    // (a button puts its content at the top: centred in the 34 px, like every other item)
    focus::press(
        button(container(face).center_y(Fill))
            .height(SIDE)
            .padding([0.0, 10.0])
            .style(move |_, status| quiet_style(false, open, radius::FULL, c().text, status)),
        radius::FULL,
        Some(on_press),
    )
    .into()
}

/// `1920×1080 • 30 fps` (`.meta`): mono, always left to right.
pub fn meta<'a, M: 'a>(width: u32, height: u32, fps: String) -> Element<'a, M> {
    let part = |s: String| {
        text::text(mono(11.0, Weight::Medium), s)
            .color(c().text_sub)
            .wrapping(iced::widget::text::Wrapping::None)
    };
    let sep = container(Space::new())
        .width(3)
        .height(3)
        .style(|_| container::Style {
            background: Some(c().text_muted.into()),
            border: Border::default().rounded(2),
            ..container::Style::default()
        });
    row![part(format!("{width}×{height}")), sep, part(fps)]
        .spacing(8)
        .align_y(Center)
        .padding([0.0, 10.0])
        .into()
}

/// Level bars (`.lvl`): heights 0..1 of 16 px, accent.
pub fn levels<'a, M: 'a>(heights: &[f32]) -> Element<'a, M> {
    let bars = heights.iter().map(|h| {
        container(Space::new())
            .width(3)
            .height((h.clamp(0.0, 1.0) * 14.0).max(2.0))
            .style(|_| container::Style {
                background: Some(c().accent.into()),
                border: Border::default().rounded(2),
                ..container::Style::default()
            })
            .into()
    });
    container(row(bars).spacing(2).align_y(Center))
        .padding([0.0, 10.0])
        .center_y(16)
        .into()
}

/// Interactive audio-chip waveform (`.wave`): fills the full available width, 28 px tall;
/// bars up to `progress` (0..1) are full accent, the rest faint. Click or drag anywhere to seek
/// (`on_seek` receives per-mille 0..=1000).
pub fn wave<'a, M: Clone + 'a>(
    heights: &[f32],
    progress: f32,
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
    iced::widget::canvas(prog).width(Fill).height(28).into()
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
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path};
        let mut frame = Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let h = bounds.height;
        let n = self.bars.len().max(1);
        let gap = 2.0_f32;
        let bar_w = ((w - gap * (n.saturating_sub(1)) as f32) / n as f32).max(1.5);
        let step = if n > 1 {
            (w - bar_w) / (n - 1) as f32
        } else {
            0.0
        };
        let corner = (bar_w / 2.0).min(2.0);
        let accent = c().accent;
        for (i, amp) in self.bars.iter().enumerate() {
            let vi = if self.rtl { n - 1 - i } else { i };
            let x = vi as f32 * step;
            let bh = (amp.clamp(0.0, 1.0) * h).max(3.0);
            let y = (h - bh) / 2.0;
            let bar_frac = (i as f32 + 0.5) / n as f32;
            let alpha = if self.progress > 0.0 && bar_frac <= self.progress {
                0.88
            } else {
                0.28
            };
            let rect = Path::rounded_rectangle(
                iced::Point::new(x, y),
                iced::Size::new(bar_w, bh),
                corner.into(),
            );
            frame.fill(&rect, faded(accent, alpha));
        }
        if self.progress > 0.0 {
            let vx = if self.rtl {
                1.0 - self.progress
            } else {
                self.progress
            };
            let px = (vx * w).clamp(1.0, (w - 1.0).max(1.0));
            let head = Path::rounded_rectangle(
                iced::Point::new(px - 1.0, 1.0),
                iced::Size::new(2.0, (h - 2.0).max(2.0)),
                1.0.into(),
            );
            frame.fill(&head, accent);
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
        row![
            icon(glyph, 12.0).color(Color::WHITE),
            text::text(mono(10.5, Weight::Semibold), words.to_string()).color(Color::WHITE),
        ]
        .spacing(5)
        .align_y(Center),
    )
    .height(22)
    .padding([0.0, 8.0])
    .center_y(22)
    .style(|_| container::Style {
        background: Some(fixed::GLASS.into()),
        border: Border::default().rounded(11),
        ..container::Style::default()
    })
    .into()
}

/// A thumbnail's action (`.acts2 span`): 30 px, `widget` fill; the primary one in the accent.
pub fn action<'a, M: Clone + 'a>(glyph: char, primary: bool, on_press: M) -> Element<'a, M> {
    let face = container(
        iced::widget::text(glyph)
            .font(FONT)
            .size(size::ICON_SMALL + 2.0),
    )
    .center(Fill);
    focus::press(
        button(face)
            .width(30)
            .height(30)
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
                        border: Border::default().rounded(radius::TRACK),
                        ..button::Style::default()
                    }
                } else {
                    quiet_style(false, false, radius::TRACK, c().text_sub, status)
                }
            }),
        radius::TRACK,
        Some(on_press),
    )
    .into()
}

/// The actions in a row (in the reading direction), 6 px apart.
pub fn actions<'a, M: 'a>(items: Vec<Element<'a, M>>) -> Element<'a, M> {
    dir::row(items).spacing(6).into()
}

/// The video thumbnail (`.thumb`): the picture (or a flat tile), the duration
/// chip at the start of the foot, `actions` at the end of the top (on hover),
/// and the timer line along the foot (`left`: 0..1 of it).
/// Header strip of a draggable result widget: grip, label, quiet close button.
pub fn result_header<'a, M: Clone + 'a>(
    grip_el: Element<'a, M>,
    close_btn: Element<'a, M>,
) -> Element<'a, M> {
    dir::row(vec![grip_el, Space::new().width(Fill).into(), close_btn])
        .spacing(4)
        .align_y(Center)
        .into()
}

/// Centred translucent Play circle drawn over a video poster.
pub fn play_circle<'a, M: Clone + 'a>(on_press: M) -> Element<'a, M> {
    let face = container(icon(Icon::Play, 18.0).color(Color::WHITE)).center(Fill);
    focus::press(
        button(face)
            .width(40)
            .height(40)
            .padding(0)
            .style(|_, status| button::Style {
                background: Some(
                    fixed::GLASS
                        .scale_alpha(if hot(status) { 0.95 } else { 0.78 })
                        .into(),
                ),
                text_color: Color::WHITE,
                border: Border::default().rounded(20),
                ..button::Style::default()
            }),
        20.0,
        Some(on_press),
    )
    .into()
}

/// Clickable status link at the foot of a result widget (Saved to folder, or Save).
pub fn result_link<'a, M: Clone + 'a>(label: String, on_press: M) -> Element<'a, M> {
    let shown = text::cut(&label, 11.0, text::font(Role::NOTE), 170.0);
    let face = row![
        iced::widget::text('\u{e246}')
            .font(FONT)
            .size(12.0)
            .color(c().accent),
        text::text(Role::NOTE, shown)
            .color(c().accent)
            .wrapping(iced::widget::text::Wrapping::None),
    ]
    .spacing(5)
    .align_y(Center);
    focus::press(
        button(face).padding([2.0, 4.0]).style(|_, status| {
            let mut st = quiet_style(false, false, 6.0, c().accent, status);
            st.text_color = c().accent;
            st
        }),
        6.0,
        Some(on_press),
    )
    .into()
}

/// The "Not saved · Save" button at the foot of a result widget (outlined, so it reads as a button).
pub fn result_button<'a, M: Clone + 'a>(label: String, on_press: M) -> Element<'a, M> {
    let shown = text::cut(&label, 11.0, text::font(Role::NOTE), 170.0);
    focus::press(
        button(
            text::text(Role::NOTE, shown)
                .color(c().accent)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .padding([3.0, 10.0])
        .style(|_, status| quiet_style(true, false, radius::FULL, c().accent, status)),
        radius::FULL,
        Some(on_press),
    )
    .into()
}

/// Thin 3 px auto-dismiss timer line (0..1 left).
pub fn timer_line<'a, M: 'a>(left: f32) -> Element<'a, M> {
    let rest = fixed::GLASS_LINE;
    container(
        container(Space::new())
            .width(Length::FillPortion(
                (left.clamp(0.0, 1.0) * 1000.0) as u16 + 1,
            ))
            .height(3)
            .style(|_| container::Style::default().background(c().accent)),
    )
    .width(Fill)
    .height(3)
    .style(move |_| container::Style::default().background(rest))
    .into()
}

/// Style E video result widget: recessed tray holding header grip, poster (with Play circle &
/// duration chip), always-visible raised action segment, and clickable save-location footer.
pub fn video_result<'a, M: 'a>(
    corners: f32,
    header: Element<'a, M>,
    poster_area: Element<'a, M>,
    action_bar: Element<'a, M>,
    footer: Element<'a, M>,
    left: f32,
) -> Element<'a, M> {
    let actions_seg = segment_card(radius::TRACK, action_bar)
        .padding([3.0, 6.0])
        .width(Fill);
    let body = column![header, poster_area, actions_seg, footer, timer_line(left),].spacing(4);
    tray(false, corners, Join::None, body)
        .padding([widget_e::TRAY_PAD_Y, widget_e::TRAY_PAD_X])
        .width(Fill)
        .height(Fill)
        .into()
}

/// Poster surface inside video_result: fills the widget's full inner width with the cover-cropped
/// image (or flat tile), centred Play overlay, and duration chip.
pub fn poster<'a, M: 'a>(
    image_handle: Option<&image::Handle>,
    size: iced::Size,
    play_btn: Element<'a, M>,
    chip: Element<'a, M>,
) -> Element<'a, M> {
    let picture: Element<'a, M> = match image_handle {
        Some(handle) => image(handle.clone())
            .width(Fill)
            .height(Fill)
            .content_fit(ContentFit::Cover)
            .border_radius(radius::TRACK)
            .into(),
        None => container(Space::new())
            .width(Fill)
            .height(Fill)
            .style(move |_| container::Style {
                background: Some(c().track.into()),
                border: Border::default().rounded(radius::TRACK),
                ..container::Style::default()
            })
            .into(),
    };
    let mid = container(play_btn).center(Fill);
    let foot = container(chip)
        .padding(6.0)
        .align_bottom(Fill)
        .align_left(Fill);
    segment_card(radius::TRACK, stack![picture, mid, foot])
        .width(Fill)
        .height(size.height)
        .clip(true)
        .into()
}

/// Style E audio result chip: recessed tray holding header grip, raised inline player segment
/// (Play/Pause + waveform + time), and footer with save link + actions.
pub fn audio_result<'a, M: 'a>(
    corners: f32,
    header: Element<'a, M>,
    player: Element<'a, M>,
    footer: Element<'a, M>,
    left: f32,
) -> Element<'a, M> {
    let player_seg = segment_card(radius::TRACK, player)
        .padding([4.0, 8.0])
        .width(Fill);
    let body = column![header, player_seg, footer, timer_line(left)].spacing(4);
    tray(false, corners, Join::None, body)
        .padding([widget_e::TRAY_PAD_Y, widget_e::TRAY_PAD_X])
        .width(Fill)
        .height(Fill)
        .into()
}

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
            .width(3)
            .height(h)
            .style(move |_| container::Style {
                background: Some(fill.into()),
                border: Border::default().rounded(2),
                ..container::Style::default()
            })
            .into()
    });
    container(row(bars).spacing(2).align_y(Center))
        .center_y(16)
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
        button(container(icon(glyph, size::ICON_SMALL).color(ink)).center(Fill))
            .width(SIDE)
            .height(SIDE)
            .padding(0)
            .style(move |_, status| {
                let mut st = quiet_style(false, false, radius::FULL, ink, status);
                if muted {
                    st.text_color = fixed::DANGER;
                }
                st
            }),
        radius::FULL,
        Some(on_toggle),
    );
    let pick_face = row![
        mini_meter(level, !muted),
        icon(Icon::ChevronDown, size::ICON_SMALL - 2.0).color(c().text_sub),
    ]
    .spacing(4)
    .align_y(Center);
    let pick = focus::press(
        button(container(pick_face).center_y(Fill))
            .height(SIDE)
            .padding([0.0, 6.0])
            .style(move |_, status| quiet_style(false, open, radius::FULL, c().text_sub, status)),
        radius::FULL,
        Some(on_menu),
    );
    dir::row(vec![toggle.into(), pick.into()])
        .spacing(1)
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
    .spacing(5)
    .align_y(Center);
    focus::press(
        button(container(face).center_y(Fill))
            .height(SIDE)
            .padding([0.0, 8.0])
            .style(move |_, status| quiet_style(on, false, radius::FULL, ink, status)),
        radius::FULL,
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
            text::text(mono(11.0, Weight::Semibold), zones.to_string())
                .color(c().accent)
                .into(),
        );
    }
    let face = dir::row(parts_row).spacing(4).align_y(Center);
    focus::press(
        button(container(face).center_y(Fill))
            .height(SIDE)
            .padding([0.0, 8.0])
            .style(move |_, status| quiet_style(active, false, radius::FULL, c().text_sub, status)),
        radius::FULL,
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
    let part = |s: String| {
        text::text(mono(11.0, Weight::Medium), s)
            .color(c().text_sub)
            .wrapping(iced::widget::text::Wrapping::None)
    };
    let sep = container(Space::new())
        .width(3)
        .height(3)
        .style(|_| container::Style {
            background: Some(c().text_muted.into()),
            border: Border::default().rounded(2),
            ..container::Style::default()
        });
    let face = row![
        part(format!("{width}×{height}")),
        sep,
        part(fps),
        icon(Icon::ChevronDown, size::ICON_SMALL - 2.0).color(c().text_sub),
    ]
    .spacing(6)
    .align_y(Center);
    focus::press(
        button(container(face).center_y(Fill))
            .height(SIDE)
            .padding([0.0, 8.0])
            .style(move |_, status| quiet_style(false, open, radius::FULL, c().text_sub, status)),
        radius::FULL,
        Some(msg),
    )
    .into()
}

/// Inline audio player row inside audio_result (Play/Pause button, waveform, time readout).
pub fn audio_player<'a, M: 'a>(
    play_btn: Element<'a, M>,
    wave_el: Element<'a, M>,
    time_el: Element<'a, M>,
) -> Element<'a, M> {
    dir::row(vec![play_btn, wave_el, time_el])
        .spacing(8)
        .align_y(Center)
        .into()
}

/// Footer row of a result widget: save link on the start side, optional actions on the end side.
pub fn result_footer<'a, M: 'a>(
    link: Element<'a, M>,
    end: Option<Element<'a, M>>,
) -> Element<'a, M> {
    let mut items = vec![link, Space::new().width(Fill).into()];
    if let Some(e) = end {
        items.push(e);
    }
    dir::row(items).spacing(6).align_y(Center).into()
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
    let body = column![header, media, controls, info, actions].spacing(16);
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
            .size(20.0)
            .font(text::font(Role::PREVIEW_MAX_TITLE))
            .color(fixed::TRIM_TEXT),
        iced::widget::text(subtitle)
            .size(12.5)
            .font(text::font(Role::ROW_DESC))
            .color(fixed::TRIM_SUB),
    ]
    .spacing(3)
    .width(Fill)
    .align_x(dir::start());

    let esc_chip = container(
        iced::widget::text("Esc")
            .size(10.5)
            .font(text::MONO)
            .color(fixed::TRIM_TEXT),
    )
    .padding([3, 7])
    .style(|_| container::Style {
        background: Some(fixed::TRIM_FIELD_BG.into()),
        border: Border::default()
            .rounded(radius::KEYCAP)
            .width(1)
            .color(fixed::PREVIEW_WHITE_20),
        ..container::Style::default()
    });

    let close_btn = focus::press(
        button(container(icon(Icon::Close, 16.0).color(fixed::TRIM_TEXT)).center(Fill))
            .width(34)
            .height(34)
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
                        .rounded(17.0)
                        .width(1)
                        .color(fixed::TRIM_RING),
                    ..button::Style::default()
                }
            }),
        17.0,
        Some(on_close),
    );

    // Title bars are never mirrored: close stays on the right.
    row![
        title_col,
        row![esc_chip, close_btn].spacing(10).align_y(Center),
    ]
    .spacing(12)
    .align_y(iced::Alignment::Start)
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
            border: Border::default().rounded(14.0),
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
                    border: Border::default().rounded(14.0),
                    ..container::Style::default()
                })
                .into()
        }
    };

    let content: Element<'a, M> = if !playing {
        let alpha = if locked { 0.4 } else { 1.0 };
        let big_play = focus::press(
            button(
                container(icon(Icon::Play, 28.0).color(Color::WHITE.scale_alpha(alpha)))
                    .center(Fill),
            )
            .width(64)
            .height(64)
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
                    border: Border::default().rounded(32.0),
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
        .height(340)
        .clip(true)
        .style(|_| container::Style {
            border: Border::default().rounded(14.0),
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
        button(container(icon(glyph, 20.0).color(fixed::TRIM_PLAY_INK)).center(Fill))
            .width(44)
            .height(44)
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
                    border: Border::default().rounded(22.0),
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
            .size(12.5)
            .font(iced::Font {
                weight: Weight::Semibold,
                ..text::MONO
            })
            .color(fixed::TRIM_TEXT),
        iced::widget::text(format!(" / {total}"))
            .size(12.5)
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
    dir::row(items).spacing(14).align_y(Center).into()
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
                        fixed::TRIM_WAVE_OFF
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
    focused_start: bool,
    locked: bool,
    keeping_prefix: &'a str,
    keeping_val: String,
    keeping_of: &'a str,
    total_val: String,
    on_focus_start: M,
    on_focus_end: M,
) -> Element<'a, M> {
    let field_pill = |label: &'a str, val: String, active: bool, msg: M| -> Element<'a, M> {
        let inner = dir::row(vec![
            iced::widget::text(label)
                .size(12.0)
                .font(text::font(Role::ROW_DESC))
                .color(fixed::TRIM_SUB)
                .into(),
            iced::widget::text(val)
                .size(12.5)
                .font(iced::Font {
                    weight: Weight::Semibold,
                    ..text::MONO
                })
                .color(fixed::TRIM_TEXT)
                .into(),
        ])
        .spacing(8)
        .align_y(Center);
        focus::press(
            button(inner)
                .height(32)
                .padding([0, 12])
                .style(move |_, status| {
                    let hot = !locked
                        && matches!(status, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: Some(
                            if hot {
                                fixed::TRIM_LINE
                            } else {
                                fixed::TRIM_FIELD_BG
                            }
                            .into(),
                        ),
                        text_color: fixed::TRIM_TEXT,
                        border: Border::default()
                            .rounded(10.0)
                            .width(if active && !locked { 1.0 } else { 0.0 })
                            .color(fixed::TRIM_ACCENT),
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
            .size(12.5)
            .font(text::font(Role::ROW_DESC))
            .color(fixed::TRIM_SUB)
            .into(),
        iced::widget::text(keeping_val)
            .size(12.5)
            .font(iced::Font {
                weight: Weight::Semibold,
                ..text::MONO
            })
            .color(fixed::TRIM_TEXT)
            .into(),
        iced::widget::text(keeping_of)
            .size(12.5)
            .font(text::font(Role::ROW_DESC))
            .color(fixed::TRIM_SUB)
            .into(),
        iced::widget::text(total_val)
            .size(12.5)
            .font(text::MONO)
            .color(fixed::TRIM_SUB)
            .into(),
    ])
    .spacing(5)
    .align_y(Center);

    dir::row(vec![
        field_pill(start_label, start_val, focused_start, on_focus_start),
        field_pill(end_label, end_val, !focused_start, on_focus_end),
        Space::new().width(Fill).into(),
        keep.into(),
    ])
    .spacing(12)
    .align_y(Center)
    .into()
}

/// Action row: Cancel | Save as copy | Save trimmed.
pub fn trim_actions<'a, M: Clone + 'a>(
    cancel_label: &'a str,
    copy_label: &'a str,
    save_label: &'a str,
    on_cancel: M,
    on_copy: M,
    on_save: M,
) -> Element<'a, M> {
    let cancel = focus::press(
        button(
            container(
                iced::widget::text(cancel_label)
                    .size(13.0)
                    .font(text::font(Role::ROW_TITLE))
                    .color(fixed::TRIM_SUB),
            )
            .center_y(Fill),
        )
        .height(40)
        .padding([0, 18])
        .style(|_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(
                    if hot {
                        fixed::TRIM_FIELD_BG
                    } else {
                        Color::TRANSPARENT
                    }
                    .into(),
                ),
                text_color: fixed::TRIM_SUB,
                border: Border::default().rounded(12.0),
                ..button::Style::default()
            }
        }),
        12.0,
        Some(on_cancel),
    );

    let copy = focus::press(
        button(
            container(
                dir::row(vec![
                    iced::widget::text('\u{e0a2}')
                        .font(FONT)
                        .size(16.0)
                        .color(fixed::TRIM_TEXT)
                        .into(),
                    iced::widget::text(copy_label)
                        .size(13.0)
                        .font(text::font(Role::CHOICE_TITLE))
                        .color(fixed::TRIM_TEXT)
                        .into(),
                ])
                .spacing(8)
                .align_y(Center),
            )
            .center_y(Fill),
        )
        .height(40)
        .padding([0, 18])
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
                border: Border::default().rounded(12.0),
                ..button::Style::default()
            }
        }),
        12.0,
        Some(on_copy),
    );

    let save = focus::press(
        button(
            container(
                dir::row(vec![
                    icon(Icon::Check, 16.0)
                        .color(fixed::TRIM_ACCENT_TEXT)
                        .into(),
                    iced::widget::text(save_label)
                        .size(13.0)
                        .font(text::font(Role::CHOICE_TITLE))
                        .color(fixed::TRIM_ACCENT_TEXT)
                        .into(),
                ])
                .spacing(8)
                .align_y(Center),
            )
            .center_y(Fill),
        )
        .height(40)
        .padding([0, 18])
        .style(|_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(
                    fixed::TRIM_ACCENT
                        .scale_alpha(if hot { 0.9 } else { 1.0 })
                        .into(),
                ),
                text_color: fixed::TRIM_ACCENT_TEXT,
                border: Border::default().rounded(12.0),
                ..button::Style::default()
            }
        }),
        12.0,
        Some(on_save),
    );

    dir::row(vec![
        Space::new().width(Fill).into(),
        cancel.into(),
        copy.into(),
        save.into(),
    ])
    .spacing(10)
    .align_y(Center)
    .into()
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
        .width(14)
        .height(14)
        .into();
    let top = dir::row(vec![
        spinner,
        iced::widget::text(label)
            .size(12.5)
            .font(text::font(Role::ROW_DESC))
            .color(fixed::TRIM_TEXT)
            .into(),
        Space::new().width(Fill).into(),
        iced::widget::text(format!("{pct}%"))
            .size(12.0)
            .font(iced::Font {
                weight: Weight::Semibold,
                ..text::MONO
            })
            .color(fixed::TRIM_SUB)
            .into(),
    ])
    .spacing(9)
    .align_y(Center);

    let bar: Element<'a, M> = iced::widget::canvas(TrimProgressBar {
        progress: progress.clamp(0.0, 1.0),
        rtl: dir::rtl(),
    })
    .width(Fill)
    .height(6)
    .into();

    let prog_col = column![top, bar].spacing(7).width(Fill);

    let stop = focus::press(
        button(
            container(
                iced::widget::text(stop_label)
                    .size(13.0)
                    .font(text::font(Role::ROW_TITLE))
                    .color(fixed::TRIM_SUB),
            )
            .center_y(Fill),
        )
        .height(40)
        .padding([0, 18])
        .style(|_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(
                    if hot {
                        fixed::TRIM_FIELD_BG
                    } else {
                        Color::TRANSPARENT
                    }
                    .into(),
                ),
                text_color: fixed::TRIM_SUB,
                border: Border::default().rounded(12.0),
                ..button::Style::default()
            }
        }),
        12.0,
        Some(on_stop),
    );

    dir::row(vec![prog_col.into(), stop.into()])
        .spacing(10)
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
mod tests {
    use super::widget_scale;

    #[test]
    fn u04_5_widget_scale_grows_with_monitor_size_and_dpi() {
        assert_eq!(widget_scale((1366, 768), 1.0), 1.0, "small laptop stays 1x");
        assert_eq!(widget_scale((1920, 1080), 1.0), 1.0, "1080p 1x is 1x");
        let qhd = widget_scale((2560, 1440), 1.0);
        let uhd_150 = widget_scale((3840, 2160), 1.5);
        let uhd_200 = widget_scale((3840, 2160), 2.0);
        let uhd_100 = widget_scale((3840, 2160), 1.0);
        assert!(qhd > 1.0, "1440p must scale up: {qhd}");
        assert!(uhd_150 > qhd, "4K@150% ({uhd_150}) > 1440p@100% ({qhd})");
        assert!(uhd_200 > 1.0, "4K@200% must scale up: {uhd_200}");
        assert_eq!(uhd_100, 1.5, "clamped at 1.5x");
        assert!(
            widget_scale((1920, 1080), 1.5) > widget_scale((1920, 1080), 1.0),
            "higher DPI scales up"
        );
    }
}
