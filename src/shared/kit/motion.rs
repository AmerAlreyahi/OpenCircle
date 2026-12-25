//! Widget motion, one place for every animation: the overlay's opening, the
//! bar's glide and its turn into the editing toolbar, a snapped selection's
//! morph, a window's or a widget's open and close (`Shown`), the toast's fade
//! and rise. The durations and curves are the new design's
//! (`core/motion.js`, DESIGN_BEHAVIOR 1.5 and 12), always by the time since
//! the motion began (never a step per frame, so a slow frame shows the motion
//! further on, it never jumps nor slows it down). With the OS's animations
//! off (Windows "Show animations"), every motion is instant.
//!
//! Cost: the CPU renderer has no alpha for a group of widgets, and a fade of
//! anything big redraws all of it every frame. So a whole window fades by
//! its opacity (the OS composites it: `windows::opacity`), and widgets inside
//! the overlay move (rise, glide, scale) and redraw only round themselves.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::{Color, Element, Event, Length, Rectangle, Size, Vector, window};

/// A widget or window opening (`setWidgetOpen`, opacity 0 -> 1, scale .93 -> 1).
pub const OPEN: Duration = Duration::from_millis(210);
/// Closing: a little faster, eased in.
pub const CLOSE: Duration = Duration::from_millis(150);
/// The bar's body swapped in place (actions <-> editor).
pub const MORPH: Duration = Duration::from_millis(190);
/// A bar taking another's place (the main bar, Snip's): it grows and rises `ARRIVE_RISE` px.
pub const ARRIVE: Duration = Duration::from_millis(200);
pub const ARRIVE_RISE: f32 = 28.0;
/// Something gliding to a new place (a thumb, a snapped box).
pub const GLIDE: Duration = Duration::from_millis(200);
/// A dragged widget let go: it settles into its place.
pub const DOCK: Duration = Duration::from_millis(240);
/// The toast pill showing or hiding (opacity and `TOAST_RISE` px).
pub const TOAST: Duration = Duration::from_millis(200);
pub const TOAST_RISE: f32 = 8.0;
/// A widget's scale when closed (it grows to 1 as it opens).
pub const OPEN_SCALE: f32 = 0.93;
/// A dragged widget, picked up (`scale(1.012)`, design 3.4); back to 1 on release.
pub const DRAG_SCALE: f32 = 1.012;
/// How near a dragged widget may come to the screen's left, right and top
/// edges, and to its bottom (the taskbar strip), design 3.4.
pub const DRAG_EDGE: f32 = 6.0;
pub const DRAG_EDGE_BOTTOM: f32 = 54.0;

/// A side panel sliding over its window (Studio's Steps panel): in with `Curve::Out`, out with
/// `Curve::In`; reduced motion = no slide.
pub const PANEL_OPEN: Duration = Duration::from_millis(220);
pub const PANEL_CLOSE: Duration = Duration::from_millis(180);
/// Settings (M-01): a new page's head rises `PAGE_RISE` px into its place (the page itself
/// is there at once: moving it whole took 20 to 30 ms a frame on a 3440x1440 screen).
pub const PAGE_TURN: Duration = Duration::from_millis(180);
pub const PAGE_RISE: f32 = 14.0;
/// The sidebar widening and narrowing, Nyra's sidebar (never past its place) in our time.
pub const SIDEBAR: Pace = Pace {
    open: (Duration::from_millis(200), Curve::Ease),
    close: (Duration::from_millis(160), Curve::Ease),
};
/// Search results opening out of the field and closing back into it.
pub const UNFOLD: Pace = Pace {
    open: (Duration::from_millis(160), Curve::Standard),
    close: (Duration::from_millis(100), Curve::In),
};
/// A part of a page opening and closing (Settings' demo): what is under it slides down and up.
pub const FOLD: Pace = Pace {
    open: (Duration::from_millis(220), Curve::Standard),
    close: (Duration::from_millis(180), Curve::Standard),
};
/// How a menu, list, panel or popover opens (M-01): `MENU_RISE` px up into its place in
/// `MENU_OPEN`. It moves only (no fade: the CPU renderer has no alpha for a group) and closes at
/// once: a move back down with nothing fading reads as a twitch.
pub const MENU_RISE: f32 = 12.0;
pub const MENU_OPEN: Duration = Duration::from_millis(170);
/// The options row's contents coming in for another tool.
pub const ROW_CROSS: Duration = Duration::from_millis(120);

