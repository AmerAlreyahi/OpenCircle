//! The one tile every control that can be hovered or chosen is drawn with (owner, 2026-12-22):
//! its shape follows the group around it (round ends in a floating bar; in a rectangular place
//! the group's radius less the room, [`inner`]), and one state table gives its fill, edge and
//! ink. No other file reads the state colours (a test says so).
//!
//! Keyboard focus is a soft accent fill ([`focus`]) in the control's shape, never a ring or a
//! border (owner's rule): stronger than chosen and "on", and it wins over chosen, "on" and
//! hover. A control that is "on" keeps its accent ink, so it is told from a focused one.
use iced::widget::button::{self, Status};
use iced::{Border, Color};

use super::colour::mix;
use super::scale::len;
use super::themes::{c, current};
use super::tokens::widget_e::ROOM;

/// The radius of a control `ROOM` inside a rectangular group of `outer` radius.
pub const fn inner(outer: f32) -> f32 {
    outer - ROOM
}

/// The pointer is on the control (or holds it down).
pub fn hot(status: Status) -> bool {
    matches!(status, Status::Hovered | Status::Pressed)
}

/// Held down.
pub fn pressed(status: Status) -> bool {
    status == Status::Pressed
}

/// The keyboard's fill: the accent at 30 % (a light theme's chosen takes 14 %).
pub fn focus() -> Color {
    if super::glass::on() {
        return super::glass::focus();
    }
    Color {
        a: 0.30,
        ..c().accent
    }
}

/// What the keyboard lays over a control filled with `fill` (a call to action), where the accent
/// would not show: its text colour at [`tint`]'s strength; on glass, or under white text, the
/// other way, for the text would not read (`focus::shade` draws it).
pub fn focus_over(fill: Color) -> Color {
    let ink = super::themes::on(fill);
    let (a, ink) = match ink == Color::WHITE {
        true => (0.25, Color::BLACK),
        false if super::glass::on() => (0.25, Color::WHITE),
        false => (tint().a, ink),
    };
    Color { a, ..ink }
}

/// `fill` with [`focus_over`] on it.
pub fn focus_on(fill: Color) -> Color {
    let over = focus_over(fill);
    mix(fill, Color { a: 1.0, ..over }, over.a)
}

/// A still, quiet tint (chips, tracks, badges): not a state.
pub fn veil() -> Color {
    c().hover
}

/// Under the pointer: the theme's tint twice as strong, so it shows in every theme.
pub fn hover() -> Color {
    let v = c().hover;
    Color {
        a: (v.a * 2.0).min(1.0),
        ..v
    }
}

/// A still raised surface (a card's button at rest, a slider thumb).
pub fn raised() -> Color {
    c().elevated
}

/// A raised control under the pointer.
pub fn raised_hover() -> Color {
    c().elevated_hover
}

/// "On": the accent's soft tint.
pub fn tint() -> Color {
    c().accent_soft
}

/// "On", under the pointer.
pub fn tint_hover() -> Color {
    let v = c().accent_soft;
    Color {
        a: (v.a * 1.6).min(1.0),
        ..v
    }
}

/// The chosen one's fill. A light theme's raised tone is the group's own white, so there it
/// takes a little of the accent.
pub fn chosen() -> Color {
    match current().light {
        true => mix(c().widget, c().accent, 0.14),
        false => c().elevated,
    }
}

/// The chosen one under the pointer: never equal to the resting one, nor to plain hover.
pub fn chosen_hover() -> Color {
    match current().light {
        true => mix(c().widget, c().accent, 0.22),
        false => c().elevated_hover,
    }
}

/// The chosen one's thin soft outline.
pub fn chosen_edge() -> Color {
    match current().light {
        true => Color {
            a: 0.28,
            ..c().accent
        },
        false => c().elevated_hi,
    }
}

