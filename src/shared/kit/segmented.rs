//! `.oc-track` with `.oc-pills` and the gliding thumb: one choice of a few.
//! An on/off setting is a `switch` (C7), not a segmented control.
use super::scale::{half, len};
use super::tile;
use iced::widget::{Space, button, container, row, stack, text};
use iced::{Border, Element, Fill, Size};

use super::icon::Icon;
use super::themes::c;
use super::tokens::{Role, radius, size, space};

/// A pill's width: its label (12 px / 500) and 12 px each side, at least 42 px
/// (the design's Off / On are 45 / 42 px) and 7 px a letter (the design's
/// pills, measured for Latin), never narrower than the label as drawn.
fn pill_width(label: &str) -> f32 {
    let drawn = super::text::width(
        label,
        super::text::size(Role::CONTROL),
        super::text::font(Role::CONTROL),
    );
    (len(24.0) + (len(7.0) * label.chars().count() as f32).max(drawn.ceil())).max(len(42.0))
}

/// Radius 10 track (`track`, divider edge, 3 px inside), 7.5 px pills; the
/// thumb (`elevated`) slides from `from` to `chosen` as `glide` goes 0 → 1
/// (the caller's clock: `motion::GLIDE`, standard). As wide as a settings
/// row's control column (`size::CONTROL_COLUMN`): the room left over is
/// shared out equally between the pills.
pub fn segmented<'a, Message: Clone + 'a, T: Copy + PartialEq + 'a>(
    options: &[(T, &'a str)],
    chosen: T,
    from: T,
    glide: f32,
    on: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message> {
    let mut widths: Vec<f32> = options.iter().map(|&(_, l)| pill_width(l)).collect();
    let n = widths.len().max(1) as f32;
    let room = len(size::CONTROL_COLUMN)
        - 2.0 * len(space::TRACK_PAD)
        - len(space::TRACK_GAP) * (n - 1.0)
        - widths.iter().sum::<f32>();
    for w in &mut widths {
        *w += (room / n).max(0.0);
    }
    track(
        options,
        &widths,
        Role::CONTROL,
        chosen,
        from,
        glide,
        &[],
        on,
    )
}

/// `segmented` only as wide as its labels (a toolbar, the installer).
pub fn inline<'a, Message: Clone + 'a, T: Copy + PartialEq + 'a>(
    options: &[(T, &'a str)],
    chosen: T,
    from: T,
    glide: f32,
    on: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message> {
    let widths: Vec<f32> = options.iter().map(|&(_, l)| pill_width(l)).collect();
    track(
        options,
        &widths,
        Role::CONTROL,
        chosen,
        from,
        glide,
        &[],
        on,
    )
}

/// `inline` whose pills each lead with an icon and end with their key as a keycap, also in
/// a tooltip (`marks[i]` = (icon, key) for `options[i]`, "Video · V"): a switch driven by
/// the keyboard too (the capture widget's Picture | Video | Audio).
pub fn inline_keyed<'a, Message: Clone + 'a, T: Copy + PartialEq + 'a>(
    options: &[(T, &'a str)],
    marks: &[(Icon, &'a str)],
    chosen: T,
    on: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message> {
    let widths = keyed_widths(options);
    track(
        options,
        &widths,
        Role::CONTROL,
        chosen,
        chosen,
        1.0,
        marks,
        on,
    )
}

fn keyed_widths<T>(options: &[(T, &str)]) -> Vec<f32> {
    (options.iter())
        .map(|&(_, l)| pill_width(l) + len(MARK) + 2.0 * len(MARK_GAP) + len(KEY))
        .collect()
}

/// The whole width of `inline_keyed`'s track (a widget that holds it needs it up front).
pub fn keyed_width<T>(options: &[(T, &str)]) -> f32 {
    let n = options.len() as f32;
    keyed_widths(options).iter().sum::<f32>()
        + len(space::TRACK_GAP) * (n - 1.0).max(0.0)
        + 2.0 * (len(space::TRACK_PAD) + 1.0)
}

/// The full-width track (onboarding's steps, `oc-track w-full` with `flex-1`
/// pills, 11 px): `width` across, the pills sharing it equally.
pub fn spread<'a, Message: Clone + 'a, T: Copy + PartialEq + 'a>(
    width: f32,
    options: &[(T, &'a str)],
    chosen: T,
    from: T,
    glide: f32,
    on: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message> {
    let labels: Vec<&str> = options.iter().map(|&(_, l)| l).collect();
    let (widths, _) = spread_layout(width, &labels);
    track(options, &widths, Role::STEP, chosen, from, glide, &[], on)
}

/// `spread`'s pill widths for `labels` in a track `width` across, and whether each label
/// fits its pill on one line: each pill is as wide as its label (and `SPREAD_PAD` each
/// side) and the spare room is shared equally, so a long label never wraps (a tab as wide
/// as the others' share broke "4. ربط الذكاء الاصطناعي" onto two lines). Too little room:
/// every pill shrinks alike (`false`) and the text is cut rather than wrapped.
pub fn spread_layout(width: f32, labels: &[&str]) -> (Vec<f32>, bool) {
    let n = labels.len().max(1) as f32;
    let inner = width - 2.0 * (len(space::TRACK_PAD) + 1.0) - len(space::TRACK_GAP) * (n - 1.0);
    let role = Role::STEP;
    let need: Vec<f32> = labels
        .iter()
        .map(|l| {
            let drawn = super::text::width(l, super::text::size(role), super::text::font(role));
            drawn.ceil() + 2.0 * len(SPREAD_PAD)
        })
        .collect();
    let spare = inner - need.iter().sum::<f32>();
    match spare >= 0.0 {
        true => (need.iter().map(|w| w + spare / n).collect(), true),
        false => (
            need.iter().map(|w| w * inner / (inner - spare)).collect(),
            false,
        ),
    }
}

/// A `spread` pill's room on each side of its label.
const SPREAD_PAD: f32 = 6.0;

/// A pill's height: 12 px x 1.25 and 6 px above and below.
const PILL: f32 = 27.0;
/// A keyed pill's leading icon and its gap to the label.
const MARK: f32 = 15.0;
const MARK_GAP: f32 = 6.0;
/// A keyed pill's keycap (one letter).
const KEY: f32 = 18.0;
/// The whole track's height: a setting row's single button is this tall too.
pub const TRACK_H: f32 = PILL + 2.0 * space::TRACK_PAD;

#[allow(clippy::too_many_arguments)] // one private builder for the four track shapes
fn track<'a, Message: Clone + 'a, T: Copy + PartialEq + 'a>(
    options: &[(T, &'a str)],
    widths: &[f32],
    role: Role,
    chosen: T,
    from: T,
    glide: f32,
    marks: &[(Icon, &'a str)],
    on: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message> {
    const GAP: f32 = space::TRACK_GAP;
    let on = std::rc::Rc::new(on);
    let values: Vec<T> = options.iter().map(|&(v, _)| v).collect();
    // right to left: the first option at the right (Off right, On left)
    let tips: Vec<Option<(Icon, &'a str)>> =
        (0..options.len()).map(|i| marks.get(i).copied()).collect();
    let tips = super::dir::order(tips);
    let options = &super::dir::order(options.to_vec())[..];
    let widths = &super::dir::order(widths.to_vec())[..];
    let at = |value: T| {
        let mut x = 0.0;
        for (&(v, _), &w) in options.iter().zip(widths) {
            if v == value {
                return (x, w);
            }
            x += w + len(GAP);
        }
        (0.0, 0.0)
    };
    let ((x0, w0), (x1, w1)) = (at(from), at(chosen));
    let glide = glide.clamp(0.0, 1.0);
    let (x, w) = (x0 + (x1 - x0) * glide, w0 + (w1 - w0) * glide);
    // the keyed track is the capture widget's (a floating bar): round ends, a pill thumb
    let (outer, inner) = match marks.is_empty() {
        true => (radius::TRACK, super::tile::inner(radius::TRACK)),
        false => (radius::FULL, radius::FULL),
    };
    // its pills fill a floating bar's button height, so the room above matches its neighbours'
    let h = match marks.is_empty() {
        true => PILL,
        false => super::tokens::size::ICON_BUTTON - 2.0 * space::TRACK_PAD,
    };
    let thumb = row![
        Space::new().width(x),
        container(Space::new().width(w).height(len(h))).style(move |_| container::Style {
            background: Some(tile::chosen().into()),
            border: Border::default()
                .rounded(half(inner))
                .width(len(1.0))
                .color(tile::chosen_edge()),
            ..container::Style::default()
        }),
    ]
    // the base layer of the stack sets its size: as wide as all the pills
    .width(widths.iter().map(|w| w + len(GAP)).sum::<f32>() - len(GAP));
    let pills = options
        .iter()
        .zip(widths)
        .zip(tips)
        .map(|((&(value, label), &w), mark)| {
            let active = value == chosen;
            let on = on.clone();
            // centred by its box, the text exactly as wide as drawn: a wider box
            // lays a right-to-left line out from its right edge (Arabic sat right
            // of the thumb on Windows), and the text's own centring shifts it too
            let drawn = super::text::width(label, super::text::size(role), super::text::font(role));
            let words = text(label)
                .size(super::text::size(role))
                .font(super::text::font(role))
                .line_height(1.25)
                .wrapping(text::Wrapping::None)
                .width(drawn.ceil());
            let face: Element<'a, Message> = match mark {
                Some((glyph, key)) => {
                    let cap = container(super::keycap::small(key)).width(len(KEY));
                    super::dir::row(vec![
                        super::icon::icon(glyph, MARK).into(),
                        words.into(),
                        cap.into(),
                    ])
                    .spacing(len(MARK_GAP))
                    .align_y(iced::Center)
                    .into()
                }
                None => words.into(),
            };
            let pill = button(container(face).center_x(Fill))
                .width(w)
                .padding([len(6.0), 0.0])
                .height(len(h))
                .on_press(on(value)) // mouse only: the track is one focus stop (`choices`)
                .style(move |_, status| {
                    let hovered =
                        matches!(status, button::Status::Hovered | button::Status::Pressed);
                    // the chosen pill's hover is the thumb's: nothing until it has arrived
                    // (two pills showed while it glided)
                    let landed = active && glide >= 1.0;
                    let fill = match active {
                        true => landed.then(tile::chosen_hover),
                        false => Some(tile::hover()),
                    };
                    let edge = Border::default().rounded(half(inner));
                    button::Style {
                        background: fill.filter(|_| hovered).map(Into::into),
                        text_color: if active || hovered {
                            c().text
                        } else {
                            c().text_sub
                        },
                        border: match hovered && landed {
                            true => edge.width(len(1.0)).color(tile::chosen_edge()),
                            false => edge,
                        },
                        ..button::Style::default()
                    }
                });
            match mark {
                Some((_, k)) => super::tooltip::hint(
                    pill,
                    label,
                    super::tooltip::Why::Keys(k),
                    iced::widget::tooltip::Position::Bottom,
                ),
                None => pill.into(),
            }
        });
    let pills = row(pills).spacing(len(GAP)).height(len(h));
    let track = container(stack![thumb, pills])
        .padding(len(space::TRACK_PAD))
        .style(move |_| container::Style {
            background: Some(c().track.into()),
            border: Border::default()
                .rounded(half(outer))
                .width(len(1.0))
                .color(super::glass::edge(c().divider)),
            ..container::Style::default()
        });
    let at = values.iter().position(|&v| v == chosen);
    choices(track, half(outer), values.len(), at, move |i| on(values[i]))
}

/// Three size presets in a small track (Snip's toolbar panels: S / M / L):
/// each a dot (4, 6, 8 px) or `letter` (10, 12.5, 15 px); `chosen` raised on
/// `elevated` (none: the size is between presets, or Auto is on); `dim`: the
/// marks faded (Auto decides; a press still picks one).
pub fn presets<'a, Message: Clone + 'a>(
    chosen: Option<usize>,
    letter: Option<&'a str>,
    dim: bool,
    on: impl Fn(usize) -> Message + 'a,
) -> Element<'a, Message> {
    const SIDE: [f32; 3] = [4.0, 6.0, 8.0];
    const PX: [f32; 3] = [10.0, 12.5, 15.0];
    const CELL: Size = Size::new(30.0, 24.0);
    let cells = (0..3).map(|i| {
        let active = chosen == Some(i);
        let ink = move |hot: bool| {
            let ink = if active || hot {
                c().text
            } else {
                c().text_sub
            };
            if dim {
                super::button::faded(ink, 0.45)
            } else {
                ink
            }
        };
        let mark: Element<'a, Message> = match letter {
            Some(l) => text(l)
                .size(PX[i])
                .font(super::text::font(Role::CONTROL))
                .into(),
            None => container(Space::new())
                .width(SIDE[i])
                .height(SIDE[i])
                .style(move |_| container::Style {
                    background: Some(ink(false).into()),
                    border: Border::default().rounded(half(radius::FULL)),
                    ..container::Style::default()
                })
                .into(),
        };
        button(container(mark).center(Fill))
            .width(CELL.width)
            .height(CELL.height)
            .padding(0.0)
            .on_press(on(i)) // mouse only: the track is one focus stop (`choices`)
            .style(move |_, status| {
                let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: match () {
                        _ if active && hot => Some(tile::chosen_hover().into()),
                        _ if active => Some(tile::chosen().into()),
                        _ if hot => Some(tile::hover().into()),
                        _ => None,
                    },
                    text_color: ink(hot),
                    border: Border::default()
                        .rounded(half(radius::PILL))
                        .width(if active { 1 } else { 0 })
                        .color(c().elevated_border),
                    ..button::Style::default()
                }
            })
            .into()
    });
    let track = container(row(cells).spacing(len(space::TRACK_GAP)))
        .padding(len(space::TRACK_PAD))
        .style(|_| container::Style {
            background: Some(c().track.into()),
            border: Border::default()
                .rounded(half(radius::TRACK))
                .width(len(1.0))
                .color(super::glass::edge(c().divider)),
            ..container::Style::default()
        });
    choices(track, half(radius::TRACK), 3, chosen, on)
}

/// A track of `n` choices as one focus stop: Enter / Space picks the next
/// (Off / On flips), the arrows step along (none past the ends); `chosen`'s
/// index, `pick` sends the choice at an index.
fn choices<'a, Message: Clone + 'a>(
    track: impl Into<Element<'a, Message>>,
    corner: f32,
    n: usize,
    chosen: Option<usize>,
    pick: impl Fn(usize) -> Message + 'a,
) -> Element<'a, Message> {
    let pick = std::rc::Rc::new(pick);
    let press = (n > 0).then(|| pick(chosen.map_or(0, |i| (i + 1) % n)));
    super::focus::stop(track, corner, press)
        .steps(move |s| {
            let to = match (s, chosen) {
                (super::focus::Step::On, Some(i)) => i + 1,
                (super::focus::Step::Back, Some(i)) => i.checked_sub(1)?,
                (_, None) => 0,
            };
            (to < n).then(|| pick(to))
        })
        .into()
}

/// An on/off setting as the kit's toggle switch (`button::toggle`; owner call C7, it used to be
/// Off | On segments), at the end of its row's control column. Its accessible name is the row's
/// `name` and the state (`labels`: Off, On), "Start with Windows: On".
pub fn boolean<'a, Message: Clone + 'a>(
    name: &str,
    labels: [&str; 2],
    on: bool,
    pick: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    boolean_with(name, labels, on, Some(pick(!on)))
}

/// `boolean` that shows its state and answers no click (`None`): something else holds it.
pub fn boolean_with<'a, Message: Clone + 'a>(
    name: &str,
    labels: [&str; 2],
    on: bool,
    click: Option<Message>,
) -> Element<'a, Message> {
    let named = format!("{name}: {}", labels[usize::from(on)]);
    let switch = container(super::button::toggle(on, click))
        .width(Fill)
        .align_x(super::dir::end());
    super::tooltip::tip(switch, named, iced::widget::tooltip::Position::Bottom)
}

/// `boolean` only as wide as its labels (the installer).
pub fn inline_boolean<'a, Message: Clone + 'a>(
    labels: [&'a str; 2],
    on: bool,
    from: bool,
    glide: f32,
    pick: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    inline(
        &[(false, labels[0]), (true, labels[1])],
        on,
        from,
        glide,
        pick,
    )
}

#[cfg(test)]
mod tests {
    /// The width a pill gives its label is at least what the text widget lays
    /// out for it, so a label never wraps ("Wait for me" broke on Windows:
    /// measured kerned, drawn unkerned).
    #[test]
    fn a_label_measures_as_the_text_widget_lays_it_out() {
        use super::super::text::{font, width};
        use super::super::tokens::Role;
        use iced::advanced::text::{self, Paragraph as _};
        type P = <iced::Renderer as text::Renderer>::Paragraph;
        let _ = super::super::text::ui_font_name(); // the fonts loaded
        for label in [
            "Wait for me",
            "Run at once",
            "Snap to box",
            "AVA Wave",
            "Off",
        ] {
            let laid = P::with_text(text::Text {
                content: label,
                bounds: iced::Size::INFINITE,
                size: iced::Pixels(Role::CONTROL.size),
                line_height: text::LineHeight::Relative(1.25),
                font: font(Role::CONTROL),
                align_x: text::Alignment::Default,
                align_y: iced::alignment::Vertical::Top,
                shaping: text::Shaping::default(),
                wrapping: text::Wrapping::default(),
            })
            .min_width();
            let ours = width(label, Role::CONTROL.size, font(Role::CONTROL));
            assert!(
                ours.ceil() >= laid,
                "{label}: measured {ours}, laid out {laid}"
            );
        }
    }

    /// Every pill holds its label as drawn, Arabic too (7 px a letter was
    /// too narrow for Arabic: the labels ran into each other).
    #[test]
    fn every_pill_holds_its_label() {
        use super::super::text::{font, width};
        use super::super::tokens::Role;
        for label in [
            "Off",
            "On",
            "Keep",
            "Remove",
            "إيقاف",
            "تشغيل",
            "النظام",
            "داكن",
        ] {
            let drawn = width(label, Role::CONTROL.size, font(Role::CONTROL));
            assert!(drawn > 0.0, "{label}");
            assert!(super::pill_width(label) >= drawn + 24.0, "{label}: {drawn}");
        }
    }

    /// While the thumb glides there is one pill: the chosen (target) one paints no hover.
    #[test]
    fn f04_no_second_pill_while_the_thumb_glides() {
        let options = [(0, "Off"), (1, "On")];
        let size = iced::Size::new(400.0, 40.0);
        let shot = |glide, cursor| {
            let view = super::segmented(&options, 1, 0, glide, |_| ());
            crate::shared::kit::testing::shot::render_with(view, size, cursor, &[])
        };
        // over the chosen (second) pill
        let over = Some(iced::Point::new(
            crate::shared::kit::tokens::size::CONTROL_COLUMN * 0.75,
            15.0,
        ));
        assert!(
            shot(0.0, over) == shot(0.0, None),
            "a pill under the pointer"
        );
        assert!(shot(1.0, over) != shot(1.0, None), "landed: hover shows");
    }
}
