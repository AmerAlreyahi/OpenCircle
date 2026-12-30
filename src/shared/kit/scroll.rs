//! The one scroll area and the one scrollbar: a 5 px round scroller in `rim`
//! on no rail (the design's `::-webkit-scrollbar`), down or across. Every
//! scroll area (pages, panels, code blocks, a dropdown's menu) is one of these.
use std::cell::Cell;
use std::rc::Rc;

use iced::advanced::widget::{Id, Operation, operation};
use iced::widget::scrollable::{
    self, AbsoluteOffset, Direction, Rail, RelativeOffset, Scrollbar, Scroller,
};
use iced::{Border, Element, Rectangle, Vector};

use super::themes::c;
use super::tokens::radius;

/// The scrollbar's width.
pub const WIDTH: f32 = 5.0;

/// A scroll area filling a rounded card keeps this far from the card's top and bottom edge, so
/// scrolled content never runs into the rounded border (the page's own padding is this much less).
pub const CARD_INSET: f32 = 12.0;

/// `area` (a scroll area that fills a card) kept `CARD_INSET` clear of the card's top and bottom.
pub fn inset<'a, Message: 'a>(
    area: impl Into<Element<'a, Message>>,
) -> iced::widget::Container<'a, Message> {
    iced::widget::container(area)
        .padding(iced::Padding::from([CARD_INSET, 0.0]))
        .width(iced::Length::Fill)
        .height(iced::Length::Fill)
}

/// As `inset`, for a scroll area that sits under a header in its card: only the bottom is inset.
pub fn inset_bottom<'a, Message: 'a>(
    area: impl Into<Element<'a, Message>>,
) -> iced::widget::Container<'a, Message> {
    iced::widget::container(area)
        .padding(iced::Padding::ZERO.bottom(CARD_INSET))
        .width(iced::Length::Fill)
        .height(iced::Length::Fill)
}

/// Scrolls the area `area` so the container `row` in it is in the middle (the ends
/// clamp it); with no such container, to `otherwise` of the way down. `row`'s place
/// is read from the layout: a row's number in a list says nothing about it.
pub fn reveal<T: Send + 'static>(
    area: &'static str,
    row: &'static str,
    otherwise: f32,
) -> impl Operation<T> {
    Reveal {
        area: area.into(),
        row: row.into(),
        otherwise,
        view: None,
        found: None,
    }
}

struct Reveal {
    area: Id,
    row: Id,
    otherwise: f32,
    view: Option<Rectangle>,
    found: Option<Rectangle>,
}

impl<T: Send + 'static> Operation<T> for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _: Rectangle,
        _: Vector,
        _: &mut dyn operation::Scrollable,
    ) {
        if id == Some(&self.area) {
            self.view = Some(bounds);
        }
    }
    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&self.row) {
            self.found = Some(bounds);
        }
    }
    fn finish(&self) -> operation::Outcome<T> {
        let area = self.area.clone();
        operation::Outcome::Chain(match self.view.zip(self.found) {
            // (the row's bounds are the page's, unscrolled)
            Some((view, row)) => Box::new(operation::scrollable::scroll_to(
                area,
                AbsoluteOffset {
                    x: None,
                    y: Some((row.center_y() - view.center_y()).max(0.0)),
                },
            )),
            None => Box::new(operation::scrollable::snap_to(
                area,
                RelativeOffset {
                    x: None,
                    y: Some(self.otherwise),
                },
            )),
        })
    }
}

/// Scrolls down. Right to left its bar is on the left (`Scroll`).
pub fn scroll<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Scroll<'a, Message> {
    let rtl = super::dir::rtl();
    let bar = match rtl {
        true => Scrollbar::hidden(),
        false => bar(),
    };
    area(content, bar, rtl)
}

fn area<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    bar: Scrollbar,
    left: bool,
) -> Scroll<'a, Message> {
    let notch = Rc::new(Notch::default());
    Scroll {
        inner: iced::widget::scrollable(super::wrap::wrap(content, Taken(notch.clone())))
            .direction(Direction::Vertical(bar))
            .style(style),
        rtl: left,
        glides: true,
        id: None,
        what: 0,
        notch,
    }
}

/// iced's scroll area, gliding: a notch of the wheel moves it there over some frames, not in one
/// jump (owner, 2026-12-30: scrolling felt laggy). iced draws the bar on the right only: right to
/// left the area's own is hidden and this draws the same 5 px scroller on the left edge, where a
/// press grabs it and a drag moves the page.
pub struct Scroll<'a, Message> {
    inner: scrollable::Scrollable<'a, Message>,
    rtl: bool,
    glides: bool,
    id: Option<Id>,
    what: u64,
    notch: Rc<Notch>,
}

/// A notch of the wheel on its way through an area: the area says whether it can move up or down,
/// its content (nothing in it wanted the notch) takes it.
#[derive(Default)]
struct Notch {
    can: Cell<(bool, bool)>,
    /// How far down it goes, logical px.
    by: Cell<f32>,
}

/// The px a line of the wheel is, as iced's own.
const LINE: f32 = 60.0;

/// Round an area's content: takes a notch that nothing in it did.
struct Taken(Rc<Notch>);

