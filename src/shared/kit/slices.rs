//! A-01: what a tap on the touch button opens: six slices around it (the owner's design C2,
//! "Slices"), each with an icon and a short name. A half circle towards the screen's middle
//! (mirrored on the left side); a quarter, further out, where a half would leave the screen.
//! All of the geometry is here: the drawing, the hit areas and the window's cut.
use std::time::{Duration, Instant};

use iced::widget::canvas::{self, LineJoin, Path, Stroke};
use iced::widget::{Space, column, row, stack};
use iced::{Element, Length, Point, Rectangle, Renderer, Size, Theme, mouse, touch};

use super::icon::FONT;
use super::motion;
use super::scale::len;
use super::text::ui_font;
use super::tile;
use super::touch_disc;

pub const COUNT: usize = 6;
/// The corners' rounding: half the width of the stroke round each slice's core (at M).
const ROUND: f32 = 7.5;
/// The core's side stays this far from the slice's boundary: 2 x (10.5 - ROUND) = a 6 px gap.
const INSET: f32 = 10.5;
/// The button's radius in the middle.
const HUB: f32 = 26.0;
/// The motion (owner's "bloom", motion/motion.html): each slice starts `STEP` after the one
/// before and is in place `OPEN` after the tap; closing takes `CLOSE`, all together.
pub const OPEN: Duration = Duration::from_millis(200);
pub const CLOSE: Duration = Duration::from_millis(120);
const STEP: Duration = Duration::from_millis(9);
/// One frame of an opening: what its window's first picture shows, and the most the first
/// frame clock tick after it moves on.
const FRAME: Duration = Duration::from_millis(16);

/// Which part of the circle the slices take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    /// Above and below the button.
    Half,
    /// A button near the bottom: the slices go up.
    Up,
    /// Near the top: down.
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fan {
    /// The button sits on the screen's left side: the slices open to the right.
    pub left: bool,
    pub span: Span,
}

impl Fan {
    /// The first slice's start and each slice's width (degrees; 0 = up, 90 = towards the
    /// screen's middle, 180 = down). Slices are numbered from the top.
    fn angles(self) -> (f32, f32) {
        match self.span {
            Span::Half => (0.0, 30.0),
            Span::Up => (0.0, 15.0),
            Span::Down => (90.0, 15.0),
        }
    }

    /// The core's radii (before rounding).
    fn radii(self) -> (f32, f32) {
        match self.span {
            Span::Half => (len(82.0), len(190.0)),
            // (narrower slices: further out, so icons and names still fit)
            Span::Up | Span::Down => (len(230.0), len(324.0)),
        }
    }

    /// How far the slices reach from the button's centre (logical px).
    pub fn reach(self) -> f32 {
        self.radii().1 + len(ROUND)
    }

    /// The window (logical px).
    pub fn size(self) -> Size {
        let (out, hub) = (self.reach().ceil(), len(HUB));
        let height = match self.span {
            Span::Half => 2.0 * out,
            Span::Up | Span::Down => out + hub,
        };
        Size::new(out + hub, height)
    }

    /// The button's centre in that window.
    pub fn centre(self) -> Point {
        let hub = len(HUB);
        let x = match self.left {
            true => hub,
            false => self.size().width - hub,
        };
        let y = match self.span {
            Span::Down => hub,
            _ => self.reach().ceil(),
        };
        Point::new(x, y)
    }

    /// The point `r` from the centre at `a` degrees.
    pub fn point(self, r: f32, a: f32) -> Point {
        let (c, dir) = (self.centre(), if self.left { 1.0 } else { -1.0 });
        let (sin, cos) = a.to_radians().sin_cos();
        Point::new(c.x + dir * r * sin, c.y - r * cos)
    }

    /// `p` as (distance from the centre, angle).
    fn polar(self, p: Point) -> (f32, f32) {
        let (c, dir) = (self.centre(), if self.left { 1.0 } else { -1.0 });
        let (dx, dy) = ((p.x - c.x) * dir, c.y - p.y);
        (dx.hypot(dy), dx.atan2(dy).to_degrees())
    }

    /// The slice `p` is on. A finger's target: the whole wedge, gaps included.
    pub fn hit(self, p: Point) -> Option<usize> {
        let ((r, a), (start, step)) = (self.polar(p), self.angles());
        let (inner, outer) = self.radii();
        let ring = r >= inner - len(ROUND) && r <= outer + len(ROUND);
        let i = ((a - start) / step).floor();
        (ring && i >= 0.0 && i < COUNT as f32).then_some(i as usize)
    }

