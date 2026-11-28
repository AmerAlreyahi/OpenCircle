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
use super::surface::{Join, segment_card, segment_edge, segment_row_pad, tray};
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
            .style(move |_, status| button::Style {
                background: (open || hot(status)).then(|| c().hover.into()),
                text_color: c().text,
                border: Border::default().rounded(radius::TRACK),
                ..button::Style::default()
            }),
        radius::TRACK,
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

/// A waveform (`.wave`): heights 0..1 of 28 px; the first `played` bars full, the rest faint.
pub fn wave<'a, M: 'a>(heights: &[f32], played: usize) -> Element<'a, M> {
    let bars = heights.iter().enumerate().map(|(i, h)| {
        let alpha = if i < played { 0.85 } else { 0.28 };
        container(Space::new())
            .width(3)
            .height((h.clamp(0.0, 1.0) * 28.0).max(3.0))
            .style(move |_| container::Style {
                background: Some(faded(c().accent, alpha).into()),
                border: Border::default().rounded(2),
                ..container::Style::default()
            })
            .into()
    });
    container(row(bars).spacing(2).align_y(Center))
        .width(Fill)
        .center_y(28)
        .clip(true)
        .into()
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
                let (fill, ink) = match (primary, hot(status)) {
                    (true, _) => (c().accent, Color::WHITE),
                    (false, true) => (c().elevated_hover, c().text),
                    (false, false) => (c().widget, c().text),
                };
                button::Style {
                    background: Some(fill.into()),
                    text_color: ink,
                    border: Border::default()
                        .rounded(radius::TRACK)
                        .width(1)
                        .color(segment_edge()),
                    ..button::Style::default()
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
    let shown = text::cut(&label, 11.0, text::font(Role::NOTE), 185.0);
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
        button(face)
            .padding([2.0, 4.0])
            .style(|_, status| button::Style {
                background: hot(status).then(|| c().hover.into()),
                text_color: c().accent,
                border: Border::default().rounded(6),
                ..button::Style::default()
            }),
        6.0,
        Some(on_press),
    )
    .into()
}

/// The "Not saved · Save" button at the foot of a result widget (outlined, so it reads as a button).
pub fn result_button<'a, M: Clone + 'a>(label: String, on_press: M) -> Element<'a, M> {
    let shown = text::cut(&label, 11.0, text::font(Role::NOTE), 185.0);
    focus::press(
        button(
            text::text(Role::NOTE, shown)
                .color(c().accent)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .padding([3.0, 10.0])
        .style(|_, status| button::Style {
            background: Some(
                if hot(status) {
                    c().hover
                } else {
                    c().accent_soft
                }
                .into(),
            ),
            text_color: c().accent,
            border: Border::default().rounded(radius::FULL),
            ..button::Style::default()
        }),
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

/// Poster surface inside video_result: image (or flat tile), centred Play overlay, duration chip.
pub fn poster<'a, M: 'a>(
    image_handle: Option<&image::Handle>,
    size: iced::Size,
    play_btn: Element<'a, M>,
    chip: Element<'a, M>,
) -> Element<'a, M> {
    // the picture is already cropped to `size`: drawn at exactly it (a Cover image can spill)
    let picture: Element<'a, M> = match image_handle {
        Some(handle) => image(handle.clone())
            .width(size.width)
            .height(size.height)
            .content_fit(ContentFit::Fill)
            .border_radius(radius::TRACK)
            .into(),
        None => container(Space::new())
            .width(size.width)
            .height(size.height)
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
        .width(size.width)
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
            .style(move |_, status| button::Style {
                background: hot(status).then(|| c().hover.into()),
                text_color: ink,
                border: Border::default().rounded(radius::TRACK),
                ..button::Style::default()
            }),
        radius::TRACK,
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
            .style(move |_, status| button::Style {
                background: (open || hot(status)).then(|| c().hover.into()),
                text_color: c().text,
                border: Border::default().rounded(radius::TRACK),
                ..button::Style::default()
            }),
        radius::TRACK,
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
    let face = row![
        icon(Icon::Waveform, size::ICON_SMALL).color(ink),
        mini_meter(level, on),
    ]
    .spacing(5)
    .align_y(Center);
    focus::press(
        button(container(face).center_y(Fill))
            .height(SIDE)
            .padding([0.0, 8.0])
            .style(move |_, status| button::Style {
                background: if on {
                    Some(
                        if hot(status) {
                            c().hover
                        } else {
                            c().accent_soft
                        }
                        .into(),
                    )
                } else {
                    hot(status).then(|| c().hover.into())
                },
                text_color: ink,
                border: Border::default().rounded(radius::TRACK),
                ..button::Style::default()
            }),
        radius::TRACK,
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
            .style(move |_, status| button::Style {
                background: if active {
                    Some(
                        if hot(status) {
                            c().hover
                        } else {
                            c().accent_soft
                        }
                        .into(),
                    )
                } else {
                    hot(status).then(|| c().hover.into())
                },
                text_color: ink,
                border: Border::default().rounded(radius::TRACK),
                ..button::Style::default()
            }),
        radius::TRACK,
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
            .style(move |_, status| button::Style {
                background: (open || hot(status)).then(|| c().hover.into()),
                text_color: c().text_sub,
                border: Border::default().rounded(radius::TRACK),
                ..button::Style::default()
            }),
        radius::TRACK,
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
