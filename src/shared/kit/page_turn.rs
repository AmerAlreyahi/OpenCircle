//! Another page of the main window, or another option of a page's tabs: what was there goes a
//! little to its side and clear, then the new comes in from the side it lies on (owner, 2026-12-28:
//! as in Nyra's settings; 2026-12-30: one motion for every change of option). Old and new are
//! pictures, one of them laid a frame, not the page's widgets, so it is as smooth on a big window.
//! The widgets under it are live: a click lands on what is there.
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use iced::advanced::image::{FilterMethod, Handle, Image, Renderer as _};
use iced::advanced::layout::Layout;
use iced::advanced::widget::Tree;
use iced::advanced::{Renderer as _, renderer};
use iced::window::Screenshot;
use iced::{Element, Pixels, Point, Rectangle, Size, Vector, mouse};

use super::motion::{self, Curve};
use super::wrap;

/// How long a page takes to come in, and from how far (logical px).
pub const LONG: Duration = Duration::from_millis(260);
pub const FROM: f32 = 40.0;
/// How long what was there takes to go first, and how far.
pub const OUT: Duration = Duration::from_millis(90);
const OUT_BY: f32 = 16.0;

/// One change of page.
#[derive(Clone)]
pub struct Turn(Rc<Inner>);

struct Inner {
    /// 1: from the right, -1: from the left.
    side: f32,
    /// When it was asked for, and when its first frame was drawn (the motion starts there).
    asked: Instant,
    start: Cell<Option<Instant>>,
    /// The page's picture.
    page: RefCell<Option<Handle>>,
    /// The window as it was, and its size in logical px (`None`: the new simply comes in).
    old: Option<(Handle, Size)>,
}

impl Turn {
    /// The new page lies `after` the old one in the list: it comes from the end side (the left in
    /// a right-to-left window). `was`: a picture of the window before.
    pub fn new(after: bool, was: Option<Screenshot>) -> Turn {
        Turn(Rc::new(Inner {
            side: if after == super::dir::rtl() {
                -1.0
            } else {
                1.0
            },
            asked: Instant::now(),
            start: Cell::new(None),
            page: RefCell::new(None),
            old: was.map(|s| {
                let (w, h) = (s.size.width, s.size.height);
                let size = Size::new(w as f32, h as f32) * (1.0 / s.scale_factor);
                (Handle::from_rgba(w, h, s.rgba), size)
            }),
        }))
    }

    /// The page is in its place (or was never drawn: its window is hidden).
    pub fn done(&self) -> bool {
        motion::reduced() || self.0.start.get().unwrap_or(self.0.asked).elapsed() >= self.long()
    }

    /// Before the new comes in: the old goes.
    fn out(&self) -> Duration {
        self.0.old.as_ref().map_or(Duration::ZERO, |_| OUT)
    }

    /// All of it.
    pub fn long(&self) -> Duration {
        self.out() + LONG
    }

    /// Tests and timing: its first frame was `ms` ago.
    #[cfg(test)]
    pub fn age(&self, ms: u64) {
        (self.0.start).set(Some(Instant::now() - Duration::from_millis(ms)));
    }
}

/// `content`, a page or what stands under its tabs, on the page's card, coming in by `turn`; `scale`: the window's.
pub fn through<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    turn: Option<Turn>,
    scale: f32,
) -> Element<'a, Message> {
    match turn.filter(|t| !t.done()) {
        Some(turn) => wrap::wrap(content, Coming { turn, scale }),
        None => content.into(),
    }
}

struct Coming {
    turn: Turn,
    scale: f32,
}

