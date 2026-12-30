//! A window's whole look changing (another colour theme) as one soft fade: a picture of how it
//! looked goes clear over how it looks. The new look is drawn once, into a picture; each frame of
//! the fade then lays two pictures, not the window's widgets, so it is as smooth on a big window.
//! The widgets under it are live: a click lands on what is there.
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use iced::advanced::graphics::Viewport;
use iced::advanced::image::{FilterMethod, Handle, Image, Renderer as _};
use iced::advanced::layout::Layout;
use iced::advanced::widget::Tree;
use iced::advanced::{Clipboard, Renderer as _, Shell, renderer};
use iced::{Color, Element, Event, Pixels, Point, Rectangle, Size, Vector, mouse, window};

use super::motion::{self, Curve};
use super::wrap;

/// How long a new look takes to come through.
pub const LONG: Duration = Duration::from_millis(220);

/// A window's fade from the look in a picture of it.
#[derive(Clone)]
pub struct Fade(Rc<Inner>);

struct Inner {
    old: Handle,
    /// Its size, physical px, and the window's scale.
    size: Size<u32>,
    scale: f32,
    /// How the window looks now, drawn at the first frame; and when that was.
    new: RefCell<Option<Handle>>,
    start: Cell<Option<Instant>>,
}

impl Fade {
    /// From `shot`, the window as it was.
    pub fn from(shot: window::Screenshot) -> Fade {
        Fade(Rc::new(Inner {
            old: Handle::from_rgba(shot.size.width, shot.size.height, shot.rgba),
            size: shot.size,
            scale: shot.scale_factor,
            new: RefCell::new(None),
            start: Cell::new(None),
        }))
    }

    /// How far the new look has come through (0..1).
    fn at(&self, now: Instant) -> f32 {
        (self.0.start.get()).map_or(0.0, |t| motion::progress(t, now, LONG, Curve::Ease))
    }
}

/// `content`, a window's whole view, coming through `fade`.
pub fn through<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    fade: Option<Fade>,
) -> Element<'a, Message> {
    match fade {
        Some(fade) => wrap::wrap(content, fade),
        None => content.into(),
    }
}

impl<Message> wrap::Hook<Message> for Fade {
    fn update(
        &mut self,
        content: &mut Element<'_, Message>,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && self.at(*now) < 1.0
        {
            shell.request_redraw();
        }
        content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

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
        let (inner, page) = (&self.0, layout.bounds());
        let (w, h) = (inner.size.width as f32, inner.size.height as f32);
        let at = Rectangle::with_size(Size::new(w / inner.scale, h / inner.scale));
        // (Windows cuts a window's last row off: its page is a row shorter, `shape::shift_for`)
        let near = |v: f32, px: f32| (v * inner.scale - px).abs() <= 2.0;
        let same = near(page.width, w) && near(page.height, h);
        let shown = self.at(Instant::now());
        let draw = |renderer: &mut iced::Renderer| {
            (content.as_widget()).draw(tree, renderer, theme, style, layout, cursor, viewport);
        };
        // (another size meanwhile: the picture is of a window that is gone)
        if shown >= 1.0 || !same {
            draw(renderer);
            return;
        }
        if inner.new.borrow().is_none() {
            let mut apart = iced::Renderer::new(super::text::ui_font(), Pixels(16.0));
            draw(&mut apart);
            let (w, h) = (inner.size.width, inner.size.height);
            let now = pixels(&mut apart, (w, h), inner.scale, Color::BLACK);
            *inner.new.borrow_mut() = Some(Handle::from_rgba(w, h, now));
            inner.start.set(Some(Instant::now()));
        }
        let new = inner.new.borrow().clone();
        let mut lay = |picture: Handle, opacity: f32| {
            let image = Image {
                filter_method: FilterMethod::Nearest,
                opacity,
                ..Image::new(picture)
            };
            renderer.draw_image(image, at, at);
        };
        if let Some(new) = new {
            lay(new, 1.0);
        }
        lay(inner.old.clone(), 1.0 - shown);
    }
}

/// `content` (a panel over a page) on its way in or out, `open` (0..1): so far clear, and so far
/// above its place. It is drawn into a picture a frame; at 1 it is itself.
pub fn dropping<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    open: f32,
    scale: f32,
) -> Element<'a, Message> {
    match open < 1.0 {
        true => wrap::wrap(content, Dropping { open, scale }),
        false => content.into(),
    }
}

struct Dropping {
    open: f32,
    scale: f32,
}

