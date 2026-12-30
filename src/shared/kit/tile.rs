//! The one tile every control that can be hovered or chosen is drawn with (owner, 2026-12-22):
//! its shape follows the group around it (round ends in a floating bar; in a rectangular place
//! the group's radius less the room, [`inner`]), and one state table gives its fill, edge and
//! ink. No other file reads the state colours (a test says so).
//!
//! Keyboard focus is a soft accent fill ([`focus`]) in the control's shape, never a ring or a
//! border (owner's rule): stronger than chosen and "on", and it wins over chosen, "on" and
//! hover. A control that is "on" keeps its accent ink, so it is told from a focused one.
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::widget::button::{self, Status};
use iced::{
    Background, Border, Color, Element, Event, Length, Padding, Point, Rectangle, Size, Vector,
    window,
};

use super::colour::mix;
use super::motion::{self, Curve, FRAME, Pace, Shown};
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

// ---- the hover fade ----

/// A hover comes in over 80 ms and leaves over 120 (M-01); press follows at once.
pub const HOVER_PACE: Pace = Pace {
    open: (Duration::from_millis(80), Curve::Ease),
    close: (Duration::from_millis(120), Curve::Ease),
};

/// The kit's button: iced's, its hover look fading in and out. Every focus stop is one
/// (`focus::press` takes no other), so no control fades by code of its own.
pub struct Button<'a, Message> {
    inner: iced::widget::Button<'a, Message>,
    /// How far in the hover look is (0..1), read by the style while drawing.
    heat: Rc<Cell<f32>>,
    live: bool,
    /// The one chosen of its group: what a [`glide`] round the group moves to.
    chosen: Rc<Cell<bool>>,
}

thread_local! {
    /// A [`glide`] is drawing its group and the chosen shape is on the way: the chosen button
    /// paints none of its own.
    static GLIDING: Cell<bool> = const { Cell::new(false) };
}

/// The chosen shape of the group being drawn is on the way (a mark of the chosen control's
/// own, as the sidebar's bar, travels with it: hide it).
pub fn gliding() -> bool {
    GLIDING.get()
}

pub fn button<'a, Message: Clone>(content: impl Into<Element<'a, Message>>) -> Button<'a, Message> {
    Button {
        inner: iced::widget::button(content),
        heat: Rc::new(Cell::new(1.0)),
        live: false,
        chosen: Rc::default(),
    }
}

impl<'a, Message: Clone + 'a> Button<'a, Message> {
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.inner = self.inner.width(width);
        self
    }
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.inner = self.inner.height(height);
        self
    }
    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.inner = self.inner.padding(padding);
        self
    }
    pub fn on_press(self, message: Message) -> Self {
        self.on_press_maybe(Some(message)) // mouse only: the builder; its callers are checked
    }
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.live = message.is_some();
        self.inner = self.inner.on_press_maybe(message); // mouse only: the builder
        self
    }
    /// Marks the one chosen of its group.
    pub fn chosen(self, chosen: bool) -> Self {
        self.chosen.set(chosen);
        self
    }
    /// `style` as for iced's button; under the pointer it is blended from the resting look.
    pub fn style(mut self, style: impl Fn(&iced::Theme, Status) -> button::Style + 'a) -> Self {
        let (heat, chosen) = (self.heat.clone(), self.chosen.clone());
        self.inner = self.inner.style(move |theme, status| {
            let mut drawn = match status {
                Status::Active | Status::Hovered => blend(
                    style(theme, Status::Active),
                    style(theme, Status::Hovered),
                    heat.get(),
                ),
                other => style(theme, other),
            };
            if chosen.get() && GLIDING.get() {
                // (clear, not gone: as many quads, so only the moving shape repaints)
                drawn.background = drawn.background.map(|_| Color::TRANSPARENT.into());
                drawn.border.color = Color::TRANSPARENT;
            }
            drawn
        });
        self
    }
}