impl<Message> wrap::Hook<Message> for Coming {
    fn draw(
        &self,
        content: &Element<'_, Message>,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let (inner, k) = (&self.turn.0, self.scale);
        let Some(seen) = layout.bounds().intersection(viewport) else {
            return;
        };
        // on whole px, so the picture is laid as it was drawn
        let whole = |v: f32| (v * k).round() / k;
        let at = Point::new(whole(seen.x), whole(seen.y));
        let (w, h) = ((seen.width * k).round(), (seen.height * k).round());
        if inner.page.borrow().is_none() {
            let mut apart = iced::Renderer::new(super::text::ui_font(), Pixels(16.0));
            apart.with_translation(Vector::new(-at.x, -at.y), |apart| {
                (content.as_widget()).draw(tree, apart, theme, style, layout, cursor, viewport);
            });
            let size = (w as u32, h as u32);
            let px = super::crossfade::pixels(&mut apart, size, k, super::themes::c().widget);
            *inner.page.borrow_mut() = Some(Handle::from_rgba(size.0, size.1, px));
            inner.start.set(Some(Instant::now()));
        }
        let (start, now) = (inner.start.get().unwrap_or(inner.asked), Instant::now());
        let gone = motion::progress(start, now, OUT, Curve::Ease);
        if let Some((old, size)) = inner.old.as_ref().filter(|_| gone < 1.0) {
            // (what was there can be longer than what comes: down to the end of the view)
            let room = Rectangle::new(
                at,
                Size::new(w / k, whole(viewport.y + viewport.height) - at.y),
            );
            let by = whole(-inner.side * OUT_BY * gone);
            let to = Rectangle::new(Point::new(by, 0.0), *size);
            let image = Image {
                filter_method: FilterMethod::Nearest,
                opacity: 1.0 - gone,
                ..Image::new(old.clone())
            };
            renderer.with_layer(room, |renderer| renderer.draw_image(image, to, to));
            return;
        }
        let shown = motion::progress(start + self.turn.out(), now, LONG, Curve::Standard);
        if let Some(page) = inner.page.borrow().clone() {
            let image = Image {
                filter_method: FilterMethod::Nearest,
                opacity: shown,
                ..Image::new(page)
            };
            let by = whole(inner.side * FROM * (1.0 - shown));
            let to = Rectangle::new(at + Vector::new(by, 0.0), Size::new(w / k, h / k));
            renderer.with_layer(seen, |renderer| renderer.draw_image(image, to, to));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::kit::testing::shot::Window;
    use iced::widget::{Space, container};
    use iced::{Color, Fill, Padding};

    /// S-18: the page comes from its side, clear at first, and then only the page is there.
    #[test]
    fn s18_a_page_comes_in_from_its_side() {
        motion::set_reduced(false);
        let turn = Turn::new(true, None);
        assert!(!turn.done());
        let mut w = Window::new(Size::new(100.0, 20.0), 1.0);
        // (a white bar at the page's start, on its card)
        let mut bar = |t: u64| {
            let bar: Element<'_, ()> = container(Space::new())
                .width(10)
                .height(Fill)
                .style(|_| container::background(Color::WHITE))
                .into();
            let page = container(bar).width(Fill).height(Fill);
            let card = container(through(page, Some(turn.clone()), 1.0))
                .style(|_| container::background(crate::shared::kit::themes::c().widget));
            let px = w.frame(card.padding(Padding::ZERO).into(), t, None, &[]).px;
            let row: Vec<u8> = (0..100).map(|x| px[(10 * 100 + x) * 4]).collect();
            let top = *row.iter().max().unwrap();
            (row.iter().position(|v| *v == top).unwrap(), top)
        };
        let _ = bar(0);
        turn.age(60);
        let (x, light) = bar(60);
        assert!(
            (2..38).contains(&x) && light < 250,
            "on its way: {x} {light}"
        );
        turn.age(LONG.as_millis() as u64);
        assert!(turn.done());
        assert_eq!(bar(300), (0, 255), "in its place");
        motion::set_reduced(true);
        assert!(Turn::new(true, None).done(), "reduced motion: simply there");
        motion::set_reduced(false);
    }

    /// What was there goes first, over nothing of the new, also where the new is shorter; then the
    /// new comes, and nothing of the old is left.
    #[test]
    fn what_was_there_goes_before_the_new_comes() {
        motion::set_reduced(false);
        let was = Screenshot::new([255u8; 100 * 40 * 4].to_vec(), Size::new(100, 40), 1.0);
        let turn = Turn::new(true, Some(was));
        let mut w = Window::new(Size::new(100.0, 40.0), 1.0);
        // (the new: 20 px high, clear, so only the card is seen)
        let mut lights = |t: u64| {
            let new: Element<'_, ()> = container(Space::new()).width(Fill).height(20).into();
            let card = container(through(new, Some(turn.clone()), 1.0))
                .style(|_| container::background(Color::BLACK))
                .width(Fill)
                .height(Fill);
            let px = w.frame(card.into(), t, None, &[]).px;
            [10, 30].map(|y| px[(y * 100 + 20) * 4])
        };
        assert!(lights(0).iter().all(|v| *v > 200), "still there at first");
        turn.age(OUT.as_millis() as u64 / 2);
        let half = lights(45);
        assert!(
            half.iter().all(|v| (10..240).contains(v)),
            "going: {half:?}"
        );
        turn.age((OUT + LONG).as_millis() as u64);
        assert!(turn.done());
        assert_eq!(lights(400), [0, 0], "gone");
    }
}