impl<Message> super::wrap::Hook<Message> for Taken {
    fn update(
        &mut self,
        content: &mut Element<'_, Message>,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
        let (up, down) = self.0.can.get();
        if let Some(y) = turned(event)
            && !shell.is_event_captured()
            && (if y > 0.0 { up } else { down })
        {
            self.0.by.set(-y);
            shell.capture_event();
        }
    }
}

/// How far the wheel or a touchpad turned, logical px (up: positive). GNOME and KDE on Wayland say
/// a notch of the wheel in px, too.
fn turned(event: &iced::Event) -> Option<f32> {
    use iced::mouse::{Event as Mouse, ScrollDelta};
    let y = match event {
        iced::Event::Mouse(Mouse::WheelScrolled { delta }) => match delta {
            ScrollDelta::Lines { y, .. } => y * LINE,
            ScrollDelta::Pixels { y, .. } => *y,
        },
        _ => return None,
    };
    (y != 0.0).then_some(y)
}

/// Glides the area `area` by `y` px (the wheel, turned beside it; infinite: to its end).
pub fn glide<T: Send + 'static>(area: &'static str, y: f32) -> impl Operation<T> {
    struct Push(Id, f32);
    impl<T> Operation<T> for Push {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
            operate(self);
        }
        fn custom(&mut self, id: Option<&Id>, _: Rectangle, state: &mut dyn std::any::Any) {
            if id == Some(&self.0)
                && let Some(state) = state.downcast_mut::<left_bar::State>()
            {
                state.push(self.1);
            }
        }
    }
    Push(area.into(), y)
}

impl<'a, Message: 'a> Scroll<'a, Message> {
    pub fn width(mut self, width: impl Into<iced::Length>) -> Self {
        self.inner = self.inner.width(width);
        self
    }
    pub fn height(mut self, height: impl Into<iced::Length>) -> Self {
        self.inner = self.inner.height(height);
        self
    }
    /// For `operation::snap_to` / `scroll_to`.
    pub fn id(mut self, id: impl Into<iced::widget::Id>) -> Self {
        let id = id.into();
        self.id = Some(id.clone());
        self.inner = self.inner.id(id);
        self
    }
    /// Which thing it shows: another one starts at its top.
    pub fn shows(mut self, what: u64) -> Self {
        self.what = what;
        self
    }
    pub fn on_scroll(mut self, f: impl Fn(scrollable::Viewport) -> Message + 'a) -> Self {
        self.inner = self.inner.on_scroll(f);
        self
    }
    /// Its end stays in place as it grows. (Its offsets then count from the end: no glide.)
    pub fn anchor_bottom(mut self) -> Self {
        self.inner = self.inner.anchor_bottom();
        self.glides = false;
        self
    }
}

impl<'a, Message: 'a> From<Scroll<'a, Message>> for Element<'a, Message> {
    fn from(scroll: Scroll<'a, Message>) -> Self {
        Element::new(scroll)
    }
}

mod left_bar {
    use iced::advanced::layout::{self, Layout};
    use iced::advanced::widget::{Operation, Tree, operation, tree};
    use iced::advanced::{Clipboard, Shell, Widget, overlay, renderer};
    use iced::widget::scrollable::AbsoluteOffset;
    use iced::{Border, Event, Rectangle, Size, Vector, mouse, window};
    use std::time::{Duration, Instant};

    use super::super::themes::c;
    use super::super::tokens::radius;

    type R = iced::Renderer;
    type T = iced::Theme;

    /// How far in from the area's left edge the scroller is: a page that
    /// starts at the window's left edge (Settings in Arabic) has the window's
    /// resize strip there (`header::EDGE`), on top of everything: a press on a
    /// scroller under it resized the window (seen on the Windows VM).
    const INSET: f32 = super::super::header::EDGE;

    /// How tall the content is and how far it is scrolled (from the last
    /// layout or event; the area's place comes from the layout drawn); the grab.
    #[derive(Default)]
    pub struct State {
        what: u64,
        content: f32,
        down: f32,
        /// The press's distance from the scroller's top while it is held.
        grab: Option<f32>,
        /// How far the wheel still has to take it, and when it last moved.
        rest: f32,
        moved: Option<Instant>,
    }

    /// Two thirds of what is left of a glide are done in this long, a step at most this often
    /// (a 120 Hz screen's frame).
    const EASE: Duration = Duration::from_millis(45);
    const STEP: Duration = Duration::from_millis(8);

