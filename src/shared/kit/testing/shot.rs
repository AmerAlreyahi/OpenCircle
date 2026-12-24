//! Headless renders for tests: an `Element` to RGBA pixels, and to a PNG when
//! `OPENCIRCLE_RENDER_DIR` is set.
use iced::advanced::{graphics::Viewport, mouse, renderer};
use iced::{Color, Element, Pixels, Rectangle, Size, Theme};
use iced_runtime::user_interface::{Cache, UserInterface};

/// A renderer as the app's: its fonts loaded, the UI font by default.
pub fn renderer() -> iced::Renderer {
    super::super::text::load();
    iced::Renderer::new(super::super::text::ui_font(), Pixels(16.0))
}

pub fn render<Message>(view: Element<'_, Message>, width: u32, height: u32) -> Vec<u8> {
    crate::app::offscreen::paint(
        view,
        &mut renderer(),
        (width, height),
        1.0,
        crate::shared::kit::themes::c().bg,
    )
}

/// The drawn width of what stands on the window: first to last column holding a pixel unlike the
/// top-left one (the window's), over `height` rows of `px` (RGBA, `width` wide).
pub fn ink_width(px: &[u8], width: usize, height: usize) -> usize {
    let cols: Vec<usize> = (0..width)
        .filter(|&x| (0..height).any(|y| px[(y * width + x) * 4..][..4] != px[..4]))
        .collect();
    cols.last().map_or(0, |l| l - cols[0] + 1)
}

/// The drawn width of `view` set 20 px in from the corner of a `width` x `height` window.
pub fn drawn_width<Message>(view: Element<'_, Message>, width: usize, height: usize) -> usize {
    let px = render(
        iced::widget::container(view).padding(20).into(),
        width as u32,
        height as u32,
    );
    ink_width(&px, width, height)
}

/// `view` drawn whole, then drawn again over it within
/// `damage` only, as a window redraws what changed: (first, second).
pub fn render_twice<Message>(
    view: Element<'_, Message>,
    width: u32,
    height: u32,
    damage: Rectangle,
) -> (Vec<u8>, Vec<u8>) {
    let mut renderer = renderer();
    let size = Size::new(width as f32, height as f32);
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let style = renderer::Style {
        text_color: Color::WHITE,
    };
    ui.draw(
        &mut renderer,
        &Theme::Dark,
        &style,
        mouse::Cursor::Unavailable,
    );
    let mut pixmap = tiny_skia::Pixmap::new(width, height).unwrap();
    let mut mask = tiny_skia::Mask::new(width, height).unwrap();
    let viewport = Viewport::with_physical_size(Size::new(width, height), 1.0);
    let background = crate::shared::kit::themes::c().bg;
    // iced draws B, G, R, A.
    let rgba = |p: &tiny_skia::Pixmap| -> Vec<u8> {
        (p.data().as_chunks::<4>().0.iter())
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect()
    };
    let all = Rectangle::with_size(size);
    renderer.draw(
        &mut pixmap.as_mut(),
        &mut mask,
        &viewport,
        &[all],
        background,
    );
    let first = rgba(&pixmap);
    renderer.draw(
        &mut pixmap.as_mut(),
        &mut mask,
        &viewport,
        &[damage],
        background,
    );
    (first, rgba(&pixmap))
}

/// `view` after `events` (a hover, a press, a click that focuses), drawn whole
/// with the cursor at `cursor` and its widgets' status as a window shows it
/// (a redraw request ends the events: buttons take their status from it).
/// The picture at rest (a golden is a still picture): motion off while the guard lives.
pub fn still() -> impl Drop {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            crate::shared::kit::motion::set_reduced(self.0);
        }
    }
    let back = Back(crate::shared::kit::motion::reduced());
    crate::shared::kit::motion::set_reduced(true);
    back
}

pub fn render_with<Message>(
    view: Element<'_, Message>,
    size: Size,
    cursor: Option<iced::Point>,
    events: &[iced::Event],
) -> Vec<u8> {
    let _still = still();
    use iced::{Event, window};
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let cursor = cursor.map_or(mouse::Cursor::Unavailable, mouse::Cursor::Available);
    let mut events = events.to_vec();
    events.push(Event::Window(window::Event::RedrawRequested(
        std::time::Instant::now(),
    )));
    let mut messages = Vec::new();
    ui.update(
        &events,
        cursor,
        &mut renderer,
        &mut iced::advanced::clipboard::Null,
        &mut messages,
    );
    let style = renderer::Style {
        text_color: Color::WHITE,
    };
    ui.draw(&mut renderer, &Theme::Dark, &style, cursor);
    let (w, h) = (size.width as u32, size.height as u32);
    let mut pixmap = tiny_skia::Pixmap::new(w, h).unwrap();
    let mut mask = tiny_skia::Mask::new(w, h).unwrap();
    renderer.draw(
        &mut pixmap.as_mut(),
        &mut mask,
        &Viewport::with_physical_size(Size::new(w, h), 1.0),
        &[Rectangle::with_size(size)],
        crate::shared::kit::themes::c().bg,
    );
    // iced draws B, G, R, A.
    (pixmap.data().as_chunks::<4>().0.iter())
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect()
}