/// What a control is, besides hover and press.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct State {
    /// The one chosen of its group (a tool, a tab, a colour).
    pub chosen: bool,
    /// Switched on (Live, pinned, muted): the accent's tint.
    pub on: bool,
    /// Its menu or panel is open.
    pub open: bool,
    /// Tab put the keyboard on it.
    pub focused: bool,
    /// It can't be pressed: dimmed, no hover. (Not read from the status: a button not yet
    /// redrawn reports itself disabled.)
    pub off: bool,
}

/// The state table for a control that rests bare on its group. `ink` is its resting ink;
/// off it is dimmed (the chosen one keeps its fill).
pub fn plain(state: State, radius: f32, ink: Color, status: Status) -> button::Style {
    let hot = !state.off && hot(status);
    let fill = match () {
        _ if state.focused && !state.off => Some(focus()),
        _ if state.on => Some(if hot { tint_hover() } else { tint() }),
        _ if state.chosen => Some(if hot { chosen_hover() } else { chosen() }),
        _ if hot || state.open => Some(hover()),
        _ => None,
    };
    let text_color = match () {
        _ if state.off => Color {
            a: ink.a * 0.38,
            ..ink
        },
        _ if state.on => c().accent,
        _ if state.chosen || state.open || state.focused || hot => c().text,
        _ => ink,
    };
    let (width, edge) = match () {
        _ if !state.off && pressed(status) => (2.0, c().widget),
        _ if state.chosen && !state.on => (len(1.0), chosen_edge()),
        // always an edge, if a clear one: every state draws the same quads, so choosing
        // another repaints only the two tiles
        _ => (len(1.0), Color::TRANSPARENT),
    };
    button::Style {
        background: fill.map(Into::into),
        text_color,
        border: Border::default().rounded(radius).width(width).color(edge),
        ..button::Style::default()
    }
}

/// A slice around the touch button (`kit::slices`): its fill and ink. Held down it takes the
/// accent; the keyboard's and the pointer's tints lie over the widget colour.
pub fn slice(down: bool, focused: bool, over: bool) -> (Color, Color) {
    let lay = |t: Color| mix(c().widget, Color { a: 1.0, ..t }, t.a);
    if down {
        let fill = c().accent;
        return (fill, super::themes::on(fill));
    }
    let fill = match (focused, over) {
        (true, _) => lay(focus()),
        (false, true) => lay(hover()),
        _ => c().widget,
    };
    (fill, c().text)
}