    /// Where slice `i`'s icon and name sit while it spans `r0..r1`, `q` of the way out.
    fn label(self, i: usize, (r0, r1): (f32, f32), q: f32) -> Point {
        let (start, step) = self.angles();
        let extra = if self.span == Span::Half { 7.0 } else { 0.0 };
        self.point(
            (r0 + r1) / 2.0 + len(extra) * q,
            start + step * (i as f32 + 0.5),
        )
    }

    /// Where they sit once the slices stand.
    #[cfg(test)]
    fn label_at(self, i: usize) -> Point {
        self.label(i, self.radii(), 1.0)
    }

    /// Something is drawn at `p`: a slice (not the gap beside it) or the button.
    fn drawn(self, p: Point) -> bool {
        let (r, a) = self.polar(p);
        if r <= len(HUB) {
            return true;
        }
        let (start, step) = self.angles();
        let past = (a - start).rem_euclid(step);
        let gap = (len(INSET - ROUND) / r).asin().to_degrees();
        self.hit(p).is_some() && past >= gap && past <= step - gap
    }

    /// The window cut to what is drawn, row by row (physical px at `scale`): for a window
    /// system with no see-through pixels (X11 without a compositor: hard edges).
    pub fn pieces(self, scale: f32) -> Vec<(i32, i32, u32, u32)> {
        let size = self.size();
        let (w, h) = ((size.width * scale) as i32, (size.height * scale) as i32);
        let mut out = Vec::new();
        for y in 0..h {
            let at = |x: i32| Point::new((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
            let mut from = None;
            for x in 0..=w {
                match (from, x < w && self.drawn(at(x))) {
                    (None, true) => from = Some(x),
                    (Some(start), false) => {
                        out.push((start, y, (x - start) as u32, 1));
                        from = None;
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

/// The one place the motion comes from: how far along `slice` is, `time` after a tap, 0 to 1.
/// Opening eases out (cubic), one slice after another; closing eases in, all together. No
/// overshoot; done at once with the system's reduced motion.
pub fn progress(slice: usize, time: Duration, closing: bool) -> f32 {
    if motion::reduced() {
        return 1.0;
    }
    let (start, length) = match closing {
        true => (Duration::ZERO, CLOSE),
        false => (STEP * slice as u32, OPEN - STEP * (COUNT as u32 - 1)),
    };
    let t = (time.saturating_sub(start).as_secs_f32() / length.as_secs_f32()).min(1.0);
    match closing {
        true => t * t,
        false => 1.0 - (1.0 - t).powi(3),
    }
}

/// The slices on their way out of the button or back into it, on the frame clock. A new tap
/// turns them round from where they are.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Bloom {
    /// Where each slice was when this run began.
    from: [f32; COUNT],
    /// When the run began.
    since: Option<Instant>,
    time: Duration,
    closing: bool,
    /// Drawn by a new window, the clock not yet a step on.
    fresh: bool,
}

impl Bloom {
    /// The window is opening: its first picture already shows one frame of the motion.
    pub fn start(&mut self) {
        (self.time, self.fresh) = (FRAME, true);
    }

    /// The clock goes on from what is drawn.
    pub fn tick(&mut self, now: Instant) {
        let Some(since) = self.since else {
            self.since = now.checked_sub(self.time);
            return;
        };
        let mut time = now.saturating_duration_since(since);
        // the first tick that comes late after the window's picture doesn't jump
        if std::mem::take(&mut self.fresh) && time > self.time + FRAME {
            time = self.time + FRAME;
            self.since = now.checked_sub(time);
        }
        self.time = time;
    }

    /// Each slice's place now: 0 in the button, 1 out.
    pub fn q(&self) -> [f32; COUNT] {
        std::array::from_fn(|i| {
            let (from, to) = (self.from[i], if self.closing { 0.0 } else { 1.0 });
            from + (to - from) * progress(i, self.time, self.closing)
        })
    }

    /// Frames are still wanted: nothing is drawn once it stands still.
    pub fn moving(&self) -> bool {
        !motion::reduced() && self.time < if self.closing { CLOSE } else { OPEN }
    }

    pub fn closing(&self) -> bool {
        self.closing
    }

    /// Turns towards closed or open, from where the slices are.
    pub fn turn(&mut self, closing: bool) {
        *self = Bloom {
            from: self.q(),
            closing,
            ..Bloom::default()
        };
    }
}

struct Slices<'a, Message> {
    fan: Fan,
    items: [(char, &'a str); COUNT],
    focus: Option<usize>,
    q: [f32; COUNT],
    pick: fn(usize) -> Message,
    close: Message,
}

/// The contact that is down (and on which slice), and the slice under the pointer.
#[derive(Debug, Default)]
struct Held(Option<Option<usize>>, Option<usize>);

impl<Message: Clone> canvas::Program<Message> for Slices<'_, Message> {
    type State = Held;

    fn update(
        &self,
        held: &mut Held,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        use iced::Event::{Mouse, Touch};
        use mouse::Button::Left;
        let here = |p: Point| Point::new(p.x - bounds.x, p.y - bounds.y);
        let (at, down) = match *event {
            Mouse(mouse::Event::ButtonPressed(Left)) => (cursor.position_in(bounds)?, true),
            Mouse(mouse::Event::ButtonReleased(Left)) => (here(cursor.position()?), false),
            Mouse(mouse::Event::CursorMoved { .. }) => {
                let over = cursor.position_in(bounds).and_then(|p| self.fan.hit(p));
                let changed = std::mem::replace(&mut held.1, over) != over;
                return changed.then(canvas::Action::request_redraw);
            }
            Touch(touch::Event::FingerPressed { position, .. }) => (here(position), true),
            Touch(touch::Event::FingerLifted { position, .. }) => (here(position), false),
            _ => return None,
        };
        let on = self.fan.hit(at);
        if down {
            held.0 = Some(on);
            return Some(canvas::Action::request_redraw().and_capture());
        }
        // lifted: the slice it went down on runs; off every slice closes; slid to another, nothing
        let was = held.0.take()?;
        let message = match on {
            Some(i) if was == on => (self.pick)(i),
            None => self.close.clone(),
            _ => return Some(canvas::Action::request_redraw().and_capture()),
        };
        Some(canvas::Action::publish(message).and_capture())
    }

    fn draw(
        &self,
        held: &Held,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let over = cursor.position_in(bounds).and_then(|p| self.fan.hit(p));
        let ((start, step), (inner, outer)) = (self.fan.angles(), self.fan.radii());
        for (i, (icon, name)) in self.items.iter().enumerate() {
            let q = self.q[i];
            if q <= 0.0 {
                continue;
            }
            // grows from the button: the radii go out, the angle stays the slice's own
            let (near, far) = (len(12.0), len(30.0));
            let (r0, r1) = (near + (inner - near) * q, far + (outer - far) * q);
            let a = start + step * i as f32;
            let mid = a + step / 2.0;
            let edge = |r: f32| {
                let gap = (len(INSET) / r).min(0.95).asin().to_degrees();
                (step / 2.0 - gap).max(0.4)
            };
            let arc = |r: f32, reverse: bool| {
                (0..=12).map(move |n| {
                    let t = if reverse { 12 - n } else { n } as f32 / 6.0 - 1.0;
                    (r, mid + t * edge(r))
                })
            };
            let mut points = arc(r1, false)
                .chain(arc(r0, true))
                .map(|(r, a)| self.fan.point(r, a));
            let shape = Path::new(|p| {
                if let Some(first) = points.next() {
                    p.move_to(first);
                    points.for_each(|point| p.line_to(point));
                    p.close();
                }
            });
            let fade = |c: iced::Color, by: f32| iced::Color {
                a: c.a * by.clamp(0.0, 1.0),
                ..c
            };
            let (fill, ink) = tile::slice(
                held.0 == Some(Some(i)),
                self.focus == Some(i),
                over == Some(i),
            );
            let fill = fade(fill, q * 4.0);
            frame.fill(&shape, fill);
            let round = Stroke::default()
                .with_width(2.0 * len(ROUND))
                .with_color(fill)
                .with_line_join(LineJoin::Round);
            frame.stroke(&shape, round);
            // the names come in over the last 45 %
            let shown = (q - 0.55) / 0.45;
            if shown <= 0.0 {
                continue;
            }
            let at = self.fan.label(i, (r0, r1), q);
            let grown = 0.7 + 0.3 * q;
            let word = |content: String, y: f32, size: f32, font: iced::Font| canvas::Text {
                content,
                position: Point::new(at.x, at.y + len(y) * grown),
                color: fade(ink, shown),
                size: len(size * grown).into(),
                font,
                align_x: iced::widget::text::Alignment::Center,
                align_y: iced::alignment::Vertical::Center,
                shaping: iced::widget::text::Shaping::Advanced,
                ..canvas::Text::default()
            };
            frame.fill_text(word(icon.to_string(), -9.0, 23.0, FONT));
            frame.fill_text(word(name.to_string(), 15.0, 11.5, ui_font()));
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _: &Held,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        // (the button in the middle too: a click there closes them)
        let takes = |p| self.fan.hit(p).is_some() || self.fan.polar(p).0 <= len(HUB);
        match cursor.position_in(bounds).is_some_and(takes) {
            true => mouse::Interaction::Pointer,
            false => mouse::Interaction::None,
        }
    }
}

/// The six slices and the button among them, in a window of `fan.size()`: `pick(i)` on a tap on
/// slice `i`, `close` on a tap anywhere else; `focus` is the keyboard's.
pub fn slices<'a, Message: Clone + 'a>(
    fan: Fan,
    items: [(char, &'a str); COUNT],
    focus: Option<usize>,
    q: [f32; COUNT],
    pick: fn(usize) -> Message,
    close: Message,
) -> Element<'a, Message> {
    let wheel = canvas::Canvas::new(Slices {
        fan,
        items,
        focus,
        q,
        pick,
        close,
    })
    .width(Length::Fill)
    .height(Length::Fill);
    let (hub, c) = (len(HUB), fan.centre());
    let button = column![
        Space::new().height(c.y - hub),
        row![
            Space::new().width(c.x - hub),
            touch_disc::face(2.0 * hub, iced::widget::button::Status::Active)
        ]
    ];
    stack![wheel, button].into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::kit::testing::golden;

    fn fans() -> impl Iterator<Item = Fan> {
        [Span::Half, Span::Up, Span::Down]
            .into_iter()
            .flat_map(|span| [false, true].map(|left| Fan { left, span }))
    }

    /// A-01: every slice is hit where its name is, from the top down, on both sides, in the
    /// window; the button and the empty corner are no slice; the gaps still count for a finger
    /// but are cut out of the window.
    #[test]
    fn a01_the_slices_are_hit_where_they_are_drawn() {
        for fan in fans() {
            let room = Rectangle::with_size(fan.size());
            for i in 0..COUNT {
                let at = fan.label_at(i);
                assert_eq!(fan.hit(at), Some(i), "{fan:?}");
                assert!(room.contains(at) && fan.drawn(at), "{fan:?} {i}");
                if i > 0 {
                    assert!(at.y > fan.label_at(i - 1).y, "{fan:?}: top to bottom");
                }
                let towards = at.x - fan.centre().x;
                assert_eq!(towards > 0.0, fan.left, "{fan:?} {i}: towards the middle");
            }
            assert_eq!(fan.hit(fan.centre()), None);
            assert!(fan.drawn(fan.centre()));
            let (start, step) = fan.angles();
            let (inner, outer) = fan.radii();
            let seam = fan.point((inner + outer) / 2.0, start + step);
            assert!(fan.hit(seam).is_some() && !fan.drawn(seam), "{fan:?}");
            let pieces = fan.pieces(2.0);
            let has = |p: Point| {
                let (x, y) = ((p.x * 2.0) as i32, (p.y * 2.0) as i32);
                (pieces.iter()).any(|&(px, py, w, _)| py == y && x >= px && x < px + w as i32)
            };
            assert!(has(fan.label_at(0)) && !has(seam), "{fan:?}");
        }
    }

    /// A-01: a MOUSE click on the button the slices draw closes them, as a finger's tap does,
    /// anywhere on the square it sits in.
    #[test]
    fn a01_a_mouse_click_on_the_button_closes_the_slices() {
        use crate::shared::kit::testing::shot::click;
        let items = [('x', "x"); COUNT];
        for fan in fans() {
            let (c, out) = (fan.centre(), len(HUB) - 2.0);
            for d in [(0.0, 0.0), (out, 0.0), (0.0, out), (out - 8.0, out - 8.0)] {
                let at = Point::new(c.x + if fan.left { d.0 } else { -d.0 }, c.y - d.1);
                let view = slices(fan, items, None, [1.0; COUNT], Some, None);
                assert_eq!(click(view, fan.size(), at), [None], "{fan:?} {d:?}");
            }
        }
    }

    /// A-02: at another size than M the hand shows where the slices are drawn (the cursor was
    /// asked for outside the widget's scale).
    #[test]
    fn a02_the_hand_shows_over_the_whole_slice_at_every_size() {
        use crate::shared::kit::{scale, testing::shot::cursor_at};
        let items = [('x', "x"); COUNT];
        for p in [85, 115, 130] {
            for fan in fans() {
                let (edge, size) = scale::scoped(p, || {
                    let (start, step) = fan.angles();
                    let out = fan.radii().1 - 2.0;
                    (fan.point(out, start + step / 2.0), fan.size())
                });
                let view = scale::scoped(p, || slices(fan, items, None, [1.0; COUNT], |_| (), ()));
                let got = cursor_at(scale::drawn(p, view), size, edge);
                assert_eq!(got, mouse::Interaction::Pointer, "{p} % {fan:?}");
            }
        }
    }

    /// A-01: bloom: from the button, one slice 9 ms after the one before, all in place after
    /// 200 ms; back in 120 ms together; no overshoot; off with the system's reduced motion.
    #[test]
    fn a01_the_slices_progress_has_no_bounce_and_obeys_reduced_motion() {
        let ms = Duration::from_millis;
        let at = |i, t| progress(i, ms(t), false);
        assert_eq!((at(0, 0), at(1, 9), at(5, 45)), (0.0, 0.0, 0.0));
        assert!(at(0, 9) > at(1, 9) && at(4, 46) > at(5, 46));
        assert_eq!((at(0, 155), at(5, 200), at(5, 900)), (1.0, 1.0, 1.0));
        assert!((0..200).all(|t| at(3, t) <= at(3, t + 1) && at(3, t + 1) <= 1.0));
        let back = |t| progress(5, ms(t), true);
        assert_eq!((back(0), back(120)), (0.0, 1.0));
        motion::set_reduced(true);
        assert_eq!(at(5, 0), 1.0);
        assert!(!Bloom::default().moving());
        motion::set_reduced(false);
    }

    /// A-01: the clock starts at the first frame, stops when the slices stand, and a tap on the
    /// way turns them round from where they are.
    #[test]
    fn a01_a_new_tap_turns_the_slices_round_from_where_they_are() {
        let (t0, ms) = (Instant::now(), Duration::from_millis);
        let mut b = Bloom::default();
        assert!(b.moving() && b.q() == [0.0; COUNT]);
        b.tick(t0);
        b.tick(t0 + ms(60));
        let midway = b.q();
        assert!(midway[0] > midway[5] && midway[0] < 1.0);
        b.turn(true);
        assert_eq!(b.q(), midway, "no jump");
        b.tick(t0 + ms(70));
        b.tick(t0 + ms(190));
        assert_eq!((b.q(), b.moving()), ([0.0; COUNT], false));
        b.turn(false);
        b.tick(t0 + ms(200));
        b.tick(t0 + ms(400));
        assert_eq!((b.q(), b.moving()), ([1.0; COUNT], false));
    }

    /// A-01: the window's first picture shows the slices just out of the button, and a late
    /// clock goes on one frame from there, without a jump.
    #[test]
    fn a01_a_late_first_frame_starts_the_bloom_from_the_button() {
        let (t0, ms) = (Instant::now(), Duration::from_millis);
        let mut b = Bloom::default();
        b.start();
        let drawn = b.q();
        assert!(drawn[0] > 0.0 && drawn[0] < 0.4);
        b.tick(t0);
        assert_eq!(b.q(), drawn, "the clock starts at what is drawn");
        b.tick(t0 + ms(190));
        assert_eq!(b.time, FRAME * 2);
        assert!(b.moving(), "and the rest still plays");
    }

    /// A-01: the slices, Sapphire and Daylight; a half on each side and a quarter, mirrored.
    #[test]
    fn a01_the_slices_match_their_golden_images() {
        let items = [
            ('\u{e3fe}', "Circle"),
            ('\u{e103}', "Translate"),
            ('\u{e044}', "Snip"),
            ('\u{e1a4}', "Video"),
            ('\u{e11b}', "Audio"),
            ('\u{e0f9}', "Studio"),
        ];
        golden::each_theme(|theme, failed| {
            for (fan, name) in [
                (
                    Fan {
                        left: false,
                        span: Span::Half,
                    },
                    "right",
                ),
                (
                    Fan {
                        left: true,
                        span: Span::Half,
                    },
                    "left",
                ),
                (
                    Fan {
                        left: false,
                        span: Span::Up,
                    },
                    "corner",
                ),
            ] {
                let file = format!("touch-slices-{name}-{}", theme.id);
                failed.extend(golden::check("screens", &file, fan.size(), &[1.0], || {
                    slices::<()>(fan, items, Some(1), [1.0; COUNT], |_| (), ())
                }));
            }
        });
    }
}