/// `views` drawn one after another into one window at `scale` (logical
/// `size`), each frame redrawn only where its layers differ from the frame
/// before, as the window compositor does (`iced_tiny_skia::window::compositor`).
/// Returns (the last frame's pixels, the last view drawn whole).
pub fn redrawn<'a, Message: 'a>(
    mut views: impl FnMut(usize) -> Option<Element<'a, Message>>,
    size: Size,
    scale: f32,
) -> (Vec<u8>, Vec<u8>) {
    use iced::advanced::graphics::damage;
    let mut renderer = renderer();
    let (w, h) = (
        (size.width * scale).round() as u32,
        (size.height * scale).round() as u32,
    );
    let viewport = Viewport::with_physical_size(Size::new(w, h), scale);
    let mut mask = tiny_skia::Mask::new(w, h).unwrap();
    let background = crate::shared::kit::themes::c().bg;
    let all = Rectangle::with_size(size);
    let style = renderer::Style {
        text_color: Color::WHITE,
    };
    let rgba = |p: &tiny_skia::Pixmap| -> Vec<u8> {
        (p.data().as_chunks::<4>().0.iter())
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect()
    };
    let (mut window, mut fresh) = (tiny_skia::Pixmap::new(w, h).unwrap(), None);
    let mut last: Option<Vec<iced_tiny_skia::Layer>> = None;
    let mut i = 0;
    while let Some(view) = views(i) {
        let ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
        let mut ui = ui;
        ui.draw(
            &mut renderer,
            &Theme::Dark,
            &style,
            mouse::Cursor::Unavailable,
        );
        let layers = renderer.layers().to_vec();
        let changed = match &last {
            Some(last) => iced_tiny_skia::Layer::frame_damage(last, &layers),
            None => vec![all],
        };
        let changed = damage::group(changed, all);
        if !changed.is_empty() {
            renderer.draw(
                &mut window.as_mut(),
                &mut mask,
                &viewport,
                &changed,
                background,
            );
        }
        let mut whole = tiny_skia::Pixmap::new(w, h).unwrap();
        renderer.draw(
            &mut whole.as_mut(),
            &mut mask,
            &viewport,
            &[all],
            background,
        );
        fresh = Some(rgba(&whole));
        last = Some(layers);
        i += 1;
    }
    (rgba(&window), fresh.unwrap_or_default())
}

/// The time each of `views` takes to reach the pixels, as a window does it: build the
/// user interface (layout), draw it (the widget tree), and rasterise only the damaged
/// part (the CPU renderer). Milliseconds: (layout + draw, raster) per frame, one renderer
/// for all (its picture cache is warm from the second frame on). Measurements only.
pub fn frame_times<'a, Message: 'a>(
    mut views: impl FnMut(usize) -> Option<Element<'a, Message>>,
    size: Size,
) -> Vec<(f64, f64)> {
    use iced::advanced::graphics::damage;
    let mut renderer = renderer();
    let (w, h) = (size.width.round() as u32, size.height.round() as u32);
    let viewport = Viewport::with_physical_size(Size::new(w, h), 1.0);
    let mut mask = tiny_skia::Mask::new(w, h).unwrap();
    let background = crate::shared::kit::themes::c().bg;
    let all = Rectangle::with_size(size);
    let style = renderer::Style {
        text_color: Color::WHITE,
    };
    let mut window = tiny_skia::Pixmap::new(w, h).unwrap();
    let (mut last, mut out) = (None::<Vec<iced_tiny_skia::Layer>>, Vec::new());
    let mut i = 0;
    loop {
        let t0 = std::time::Instant::now();
        let Some(view) = views(i) else { break };
        let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
        ui.draw(
            &mut renderer,
            &Theme::Dark,
            &style,
            mouse::Cursor::Unavailable,
        );
        let t1 = std::time::Instant::now();
        let layers = renderer.layers().to_vec();
        let changed = match &last {
            Some(last) => iced_tiny_skia::Layer::frame_damage(last, &layers),
            None => vec![all],
        };
        let changed = damage::group(changed, all);
        if !changed.is_empty() {
            renderer.draw(
                &mut window.as_mut(),
                &mut mask,
                &viewport,
                &changed,
                background,
            );
        }
        let t2 = std::time::Instant::now();
        out.push(((t1 - t0).as_secs_f64() * 1e3, (t2 - t1).as_secs_f64() * 1e3));
        last = Some(layers);
        i += 1;
    }
    out
}

/// One frame of `frames_of`: layout + draw and raster milliseconds, and what was redrawn.
pub struct Frame {
    pub draw_ms: f64,
    pub raster_ms: f64,
    /// The part of `raster_ms` spent finding the damage (cloning the layers and comparing them).
    pub damage_ms: f64,
    pub damage: Vec<Rectangle>,
}

/// `steps` frames as a window draws them: the user interface kept between frames (the widget
/// states, paragraphs and image handles of an unchanged part stay the same objects, so the
/// damage is what a window really repaints), `step(i, show)` changes the state and `show`s the
/// view (once). Only the damaged part is rastered.
pub fn frames_of<Message>(
    size: Size,
    steps: usize,
    mut step: impl FnMut(usize, &mut dyn for<'x> FnMut(Element<'x, Message>)),
) -> Vec<Frame> {
    use iced::advanced::graphics::damage;
    let mut renderer = renderer();
    let (w, h) = (size.width.round() as u32, size.height.round() as u32);
    let viewport = Viewport::with_physical_size(Size::new(w, h), 1.0);
    let mut mask = tiny_skia::Mask::new(w, h).unwrap();
    let background = crate::shared::kit::themes::c().bg;
    let all = Rectangle::with_size(size);
    let style = renderer::Style {
        text_color: Color::WHITE,
    };
    let mut window = tiny_skia::Pixmap::new(w, h).unwrap();
    let mut cache = Cache::default();
    let (mut last, mut out) = (None::<Vec<iced_tiny_skia::Layer>>, Vec::new());
    for i in 0..steps {
        let t0 = std::time::Instant::now();
        let mut shown = false;
        step(i, &mut |view| {
            shown = true;
            let mut ui =
                UserInterface::build(view, size, std::mem::take(&mut cache), &mut renderer);
            ui.draw(
                &mut renderer,
                &Theme::Dark,
                &style,
                mouse::Cursor::Unavailable,
            );
            cache = ui.into_cache();
        });
        if !shown {
            break;
        }
        let t1 = std::time::Instant::now();
        let layers = renderer.layers().to_vec();
        let changed = match &last {
            Some(last) => iced_tiny_skia::Layer::frame_damage(last, &layers),
            None => vec![all],
        };
        let changed = damage::group(changed, all);
        let t_damage = std::time::Instant::now();
        if !changed.is_empty() {
            renderer.draw(
                &mut window.as_mut(),
                &mut mask,
                &viewport,
                &changed,
                background,
            );
        }
        let t2 = std::time::Instant::now();
        out.push(Frame {
            draw_ms: (t1 - t0).as_secs_f64() * 1e3,
            raster_ms: (t2 - t1).as_secs_f64() * 1e3,
            damage_ms: (t_damage - t1).as_secs_f64() * 1e3,
            damage: changed,
        });
        last = Some(layers);
    }
    out
}