    impl State {
        /// The wheel turned: `by` px further (the other way: from here).
        pub fn push(&mut self, by: f32) {
            self.rest = match self.rest * by < 0.0 {
                true => by,
                false => self.rest + by,
            };
        }
        /// The next piece of the glide, whole px so the text stays sharp.
        fn step(&mut self, now: Instant) -> f32 {
            let since = self
                .moved
                .map_or(STEP, |t| now.saturating_duration_since(t));
            let part = match super::super::motion::reduced() {
                true => 1.0,
                false => 1.0 - (-since.as_secs_f32() / EASE.as_secs_f32()).exp(),
            };
            // whole px (a scroll area stands on those) that are whole pixels of the screen, too: 4 px
            // at 125 %, 2 at 150. The renderer then copies what is there already
            let k = iced_tiny_skia::scroll::scale();
            let whole = |n: &f32| (n * k - (n * k).round()).abs() < 0.01;
            let unit = [1.0, 2.0, 3.0, 4.0].into_iter().find(whole).unwrap_or(1.0);
            let piece = (self.rest * part / unit).round() * unit;
            let piece = match piece == 0.0 {
                true => unit.copysign(self.rest),
                false => piece,
            };
            let by = if piece.abs() >= self.rest.abs() {
                self.rest
            } else {
                piece
            };
            self.rest -= by;
            self.moved = (self.rest != 0.0).then_some(now);
            by
        }
        /// The scroller (as iced places it on the right, here on the left,
        /// `INSET` in).
        fn scroller(&self, area: Rectangle) -> Option<Rectangle> {
            let ratio = area.height / self.content;
            (ratio < 1.0).then(|| Rectangle {
                x: area.x + INSET,
                y: (area.y + self.down * ratio).max(0.0),
                width: super::WIDTH,
                height: (area.height * ratio).max(2.0),
            })
        }
        /// The offset that puts the scroller's top at `top`.
        fn offset_at(&self, area: Rectangle, top: f32) -> f32 {
            let room = area.height - (area.height * area.height / self.content).max(2.0);
            let share = ((top - area.y) / room.max(1.0)).clamp(0.0, 1.0);
            share * (self.content - area.height)
        }
    }

    /// Reads the area (the outermost one) and, with `to`, scrolls it there.
    struct Probe<'s>(&'s mut State, Option<f32>, bool);

    impl Operation for Probe<'_> {
        fn traverse(&mut self, _: &mut dyn FnMut(&mut dyn Operation)) {}
        fn scrollable(
            &mut self,
            _: Option<&iced::advanced::widget::Id>,
            _: Rectangle,
            content: Rectangle,
            translation: Vector,
            state: &mut dyn operation::Scrollable,
        ) {
            if std::mem::replace(&mut self.2, true) {
                return;
            }
            (self.0.content, self.0.down) = (content.height, translation.y);
            if let Some(y) = self.1 {
                state.scroll_to(AbsoluteOffset {
                    x: None,
                    y: Some(y),
                });
                self.0.down = y;
            }
        }
    }

    impl<'a, Message> super::Scroll<'a, Message> {
        fn probe(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &R, to: Option<f32>) {
            let state = tree.state.downcast_mut::<State>();
            let mut probe = Probe(state, to, false);
            self.inner
                .operate(&mut tree.children[0], layout, renderer, &mut probe);
        }
    }

    impl<'a, Message> Widget<Message, T, R> for super::Scroll<'a, Message> {
        fn size(&self) -> Size<iced::Length> {
            Widget::size(&self.inner)
        }
        fn size_hint(&self) -> Size<iced::Length> {
            self.inner.size_hint()
        }
        fn tag(&self) -> tree::Tag {
            tree::Tag::of::<State>()
        }
        fn state(&self) -> tree::State {
            tree::State::new(State {
                what: self.what,
                ..State::default()
            })
        }
        fn children(&self) -> Vec<Tree> {
            vec![Tree::new(&self.inner as &dyn Widget<Message, T, R>)]
        }
        fn diff(&self, tree: &mut Tree) {
            let state = tree.state.downcast_mut::<State>();
            if state.what != self.what {
                *state = State {
                    what: self.what,
                    ..State::default()
                };
                tree.children = self.children();
                return;
            }
            tree.diff_children(&[&self.inner as &dyn Widget<Message, T, R>]);
        }
        fn layout(
            &mut self,
            tree: &mut Tree,
            renderer: &R,
            limits: &layout::Limits,
        ) -> layout::Node {
            let node = self.inner.layout(&mut tree.children[0], renderer, limits);
            self.probe(tree, Layout::new(&node), renderer, None);
            node
        }
        fn draw(
            &self,
            tree: &Tree,
            renderer: &mut R,
            theme: &T,
            style: &renderer::Style,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
        ) {
            use iced::advanced::Renderer as _;
            self.inner.draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
            let state = tree.state.downcast_ref::<State>();
            let Some(bar) = state.scroller(layout.bounds()).filter(|_| self.rtl) else {
                return;
            };
            // on its own layer: over the page, as iced draws its own bar
            renderer.with_layer(layout.bounds(), |r| {
                r.fill_quad(
                    renderer::Quad {
                        bounds: bar,
                        border: Border::default().rounded(radius::FULL),
                        ..renderer::Quad::default()
                    },
                    c().rim,
                );
            });
        }
        fn operate(
            &mut self,
            tree: &mut Tree,
            layout: Layout<'_>,
            renderer: &R,
            operation: &mut dyn Operation,
        ) {
            let state = tree.state.downcast_mut::<State>();
            operation.custom(self.id.as_ref(), layout.bounds(), state);
            self.inner
                .operate(&mut tree.children[0], layout, renderer, operation);
        }
        fn update(
            &mut self,
            tree: &mut Tree,
            event: &Event,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            renderer: &R,
            clipboard: &mut dyn Clipboard,
            shell: &mut Shell<'_, Message>,
            viewport: &Rectangle,
        ) {
            let area = layout.bounds();
            if let Event::Window(window::Event::RedrawRequested(now)) = event
                && tree.state.downcast_ref::<State>().rest != 0.0
            {
                self.probe(tree, layout, renderer, None);
                let state = tree.state.downcast_mut::<State>();
                let (from, most) = (state.down, (state.content - area.height).max(0.0));
                state.rest = state.rest.clamp(-from, (most - from).max(0.0));
                let to = match state.rest == 0.0 {
                    true => from,
                    false => (from + state.step(*now)).clamp(0.0, most),
                };
                if to == from {
                    (state.rest, state.moved) = (0.0, None); // an end
                } else {
                    self.probe(tree, layout, renderer, Some(to));
                    iced_tiny_skia::scroll::scrolled(area, from - to);
                    shell.request_redraw_at(*now + STEP);
                }
            }
            let glides = self.glides && !super::super::motion::reduced();
            if super::turned(event).is_some() && glides && cursor.is_over(area) {
                self.probe(tree, layout, renderer, None);
                let state = tree.state.downcast_mut::<State>();
                let most = state.content - area.height;
                let can = (state.down > 0.0, state.down < most - 0.5);
                self.notch.can.set(can);
                self.notch.by.set(0.0);
            }
            let state = tree.state.downcast_mut::<State>();
            match event {
                // (held: from here)
                Event::Mouse(mouse::Event::ButtonPressed(_)) | Event::Touch(_) => state.rest = 0.0,
                _ => {}
            }
            match event {
                _ if !self.rtl => {}
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                    // the bar's column, as iced's: a press on it never reaches the page
                    let column = Rectangle {
                        x: area.x + INSET,
                        width: super::WIDTH,
                        ..area
                    };
                    if let (Some(at), Some(bar)) =
                        (cursor.position_over(column), state.scroller(area))
                    {
                        // on the scroller: hold it there; beside it: centre it there
                        let grab = match bar.contains(at) {
                            true => at.y - bar.y,
                            false => bar.height / 2.0,
                        };
                        state.grab = Some(grab);
                        let to = state.offset_at(area, at.y - grab);
                        self.probe(tree, layout, renderer, Some(to));
                        shell.capture_event();
                        shell.request_redraw();
                        return;
                    }
                }
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    if let Some(grab) = state.grab {
                        let to = state.offset_at(area, position.y - grab);
                        self.probe(tree, layout, renderer, Some(to));
                        shell.capture_event();
                        shell.request_redraw();
                        return;
                    }
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                    if state.grab.take().is_some() =>
                {
                    shell.capture_event();
                    return;
                }
                _ => {}
            }
            self.inner.update(
                &mut tree.children[0],
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            self.notch.can.set((false, false));
            let by = self.notch.by.take();
            if by != 0.0 {
                tree.state.downcast_mut::<State>().push(by);
                shell.request_redraw();
            }
            if !self.rtl {
                return;
            }
            // the wheel, the keys or a page change may have scrolled it
            let before = tree.state.downcast_ref::<State>().down;
            self.probe(tree, layout, renderer, None);
            if tree.state.downcast_ref::<State>().down != before {
                shell.request_redraw();
            }
        }
        fn mouse_interaction(
            &self,
            tree: &Tree,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
            renderer: &R,
        ) -> mouse::Interaction {
            let state = tree.state.downcast_ref::<State>();
            let on_bar = self.rtl
                && (state.scroller(layout.bounds()).zip(cursor.position()))
                    .is_some_and(|(b, p)| b.contains(p));
            match state.grab.is_some() || on_bar {
                true => mouse::Interaction::Idle,
                false => self.inner.mouse_interaction(
                    &tree.children[0],
                    layout,
                    cursor,
                    viewport,
                    renderer,
                ),
            }
        }
        fn overlay<'b>(
            &'b mut self,
            tree: &'b mut Tree,
            layout: Layout<'b>,
            renderer: &R,
            viewport: &Rectangle,
            translation: Vector,
        ) -> Option<overlay::Element<'b, Message, T, R>> {
            self.inner.overlay(
                &mut tree.children[0],
                layout,
                renderer,
                viewport,
                translation,
            )
        }
    }
}