/// The easing curves (cubic Béziers). `Out` and `Standard` are slower to start than the design's:
/// those were over in the first 60 ms, before the eye saw them move (owner, 2026-12-25).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curve {
    /// Ease-out (open): a fast start, a soft landing.
    Out,
    /// Standard-out (glide, dock, drawer, card).
    Standard,
    /// Ease-in (close): a soft start, a quick leave.
    In,
    /// The plain ease (the toast's fade and rise).
    Ease,
    /// `animate-pulse`'s in-out (the setup's logo while installing).
    Pulse,
}

impl Curve {
    /// The control points of its cubic Bézier (x1, y1, x2, y2).
    fn points(self) -> [f32; 4] {
        match self {
            Curve::Out => [0.2, 0.6, 0.35, 1.0],
            Curve::Standard => [0.3, 0.2, 0.2, 1.0],
            Curve::In => [0.4, 0.0, 1.0, 1.0],
            Curve::Ease => [0.4, 0.0, 0.2, 1.0],
            Curve::Pulse => [0.4, 0.0, 0.6, 1.0],
        }
    }

    /// `t` (0..1 of the time) eased: 0..1 of the way, never past it.
    pub fn ease(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if t == 0.0 || t == 1.0 {
            return t;
        }
        let [x1, y1, x2, y2] = self.points();
        let at = |a: f32, b: f32, s: f32| {
            let u = 1.0 - s;
            3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
        };
        // the curve's parameter where its x is t (x rises with s: bisect)
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            match at(x1, x2, mid) < t {
                true => lo = mid,
                false => hi = mid,
            }
        }
        at(y1, y2, (lo + hi) / 2.0).clamp(0.0, 1.0)
    }
}

/// How a thing opens and closes: each way's length and curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    pub open: (Duration, Curve),
    pub close: (Duration, Curve),
}

/// Widgets and windows (`setWidgetOpen`): 210 ms expo-out, 150 ms ease-in.
pub const WIDGET: Pace = Pace {
    open: (OPEN, Curve::Out),
    close: (CLOSE, Curve::In),
};
/// The toast pill: 200 ms ease both ways.
pub const TOAST_PACE: Pace = Pace {
    open: (TOAST, Curve::Ease),
    close: (TOAST, Curve::Ease),
};

/// A thing opening or closing by `Pace`: 0 = closed .. 1 = open (its
/// opacity), from wherever it was when it turned (a close during the opening
/// goes back from there, no jump).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    pace: Pace,
    open: bool,
    from: f32,
    start: Instant,
}

impl Shown {
    /// Starting to open at `now`, from closed.
    pub fn opening(pace: Pace, now: Instant) -> Shown {
        Shown {
            pace,
            open: true,
            from: 0.0,
            start: now,
        }
    }

    /// Starting to close at `now`, from open.
    pub fn closing(pace: Pace, now: Instant) -> Shown {
        let mut shown = Shown {
            pace,
            open: true,
            from: 1.0,
            start: now,
        };
        shown.close(now);
        shown
    }

    /// Turns to close at `now` (nothing if closing already).
    pub fn close(&mut self, now: Instant) {
        if self.open {
            *self = Shown {
                open: false,
                from: self.at(now),
                start: now,
                ..*self
            };
        }
    }

    /// Turns to open at `now`, from where it is (nothing if opening already).
    pub fn open(&mut self, now: Instant) {
        if !self.open {
            *self = Shown {
                open: true,
                from: self.at(now),
                start: now,
                ..*self
            };
        }
    }

    /// Opening (or open), not closing.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// How open it is at `now` (0..1, eased).
    pub fn at(&self, now: Instant) -> f32 {
        let (length, curve) = match self.open {
            true => self.pace.open,
            false => self.pace.close,
        };
        let to = if self.open { 1.0 } else { 0.0 };
        self.from + (to - self.from) * progress(self.start, now, length, curve)
    }

    /// Still moving at `now` (a window's fade steps on until it isn't).
    pub fn moving(&self, now: Instant) -> bool {
        let to = if self.open { 1.0 } else { 0.0 };
        self.at(now) != to
    }
}