/// What the window compositor would redraw for each of `views` after the one
/// before (logical px, grouped as it groups them); the first: the whole window.
pub fn damage<'a, Message: 'a>(
    mut views: impl FnMut(usize) -> Option<Element<'a, Message>>,
    size: Size,
) -> Vec<Vec<Rectangle>> {
    use iced::advanced::graphics::damage;
    let mut renderer = renderer();
    let all = Rectangle::with_size(size);
    let style = renderer::Style {
        text_color: Color::WHITE,
    };
    let (mut last, mut out) = (None::<Vec<iced_tiny_skia::Layer>>, Vec::new());
    let mut i = 0;
    while let Some(view) = views(i) {
        let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
        ui.draw(
            &mut renderer,
            &Theme::Dark,
            &style,
            mouse::Cursor::Unavailable,
        );
        let layers = renderer.layers().to_vec();
        let changed = match &last {
            Some(last) => iced_tiny_skia::Layer::frame_damage(last, &layers),
            None => vec![all],
        };
        out.push(damage::group(changed, all));
        last = Some(layers);
        i += 1;
    }
    out
}

/// A window kept open over time, as the app runs it: the widget states live on, each frame gets
/// its `RedrawRequested` at its own time, and only the damaged part is rastered. For motion.
pub struct Window {
    renderer: iced::Renderer,
    cache: Cache,
    last: Option<Vec<iced_tiny_skia::Layer>>,
    pixmap: tiny_skia::Pixmap,
    mask: tiny_skia::Mask,
    size: Size,
    scale: f32,
    start: std::time::Instant,
}

/// One frame of a [`Window`].
pub struct Moment {
    /// Its widgets asked for another frame: a clock still runs.
    pub moving: bool,
    /// Messages the events sent.
    pub sent: usize,
    pub damage: Vec<Rectangle>,
    /// The whole window after it (RGBA).
    pub px: Vec<u8>,
}

impl Window {
    pub fn new(size: Size, scale: f32) -> Window {
        let (w, h) = (
            (size.width * scale).round() as u32,
            (size.height * scale).round() as u32,
        );
        Window {
            renderer: renderer(),
            cache: Cache::default(),
            last: None,
            pixmap: tiny_skia::Pixmap::new(w, h).unwrap(),
            mask: tiny_skia::Mask::new(w, h).unwrap(),
            size,
            scale,
            start: std::time::Instant::now(),
        }
    }

    /// The frame `ms` after the window opened: the pointer at `at`, after `events`.
    pub fn frame<Message>(
        &mut self,
        view: Element<'_, Message>,
        ms: u64,
        at: Option<iced::Point>,
        events: &[iced::Event],
    ) -> Moment {
        use iced::advanced::graphics::damage;
        let cursor = at.map_or(mouse::Cursor::Unavailable, mouse::Cursor::Available);
        let mut ui = UserInterface::build(
            view,
            self.size,
            std::mem::take(&mut self.cache),
            &mut self.renderer,
        );
        let now = self.start + std::time::Duration::from_millis(ms);
        let mut events = events.to_vec();
        events.push(iced::Event::Window(iced::window::Event::RedrawRequested(
            now,
        )));
        let mut clipboard = iced::advanced::clipboard::Null;
        let mut messages = Vec::new();
        let (state, _) = ui.update(
            &events,
            cursor,
            &mut self.renderer,
            &mut clipboard,
            &mut messages,
        );
        let moving = !matches!(
            state,
            iced_runtime::user_interface::State::Updated {
                redraw_request: iced::window::RedrawRequest::Wait,
                ..
            }
        );
        let style = renderer::Style {
            text_color: Color::WHITE,
        };
        ui.draw(&mut self.renderer, &Theme::Dark, &style, cursor);
        self.cache = ui.into_cache();
        let layers = self.renderer.layers().to_vec();
        let all = Rectangle::with_size(self.size);
        let changed = match &self.last {
            Some(last) => iced_tiny_skia::Layer::frame_damage(last, &layers),
            None => vec![all],
        };
        let changed = damage::group(changed, all);
        if !changed.is_empty() {
            let (w, h) = (self.pixmap.width(), self.pixmap.height());
            let viewport = Viewport::with_physical_size(Size::new(w, h), self.scale);
            self.renderer.draw(
                &mut self.pixmap.as_mut(),
                &mut self.mask,
                &viewport,
                &changed,
                crate::shared::kit::themes::c().bg,
            );
        }
        self.last = Some(layers);
        Moment {
            moving,
            sent: messages.len(),
            damage: changed,
            // iced draws B, G, R, A
            px: (self.pixmap.data().as_chunks::<4>().0.iter())
                .flat_map(|p| [p[2], p[1], p[0], p[3]])
                .collect(),
        }
    }
}