/// A solid disc floating over other apps (the touch button): the widget colour, with the
/// state's tint laid over it (nothing of the screen may show through). The same circle at
/// rest, under the pointer and held down: only the fill and the edge change.
pub fn disc(status: Status, radius: f32) -> iced::widget::container::Style {
    let over = |t: Color| mix(c().widget, Color { a: 1.0, ..t }, t.a);
    let (fill, edge) = match status {
        Status::Pressed => (over(tint()), chosen_edge()),
        Status::Hovered => (over(hover()), c().rim),
        _ => (c().widget, c().rim),
    };
    iced::widget::container::Style {
        background: Some(fill.into()),
        border: Border::default().rounded(radius).width(1.0).color(edge),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use iced::{Element, Size};

    use super::*;
    use crate::shared::kit::icon_button::{State as Button, icon_button, pill_icon};
    use crate::shared::kit::testing::{every_language, shot};
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
    use crate::shared::kit::tokens::radius;
    use crate::shared::kit::{button, option_bar, option_list, scale, segmented, surface};

    const ZOOM: f32 = 4.0;
    const WINDOW: Size = Size::new(420.0, 90.0);

    /// Every kind of group, its end control chosen (so its shape shows); `None`: round ends,
    /// else the group's corner radius.
    fn kind(i: usize) -> Option<(&'static str, Option<f32>, Element<'static, ()>)> {
        let chosen = Button {
            active: true,
            focused: false,
        };
        let two = |one: fn(Button) -> Element<'static, ()>| {
            surface::segment_row([one(chosen), one(chosen)])
        };
        let word = "Speichern";
        Some(match i {
            0 => (
                "icon buttons",
                None,
                two(|s| icon_button(super::super::icon::Icon::Pin.glyph(), s, Some(()))),
            ),
            1 => (
                "\"on\" buttons",
                None,
                two(|s| pill_icon(super::super::icon::Icon::Eye.glyph(), s, Some(()))),
            ),
            2 => {
                let pill = || {
                    let w = crate::shared::kit::scale::len(120.0);
                    button::compact('\u{e0a2}', Some(word), w, (true, false), Some(()))
                };
                ("word pills", None, surface::segment_row([pill(), pill()]))
            }
            3 => {
                let chip = || {
                    let size = (
                        crate::shared::kit::scale::len(108.0),
                        crate::shared::kit::scale::len(34.0),
                    );
                    option_list::opener(word.to_string(), true, false, size, ())
                };
                (
                    "language chips",
                    None,
                    surface::segment_row([chip(), chip()]),
                )
            }
            4 => {
                let (cells, _) = option_bar::scope(None, false, || {
                    let cell = || option_bar::glyph_cell('\u{e0a2}', true, Some(()));
                    option_bar::group(vec![cell(), cell()], false)
                });
                ("options row", None, cells)
            }
            5 => {
                let cell = || option_bar::glyph_cell('\u{e0a2}', true, Some(()));
                (
                    "Studio bar",
                    Some(radius::CONTROL),
                    option_bar::group(vec![cell(), cell()], false),
                )
            }
            6 => {
                let swatch = || crate::shared::kit::colour::swatch_e(Color::BLACK, false, Some(()));
                (
                    "colour buttons",
                    None,
                    surface::segment_row([swatch(), swatch()]),
                )
            }
            7 => {
                let copy = || button::tool('\u{e0a2}', button::Kind::Accent, false, Some(()));
                ("copy buttons", None, surface::segment_row([copy(), copy()]))
            }
            _ => return None,
        })
    }

    /// The room round the group's left-end control, up, left and along the corner: from a point
    /// inside it, how far from its edge to the group's edge (logical px).
    fn room(view: Element<'_, ()>, corner: Option<f32>) -> [f32; 3] {
        let (w, h) = (
            (WINDOW.width * ZOOM) as usize,
            (WINDOW.height * ZOOM) as usize,
        );
        let framed: Element<'_, ()> = iced::widget::container(view).padding(10).into();
        let (_, px) = shot::redrawn(
            {
                let mut view = Some(framed);
                move |_| view.take()
            },
            WINDOW,
            ZOOM,
        );
        let at = |x: usize, y: usize| &px[(y * w + x) * 4..][..3];
        let bg = at(0, 0).to_vec();
        let near = |a: &[u8], b: &[u8]| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 5);
        let inked: Vec<(usize, usize)> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| !near(at(x, y), &bg))
            .collect();
        let x0 = inked.iter().map(|p| p.0).min().unwrap() as f32;
        let y0 = inked.iter().map(|p| p.1).min().unwrap() as f32;
        let y1 = inked.iter().map(|p| p.1).max().unwrap() as f32 + 1.0;
        let r = corner.map_or((y1 - y0) / 2.0, |r| r * ZOOM);
        let (cx, cy) = (x0 + r, y0 + r);
        // the group's own fill: just inside its edge, above the end's centre line
        let fill = {
            let p = at(cx as usize, (y0 + 1.6 * ZOOM) as usize);
            p.to_vec()
        };
        let diagonal = std::f32::consts::FRAC_1_SQRT_2;
        [(0.0, -1.0), (-1.0, 0.0), (-diagonal, -diagonal)].map(|(dx, dy)| {
            let pixel = |d: f32| at((cx + dx * d) as usize, (cy + dy * d) as usize);
            // from the outside in: the group's edge, then where its fill ends at the control
            let far = (y1 - y0) as usize;
            let outer = (0..far)
                .rev()
                .find(|&d| !near(pixel(d as f32), &bg))
                .unwrap();
            // inward: over the edge, across the fill, to the first pixels unlike it (runs of
            // 3, so an anti-aliased pixel is neither)
            let is_fill = |d: usize| near(pixel(d as f32), &fill);
            let gap = (2..outer).rev().find(|&d| (d - 2..=d).all(is_fill));
            let control = gap.and_then(|g| (2..g).rev().find(|&d| !(d - 2..=d).any(is_fill)));
            // a round-ended group's corner is the circle itself
            if corner.is_none() && (outer as f32 - r).abs() > 1.5 * ZOOM {
                return 0.0;
            }
            control.map_or(0.0, |c| (outer - c) as f32 / ZOOM)
        })
    }

    #[test]
    fn f04_every_group_has_the_same_room_on_its_sides_and_corners() {
        let mut bad = Vec::new();
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            themes::set(theme);
            bad.extend(every_language(|| {
                let mut bad = Vec::new();
                // the Widget sizes S, M, L, XL
                for size in [85, 100, 115, 130] {
                    for i in 0.. {
                        let built = scale::scoped(size, || kind(i));
                        let Some((name, corner, _)) = built else {
                            break;
                        };
                        // the Studio's bar is never scaled
                        if corner.is_some() && size != 100 {
                            continue;
                        }
                        let view = scale::scoped(size, || kind(i).unwrap().2);
                        let view = match size {
                            100 => view,
                            _ => scale::drawn(size, view),
                        };
                        let [up, side, diag] = room(view, corner);
                        let even = (up - side).abs() <= 0.5 && (diag - side).abs() <= 0.5;
                        if side < 2.5 || !even {
                            let t = theme.id;
                            bad.push(format!("{name} {size}% {t}: {up} {side} {diag}"));
                        }
                    }
                }
                bad
            }));
        }
        themes::set(&SAPPHIRE);
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn f04_the_capture_widgets_keyed_track_has_round_ends_and_even_room() {
        let marks = [(super::super::icon::Icon::Camera, "P")];
        let options = [(true, "Picture")];
        let [up, side, diag] = room(
            segmented::inline_keyed(&options, &marks, true, |_| ()),
            None,
        );
        let even = (up - side).abs() <= 0.5 && (diag - side).abs() <= 0.5;
        assert!(side >= 2.5 && even, "{up} {side} {diag}");
    }

    /// Snip's colour and Copy buttons are as big as the icon buttons beside them, at every
    /// Widget size.
    #[test]
    fn f04_snips_colour_and_copy_buttons_follow_the_widget_size() {
        for size in [85, 100, 115, 130] {
            let [plain, colour, copy] = scale::scoped(size, || {
                use crate::shared::kit::colour::swatch_e;
                let glyph = '\u{e0a2}';
                [
                    icon_button(glyph, Button::default(), Some(())),
                    swatch_e(Color::BLACK, false, Some(())),
                    button::tool(glyph, button::Kind::Accent, false, Some(())),
                ]
                .map(crate::shared::kit::recording::natural_width)
            });
            assert_eq!((colour, copy), (plain, plain), "{size}%");
        }
    }

    /// Chosen is never plain hover, and hover is stronger than the theme's still tint.
    #[test]
    fn f04_chosen_hover_and_chosen_hovered_differ_in_every_theme() {
        for theme in themes::THEMES {
            themes::set(theme);
            let states = [veil(), hover(), chosen(), chosen_hover()];
            for (i, a) in states.iter().enumerate() {
                assert!(!states[i + 1..].contains(a), "{}", theme.id);
            }
            assert!(chosen_edge().a > 0.0, "{}", theme.id);
        }
        themes::set(&SAPPHIRE);
    }

    /// The keyboard's fill stands a visible step (`STEP` of 255 in some channel, on the group's
    /// fill) from chosen, hover and "on" in every theme, shows over all of them, and no state
    /// adds an edge for it.
    #[test]
    fn f04_keyboard_focus_is_a_soft_fill_told_apart_in_every_theme() {
        const STEP: f32 = 10.0;
        let mut bad = Vec::new();
        for theme in themes::THEMES {
            themes::set(theme);
            let seen = |f: Color| {
                let w = c().widget;
                let over = |f: f32, w: f32, a: f32| 255.0 * (f * a + w * (1.0 - a));
                [
                    over(f.r, w.r, f.a),
                    over(f.g, w.g, f.a),
                    over(f.b, w.b, f.a),
                ]
            };
            for (name, other) in [
                ("rest", Color::TRANSPARENT),
                ("chosen", chosen()),
                ("hover", hover()),
                ("on", tint()),
            ] {
                let step = seen(focus())
                    .iter()
                    .zip(seen(other))
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f32::max);
                if step < STEP {
                    bad.push(format!("{}: {name} is {step} from focus", theme.id));
                }
            }
            for (chosen, on) in [(false, false), (true, false), (false, true)] {
                for status in [Status::Active, Status::Hovered, Status::Pressed] {
                    let at = |focused| {
                        let state = State {
                            chosen,
                            on,
                            focused,
                            ..State::default()
                        };
                        plain(state, 4.0, c().text, status)
                    };
                    let (focused, not) = (at(true), at(false));
                    assert_eq!(focused.background, Some(focus().into()), "{}", theme.id);
                    assert_eq!(focused.border, not.border, "{}", theme.id);
                    // "on" keeps its accent ink, focused or not
                    assert_eq!(focused.text_color == c().accent, on, "{}", theme.id);
                }
            }
        }
        themes::set(&SAPPHIRE);
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// No other file reads the state colours: every hoverable or chosen control takes them here.
    #[test]
    fn f04_only_the_tile_reads_the_state_colours() {
        fn walk(dir: &std::path::Path, bad: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, bad);
                    continue;
                }
                let name = path.to_string_lossy().replace('\\', "/");
                // the theme preview paints another theme's colours, not a control's state
                let own = ["kit/tile.rs", "kit/themes.rs", "kit/theme_preview.rs"]
                    .iter()
                    .any(|f| name.ends_with(f));
                if own || !name.ends_with(".rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                // test modules are skipped, each from its `mod` line to its closing brace
                let (mut marked, mut test) = (false, false);
                for (i, line) in text.lines().enumerate() {
                    if test {
                        test = line != "}";
                        continue;
                    }
                    if marked && line.starts_with("mod ") {
                        test = !line.ends_with(';');
                        marked = false;
                        continue;
                    }
                    marked = line == "#[cfg(test)]";
                    let read = [
                        "hover",
                        "elevated",
                        "elevated_hover",
                        "elevated_hi",
                        "accent_soft",
                    ]
                    .iter()
                    .any(|f| {
                        let p = format!(".{f}");
                        line.match_indices(p.as_str()).any(|(at, _)| {
                            let after = line[at + p.len()..].chars().next();
                            let word = |c: char| c.is_alphanumeric() || c == '_';
                            // `hover` is also a flag these keep, not the colour
                            let receiver = line[..at].rsplit(|c| !word(c)).next();
                            let flag = *f == "hover"
                                && ["self", "pin", "look", "state", "hold", "page"]
                                    .contains(&receiver.unwrap_or(""))
                                || line[..at].ends_with("pins[0]");
                            !flag && !after.is_some_and(|c| word(c) || c == '(')
                        })
                    });
                    if read && !line.trim_start().starts_with("//") {
                        bad.push(format!("{name}:{}: {}", i + 1, line.trim()));
                    }
                }
            }
        }
        let mut bad = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut bad,
        );
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