/// The floating bar (Settings, owner 2026-11-28, a13): the page card keeps its own hidden-bar
/// scroll area (`quiet`) and this wraps the whole card. It reserves `LANE` px in the window margin
/// on the card's end side (the left in Arabic) and draws the bar there, `GAP` px off the card's
/// edge: no track, `THIN` px wide, `HOVER` px under the cursor (growing away from the card, still
/// `LANE - GAP - HOVER` px clear of the window edge), measured from the CARD's bounds (the scroll
/// area inside it can be narrower: a wide window's content column),
/// shown while scrolling and fading out afterwards. It scrolls the card's first scroll area.
pub fn floating<'a, Message: 'a>(card: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(floating_bar::Floating {
        inner: card.into(),
        rtl: super::dir::rtl(),
    })
}

/// The margin the floating bar lives in, beside the card (the card's end side).
pub const LANE: f32 = 20.0;
/// From the card's edge to the bar.
pub const GAP: f32 = 8.0;
/// The floating bar's width at rest and under the cursor.
pub const THIN: f32 = 4.0;
pub const HOVER: f32 = 8.0;

mod floating_bar {
    use std::time::{Duration, Instant};

    use iced::advanced::layout::{self, Layout};
    use iced::advanced::widget::{Operation, Tree, operation, tree};
    use iced::advanced::{Clipboard, Shell, Widget, overlay, renderer};
    use iced::widget::scrollable::AbsoluteOffset;
    use iced::{Border, Element, Event, Point, Rectangle, Size, Vector, mouse, window};

    use super::super::themes::c;
    use super::super::tokens::radius;
    use super::{GAP, HOVER, LANE, THIN};