/// The messages one left click at `at` produces (press then release) in `view`.
pub fn click<Message>(view: Element<'_, Message>, size: Size, at: iced::Point) -> Vec<Message> {
    use iced::advanced::clipboard;
    use iced::{Event, mouse::Button, mouse::Event as Mouse};
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut messages = Vec::new();
    let events = [
        Event::Mouse(Mouse::CursorMoved { position: at }),
        Event::Mouse(Mouse::ButtonPressed(Button::Left)),
        Event::Mouse(Mouse::ButtonReleased(Button::Left)),
    ];
    ui.update(
        &events,
        mouse::Cursor::Available(at),
        &mut renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    messages
}

/// The messages the pointer produces by coming to `at` in `view` (no button).
pub fn hover<Message>(view: Element<'_, Message>, size: Size, at: iced::Point) -> Vec<Message> {
    use iced::advanced::clipboard;
    use iced::{Event, mouse::Event as Mouse};
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut messages = Vec::new();
    ui.update(
        &[Event::Mouse(Mouse::CursorMoved { position: at })],
        mouse::Cursor::Available(at),
        &mut renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    messages
}

/// The mouse cursor `view` asks for with the pointer at `at`.
pub fn cursor_at<Message>(
    view: Element<'_, Message>,
    size: Size,
    at: iced::Point,
) -> mouse::Interaction {
    use iced_runtime::user_interface::State;
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let (state, _) = ui.update(
        &[iced::Event::Mouse(mouse::Event::CursorMoved {
            position: at,
        })],
        mouse::Cursor::Available(at),
        &mut renderer,
        &mut iced::advanced::clipboard::Null,
        &mut Vec::new(),
    );
    match state {
        State::Updated {
            mouse_interaction, ..
        } => mouse_interaction,
        State::Outdated => mouse::Interaction::None,
    }
}

/// The messages of a left press at `from` and a move to `to` (the button stays down).
pub fn press_move<Message>(
    view: Element<'_, Message>,
    size: Size,
    from: iced::Point,
    to: iced::Point,
) -> Vec<Message> {
    use iced::advanced::clipboard;
    use iced::{Event, mouse::Button, mouse::Event as Mouse};
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut messages = Vec::new();
    // (the press with the cursor at `from`, then the move with it at `to`)
    ui.update(
        &[
            Event::Mouse(Mouse::CursorMoved { position: from }),
            Event::Mouse(Mouse::ButtonPressed(Button::Left)),
        ],
        mouse::Cursor::Available(from),
        &mut renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    ui.update(
        &[Event::Mouse(Mouse::CursorMoved { position: to })],
        mouse::Cursor::Available(to),
        &mut renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    messages
}

/// The messages of the wheel turned `lines` notches (up = positive) at `at` in `view`.
pub fn wheel<Message>(
    view: Element<'_, Message>,
    size: Size,
    at: iced::Point,
    lines: f32,
) -> Vec<Message> {
    use iced::advanced::clipboard;
    use iced::{Event, mouse::Event as Mouse, mouse::ScrollDelta};
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut messages = Vec::new();
    ui.update(
        &[
            Event::Mouse(Mouse::CursorMoved { position: at }),
            Event::Mouse(Mouse::WheelScrolled {
                delta: ScrollDelta::Lines { x: 0.0, y: lines },
            }),
        ],
        mouse::Cursor::Available(at),
        &mut renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    messages
}

/// `press_move` in a window whose scroll area `id` was scrolled to `offset` first.
pub fn press_move_scrolled<Message>(
    view: Element<'_, Message>,
    size: Size,
    scrolled: (&'static str, iced::Vector),
    from: iced::Point,
    to: iced::Point,
) -> Vec<Message> {
    use iced::advanced::clipboard;
    use iced::advanced::widget::{Id, operation::scrollable::scroll_to};
    use iced::widget::scrollable::AbsoluteOffset;
    use iced::{Event, mouse::Button, mouse::Event as Mouse};
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut op = scroll_to(
        Id::new(scrolled.0),
        AbsoluteOffset {
            x: Some(scrolled.1.x),
            y: Some(scrolled.1.y),
        },
    );
    ui.operate(&renderer, &mut op);
    let mut messages = Vec::new();
    ui.update(
        &[
            Event::Mouse(Mouse::CursorMoved { position: from }),
            Event::Mouse(Mouse::ButtonPressed(Button::Left)),
        ],
        mouse::Cursor::Available(from),
        &mut renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    ui.update(
        &[Event::Mouse(Mouse::CursorMoved { position: to })],
        mouse::Cursor::Available(to),
        &mut renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    messages
}

/// The messages of left clicks at `points`, one after another in one window
/// (`view` built anew for each, its widgets' state kept, as a window does).
pub fn clicks<'a, Message>(
    view: impl Fn() -> Element<'a, Message>,
    size: Size,
    points: &[iced::Point],
) -> Vec<Message> {
    clicks_after(view, size, None, points)
}

/// `clicks`, after `op` ran on the window first (e.g. `dropdown::open_op`).
pub fn clicks_after<'a, Message>(
    view: impl Fn() -> Element<'a, Message>,
    size: Size,
    op: Option<&mut dyn iced::advanced::widget::Operation>,
    points: &[iced::Point],
) -> Vec<Message> {
    use iced::advanced::clipboard;
    use iced::{Event, mouse::Button, mouse::Event as Mouse};
    let mut renderer = renderer();
    let mut cache = Cache::default();
    if let Some(op) = op {
        let mut ui = UserInterface::build(view(), size, cache, &mut renderer);
        ui.operate(&renderer, op);
        cache = ui.into_cache();
    }
    let mut messages = Vec::new();
    for &at in points {
        let mut ui = UserInterface::build(view(), size, cache, &mut renderer);
        let events = [
            Event::Mouse(Mouse::CursorMoved { position: at }),
            Event::Mouse(Mouse::ButtonPressed(Button::Left)),
            Event::Mouse(Mouse::ButtonReleased(Button::Left)),
        ];
        // each event on its own, as a window delivers them (an overlay opened
        // by one sees the next)
        for e in events {
            let _ = ui.update(
                &[e],
                mouse::Cursor::Available(at),
                &mut renderer,
                &mut clipboard::Null,
                &mut messages,
            );
        }
        cache = ui.into_cache();
    }
    messages
}

/// `view` drawn (RGBA) after left clicks at `points` (an opened overlay, a
/// dropdown's menu, drawn too), the cursor resting on the last point.
pub fn after_clicks<'a, Message>(
    view: impl Fn() -> Element<'a, Message>,
    size: Size,
    points: &[iced::Point],
) -> Vec<u8> {
    let _still = still();
    use iced::advanced::clipboard;
    use iced::{Event, mouse::Button, mouse::Event as Mouse, window};
    let mut renderer = renderer();
    let mut cache = Cache::default();
    let mut messages = Vec::new();
    let last = points.last().copied().unwrap_or_default();
    let mut steps: Vec<(iced::Point, Event)> = Vec::new();
    for &at in points {
        steps.push((at, Event::Mouse(Mouse::CursorMoved { position: at })));
        steps.push((at, Event::Mouse(Mouse::ButtonPressed(Button::Left))));
        steps.push((at, Event::Mouse(Mouse::ButtonReleased(Button::Left))));
    }
    // a redraw last: the overlay opened meanwhile is laid out for it
    steps.push((
        last,
        Event::Window(window::Event::RedrawRequested(std::time::Instant::now())),
    ));
    for (at, e) in steps {
        let mut ui = UserInterface::build(view(), size, cache, &mut renderer);
        let _ = ui.update(
            &[e],
            mouse::Cursor::Available(at),
            &mut renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        cache = ui.into_cache();
    }
    let mut ui = UserInterface::build(view(), size, cache, &mut renderer);
    let cursor = mouse::Cursor::Available(last);
    let _ = ui.update(
        &[],
        cursor,
        &mut renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    let style = renderer::Style {
        text_color: Color::WHITE,
    };
    ui.draw(&mut renderer, &Theme::Dark, &style, cursor);
    let (w, h) = (size.width as u32, size.height as u32);
    let mut pixmap = tiny_skia::Pixmap::new(w, h).unwrap();
    let mut mask = tiny_skia::Mask::new(w, h).unwrap();
    renderer.draw(
        &mut pixmap.as_mut(),
        &mut mask,
        &Viewport::with_physical_size(Size::new(w, h), 1.0),
        &[Rectangle::with_size(size)],
        crate::shared::kit::themes::c().bg,
    );
    (pixmap.data().as_chunks::<4>().0.iter())
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect()
}

/// `view` drawn (RGBA) with the keyboard's focus on its first stop (as after
/// a Tab), the pointer away.
pub fn after_focus<'a, Message>(view: impl Fn() -> Element<'a, Message>, size: Size) -> Vec<u8> {
    let _still = still();
    use iced::advanced::widget::{Id, Operation, operation::Focusable};
    struct First(bool);
    impl Operation for First {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
            if !std::mem::replace(&mut self.0, true) {
                state.focus();
            }
        }
    }
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view(), size, Cache::default(), &mut renderer);
    ui.operate(&renderer, &mut First(false));
    crate::shared::kit::focus::lead(true);
    let cache = ui.into_cache();
    let mut ui = UserInterface::build(view(), size, cache, &mut renderer);
    let cursor = mouse::Cursor::Unavailable;
    let style = renderer::Style {
        text_color: Color::WHITE,
    };
    ui.draw(&mut renderer, &Theme::Dark, &style, cursor);
    let (w, h) = (size.width as u32, size.height as u32);
    let mut pixmap = tiny_skia::Pixmap::new(w, h).unwrap();
    let mut mask = tiny_skia::Mask::new(w, h).unwrap();
    renderer.draw(
        &mut pixmap.as_mut(),
        &mut mask,
        &Viewport::with_physical_size(Size::new(w, h), 1.0),
        &[Rectangle::with_size(size)],
        crate::shared::kit::themes::c().bg,
    );
    crate::shared::kit::focus::lead(false);
    (pixmap.data().as_chunks::<4>().0.iter())
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect()
}

/// A left-button drag in `view` from `from` to `to` (`clicks` > 1: that many
/// presses at `from` first, a double / triple click), then `after` (keys)
/// into `clip`: the messages and `view` drawn (RGBA), the pointer at `to`.
pub fn drag<'a, Message>(
    view: impl Fn() -> Element<'a, Message>,
    size: Size,
    (from, to, clicks): (iced::Point, iced::Point, usize),
    after: &[iced::Event],
    clip: &mut dyn iced::advanced::Clipboard,
) -> (Vec<Message>, Vec<u8>) {
    use iced::{Event, mouse::Button, mouse::Event as Mouse};
    let mut renderer = renderer();
    let mut cache = Cache::default();
    let mut messages = Vec::new();
    let mut steps = vec![(from, Event::Mouse(Mouse::CursorMoved { position: from }))];
    for i in 0..clicks.max(1) {
        steps.push((from, Event::Mouse(Mouse::ButtonPressed(Button::Left))));
        if i + 1 < clicks {
            steps.push((from, Event::Mouse(Mouse::ButtonReleased(Button::Left))));
        }
    }
    steps.push((to, Event::Mouse(Mouse::CursorMoved { position: to })));
    steps.push((to, Event::Mouse(Mouse::ButtonReleased(Button::Left))));
    steps.extend(after.iter().map(|e| (to, e.clone())));
    for (at, e) in steps {
        let mut ui = UserInterface::build(view(), size, cache, &mut renderer);
        let _ = ui.update(
            &[e],
            mouse::Cursor::Available(at),
            &mut renderer,
            clip,
            &mut messages,
        );
        cache = ui.into_cache();
    }
    let mut ui = UserInterface::build(view(), size, cache, &mut renderer);
    let style = renderer::Style {
        text_color: Color::WHITE,
    };
    ui.draw(
        &mut renderer,
        &Theme::Dark,
        &style,
        mouse::Cursor::Available(to),
    );
    let (w, h) = (size.width as u32, size.height as u32);
    let mut pixmap = tiny_skia::Pixmap::new(w, h).unwrap();
    let mut mask = tiny_skia::Mask::new(w, h).unwrap();
    renderer.draw(
        &mut pixmap.as_mut(),
        &mut mask,
        &Viewport::with_physical_size(Size::new(w, h), 1.0),
        &[Rectangle::with_size(size)],
        crate::shared::kit::themes::c().bg,
    );
    let pixels = (pixmap.data().as_chunks::<4>().0.iter())
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect();
    (messages, pixels)
}

/// A clipboard that remembers what was written to it.
#[derive(Default)]
pub struct Clip(pub Vec<String>);

impl iced::advanced::Clipboard for Clip {
    fn read(&self, _: iced::advanced::clipboard::Kind) -> Option<String> {
        None
    }
    fn write(&mut self, _: iced::advanced::clipboard::Kind, text: String) {
        self.0.push(text);
    }
}

/// The events of typing `text` (each character is a key press with its text).
pub fn typing(text: &str) -> Vec<iced::Event> {
    use iced::keyboard::{Key, key::Named};
    text.chars()
        .map(|c| match c {
            ' ' => press(Key::Named(Named::Space), c, false),
            c => press(Key::Character(c.to_string().into()), c, false),
        })
        .collect()
}

/// Ctrl+`c` (the modifier change, the press as the OS sends it - the control
/// character as its text - and the release of the modifier).
pub fn chord(c: char) -> Vec<iced::Event> {
    use iced::keyboard::{Event, Modifiers};
    let control = char::from(c as u8 & 0x1f);
    vec![
        iced::Event::Keyboard(Event::ModifiersChanged(Modifiers::CTRL)),
        press(
            iced::keyboard::Key::Character(c.to_string().into()),
            control,
            true,
        ),
        iced::Event::Keyboard(Event::ModifiersChanged(Modifiers::empty())),
    ]
}

/// A named key (Esc, Tab, Enter, Space); Space also types its character.
pub fn named(key: iced::keyboard::key::Named, shift: bool) -> Vec<iced::Event> {
    use iced::keyboard::{Event, Key, Location, Modifiers, key::Named};
    let mods = if shift {
        Modifiers::SHIFT
    } else {
        Modifiers::empty()
    };
    vec![
        iced::Event::Keyboard(Event::ModifiersChanged(mods)),
        iced::Event::Keyboard(Event::KeyPressed {
            key: Key::Named(key),
            modified_key: Key::Named(key),
            physical_key: iced::keyboard::key::Physical::Unidentified(
                iced::keyboard::key::NativeCode::Unidentified,
            ),
            location: Location::Standard,
            modifiers: mods,
            text: (key == Named::Space).then(|| " ".into()),
            repeat: false,
        }),
        iced::Event::Keyboard(Event::ModifiersChanged(Modifiers::empty())),
    ]
}

fn press(key: iced::keyboard::Key, text: char, ctrl: bool) -> iced::Event {
    use iced::keyboard::{Event, Location, Modifiers, key};
    let code = match key.as_ref() {
        iced::keyboard::Key::Character(s) => match s {
            "c" => key::Code::KeyC,
            "s" => key::Code::KeyS,
            "a" => key::Code::KeyA,
            _ => key::Code::KeyT,
        },
        _ => key::Code::KeyT,
    };
    iced::Event::Keyboard(Event::KeyPressed {
        modified_key: key.clone(),
        key,
        physical_key: key::Physical::Code(code),
        location: Location::Standard,
        modifiers: if ctrl {
            Modifiers::CTRL
        } else {
            Modifiers::empty()
        },
        text: Some(text.to_string().into()),
        repeat: false,
    })
}

/// A text field or editor of `view` to give the focus first.
pub enum Focus {
    /// None: nothing is focused.
    Nothing,
    /// The field with this id.
    Id(&'static str),
}

/// Feeds key/mouse `events` to `view` (after `focus`) and returns the messages
/// and what each event did (captured by a widget or not); the clipboard is
/// `clipboard`.
pub fn feed<Message>(
    view: Element<'_, Message>,
    size: Size,
    focus: Focus,
    events: &[iced::Event],
    clipboard: &mut dyn iced::advanced::Clipboard,
) -> (Vec<Message>, Vec<iced::event::Status>) {
    use iced::advanced::widget::{Id, operation::focusable};
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut all = Vec::new();
    let cursor = mouse::Cursor::Unavailable;
    match focus {
        Focus::Nothing => {}
        Focus::Id(id) => ui.operate(&renderer, &mut focusable::focus::<()>(Id::new(id))),
    }
    all.extend_from_slice(events);
    let mut messages = Vec::new();
    let (_, statuses) = ui.update(&all, cursor, &mut renderer, clipboard, &mut messages);
    (messages, statuses)
}

/// Every text a view holds: labels, and what each text field shows or has typed.
pub fn texts<Message>(view: Element<'_, Message>) -> Vec<String> {
    use iced::advanced::widget::{Id, Operation, operation::TextInput};
    struct Collect(Vec<String>);
    impl Operation for Collect {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn text(&mut self, _: Option<&Id>, _: Rectangle, text: &str) {
            self.0.push(text.to_string());
        }
        fn text_input(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn TextInput) {
            self.0.push(state.text().to_string());
        }
    }
    let mut renderer = renderer();
    let size = Size::new(900.0, 700.0);
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut collect = Collect(Vec::new());
    ui.operate(&renderer, &mut collect);
    collect.0
}

/// Every text of `view` laid out in `size`, with where it sits (the order
/// of a mirrored row).
pub fn texts_at<Message>(view: Element<'_, Message>, size: Size) -> Vec<(Rectangle, String)> {
    use iced::advanced::widget::{Id, Operation};
    struct Collect(Vec<(Rectangle, String)>);
    impl Operation for Collect {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
            self.0.push((bounds, text.to_string()));
        }
    }
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut collect = Collect(Vec::new());
    ui.operate(&renderer, &mut collect);
    collect.0
}

/// The bounds of every container of `view` (laid out in `size`) whose id is `id`.
pub fn containers<Message>(
    view: Element<'_, Message>,
    size: Size,
    id: &'static str,
) -> Vec<Rectangle> {
    use iced::advanced::widget::{Id, Operation};
    struct Find(Id, Vec<Rectangle>);
    impl Operation for Find {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
            if id == Some(&self.0) {
                self.1.push(bounds);
            }
        }
    }
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut find = Find(Id::new(id), Vec::new());
    ui.operate(&renderer, &mut find);
    find.1
}

/// The groups of the floating bar `view` (how many), and the heights of those that are not the
/// bar's inner one (`height`): one look, no low chip in a bar (F-04).
pub fn low_groups<Message>(
    view: Element<'_, Message>,
    size: Size,
    height: f32,
) -> (usize, Vec<f32>) {
    let found = containers(view, size, super::super::surface::GROUP);
    let low = found.iter().map(|g| g.height);
    (
        found.len(),
        low.filter(|h| (h - height).abs() > 0.5).collect(),
    )
}

/// The right edge of the widest container of `view` laid out in `size`: how wide a shrink-wrapped
/// view (a row) really is.
pub fn right_edge<Message>(view: Element<'_, Message>, size: Size) -> f32 {
    use iced::advanced::widget::{Id, Operation};
    struct Widest(f32);
    impl Operation for Widest {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn container(&mut self, _: Option<&Id>, bounds: Rectangle) {
            self.0 = self.0.max(bounds.x + bounds.width);
        }
    }
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut widest = Widest(0.0);
    ui.operate(&renderer, &mut widest);
    widest.0
}

/// The texts of `view` laid out in `size` that the user can't bring into
/// view: squeezed to nothing, or outside the window and not in a scroll area.
pub fn out_of_reach<Message>(view: Element<'_, Message>, size: Size) -> Vec<String> {
    use iced::advanced::widget::{Id, Operation, operation::Scrollable};
    struct Reach {
        window: Rectangle,
        /// One entry per traversal level: inside a scroll area there.
        scrolled: Vec<bool>,
        next_scrolls: bool,
        lost: Vec<String>,
    }
    impl Operation for Reach {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            let inside = std::mem::take(&mut self.next_scrolls)
                || self.scrolled.last().copied().unwrap_or(false);
            self.scrolled.push(inside);
            operate(self);
            self.scrolled.pop();
        }
        fn scrollable(
            &mut self,
            _: Option<&Id>,
            _: Rectangle,
            _: Rectangle,
            _: iced::Vector,
            _: &mut dyn Scrollable,
        ) {
            self.next_scrolls = true;
        }
        fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
            let scrolled = self.scrolled.last().copied().unwrap_or(false);
            // A column out of room squeezes its texts to nothing.
            let squeezed = bounds.height < 1.0 && !text.trim().is_empty();
            let shown = bounds.shrink(0.5).is_within(&self.window);
            if squeezed || !scrolled && !shown {
                self.lost.push(text.to_string());
            }
        }
    }
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut reach = Reach {
        window: Rectangle::with_size(size),
        scrolled: Vec::new(),
        next_scrolls: false,
        lost: Vec::new(),
    };
    ui.operate(&renderer, &mut reach);
    reach.lost
}