/// `rest` turned `t` of the way into `hot`. A fill or edge only one of them has fades from
/// clear, and both ends draw the same quad, so a fading tile repaints only itself.
fn blend(rest: button::Style, hot: button::Style, t: f32) -> button::Style {
    // by the alpha it covers: a fade from clear keeps the colour it fades to
    let over = |a: Color, b: Color| {
        let alpha = a.a + (b.a - a.a) * t;
        let part = if alpha > 0.0 { b.a * t / alpha } else { t };
        Color {
            a: alpha,
            ..mix(a, b, part)
        }
    };
    let clear = |c: Color| Color { a: 0.0, ..c };
    let fill = |s: &button::Style| match s.background {
        Some(Background::Color(c)) => Some(c),
        _ => None,
    };
    let background = match (fill(&rest), fill(&hot)) {
        (Some(a), Some(b)) => Some(over(a, b).into()),
        (Some(a), None) if hot.background.is_none() => Some(over(a, clear(a)).into()),
        (None, Some(b)) if rest.background.is_none() => Some(over(clear(b), b).into()),
        // (a gradient switches at once)
        _ if t < 0.5 => rest.background,
        _ => hot.background,
    };
    let edge = |s: &button::Style, other: &button::Style| match s.border.width > 0.0 {
        true => s.border.color,
        false => clear(other.border.color),
    };
    let border = Border {
        color: over(edge(&rest, &hot), edge(&hot, &rest)),
        width: rest.border.width.max(hot.border.width),
        ..hot.border
    };
    button::Style {
        background,
        text_color: over(rest.text_color, hot.text_color),
        border,
        shadow: if t > 0.0 { hot.shadow } else { rest.shadow },
        ..hot
    }
}

/// Where a button's hover fade is.
#[derive(Default)]
struct Hover(Option<Shown>);

struct Faded<'a, Message> {
    content: Element<'a, Message>,
    heat: Rc<Cell<f32>>,
    live: bool,
    chosen: Rc<Cell<bool>>,
}

impl<'a, Message: Clone + 'a> From<Button<'a, Message>> for Element<'a, Message> {
    fn from(b: Button<'a, Message>) -> Self {
        Element::new(Faded {
            content: b.inner.into(),
            heat: b.heat,
            live: b.live,
            chosen: b.chosen,
        })
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Faded<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<(Hover, f32)>()
    }
    fn state(&self) -> tree::State {
        tree::State::new((Hover::default(), 1.0f32))
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        (self.content.as_widget_mut()).layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.chosen.get() {
            operation.custom(None, layout.bounds(), &mut Mark);
        }
        (self.content.as_widget_mut()).operate(&mut tree.children[0], layout, renderer, operation);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        (self.content.as_widget_mut()).update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let over = self.live && cursor.is_over(layout.bounds());
        let (Hover(shown), heat) = tree.state.downcast_mut::<(Hover, f32)>();
        let turned = shown.is_some_and(|s| s.is_open() != over);
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            if turned {
                shell.request_redraw();
            }
            return;
        };
        let shown = shown.get_or_insert_with(|| {
            // first seen (a widget appearing under a still pointer): no motion
            let before = *now - Duration::from_secs(1);
            match over {
                true => Shown::opening(HOVER_PACE, before),
                false => Shown::closing(HOVER_PACE, before),
            }
        });
        match over {
            true => shown.open(*now),
            false => shown.close(*now),
        }
        *heat = shown.at(*now);
        if shown.moving(*now) {
            shell.request_redraw_at(*now + FRAME);
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.heat.set(tree.state.downcast_ref::<(Hover, f32)>().1);
        (self.content.as_widget()).draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        self.heat.set(1.0);
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        (self.content.as_widget()).mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        (self.content.as_widget_mut()).overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

// ---- the chosen shape's glide ----

/// How long the chosen shape takes to reach the new choice (M-01).
pub const SELECT: Duration = Duration::from_millis(160);

/// The shape that travels: the chosen control's own at rest. Its colours are read as it is
/// drawn, as the control's are (on glass the theme in use is the glass one: no edge there).
#[derive(Debug, Clone, Copy)]
pub struct Pill {
    pub fill: fn() -> Color,
    pub edge: fn() -> Color,
    pub radius: f32,
    /// The sidebar's accent bar at the row's start.
    pub bar: Option<Bar>,
}

#[derive(Debug, Clone, Copy)]
pub struct Bar {
    pub colour: fn() -> Color,
    pub size: Size,
    pub inset: f32,
    pub rtl: bool,
}

impl Pill {
    /// The tile's chosen shape ([`plain`]).
    pub fn tile(radius: f32) -> Pill {
        Pill {
            fill: chosen,
            edge: chosen_edge,
            radius,
            bar: None,
        }
    }
}

/// A group whose chosen shape glides to the new choice: `content`'s button marked
/// [`Button::chosen`] is the `key`th choice; when `key` changes the shape travels there
/// from wherever it is. A group that only moved or resized takes its shape along at once.
/// At rest the chosen button draws itself.
pub fn glide<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    key: Option<usize>,
    pill: Pill,
) -> Element<'a, Message> {
    Element::new(Glide {
        content: content.into(),
        key,
        pill,
    })
}

/// What a chosen button tells the group's `operate` walk.
struct Mark;