/// The frame clock's beat: 16 ms (62.5 a second; the frame budget, #23).
pub const FRAME: Duration = Duration::from_millis(16);

/// One message per `FRAME` (its time) while subscribed: the clock every motion
/// on the overlay steps by. A thread ticks on deadlines; a tick the app is
/// still busy with is dropped (no backlog). Not iced's `window::frames`:
/// with no vsync on the CPU renderer every message redraws at once, so those
/// came as fast as a frame could be drawn (500 a second for a small motion,
/// a core busy for nothing).
pub fn frames() -> iced::Subscription<Instant> {
    iced::Subscription::run(|| ticks(FRAME))
}

/// The slow beat of a timer on screen (a recording's `00:12`, a thumbnail's 8 s).
pub const BEAT: Duration = Duration::from_millis(250);

/// One message per `BEAT` while subscribed (`frames`, slower).
pub fn beats() -> iced::Subscription<Instant> {
    iced::Subscription::run(|| ticks(BEAT))
}

/// A slow look around: is a full-screen app up, did a screen change (the touch button).
pub const WATCH: Duration = Duration::from_secs(2);

/// One message per `WATCH` while subscribed.
pub fn watch() -> iced::Subscription<Instant> {
    iced::Subscription::run(|| ticks(WATCH))
}

fn ticks(period: Duration) -> impl iced::futures::Stream<Item = Instant> {
    iced::stream::channel(1, async move |mut out| {
        std::thread::spawn(move || {
            let mut next = Instant::now();
            loop {
                next += period;
                let now = Instant::now();
                match next.checked_duration_since(now) {
                    Some(wait) => std::thread::sleep(wait),
                    None => next = now, // behind: start again from now
                }
                // the subscription ended (nothing moves): the clock stops
                if out
                    .try_send(Instant::now())
                    .is_err_and(|e| e.is_disconnected())
                {
                    return;
                }
            }
        });
        std::future::pending::<()>().await;
    })
}

/// The OS asks for no animations (read by `refresh`).
static REDUCED: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    /// Tests: this thread's "Show animations" (CI runners turn it off).
    static TEST_REDUCED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Tests: the OS setting as `reduced` for this thread.
#[cfg(test)]
pub fn set_reduced(reduced: bool) {
    TEST_REDUCED.set(reduced);
}

/// Reads the OS's animation setting again (at start, and when the overlay or a window opens).
/// Linux asks the desktop over D-Bus, on a thread of its own: nothing waits for the answer.
pub fn refresh() {
    let read = || REDUCED.store(!os_animates(), Ordering::Relaxed);
    #[cfg(target_os = "linux")]
    if !cfg!(test) {
        std::thread::spawn(read);
    }
    #[cfg(not(target_os = "linux"))]
    read();
}

/// The OS asks for no animations: motions are instant.
pub fn reduced() -> bool {
    #[cfg(test)]
    return TEST_REDUCED.get();
    #[cfg(not(test))]
    REDUCED.load(Ordering::Relaxed)
}

/// How much of a motion `length` long begun at `start` is done at `now`
/// (0..1 of the time, linear; 1 at once when motion is reduced).
pub fn done(start: Instant, now: Instant, length: Duration) -> f32 {
    if reduced() || length.is_zero() {
        return 1.0;
    }
    (now.saturating_duration_since(start).as_secs_f32() / length.as_secs_f32()).min(1.0)
}

/// How far a motion `length` long begun at `start` is at `now` (0..1, `curve`).
pub fn progress(start: Instant, now: Instant, length: Duration, curve: Curve) -> f32 {
    curve.ease(done(start, now, length))
}

/// The OS's "show animations" setting (Windows).
#[cfg(windows)]
fn os_animates() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut on = windows::core::BOOL(1);
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL into `on`.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut windows::core::BOOL as *mut std::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_err() || on.as_bool()
}

/// The desktop's setting through the settings portal: GNOME's "enable-animations" off, or
/// KDE's "AnimationDurationFactor" 0, means none. No answer = animate.
#[cfg(target_os = "linux")]
fn os_animates() -> bool {
    use gtk::gio;
    use gtk::glib::ToVariant;
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>) else {
        return true;
    };
    let read = |namespace: &str, key: &str| {
        bus.call_sync(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            "Read",
            Some(&(namespace, key).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            1000,
            None::<&gio::Cancellable>,
        )
        .ok()
        .map(|reply| reply.child_value(0))
    };
    desktop_animates(
        read("org.gnome.desktop.interface", "enable-animations"),
        read("org.kde.kdeglobals.KDE", "AnimationDurationFactor"),
    )
}