/// The texts of `view` laid out in `size` whose glyphs are drawn outside their
/// own box, left or right (a wrapped line wider than its column: Arabic
/// descriptions ran past their row's edge), with where.
pub fn drawn_past_their_box<Message>(view: Element<'_, Message>, size: Size) -> Vec<String> {
    use iced::advanced::widget::{Id, Operation};
    struct Boxes(Vec<(Rectangle, String)>);
    impl Operation for Boxes {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
            self.0.push((bounds, text.to_string()));
        }
    }
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut boxes = Boxes(Vec::new());
    ui.operate(&renderer, &mut boxes);
    let style = renderer::Style {
        text_color: Color::WHITE,
    };
    ui.draw(
        &mut renderer,
        &Theme::Dark,
        &style,
        mouse::Cursor::Unavailable,
    );
    let mut past = Vec::new();
    for layer in renderer.layers() {
        let texts = (layer.text.iter())
            .flat_map(|item| item.as_slice().iter().map(|t| (item.transformation(), t)));
        for (moved, text) in texts {
            let iced_tiny_skia::graphics::text::Text::Paragraph {
                paragraph,
                position,
                transformation,
                ..
            } = text
            else {
                continue;
            };
            // where it lands on the window (a group's or a scroll's offset)
            let position = *position * (moved * *transformation);
            let Some(paragraph) = paragraph.upgrade() else {
                continue;
            };
            let buffer = paragraph.buffer();
            let content: Vec<&str> = buffer.lines.iter().map(|l| l.text()).collect();
            let content = content.join("\n");
            let glyphs = buffer.layout_runs().flat_map(|r| r.glyphs.iter());
            let (lo, hi) = glyphs.fold((f32::MAX, f32::MIN), |(lo, hi), g| {
                (lo.min(g.x), hi.max(g.x + g.w))
            });
            if lo > hi {
                continue;
            }
            let (left, right) = (position.x + lo, position.x + hi);
            // its own box: the text widget of that content whose top is nearest
            // (a text is drawn from its box's top; a centred one within it)
            let near = |b: &Rectangle| {
                let off_y = (position.y - b.y).max(b.y - position.y - b.height).max(0.0);
                off_y * 1000.0 + (b.center_x() - (left + right) / 2.0).abs()
            };
            // (none: drawn by another widget, e.g. a dropdown's value)
            let Some((b, _)) = (boxes.0.iter())
                .filter(|(b, t)| *t == content && near(b) < 1000.0)
                .min_by(|a, b| near(&a.0).total_cmp(&near(&b.0)))
            else {
                continue;
            };
            if left < b.x - 0.5 || right > b.x + b.width + 0.5 {
                past.push(format!(
                    "{content:?}: drawn {left:.1}..{right:.1}, its box {:.1}..{:.1}",
                    b.x,
                    b.x + b.width
                ));
            }
        }
    }
    past
}