#[derive(Default)]
struct Find(Option<Rectangle>);

impl Operation for Find {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn custom(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn std::any::Any) {
        if self.0.is_none() && state.is::<Mark>() {
            self.0 = Some(bounds);
        }
    }
}

/// Where the shape is, from the group's corner.
#[derive(Default)]
struct Travel {
    key: Option<usize>,
    from: Rectangle,
    to: Rectangle,
    start: Option<Instant>,
    /// Of the way, at the last frame (eased).
    at: f32,
}

impl Travel {
    fn now(&self) -> Rectangle {
        let (a, b, t) = (self.from, self.to, self.at);
        let l = |a: f32, b: f32| a + (b - a) * t;
        Rectangle {
            x: l(a.x, b.x),
            y: l(a.y, b.y),
            width: l(a.width, b.width),
            height: l(a.height, b.height),
        }
    }
}

struct Glide<'a, Message> {
    content: Element<'a, Message>,
    key: Option<usize>,
    pill: Pill,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Glide<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Travel>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Travel::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        (self.content.as_widget_mut()).layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        (self.content.as_widget_mut()).operate(&mut tree.children[0], layout, renderer, operation);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        (self.content.as_widget_mut()).update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let mut find = Find::default();
        (self.content.as_widget_mut()).operate(&mut tree.children[0], layout, renderer, &mut find);
        let travel = tree.state.downcast_mut::<Travel>();
        let origin = layout.position();
        let to = (find.0).map(|r| r - Vector::new(origin.x, origin.y));
        if travel.key != self.key {
            let from = travel.now();
            let both = travel.key.is_some() && self.key.is_some() && to.is_some();
            travel.start = (both && !motion::reduced()).then_some(*now);
            travel.from = from;
            travel.key = self.key;
        }
        travel.to = to.unwrap_or_default();
        travel.at = 1.0;
        if let Some(start) = travel.start {
            travel.at = motion::progress(start, *now, SELECT, Curve::Standard);
            match motion::done(start, *now, SELECT) < 1.0 {
                true => shell.request_redraw_at(*now + FRAME),
                false => travel.start = None,
            }
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let travel = tree.state.downcast_ref::<Travel>();
        let moving = travel.start.is_some();
        let before = GLIDING.replace(moving);
        (self.content.as_widget()).draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        GLIDING.set(before);
        if !moving {
            return;
        }
        // (over the group's own fills; the glyphs and words are drawn over every quad)
        use iced::advanced::Renderer as _;
        let origin = layout.position();
        let r = travel.now() + Vector::new(origin.x, origin.y);
        let quad = |bounds: Rectangle, radius: f32, edge: Color| renderer::Quad {
            bounds,
            border: Border::default()
                .rounded(radius)
                .width(len(1.0))
                .color(edge),
            ..renderer::Quad::default()
        };
        renderer.fill_quad(
            quad(r, self.pill.radius, (self.pill.edge)()),
            (self.pill.fill)(),
        );
        if let Some(bar) = self.pill.bar {
            let x = match bar.rtl {
                true => r.x + r.width - bar.inset - bar.size.width,
                false => r.x + bar.inset,
            };
            let y = r.y + (r.height - bar.size.height) / 2.0;
            renderer.fill_quad(
                quad(
                    Rectangle::new(Point::new(x, y), bar.size),
                    bar.size.width,
                    Color::TRANSPARENT,
                ),
                (bar.colour)(),
            );
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        (self.content.as_widget()).mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        (self.content.as_widget_mut()).overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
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

    /// Every hover fade of every theme stays a colour (0..=1): rounding took Midnight's white tint
    /// over a quiet card to 1.0000001, and the renderer panicked (the laptop crashes, 2026-12-30).
    #[test]
    fn a_hover_fade_never_leaves_the_colours() {
        let mut bad = Vec::new();
        for theme in themes::THEMES {
            themes::set(theme);
            let k = c();
            let clear = Color::TRANSPARENT;
            let fills = [
                k.card_idle,
                k.card_selected,
                k.widget,
                k.elevated,
                k.elevated_hover,
                k.track,
                k.hover,
                k.keycap,
                k.accent,
                k.accent_soft,
                k.rim,
                k.divider,
                k.text,
                k.text_sub,
                k.text_muted,
                hover(),
                tint_hover(),
                chosen(),
                chosen_hover(),
                chosen_edge(),
                focus(),
                themes::soft(),
                clear,
            ];
            let look = |f: Color| iced::widget::button::Style {
                background: Some(f.into()),
                text_color: f,
                border: Border::default().width(1).color(f),
                ..Default::default()
            };
            for (i, a) in fills.iter().enumerate() {
                for (j, b) in fills.iter().enumerate() {
                    for t in 0..=64 {
                        let s = blend(look(*a), look(*b), t as f32 / 64.0);
                        let v = s.text_color;
                        if [v.r, v.g, v.b, v.a]
                            .iter()
                            .any(|v| !(0.0..=1.0).contains(v))
                        {
                            bad.push(format!("{} {i}->{j} at {t}: {v:?}", theme.id));
                        }
                    }
                }
            }
        }
        themes::set(&SAPPHIRE);
        assert!(
            bad.is_empty(),
            "{} bad: {:#?}",
            bad.len(),
            &bad[..bad.len().min(400)]
        );
    }

    /// Two icon buttons in a row; the pointer on the first is `ON`, away from both `AWAY`.
    fn two() -> Element<'static, ()> {
        let one = || icon_button('\u{e0a2}', Button::default(), Some(()));
        iced::widget::row![one(), one()].spacing(40).into()
    }
    const ON: Option<iced::Point> = Some(iced::Point::new(17.0, 17.0));
    const AWAY: Option<iced::Point> = Some(iced::Point::new(17.0, 80.0));
    /// A pixel inside the first tile, off its glyph.
    fn fill_at(px: &[u8]) -> [u8; 4] {
        let at = (17 * 200 + 5) * 4;
        [px[at], px[at + 1], px[at + 2], px[at + 3]]
    }

    /// M-01: hover fades in over 80 ms and out over 120, turns back from where it is, repaints
    /// its own tile only, and no frame is asked for once it is still.
    #[test]
    fn m01_hover_fades_in_and_out_and_the_clock_stops() {
        use crate::shared::kit::testing::shot::Window;
        let mut w = Window::new(Size::new(200.0, 100.0), 1.0);
        let rest = w.frame(two(), 0, AWAY, &[]);
        assert!(!rest.moving, "nothing moves by itself");
        let start = w.frame(two(), 1000, ON, &[]);
        assert!(start.moving);
        assert_eq!(fill_at(&start.px), fill_at(&rest.px), "starts from rest");
        let mid = w.frame(two(), 1040, ON, &[]);
        let end = w.frame(two(), 1080, ON, &[]);
        assert!(mid.moving && !end.moving, "80 ms, then still");
        let (r, m, e) = (fill_at(&rest.px), fill_at(&mid.px), fill_at(&end.px));
        assert!(r != m && m != e && r != e, "{r:?} {m:?} {e:?}");
        assert!(
            mid.damage.iter().all(|d| d.x + d.width < 40.0),
            "only the hovered tile: {:?}",
            mid.damage
        );
        // out: 120 ms
        let out = w.frame(two(), 2000, AWAY, &[]);
        assert_eq!(fill_at(&out.px), e, "leaves from where it is");
        assert!(w.frame(two(), 2080, AWAY, &[]).moving);
        let gone = w.frame(two(), 2120, AWAY, &[]);
        assert!(!gone.moving);
        assert_eq!(gone.px, rest.px, "as never hovered");
        // interrupted half-way in: back from there, no jump
        w.frame(two(), 3000, ON, &[]);
        let half = fill_at(&w.frame(two(), 3040, ON, &[]).px);
        let turned = w.frame(two(), 3040, AWAY, &[]);
        assert_eq!(fill_at(&turned.px), half);
        assert_eq!(w.frame(two(), 3200, AWAY, &[]).px, rest.px);
    }

    /// M-01: with the system's reduced motion the hover is there at once.
    #[test]
    fn m01_reduced_motion_hover_is_instant() {
        use crate::shared::kit::testing::shot::Window;
        let mut w = Window::new(Size::new(200.0, 100.0), 1.0);
        crate::shared::kit::motion::set_reduced(true);
        let rest = w.frame(two(), 0, AWAY, &[]);
        let on = w.frame(two(), 10, ON, &[]);
        let later = w.frame(two(), 500, ON, &[]);
        crate::shared::kit::motion::set_reduced(false);
        assert!(!on.moving && on.px == later.px && on.px != rest.px);
    }

    /// M-01: a button that appears under a still pointer is simply hovered.
    #[test]
    fn m01_a_button_appearing_under_the_pointer_does_not_move() {
        use crate::shared::kit::testing::shot::Window;
        let mut w = Window::new(Size::new(200.0, 100.0), 1.0);
        let first = w.frame(two(), 0, ON, &[]);
        assert!(!first.moving);
        assert_eq!(w.frame(two(), 500, ON, &[]).px, first.px);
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