    type R = iced::Renderer;
    type T = iced::Theme;

    const MIN_THUMB: f32 = 24.0;
    /// The bar stays this long after the last scroll, then fades over `FADE`.
    const HOLD: Duration = Duration::from_millis(900);
    const FADE: Duration = Duration::from_millis(300);

    pub struct Floating<'a, Message> {
        pub inner: Element<'a, Message>,
        pub rtl: bool,
    }

    #[derive(Default)]
    struct State {
        last: Option<Instant>,
        /// The card's bounds (the bar is measured from them), and the scroll area's.
        card: Rectangle,
        view: Rectangle,
        content: f32,
        down: f32,
        hover: bool,
        grab: Option<f32>,
        rtl: bool,
    }

    impl State {
        fn track(&self) -> (f32, f32) {
            // (the scroll area itself is `CARD_INSET` clear of the card's corners)
            (self.view.y, self.view.height.max(1.0))
        }
        fn length(&self) -> f32 {
            let (_, h) = self.track();
            (h * self.view.height / self.content).clamp(MIN_THUMB.min(h), h)
        }
        fn scrolls(&self) -> bool {
            self.content > self.view.height + 0.5
        }
        /// The bar's rectangle (`hot`: its wide form).
        fn thumb(&self, hot: bool) -> Option<Rectangle> {
            if !self.scrolls() {
                return None;
            }
            let (top, h) = self.track();
            let len = self.length();
            let share = (self.down / (self.content - self.view.height)).clamp(0.0, 1.0);
            let w = if hot { HOVER } else { THIN };
            Some(Rectangle {
                x: self.edge(w),
                y: top + share * (h - len),
                width: w,
                height: len,
            })
        }
        /// Where a bar `w` wide starts: `GAP` off the card, growing away from it.
        fn edge(&self, w: f32) -> f32 {
            match self.rtl {
                true => self.card.x - GAP - w,
                false => self.card.x + self.card.width + GAP,
            }
        }
        fn offset_at(&self, top: f32) -> f32 {
            let (y, h) = self.track();
            let room = (h - self.length()).max(1.0);
            ((top - y) / room).clamp(0.0, 1.0) * (self.content - self.view.height)
        }
        fn alpha(&self) -> f32 {
            if self.grab.is_some() || self.hover {
                return 1.0;
            }
            let Some(at) = self.last else { return 0.0 };
            let e = at.elapsed();
            if e <= HOLD {
                1.0
            } else if super::super::motion::reduced() || e >= HOLD + FADE {
                0.0
            } else {
                1.0 - (e - HOLD).as_secs_f32() / FADE.as_secs_f32()
            }
        }
        fn busy(&self) -> bool {
            self.last.is_some_and(|at| at.elapsed() < HOLD + FADE)
        }
    }

    /// Reads the card's first scroll area and, with `to`, scrolls it there.
    struct Probe<'s>(&'s mut State, Option<f32>, bool);

    impl Operation for Probe<'_> {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn scrollable(
            &mut self,
            _: Option<&iced::advanced::widget::Id>,
            bounds: Rectangle,
            content: Rectangle,
            translation: Vector,
            state: &mut dyn operation::Scrollable,
        ) {
            if std::mem::replace(&mut self.2, true) {
                return;
            }
            self.0.view = bounds;
            (self.0.content, self.0.down) = (content.height, translation.y);
            if let Some(y) = self.1 {
                state.scroll_to(AbsoluteOffset {
                    x: None,
                    y: Some(y),
                });
                self.0.down = y;
            }
        }
    }

    impl<'a, Message> Floating<'a, Message> {
        fn probe(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &R, to: Option<f32>) {
            let card = layout.children().next().unwrap_or(layout);
            let state = tree.state.downcast_mut::<State>();
            state.rtl = self.rtl;
            state.card = card.bounds();
            let mut probe = Probe(state, to, false);
            self.inner
                .as_widget_mut()
                .operate(&mut tree.children[0], card, renderer, &mut probe);
        }
        /// The margin strip beside the card.
        fn lane(&self, layout: Layout<'_>) -> Rectangle {
            let b = layout.bounds();
            Rectangle {
                x: if self.rtl { b.x } else { b.x + b.width - LANE },
                width: LANE,
                ..b
            }
        }
    }

    impl<'a, Message> Widget<Message, T, R> for Floating<'a, Message> {
        fn size(&self) -> Size<iced::Length> {
            self.inner.as_widget().size()
        }
        fn size_hint(&self) -> Size<iced::Length> {
            self.inner.as_widget().size_hint()
        }
        fn tag(&self) -> tree::Tag {
            tree::Tag::of::<State>()
        }
        fn state(&self) -> tree::State {
            tree::State::new(State::default())
        }
        fn children(&self) -> Vec<Tree> {
            vec![Tree::new(&self.inner)]
        }
        fn diff(&self, tree: &mut Tree) {
            tree.diff_children(std::slice::from_ref(&self.inner));
        }
        fn layout(
            &mut self,
            tree: &mut Tree,
            renderer: &R,
            limits: &layout::Limits,
        ) -> layout::Node {
            let node = self.inner.as_widget_mut().layout(
                &mut tree.children[0],
                renderer,
                &limits.shrink(Size::new(LANE, 0.0)),
            );
            let size = node.size();
            let x = if self.rtl { LANE } else { 0.0 };
            let node = layout::Node::with_children(
                Size::new(size.width + LANE, size.height),
                vec![node.move_to(Point::new(x, 0.0))],
            );
            self.probe(tree, Layout::new(&node), renderer, None);
            node
        }
        fn draw(
            &self,
            tree: &Tree,
            renderer: &mut R,
            theme: &T,
            style: &renderer::Style,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
        ) {
            use iced::advanced::Renderer as _;
            let card = layout.children().next().unwrap_or(layout);
            self.inner.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                card,
                cursor,
                viewport,
            );
            let state = tree.state.downcast_ref::<State>();
            let alpha = state.alpha();
            let Some(bar) = state.thumb(state.hover || state.grab.is_some()) else {
                return;
            };
            if alpha <= 0.0 {
                return;
            }
            let mut colour = c().rim;
            colour.a *= alpha;
            renderer.with_layer(layout.bounds(), |r| {
                r.fill_quad(
                    renderer::Quad {
                        bounds: bar,
                        border: Border::default().rounded(radius::FULL),
                        ..renderer::Quad::default()
                    },
                    colour,
                );
            });
        }
        fn operate(
            &mut self,
            tree: &mut Tree,
            layout: Layout<'_>,
            renderer: &R,
            operation: &mut dyn Operation,
        ) {
            let card = layout.children().next().unwrap_or(layout);
            self.inner
                .as_widget_mut()
                .operate(&mut tree.children[0], card, renderer, operation);
        }
        fn update(
            &mut self,
            tree: &mut Tree,
            event: &Event,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            renderer: &R,
            clipboard: &mut dyn Clipboard,
            shell: &mut Shell<'_, Message>,
            viewport: &Rectangle,
        ) {
            let lane = self.lane(layout);
            let state = tree.state.downcast_mut::<State>();
            let over = cursor.position_over(lane).is_some() && state.scrolls();
            if over != state.hover {
                state.hover = over;
                shell.request_redraw();
            }
            match event {
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if over => {
                    // on the bar: hold it there; beside it: centre it there
                    let Some(at) = cursor.position() else {
                        return;
                    };
                    let grab = match state.thumb(true).is_some_and(|b| b.contains(at)) {
                        true => at.y - state.thumb(true).map_or(0.0, |b| b.y),
                        false => state.length() / 2.0,
                    };
                    state.grab = Some(grab);
                    let to = state.offset_at(at.y - grab);
                    self.probe(tree, layout, renderer, Some(to));
                    tree.state.downcast_mut::<State>().last = Some(Instant::now());
                    shell.capture_event();
                    shell.request_redraw();
                    return;
                }
                Event::Mouse(mouse::Event::CursorMoved { position }) if state.grab.is_some() => {
                    let to = state.offset_at(position.y - state.grab.unwrap_or(0.0));
                    self.probe(tree, layout, renderer, Some(to));
                    tree.state.downcast_mut::<State>().last = Some(Instant::now());
                    shell.capture_event();
                    shell.request_redraw();
                    return;
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                    if state.grab.take().is_some() =>
                {
                    state.last = Some(Instant::now());
                    shell.capture_event();
                    shell.request_redraw();
                    return;
                }
                Event::Window(window::Event::RedrawRequested(_)) if state.busy() => {
                    shell.request_redraw();
                }
                _ => {}
            }
            let card = layout.children().next().unwrap_or(layout);
            self.inner.as_widget_mut().update(
                &mut tree.children[0],
                event,
                card,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            // the wheel, the keys, a search jump or a page change may have scrolled it
            let before = tree.state.downcast_ref::<State>().down;
            self.probe(tree, layout, renderer, None);
            let state = tree.state.downcast_mut::<State>();
            if (state.down - before).abs() > 0.01 {
                state.last = Some(Instant::now());
                shell.request_redraw();
            }
        }
        fn mouse_interaction(
            &self,
            tree: &Tree,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
            renderer: &R,
        ) -> mouse::Interaction {
            let card = layout.children().next().unwrap_or(layout);
            self.inner.as_widget().mouse_interaction(
                &tree.children[0],
                card,
                cursor,
                viewport,
                renderer,
            )
        }
        fn overlay<'b>(
            &'b mut self,
            tree: &'b mut Tree,
            layout: Layout<'b>,
            renderer: &R,
            viewport: &Rectangle,
            translation: Vector,
        ) -> Option<overlay::Element<'b, Message, T, R>> {
            let card = layout.children().next()?;
            self.inner.as_widget_mut().overlay(
                &mut tree.children[0],
                card,
                renderer,
                viewport,
                translation,
            )
        }
    }
}