/// What the portal's two answers say (each a value wrapped in variants; none = not that
/// desktop). KDE keeps its factor as text in `kdeglobals`.
#[cfg(target_os = "linux")]
fn desktop_animates(gnome: Option<gtk::glib::Variant>, kde: Option<gtk::glib::Variant>) -> bool {
    let bare = |mut v: gtk::glib::Variant| {
        // (asked only of a variant: GLib complains about anything else)
        while v.type_() == gtk::glib::VariantTy::VARIANT
            && let Some(inner) = v.as_variant()
        {
            v = inner;
        }
        v
    };
    let off = gnome.map(bare).and_then(|v| v.get::<bool>()) == Some(false);
    let factor = kde.map(bare).and_then(|v| {
        v.get::<f64>()
            .or_else(|| v.str().and_then(|s| s.trim().parse().ok()))
    });
    !off && factor != Some(0.0)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn os_animates() -> bool {
    true
}

/// A live recording's dot breathes this slowly, seen every `BREATH_STEP` (a soft fade needs no
/// more, and the bar stays nearly free while it records).
pub const BREATH: Duration = Duration::from_millis(2400);
pub const BREATH_STEP: Duration = Duration::from_millis(80);
/// The halo's strength breathed out, of its strength at rest.
const BREATH_LOW: f32 = 0.25;

/// `dot` on its round halo of `colour` (`radius`), the halo breathing while `live`; still when
/// not (paused) and with reduced motion, and then no frame is asked for.
pub fn breathing<'a, Message: 'a>(
    dot: impl Into<Element<'a, Message>>,
    colour: Color,
    radius: f32,
    live: bool,
) -> Element<'a, Message> {
    Element::new(Breathing {
        dot: dot.into(),
        colour,
        radius,
        live,
    })
}

struct Breathing<'a, Message> {
    dot: Element<'a, Message>,
    colour: Color,
    radius: f32,
    live: bool,
}

/// Since when it breathes, and how far out it is (0 = at rest).
#[derive(Default)]
struct Breath {
    start: Option<Instant>,
    out: f32,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Breathing<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Breath>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Breath::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.dot)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.dot));
    }
    fn size(&self) -> Size<Length> {
        self.dot.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        (self.dot.as_widget_mut()).layout(&mut tree.children[0], renderer, limits)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let breath = tree.state.downcast_mut::<Breath>();
        if !self.live || reduced() {
            *breath = Breath::default();
            return;
        }
        let since = now.saturating_duration_since(*breath.start.get_or_insert(*now));
        let turn = since.as_secs_f32() / BREATH.as_secs_f32();
        breath.out = 0.5 - 0.5 * (turn * std::f32::consts::TAU).cos();
        shell.request_redraw_at(*now + BREATH_STEP);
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
        use iced::advanced::Renderer as _;
        let out = tree.state.downcast_ref::<Breath>().out;
        let halo = 0.22 * (1.0 - (1.0 - BREATH_LOW) * out);
        renderer.fill_quad(
            renderer::Quad {
                bounds: layout.bounds(),
                border: iced::Border::default().rounded(self.radius),
                ..renderer::Quad::default()
            },
            Color {
                a: self.colour.a * halo,
                ..self.colour
            },
        );
        (self.dot.as_widget()).draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }
}

/// `content` drawn `by` px below its place, its layout unchanged: it rises into it, and
/// nothing round it moves or repaints.
pub fn rise<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    by: f32,
) -> Element<'a, Message> {
    Element::new(Moved {
        content: content.into(),
        by,
        open: 1.0,
        live: true,
        appear: None,
    })
}

/// `content` rising `MENU_RISE` px into its place in `long` when it appears, and again when
/// `key` changes (another menu, another tool's row in the same place). Its layout never moves: a
/// click or a key during the motion lands on what is under it.
pub fn appear<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    key: u64,
    long: Duration,
) -> Element<'a, Message> {
    Element::new(Moved {
        content: content.into(),
        by: 0.0,
        open: 1.0,
        live: true,
        appear: Some((key, long)),
    })
}