/// Every drawn text paragraph of `view` (laid out in `size`) that is NOT in
/// the base direction of the UI (`rtl`: right-to-left or left-to-right) and
/// is not in the mono font (key caps, paths, versions stay Latin): its content.
/// Text with a direction of its own is listed too (the caller declares it).
pub fn off_base_direction<Message>(
    view: Element<'_, Message>,
    size: Size,
    rtl: bool,
) -> Vec<String> {
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let style = renderer::Style {
        text_color: Color::WHITE,
    };
    ui.draw(
        &mut renderer,
        &Theme::Dark,
        &style,
        mouse::Cursor::Unavailable,
    );
    let mono = super::super::text::MONO.family;
    let mut off = Vec::new();
    for layer in renderer.layers() {
        let texts = (layer.text.iter()).flat_map(|item| item.as_slice().iter());
        for text in texts {
            let iced_tiny_skia::graphics::text::Text::Paragraph { paragraph, .. } = text else {
                continue;
            };
            let Some(paragraph) = paragraph.upgrade() else {
                continue;
            };
            let buffer = paragraph.buffer();
            let Some(line) = buffer.lines.first() else {
                continue;
            };
            let content = line.text().trim_start_matches('\u{200F}').to_string();
            let letters = content.chars().any(char::is_alphabetic);
            let got = line.shape_opt().map(|shape| shape.rtl);
            let is_mono = iced::advanced::text::Paragraph::font(&paragraph).family == mono;
            if letters && !is_mono && got.is_some_and(|got| got != rtl) {
                off.push(content);
            }
        }
    }
    off
}