/// Scrolls down with no scrollbar (the AI chat's log: the wheel and the
/// keys scroll it; a bar on its edge read as a line in the border, owner
/// 2026-10-29).
pub fn quiet<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Scroll<'a, Message> {
    area(content, Scrollbar::hidden(), false)
}

/// Scrolls across (a code block's long lines).
pub fn across<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> scrollable::Scrollable<'a, Message> {
    iced::widget::scrollable(content)
        .direction(Direction::Horizontal(bar()))
        .style(style)
}

/// Scrolls both ways (OpenCircle Studio's canvas past fit).
pub fn both<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> scrollable::Scrollable<'a, Message> {
    iced::widget::scrollable(content)
        .direction(Direction::Both {
            vertical: bar(),
            horizontal: bar(),
        })
        .style(style)
}

/// The scroller alone, `length` tall (a list that scrolls by rows draws its
/// own): the same 5 px round `rim` bar.
pub fn thumb<'a, Message: 'a>(length: f32) -> Element<'a, Message> {
    iced::widget::container(iced::widget::Space::new())
        .width(WIDTH)
        .height(length)
        .style(|_| iced::widget::container::Style {
            background: Some(c().rim.into()),
            border: Border::default().rounded(radius::FULL),
            ..Default::default()
        })
        .into()
}