/// `card` open by `open` (0..1) from the edge it hangs from: cut at that share of its height,
/// so it comes out of its field and goes back into it. Not `live` = closing: no events.
pub fn unfold<'a, Message: 'a>(
    card: impl Into<Element<'a, Message>>,
    open: f32,
    live: bool,
) -> Element<'a, Message> {
    Element::new(Moved {
        content: card.into(),
        by: 0.0,
        open: open.clamp(0.0, 1.0),
        live,
        appear: None,
    })
}

/// `content` as part of a page, open by `open` (0..1): it takes that share of its height, cut at
/// its foot, and what is under it moves with it.
pub fn fold<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    open: f32,
) -> Element<'a, Message> {
    struct Fold(f32);
    impl<M> super::wrap::Hook<M> for Fold {
        fn layout(
            &mut self,
            content: &mut Element<'_, M>,
            tree: &mut Tree,
            renderer: &iced::Renderer,
            limits: &layout::Limits,
        ) -> layout::Node {
            let node = content.as_widget_mut().layout(tree, renderer, limits);
            let full = node.size();
            let shown = Size::new(full.width, (full.height * self.0).round());
            layout::Node::with_children(shown, node.children().to_vec())
        }
        fn draw(
            &self,
            content: &Element<'_, M>,
            tree: &Tree,
            renderer: &mut iced::Renderer,
            theme: &iced::Theme,
            style: &renderer::Style,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
        ) {
            use iced::advanced::Renderer as _;
            let Some(shown) = layout.bounds().intersection(viewport) else {
                return;
            };
            // (a layer inside it cuts at the viewport it is told, not at ours)
            renderer.with_layer(shown, |renderer| {
                (content.as_widget()).draw(tree, renderer, theme, style, layout, cursor, &shown);
            });
        }
    }
    match open < 1.0 {
        true => super::wrap::wrap(content, Fold(open.max(0.0))),
        false => content.into(),
    }
}

struct Moved<'a, Message> {
    content: Element<'a, Message>,
    by: f32,
    open: f32,
    live: bool,
    appear: Option<(u64, Duration)>,
}