/// Render and, when `OPENCIRCLE_RENDER_DIR` is set, save `<dir>/<name>.png`.
/// Returns the pixels either way.
pub fn save<Message>(name: &str, view: Element<'_, Message>, size: Size) -> Vec<u8> {
    let (w, h) = (size.width as u32, size.height as u32);
    let rgba = render(view, w, h);
    if let Some(dir) = std::env::var_os("OPENCIRCLE_RENDER_DIR") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::shared::picture::write_png(&dir.join(format!("{name}.png")), w, h, &rgba).unwrap();
    }
    rgba
}

/// Feeds `events` to `view` one by one (its widgets' state kept, as a window
/// does) and returns the messages and, after each event, the bounds of the
/// focused stop or field (`kit::focus`), if any.
pub fn focus_walk<'a, Message>(
    view: impl Fn() -> Element<'a, Message>,
    size: Size,
    events: &[iced::Event],
) -> (Vec<Message>, Vec<Option<Rectangle>>) {
    use iced::advanced::widget::{Id, Operation, operation::Focusable};
    struct Focused(Option<Rectangle>);
    impl Operation for Focused {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
            if state.is_focused() && self.0.is_none() {
                self.0 = Some(bounds);
            }
        }
    }
    let mut renderer = renderer();
    let mut cache = Cache::default();
    let (mut messages, mut focused) = (Vec::new(), Vec::new());
    for e in events {
        let mut ui = UserInterface::build(view(), size, cache, &mut renderer);
        let at = match e {
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                mouse::Cursor::Available(*position)
            }
            _ => mouse::Cursor::Unavailable,
        };
        let _ = ui.update(
            std::slice::from_ref(e),
            at,
            &mut renderer,
            &mut iced::advanced::clipboard::Null,
            &mut messages,
        );
        let mut find = Focused(None);
        ui.operate(&renderer, &mut find);
        focused.push(find.0);
        cache = ui.into_cache();
    }
    (messages, focused)
}