fn bar() -> Scrollbar {
    Scrollbar::new().width(WIDTH).scroller_width(WIDTH)
}

/// The one scrollbar look, for either direction.
fn style(theme: &iced::Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scrollable::default(theme, status);
    let rail = Rail {
        background: None,
        border: Border::default(),
        scroller: Scroller {
            background: c().rim.into(),
            border: Border::default().rounded(radius::FULL),
        },
    };
    style.vertical_rail = rail;
    style.horizontal_rail = rail;
    style
}

/// Scrolls the area `area` by `views` of its own height, less a tenth that stays in sight (a
/// page key never skips a line); an infinite `views` is an end.
pub fn paged<T: Send + 'static>(area: &'static str, views: f32) -> impl Operation<T> {
    Paged {
        area: area.into(),
        views,
    }
}

struct Paged {
    area: Id,
    views: f32,
}

impl<T: Send + 'static> Operation<T> for Paged {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        _: Vector,
        state: &mut dyn operation::Scrollable,
    ) {
        if id == Some(&self.area) {
            let y = self.views * bounds.height * 0.9;
            let by = operation::scrollable::AbsoluteOffset { x: 0.0, y };
            state.scroll_by(by, bounds, content);
        }
    }
}

#[cfg(test)]
mod tests {
    use iced::mouse::{Button, Event as M, ScrollDelta};
    use iced::{Element, Event, Point, Size};

    use crate::shared::kit::testing::shot;

    const SIZE: Size = Size::new(200.0, 200.0);