impl<Message> wrap::Hook<Message> for Dropping {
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
        // (what it draws is its first child's: the panel in its full-width row)
        let k = self.scale;
        let panel = layout.children().next().unwrap_or(layout).bounds();
        let Some(seen) = panel.expand(24.0).intersection(viewport) else {
            return;
        };
        let whole = |v: f32| (v * k).round() / k;
        let at = Point::new(whole(seen.x), whole(seen.y));
        let size = (
            (seen.width * k).round() as u32,
            (seen.height * k).round() as u32,
        );
        if self.open <= 0.0 || size.0 == 0 || size.1 == 0 {
            return;
        }
        let mut apart = iced::Renderer::new(super::text::ui_font(), Pixels(16.0));
        apart.with_translation(Vector::new(-at.x, -at.y), |apart| {
            (content.as_widget()).draw(tree, apart, theme, style, layout, cursor, viewport);
        });
        let mut px = pixels(&mut apart, size, k, Color::TRANSPARENT);
        // (a picture's colours are not multiplied by its alpha)
        for p in px.as_chunks_mut::<4>().0 {
            let a = u16::from(p[3]);
            if a != 0 && a != 255 {
                for v in &mut p[..3] {
                    *v = (u16::from(*v) * 255 / a).min(255) as u8;
                }
            }
        }
        let image = Image {
            filter_method: FilterMethod::Nearest,
            opacity: self.open,
            ..Image::new(Handle::from_rgba(size.0, size.1, px))
        };
        let up = whole(motion::DROP_BY * (1.0 - self.open));
        let to = Rectangle::new(
            Point::new(at.x, at.y - up),
            Size::new(size.0 as f32 / k, size.1 as f32 / k),
        );
        renderer.with_layer(to, |renderer| renderer.draw_image(image, to, to));
    }
}

/// What `renderer` was told to draw, as `width` x `height` physical px over `scale`, on
/// `background`: RGBA, premultiplied.
pub fn pixels(
    renderer: &mut iced::Renderer,
    (width, height): (u32, u32),
    scale: f32,
    background: Color,
) -> Vec<u8> {
    let mut pixmap = tiny_skia::Pixmap::new(width, height).unwrap();
    let mut mask = tiny_skia::Mask::new(width, height).unwrap();
    let viewport = Viewport::with_physical_size(Size::new(width, height), scale);
    let all = Rectangle::with_size(Size::new(width as f32, height as f32));
    renderer.draw(
        &mut pixmap.as_mut(),
        &mut mask,
        &viewport,
        &[all],
        background,
    );
    // iced draws B, G, R, A.
    let mut px = pixmap.take();
    for p in px.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    px
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A panel on its way in is so far clear and so far above its place; at the end it is itself.
    #[test]
    fn a_dropping_panel_is_clear_and_above_its_place() {
        let row = |open: f32| {
            let panel = container(Space::new())
                .width(40)
                .height(40)
                .style(|_| container::background(Color::WHITE));
            let row: Element<'_, ()> = container(panel).padding(20).into();
            let view = container(dropping(row, open, 1.0))
                .width(iced::Fill)
                .height(iced::Fill)
                .style(|_| container::background(Color::BLACK));
            let px = crate::shared::kit::testing::shot::render(view.into(), 80, 80);
            (0..80).map(|y| px[(y * 80 + 40) * 4]).collect::<Vec<u8>>()
        };
        let first = |c: &[u8]| c.iter().position(|v| *v > 20).unwrap();
        let (half, there) = (row(0.5), row(1.0));
        assert_eq!((first(&there), there[40]), (20, 255));
        assert_eq!(first(&half), 20 - (motion::DROP_BY / 2.0) as usize);
        assert!((110..145).contains(&half[30]), "{}", half[30]);
        assert!(row(0.0).iter().all(|v| *v == 0));
    }
    use crate::shared::kit::testing::shot::Window;
    use iced::widget::{Space, container};

    fn page<'a>(grey: u8) -> Element<'a, ()> {
        container(Space::new())
            .width(iced::Fill)
            .height(iced::Fill)
            .style(move |_| container::background(Color::from_rgb8(grey, grey, grey)))
            .into()
    }

    /// The old look goes over into the new one bit by bit, and then only the new one is there.
    #[test]
    fn the_old_look_fades_into_the_new_one() {
        motion::set_reduced(false);
        let size = Size::new(60.0, 40.0);
        let old = [200u8, 200, 200, 255].repeat(60 * 40);
        let fade = Fade::from(window::Screenshot::new(old, Size::new(60, 40), 1.0));
        let mut w = Window::new(size, 1.0);
        let mut seen = Vec::new();
        let mut frame = |t: u64| {
            // (a row shorter than its window, as on Windows)
            let page = container(through(page(20), Some(fade.clone())));
            let page = page.padding(iced::Padding::ZERO.bottom(1));
            let f = w.frame(page.into(), t, None, &[]);
            seen.push(f.px[(20 * 60 + 30) * 4]);
            f.moving
        };
        assert!(frame(0), "frames are asked for");
        fade.0.start.set(Some(Instant::now() - LONG / 2));
        frame(110);
        fade.0.start.set(Some(Instant::now() - LONG));
        frame(300);
        assert!(seen[0] >= 195 && seen[2] == 20, "{seen:?}");
        assert!((30..190).contains(&seen[1]), "{seen:?}");
    }
}