/// Style E's ring, in pixels: down some column of the middle third, the first
/// `track` row is the tray (`pad` counts its 1 px rim), the row where `pad - 1`
/// rows of it end is the raised segment's edge, and the next is `widget`. `old` styles (a `widget` tray, no
/// raised segment) have no such column.
pub fn two_tone_column(
    px: &[u8],
    width: u32,
    height: u32,
    theme: &super::super::themes::Theme,
    pad: f32,
) -> bool {
    let at = |x: u32, y: u32| {
        let i = ((y * width + x) * 4) as usize;
        [px[i], px[i + 1], px[i + 2]]
    };
    let is = |p: [u8; 3], col: Color| {
        let t = col.into_rgba8();
        (0..3).all(|k| p[k].abs_diff(t[k]) <= 3)
    };
    let pad = pad as u32;
    (width / 3..2 * width / 3).any(|x| {
        (0..height.saturating_sub(pad + 3))
            .find(|&y| is(at(x, y), theme.c.track))
            .is_some_and(|y| {
                // (the tray's 1 px rim sits above `y`; `pad` counts it)
                let edge = at(x, y + pad - 1);
                is(at(x, y + pad - 2), theme.c.track)
                    && !is(edge, theme.c.track)
                    && !is(edge, theme.c.widget)
                    && is(at(x, y + pad), theme.c.widget)
            })
    })
}

/// What of `view` (laid out in `size`) can't be read as written: drawn past its
/// own box, out of the window's reach, or cut short with "…" (L-01: a longer
/// language must grow or wrap, never clip).
pub fn unreadable<'a, Message: 'a>(
    view: impl Fn() -> Element<'a, Message>,
    size: Size,
) -> Vec<String> {
    let mut bad = drawn_past_their_box(view(), size);
    bad.extend((out_of_reach(view(), size).into_iter()).map(|t| format!("out of reach: {t:?}")));
    bad.extend((cut_texts(view(), size).into_iter()).map(|t| format!("cut: {t:?}")));
    bad
}

/// The drawn texts of `view` that end in a "…" the string table didn't write.
fn cut_texts<Message>(view: Element<'_, Message>, size: Size) -> Vec<String> {
    let mut renderer = renderer();
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let style = renderer::Style {
        text_color: Color::WHITE,
    };
    ui.draw(
        &mut renderer,
        &Theme::Dark,
        &style,
        mouse::Cursor::Unavailable,
    );
    let mut cut = Vec::new();
    for layer in renderer.layers() {
        for text in layer.text.iter().flat_map(|item| item.as_slice()) {
            let iced_tiny_skia::graphics::text::Text::Paragraph { paragraph, .. } = text else {
                continue;
            };
            let Some(p) = paragraph.upgrade() else {
                continue;
            };
            let lines: Vec<&str> = p.buffer().lines.iter().map(|l| l.text()).collect();
            let content = lines.join("\n");
            if content.contains('…')
                && content != "…"
                && !crate::shared::app_language::is_table_text(&content)
            {
                cut.push(content);
            }
        }
    }
    cut
}