    /// 40 rows in a 200 px area, built right to left or not.
    fn area(rtl: bool) -> Element<'static, ()> {
        let _dir = super::super::dir::scope(rtl);
        let rows = (0..40).map(|i| {
            crate::shared::kit::text::text(super::super::tokens::Role::ROW_DESC, format!("row {i}"))
                .into()
        });
        let column = iced::widget::column(rows)
            .width(iced::Fill)
            .padding([0, 20]);
        super::scroll(column).height(iced::Fill).into()
    }

    /// The rows of column `x` where the scroller is drawn (unlike the bare
    /// background at x = 150, right of every row's text): (top, bottom).
    fn scroller(rgba: &[u8], x: usize) -> Option<(usize, usize)> {
        let w = SIZE.width as usize;
        let at = |x: usize, y: usize| &rgba[(y * w + x) * 4..][..3];
        let rows: Vec<usize> = (0..SIZE.height as usize)
            .filter(|&y| (0..3).any(|k| at(x, y)[k].abs_diff(at(150, y)[k]) > 8))
            .collect();
        Some((*rows.first()?, *rows.last()?))
    }

    /// Right to left the scroller is on the left edge (none on the right); a
    /// press on it and a drag move the page, and so does the wheel. Left to
    /// right it is iced's, on the right.
    #[test]
    fn right_to_left_the_scroller_is_on_the_left_and_drags_and_wheels() {
        let still = shot::render(area(true), 200, 200);
        let (top, bottom) = scroller(&still, 8).expect("a scroller on the left");
        assert_eq!(top, 0);
        assert!(scroller(&still, 197).is_none(), "and none on the right");
        let ltr = shot::render(area(false), 200, 200);
        assert!(scroller(&ltr, 197).is_some() && scroller(&ltr, 8).is_none());
        // grab it in its middle and drag 60 px down
        let grab = Point::new(8.0, (bottom / 2) as f32);
        let events = [
            Event::Mouse(M::ButtonPressed(Button::Left)),
            Event::Mouse(M::CursorMoved {
                position: Point::new(8.0, grab.y + 60.0),
            }),
            Event::Mouse(M::ButtonReleased(Button::Left)),
        ];
        let dragged = shot::render_with(area(true), SIZE, Some(grab), &events);
        let (moved, _) = scroller(&dragged, 8).unwrap();
        assert!((58..=62).contains(&moved), "dragged to {moved}");
        assert_ne!(dragged, still, "the page moved");
        // the wheel
        let wheel = [Event::Mouse(M::WheelScrolled {
            delta: ScrollDelta::Pixels { x: 0.0, y: -100.0 },
        })];
        let wheeled = shot::render_with(area(true), SIZE, Some(Point::new(100.0, 100.0)), &wheel);
        assert!(scroller(&wheeled, 8).unwrap().0 > 0, "the wheel moved it");
    }

    /// A notch of the wheel glides: on its way at first, there in the end, whole px all along; at
    /// the end of an area nothing is left over, and reduced motion is there at once.
    #[test]
    fn a_notch_of_the_wheel_glides() {
        use crate::shared::kit::testing::shot::Window;
        let view = || -> Element<'static, ()> {
            let row = |i: u32| {
                let grey = (i % 250) as u8;
                iced::widget::container(iced::widget::Space::new())
                    .width(iced::Fill)
                    .height(1)
                    .style(move |_| {
                        iced::widget::container::background(iced::Color::from_rgb8(grey, 0, 0))
                    })
                    .into()
            };
            super::quiet(iced::widget::column((0..240).map(row)))
                .height(100)
                .into()
        };
        let at = Some(Point::new(20.0, 50.0));
        let wheel = |y: f32| {
            [Event::Mouse(M::WheelScrolled {
                delta: ScrollDelta::Lines { x: 0.0, y },
            })]
        };
        let mut w = Window::new(Size::new(60.0, 100.0), 1.0);
        let top = |w: &mut Window, t: u64, events: &[Event]| {
            let f = w.frame(view(), t, at, events);
            (f.px[10 * 4], f.moving)
        };
        assert_eq!(top(&mut w, 0, &[]), (0, false));
        top(&mut w, 1000, &wheel(-1.0));
        let (mid, moving) = top(&mut w, 1030, &[]);
        assert!((1..60).contains(&mid) && moving, "on its way: {mid}");
        for t in 0..30 {
            top(&mut w, 1040 + t * 16, &[]);
        }
        assert_eq!(top(&mut w, 1600, &[]), (60, false), "there");
        for i in 0..5 {
            top(&mut w, 2000 + i, &wheel(-1.0));
        }
        for t in 0..60 {
            top(&mut w, 2020 + t * 16, &[]);
        }
        assert_eq!(top(&mut w, 3100, &[]), (140, false), "the end");
        crate::shared::kit::motion::set_reduced(true);
        top(&mut w, 4000, &wheel(1.0));
        assert_eq!(top(&mut w, 4001, &[]).0, 80, "at once");
        crate::shared::kit::motion::set_reduced(false);
    }

    /// A page card scrolled by `quiet` inside `floating`, 240 wide: the card takes `240 - LANE`.
    fn floating_area(rtl: bool) -> Element<'static, ()> {
        let _dir = super::super::dir::scope(rtl);
        let rows = (0..40).map(|i| {
            crate::shared::kit::text::text(super::super::tokens::Role::ROW_DESC, format!("row {i}"))
                .into()
        });
        let column = iced::widget::column(rows)
            .width(iced::Fill)
            .padding([0, 20]);
        super::floating(
            iced::widget::container(super::quiet(column).height(iced::Fill))
                .width(iced::Fill)
                .height(iced::Fill),
        )
    }

    /// The columns of a 240 x 200 shot where the bar is drawn (the margin lane beside the card),
    /// after one wheel step; `hover`: with the cursor over the lane.
    fn bar_columns(rtl: bool, hover: bool) -> Vec<usize> {
        use iced::mouse::ScrollDelta;
        let wheel = [Event::Mouse(M::WheelScrolled {
            delta: ScrollDelta::Pixels { x: 0.0, y: -60.0 },
        })];
        let size = Size::new(240.0, 200.0);
        let at = match (hover, rtl) {
            (false, _) => iced::Point::new(120.0, 100.0),
            (true, false) => iced::Point::new(238.0, 100.0),
            (true, true) => iced::Point::new(2.0, 100.0),
        };
        let img = shot::render_with(floating_area(rtl), size, Some(at), &wheel);
        let px = |x: usize, y: usize| img[(y * 240 + x) * 4..][..3].to_vec();
        let lane = super::LANE as usize;
        let lane = if rtl { 0..lane } else { 240 - lane..240 };
        lane.filter(|&x| (0..200).any(|y| px(x, y) != px(x, 0)))
            .collect()
    }

    /// C-02 AC-5: the bar floats in the window margin, outside the card: on the end side, `GAP` px
    /// off the card's edge and `THIN` px wide (Arabic: the left margin), none inside the card.
    #[test]
    fn the_floating_bar_sits_in_the_margin_beside_the_card_ltr_and_rtl() {
        let (lane, gap, thin) = (
            super::LANE as usize,
            super::GAP as usize,
            super::THIN as usize,
        );
        let ltr = bar_columns(false, false);
        let card_end = 240 - lane;
        assert_eq!(
            ltr,
            (card_end + gap..card_end + gap + thin).collect::<Vec<_>>()
        );
        let rtl = bar_columns(true, false);
        assert_eq!(rtl, (lane - gap - thin..lane - gap).collect::<Vec<_>>());
    }

    /// C-02 review 6: under the cursor the bar grows AWAY from the card, to `HOVER` px, and still
    /// keeps at least 4 px from the window edge (LTR and RTL).
    #[test]
    fn the_hovered_bar_grows_away_from_the_card_and_keeps_clear_of_the_window_edge() {
        let (lane, gap, hover) = (
            super::LANE as usize,
            super::GAP as usize,
            super::HOVER as usize,
        );
        let ltr = bar_columns(false, true);
        let card_end = 240 - lane;
        assert_eq!(
            ltr,
            (card_end + gap..card_end + gap + hover).collect::<Vec<_>>()
        );
        assert!(
            240 - ltr.last().unwrap() > 4,
            "{ltr:?} touches the window edge"
        );
        let rtl = bar_columns(true, true);
        assert_eq!(rtl, (lane - gap - hover..lane - gap).collect::<Vec<_>>());
        assert!(
            *rtl.first().unwrap() >= 4,
            "{rtl:?} touches the window edge"
        );
    }
}