/// What `appear` keeps: what it shows, since when, and how far below its place (the last
/// frame's). A still render, which gets no frame, shows it in place.
#[derive(Default)]
struct Appeared {
    key: Option<u64>,
    start: Option<Instant>,
    by: f32,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Moved<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Appeared>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Appeared::default())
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
        if let (Some((key, long)), Event::Window(window::Event::RedrawRequested(now))) =
            (self.appear, event)
        {
            let shown = tree.state.downcast_mut::<Appeared>();
            if shown.key != Some(key) {
                (shown.key, shown.start) = (Some(key), Some(*now));
            }
            shown.by = 0.0;
            if let Some(start) = shown.start {
                shown.by = MENU_RISE * (1.0 - progress(start, *now, long, Curve::Standard));
                match done(start, *now, long) < 1.0 {
                    true => shell.request_redraw_at(*now + FRAME),
                    false => shown.start = None,
                }
            }
        }
        if self.live || matches!(event, Event::Window(_)) {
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
        use iced::advanced::Renderer as _;
        let draw = |renderer: &mut iced::Renderer| {
            (self.content.as_widget()).draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
        };
        if self.open < 1.0 {
            let mut shown = layout.bounds();
            shown.height *= self.open;
            if shown.height >= 1.0 {
                renderer.with_layer(shown, draw);
            }
        } else if self.by + tree.state.downcast_ref::<Appeared>().by != 0.0 {
            let by = self.by + tree.state.downcast_ref::<Appeared>().by;
            renderer.with_translation(Vector::new(0.0, by), draw);
        } else {
            draw(renderer);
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
        if !self.live {
            return mouse::Interaction::default();
        }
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
    use super::*;

    /// Every curve starts at 0, ends at 1 and only ever goes forward; the
    /// outs are ahead of the clock (fast start), ease-in behind it.
    #[test]
    fn curves_are_monotonic_and_bounded() {
        for curve in [Curve::Out, Curve::Standard, Curve::In, Curve::Ease] {
            let mut last = 0.0;
            for i in 0..=100 {
                let v = curve.ease(i as f32 / 100.0);
                assert!((0.0..=1.0).contains(&v) && v >= last, "{curve:?} at {i}");
                last = v;
            }
            assert_eq!((curve.ease(0.0), curve.ease(1.0)), (0.0, 1.0));
        }
        // (a third of the way in time, a good part of the way is still to be seen)
        assert!((0.45..0.7).contains(&Curve::Out.ease(0.3)));
        assert!((0.3..0.55).contains(&Curve::Standard.ease(0.3)));
        assert!(Curve::In.ease(0.3) < 0.2);
        // cubic-bezier(0.4, 0, 0.2, 1) at half time (CSS: 0.78)
        assert!((Curve::Ease.ease(0.5) - 0.78).abs() < 0.02);
    }

    /// A folding part never shows below its cut, its inner layers neither (the demo's button and
    /// bar stood over the row under it on Windows, 2026-12-25).
    #[test]
    fn a_folding_part_is_cut_at_its_foot() {
        use iced::widget::{Space, column, container, stack};
        let block = |grey: u8| {
            let c = Color::from_rgb8(grey, grey, grey);
            container(Space::new().width(40).height(40)).style(move |_| container::background(c))
        };
        let view = |open: f32| -> Element<'static, ()> {
            let part = stack![block(200), stack![block(200), block(90)]];
            column![fold(part, open), block(20)].into()
        };
        let row = |px: &[u8], y: usize| px[(y * 40 + 20) * 4];
        let half = super::super::testing::shot::render(view(0.5), 40, 80);
        assert_eq!((row(&half, 10), row(&half, 30)), (90, 20));
        let open = super::super::testing::shot::render(view(1.0), 40, 80);
        assert_eq!((row(&open, 30), row(&open, 50)), (90, 20));
    }

    /// The design's tokens (core/motion.js, ui-kit.css, app.js).
    #[test]
    fn the_tokens_are_the_designs() {
        let ms = |d: Duration| d.as_millis();
        assert_eq!(
            [
                ms(OPEN),
                ms(CLOSE),
                ms(MORPH),
                ms(GLIDE),
                ms(DOCK),
                ms(TOAST)
            ],
            [210, 150, 190, 200, 240, 200]
        );
        assert_eq!((TOAST_RISE, OPEN_SCALE), (8.0, 0.93));
        assert_eq!(WIDGET.open, (OPEN, Curve::Out));
        assert_eq!(WIDGET.close, (CLOSE, Curve::In));
        assert_eq!(TOAST_PACE.open, (TOAST, Curve::Ease));
    }

    /// Progress is the time since the start, whatever the frames: one slow
    /// frame lands where the clock is (no jump past it, no lag behind), and
    /// it is done exactly at its length.
    #[test]
    fn progress_follows_the_clock_not_the_frames() {
        let t0 = Instant::now();
        let at = |ms| progress(t0, t0 + Duration::from_millis(ms), GLIDE, Curve::Out);
        // 60 fps or one 100 ms frame: the same place at 100 ms
        let smooth = (0..=6).map(|i| at(i * 16)).next_back().unwrap();
        assert!((smooth - at(96)).abs() < 1e-6);
        assert!(at(100) > at(96) && at(100) < 1.0);
        assert_eq!(at(200), 1.0);
        assert_eq!(at(5000), 1.0);
        assert_eq!(done(t0, t0 - Duration::from_millis(5), GLIDE), 0.0);
    }

    /// Open: 210 ms eased out to 1; a close half-way turns back from where
    /// it is (no jump) and is gone 150 ms later.
    #[test]
    fn shown_opens_and_closes_from_where_it_is() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut s = Shown::opening(WIDGET, t0);
        assert_eq!(s.at(t0), 0.0);
        assert!(s.at(ms(50)) > 0.5 && s.moving(ms(50)), "eased out");
        assert_eq!(s.at(ms(210)), 1.0);
        assert!(!s.moving(ms(210)));
        let mid = s.at(ms(60));
        s.close(ms(60));
        assert_eq!(s.at(ms(60)), mid, "no jump");
        assert!(s.at(ms(100)) < mid && s.moving(ms(100)));
        assert_eq!(s.at(ms(210)), 0.0);
        assert!(!s.moving(ms(210)));
        s.close(ms(300)); // closing already: nothing
        assert_eq!(s.at(ms(300)), 0.0);
        // a close from open: 150 ms eased in
        let c = Shown::closing(WIDGET, t0);
        assert_eq!(c.at(t0), 1.0);
        assert!(c.at(ms(40)) > 0.85, "soft start");
        assert_eq!(c.at(ms(150)), 0.0);
        // opened again while closing: from where it is
        let mut c = Shown::closing(WIDGET, t0);
        let mid = c.at(ms(75));
        c.open(ms(75));
        assert!(c.is_open() && c.at(ms(75)) == mid, "no jump");
        assert_eq!(c.at(ms(300)), 1.0);
    }

    /// M-01: the desktop's answers as the portal sends them (a variant in a variant); what
    /// it doesn't say, or says in a shape we don't know, means animate.
    #[cfg(target_os = "linux")]
    #[test]
    fn m01_linux_follows_the_desktops_animation_setting() {
        use gtk::glib::{ToVariant, Variant};
        let wrap = |v: Variant| Some(Variant::from_variant(&Variant::from_variant(&v)));
        let gnome = |on: bool| wrap(on.to_variant());
        let kde = |f: &str| wrap(f.to_variant());
        assert!(desktop_animates(None, None), "unknown");
        assert!(desktop_animates(gnome(true), None));
        assert!(!desktop_animates(gnome(false), None));
        assert!(!desktop_animates(None, kde("0")));
        assert!(!desktop_animates(None, kde("0.0")));
        assert!(!desktop_animates(None, wrap(0.0f64.to_variant())));
        assert!(desktop_animates(None, kde("0.5")));
        assert!(desktop_animates(None, kde("")), "not a number");
        assert!(
            desktop_animates(wrap("false".to_variant()), None),
            "not a bool"
        );
        assert!(!desktop_animates(gnome(false), kde("1")), "either says no");
    }

    /// M-01: a menu rises into place in `MENU_OPEN` and the clock stops; another one in the same
    /// place rises too; a click during the rise lands on the row under it; reduced motion = it
    /// is simply there.
    #[test]
    fn m01_a_menu_rises_as_it_opens() {
        use crate::shared::kit::testing::shot::Window;
        set_reduced(false);
        let view = |key| {
            let row =
                iced::widget::button(iced::widget::Space::new().width(80).height(20)).on_press(()); // mouse only: a test's row
            appear(iced::widget::column![row].padding(10), key, MENU_OPEN)
        };
        let mut w = Window::new(Size::new(120.0, 60.0), 1.0);
        let start = w.frame(view(0), 0, None, &[]);
        let mid = w.frame(view(0), 60, None, &[]);
        let end = w.frame(view(0), 180, None, &[]);
        assert!(start.moving && mid.moving && !end.moving);
        assert!(start.px != mid.px && mid.px != end.px);
        assert!(!w.frame(view(0), 500, None, &[]).moving, "once");
        // another in its place: again
        let next = w.frame(view(1), 1000, None, &[]);
        assert!(next.moving && next.px == start.px);
        // a click on the row's top edge while it is still low: it is the row's
        let at = Some(iced::Point::new(50.0, 11.0));
        let click = |e| [iced::Event::Mouse(e)];
        let down = mouse::Event::ButtonPressed(mouse::Button::Left);
        let up = mouse::Event::ButtonReleased(mouse::Button::Left);
        w.frame(view(1), 1001, at, &click(down));
        assert_eq!(w.frame(view(1), 1002, at, &click(up)).sent, 1);
        set_reduced(true);
        let there = w.frame(view(2), 2000, None, &[]);
        set_reduced(false);
        assert!(!there.moving);
        assert_eq!(there.px, end.px);
    }

    /// The OS asks for no animation: every motion is there at once.
    #[test]
    fn reduced_motion_is_instant() {
        let t0 = Instant::now();
        set_reduced(true);
        let s = Shown::opening(WIDGET, t0);
        assert_eq!((s.at(t0), s.moving(t0)), (1.0, false));
        assert_eq!(progress(t0, t0, DOCK, Curve::Standard), 1.0);
        let mut c = s;
        c.close(t0);
        assert_eq!((c.at(t0), c.moving(t0)), (0.0, false));
        set_reduced(false);
        assert_eq!(Shown::opening(WIDGET, t0).at(t0), 0.0);
    }
}
