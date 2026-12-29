//! A-01: the floating touch button. A tap opens six slices around it, a long
//! press Circle to Search on the button's screen; a drag moves it with the finger (or the mouse)
//! and it stays where it is dropped, inside that screen's work area. While it is dragged a round
//! target waits at the screen's top centre: dropped there the button is switched off (with Undo).
//! It is a window only while it may show: not during a capture or
//! over a full-screen app. Off: no window, no timer, no event watched.
//!
//! The drag is ours, from the contact's own events, never the system's window drag (which
//! only follows the mouse): each event is read against the window's last reported origin
//! (the move's event and the contact's come in one ordered stream).
use std::time::{Duration, Instant};

use iced::widget::button::Status;
use iced::{Element, Point, Size, Subscription, Task, Vector, mouse, touch, window};

use super::host::{self, WidgetKind};
use super::{Msg as Windows_, Windows};
use crate::app::background::background;
use crate::app::screens::tray_menu;
use crate::shared::config::{self, WidgetSize};
use crate::shared::kit::motion;
use crate::shared::kit::scale::len;
use crate::shared::kit::slices::{Fan, Span};
use crate::shared::kit::touch_disc::{bin_disc, touch_disc};
use crate::shared::platform::monitor::{Place, place_window};
use crate::shared::platform::windows::{self as os, POPUP};
use crate::shared::platform::{capture::window_rect, shape};
use crate::shared::widget::scale as widget_scale;
use crate::shared::widget::{Remember, focus, memory, screen, spawn};
use crate::t;

/// The disc's diameter at size M (logical px).
const SIZE: f32 = 52.0;
/// The room to the screen's side: a finger down on the very edge pixel is the system's swipe.
const MARGIN: f32 = 8.0;
/// A contact that moved this far (logical px) is a drag, not a tap.
const DRAG_START: f32 = 8.0;
/// Left alone this long, it dims to `IDLE_ALPHA` (Windows: the system composites it).
const IDLE: Duration = Duration::from_secs(3);
const IDLE_ALPHA: f32 = 0.6;
/// Held still this long, it is a long press.
const HOLD: Duration = Duration::from_millis(500);
/// A contact silent this long was never reported as lifted.
const STUCK: Duration = Duration::from_secs(5);
/// What a tap and a long press do: the one place that maps them (the owner may swap them).
const ON_TAP: Action = Action::Menu;
const ON_HOLD: Action = Action::Circle;
/// A share of the height, in 1/10000.
const WHOLE: i32 = 10_000;
/// A spot's x: at the left edge, at the right one (the first place, and every spot saved
/// before free placement), else `ACROSS` + its share of the width.
const LEFT: i32 = 0;
const RIGHT: i32 = 1;
const ACROSS: i32 = 2;
/// The put-away target's diameter (logical px), and with the button drawn to it.
const BIN: f32 = 60.0;
const BIN_NEAR: f32 = 76.0;
/// Its room to the screen's top.
const BIN_TOP: f32 = 16.0;
/// This close (centre to centre, logical px) the button is drawn to the target.
const REACH: f32 = 72.0;
/// The first place: the right side, half way down.
const FIRST: (i32, i32) = (RIGHT, WHOLE / 2);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    /// Circle to Search on the button's screen.
    Circle,
    /// The button's menu (an open one closes).
    Menu,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// A window, finger or mouse event of the button's window.
    Event(iced::Event),
    /// The slow look around (`motion::watch`).
    Watch,
    /// A frame while it is dragged: Escape gives the drag up.
    DragTick,
    /// Left alone since the `n`th touch.
    Idle(u32),
    /// The `n`th press is `HOLD` old.
    Held(u32),
}

/// Auto (A-02): by the screen's short side after the system's scale. Laptops and 1080p keep M;
/// a bigger desktop (1440 lines, then 4K unscaled) goes up.
pub fn auto_size(screen: Place) -> WidgetSize {
    match screen.px.0.min(screen.px.1) as f32 / screen.scale {
        side if side > 1600.0 => WidgetSize::Xl,
        side if side > 1200.0 => WidgetSize::L,
        _ => WidgetSize::M,
    }
}

/// `build` at the button's size on `screen`: Settings' choice, else Auto. (Every length of the
/// button, its target and its slices is read inside this, never at the Widget size.)
fn sized_on<T>(screen: Option<Place>, build: impl FnOnce() -> T) -> T {
    widget_scale::with(size_on(screen), build)
}

fn size_on(screen: Option<Place>) -> WidgetSize {
    config::touch_button_size().unwrap_or_else(|| screen.map_or(WidgetSize::M, auto_size))
}

/// The button's diameter (inside `sized_on`).
pub fn diameter() -> f32 {
    len(SIZE)
}

/// One contact (a finger, or `None`: the mouse) from down to up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Press {
    by: Option<touch::Finger>,
    /// Where in the window it went down.
    grab: Vector,
    /// Where on the screen (logical px).
    start: Point,
    dragging: bool,
    /// When it went down or last moved.
    seen: Instant,
}

impl Press {
    /// Down at `grab` in the window, `now` on the screen (logical px).
    fn down(by: Option<touch::Finger>, grab: Point, now: Point) -> Press {
        Press {
            by,
            grab: Vector::new(grab.x, grab.y),
            start: now,
            dragging: false,
            seen: Instant::now(),
        }
    }

    /// Whether a new press `by` means this one's release was lost: the same contact again,
    /// the mouse (one pointer), or one silent too long. A second finger is not.
    fn lost(&self, by: Option<touch::Finger>) -> bool {
        by.is_none() || self.by.is_none() || self.by == by || self.seen.elapsed() > STUCK
    }

    /// The contact is `now` on the screen: the window's new origin, once it is a drag.
    fn moved(&mut self, now: Point) -> Option<Point> {
        self.seen = Instant::now();
        self.dragging |= now.distance(self.start) > DRAG_START;
        self.dragging.then(|| now - self.grab)
    }
}

/// Where a contact `at` in the window at `origin` is on the screen (logical px). The mouse:
/// where the pointer is. The sum is not it while the window moves under the mouse (its new
/// origin and the mouse's place arrive out of step: a dragged button was left short of the
/// drop). A finger: the sum, which Windows orders (its pointer stays put under a touch);
/// X11 reports no move of an override-redirect window, and its pointer follows the finger.
fn on_screen(origin: Point, at: Point, scale: f32, finger: bool) -> Point {
    let pointer = (!finger || cfg!(target_os = "linux"))
        .then(pointer)
        .flatten();
    pointer.map_or(origin + Vector::new(at.x, at.y), |px| logical(px, scale))
}

fn logical((x, y): (i32, i32), scale: f32) -> Point {
    Point::new(x as f32 / scale, y as f32 / scale)
}

/// The pointer, physical desktop px (tests say so themselves).
fn pointer() -> Option<(i32, i32)> {
    #[cfg(test)]
    return tests::POINTER.get();
    #[cfg(not(test))]
    crate::shared::platform::capture::pointer()
}

/// The window while it is up.
#[derive(Debug, Clone, Copy)]
struct Shown {
    id: window::Id,
    /// Its origin as last reported (logical px at its screen's scale).
    origin: Point,
    /// Its diameter (logical px).
    d: f32,
    /// The window's scale now (it changes as a drag crosses to another screen).
    scale: f32,
    /// Where it was last put (physical px).
    at: Place,
}

/// The put-away target while the button is dragged.
#[derive(Debug, Clone, Copy)]
struct Bin {
    id: window::Id,
    /// Its screen.
    screen: Place,
    /// The button is drawn to it.
    near: bool,
}

#[derive(Debug, Default)]
pub struct Button {
    shown: Option<Shown>,
    /// The drag has been away from the target, which may now take it.
    armed: bool,
    /// The last tick found the mouse's button up.
    up: bool,
    bin: Option<Bin>,
    /// The "is off" toast whose Undo switches it on again.
    undo: Option<window::Id>,
    /// Switched on where there can be a button (not on Wayland).
    on: bool,
    press: Option<Press>,
    /// The pointer in the window (the mouse's button events carry no position).
    cursor: Point,
    /// The pointer is over it.
    over: bool,
    /// The origin of the screen it was last left on (`None`: the last run's, else primary).
    screen: Option<(i32, i32)>,
    /// That screen as last looked at.
    monitor: Option<Place>,
    /// A point of the screen a full-screen app covers.
    full: Option<(i32, i32)>,
    /// A tap's place (physical px): the capture it asks for opens there.
    tapped: Option<(i32, i32)>,
    /// Counts the touches: an older idle timer is dropped.
    idle: u32,
    dim: bool,
    /// Counts the presses: an older hold timer is dropped.
    holds: u32,
    /// What the window's picture shows (Windows: its face is a picture, `picture`).
    painted: Option<Look>,
    /// When the menu last lost the focus: the tap that took it away reopens nothing.
    menu_lost: Option<Instant>,
    /// The window that had the keyboard when the slices opened.
    back: Option<isize>,
    /// What the slices are open around: the button, or the pointer (the shortcut).
    around: Option<Place>,
}

/// The window in front (tests name their own).
fn front() -> Option<isize> {
    #[cfg(test)]
    return tests::FRONT.get();
    #[cfg(not(test))]
    window_rect::foreground()
}

/// The keyboard goes to `window` (tests note it).
fn give(window: Option<isize>) {
    #[cfg(test)]
    tests::GIVEN.with(|g| g.borrow_mut().extend(window));
    #[cfg(not(test))]
    window_rect::activate(window);
}

/// All that changes the button's picture: its state, its px and the theme.
type Look = (Status, u32, &'static str);

/// The screen the button is on: the one at `wanted`, else the primary one.
fn screen_of(places: &[Place], wanted: Option<(i32, i32)>) -> Option<Place> {
    let primary = || {
        (places.iter())
            .min_by_key(|p| (p.origin != (0, 0), p.origin))
            .copied()
    };
    (places.iter().find(|p| Some(p.origin) == wanted).copied()).or_else(primary)
}

/// The window (physical px) for the spot `(x, share of the height)` on the work area `work`,
/// `d` logical px wide.
fn put(work: Place, (x, share): (i32, i32), d: f32) -> Place {
    let px = |v: f32| (v * work.scale).round() as i32;
    let (d, margin) = (px(d), px(MARGIN));
    // that share of the room, to the nearest px (so a drop stays where it was)
    let at = |len: u32, share: i32| {
        let room = i64::from((len as i32 - d).max(0));
        let share = i64::from(share.clamp(0, WHOLE));
        ((room * share + i64::from(WHOLE) / 2) / i64::from(WHOLE)) as i32
    };
    let left = match x {
        LEFT => margin,
        RIGHT => work.px.0 as i32 - d - margin,
        _ => at(work.px.0, x - ACROSS),
    };
    Place {
        origin: (work.origin.0 + left, work.origin.1 + at(work.px.1, share)),
        px: (d as u32, d as u32),
        scale: work.scale,
    }
}

/// The spot of a window `d` physical px wide left at `at` on `work`, brought inside it.
fn spot_of(work: Place, at: (i32, i32), d: u32) -> (i32, i32) {
    let share = |v: i32, from: i32, len: u32| {
        let room = len.saturating_sub(d).max(1) as f32;
        (((v - from) as f32 / room * WHOLE as f32).round() as i32).clamp(0, WHOLE)
    };
    (
        ACROSS + share(at.0, work.origin.0, work.px.0),
        share(at.1, work.origin.1, work.px.1),
    )
}

/// The put-away target's window (physical px), `d` logical px wide: at the top centre of
/// `work`, growing about its own centre.
fn bin_place(work: Place, d: f32) -> Place {
    let px = |v: f32| (v * work.scale).round() as i32;
    let (big, top) = (len(BIN_NEAR), len(BIN_TOP));
    let (big, d) = (px(big), px(d));
    let centre = (
        work.origin.0 + work.px.0 as i32 / 2,
        work.origin.1 + px(top) + big / 2,
    );
    Place {
        origin: (centre.0 - d / 2, centre.1 - d / 2),
        px: (d as u32, d as u32),
        scale: work.scale,
    }
}

/// The target's diameter (inside `sized_on`).
fn bin_diameter(near: bool) -> f32 {
    len(if near { BIN_NEAR } else { BIN })
}

/// The slices around the button at `button` on `work` (physical px), and their window: a half
/// towards the screen's middle; a quarter where the half would leave the screen above or below.
fn fan_place(button: Place, work: Place) -> (Fan, Place) {
    let centre = |p: Place| {
        let half = |from: i32, len: u32| from as f32 + len as f32 / 2.0;
        (half(p.origin.0, p.px.0), half(p.origin.1, p.px.1))
    };
    let ((x, y), (middle, _)) = (centre(button), centre(work));
    let mut fan = Fan {
        left: x < middle,
        span: Span::Half,
    };
    let reach = (fan.reach() + MARGIN) * work.scale;
    let above = y - reach < work.origin.1 as f32;
    let below = y + reach > (work.origin.1 + work.px.1 as i32) as f32;
    fan.span = match (above, below) {
        (true, false) => Span::Down,
        (false, true) => Span::Up,
        _ => Span::Half,
    };
    let (size, at) = (fan.size(), fan.centre());
    let px = |v: f32| (v * work.scale).round();
    let place = Place {
        origin: ((x - px(at.x)) as i32, (y - px(at.y)) as i32),
        px: (px(size.width) as u32, px(size.height) as u32),
        scale: work.scale,
    };
    (fan, place)
}

/// `id`'s events that move or press the button.
fn events(id: window::Id) -> Subscription<Msg> {
    use iced::Event;
    iced::event::listen_with(|event, _, window| {
        let wanted = matches!(
            event,
            Event::Window(window::Event::Moved(_) | window::Event::Rescaled(_))
                | Event::Touch(_)
                | Event::Mouse(
                    mouse::Event::CursorMoved { .. }
                        | mouse::Event::CursorLeft
                        | mouse::Event::ButtonPressed(mouse::Button::Left)
                        | mouse::Event::ButtonReleased(mouse::Button::Left)
                )
        );
        wanted.then_some((window, event))
    })
    .with(id)
    .filter_map(|(id, (window, event))| (window == id).then_some(Msg::Event(event)))
}

impl Windows {
    /// After every message: the button's window is there exactly while it may show.
    /// `on`: the switch; `placeable`: windows can be placed and hidden here (not Wayland);
    /// `busy`: a capture or the overlay is up.
    pub fn sync_touch(&mut self, on: bool, placeable: bool, busy: bool) -> Task<Windows_> {
        let on = on && placeable;
        if std::mem::replace(&mut self.touch.on, on) != on {
            // the desktop's tray menu shows its tick
            crate::shared::platform::tray::refresh();
            // switched on: look at once (the watch comes every 2 s)
            (self.touch.full, self.touch.monitor) = (None, None);
            if on {
                self.look_around();
            }
        }
        let t = &self.touch;
        let covered = t
            .full
            .zip(t.monitor)
            .is_some_and(|((x, y), m)| m.rect().contains(Point::new(x as f32, y as f32)));
        let wanted = on && !busy && !covered;
        // (a new size, chosen or its screen's: closed, and opened again at it)
        let resized = (t.shown).is_some_and(|s| s.d != sized_on(t.monitor, diameter));
        // its menu goes with it, at once: a capture or a full-screen app is waiting (opened by the
        // shortcut with no button there: it goes for a capture only)
        let ours = self.tray_menu.as_ref().is_some_and(|(_, m)| m.is_touch());
        let goes = match t.shown {
            Some(_) => !wanted || resized,
            None => busy,
        };
        let menu = match goes && ours {
            true => (self.tray_menu.take()).map_or(Task::none(), |(id, _)| super::gone_now(id)),
            false => Task::none(),
        };
        let task = match self.touch.shown {
            Some(_) if !wanted || resized => {
                let closed = self.close_touch();
                match wanted {
                    true => closed.chain(self.open_touch()),
                    false => closed,
                }
            }
            None if wanted => self.open_touch(),
            _ => Task::none(),
        };
        let painted = self.paint_touch();
        Task::batch([menu, task, painted])
    }

    fn touch_status(&self) -> Status {
        match (self.touch.press.is_some(), self.touch.over) {
            (true, _) => Status::Pressed,
            (false, true) => Status::Hovered,
            _ => Status::Active,
        }
    }

    /// Windows: the button's face is a picture with its own alpha, so its edge is smooth at no
    /// cost in memory; drawn again only when what it shows changed. (X11 with a compositor
    /// blends the window itself; without one it stays cut.)
    fn paint_touch(&mut self) -> Task<Windows_> {
        match self.touch_face() {
            Some((id, px, face)) => os::picture(id, (px, px), face),
            None => Task::none(),
        }
    }

    /// The picture to show, if it isn't the one painted last.
    fn touch_face(&mut self) -> Option<(window::Id, u32, Vec<u8>)> {
        let Some(s) = self.touch.shown.filter(|_| cfg!(windows) || cfg!(test)) else {
            self.touch.painted = None;
            return None;
        };
        let px = (s.d * s.scale).round() as u32;
        let look = (
            self.touch_status(),
            px,
            crate::shared::kit::themes::current().id,
        );
        if self.touch.painted.replace(look) == Some(look) {
            return None;
        }
        let face = touch_disc::<()>(s.d, look.0);
        Some((
            s.id,
            px,
            crate::app::offscreen::alone(face, (px, px), s.scale),
        ))
    }

    /// The screens and the window in front, looked at.
    fn look_around(&mut self) {
        let wanted = self.touch_screen();
        self.touch.monitor = screen_of(&screen::all(), wanted);
        // (tests set `full` themselves: the machine's own windows are not asked)
        if !cfg!(test) {
            self.touch.full = window_rect::full_screen_app();
        }
    }

    fn touch_screen(&self) -> Option<(i32, i32)> {
        let saved = || crate::shared::config::current().general.touch_button_spot;
        (self.touch.screen).or_else(|| saved().map(|[x, y, ..]| (x, y)))
    }

    /// Where the button goes now.
    fn touch_place(&self) -> Option<Place> {
        let places = screen::all();
        let m = screen_of(&places, self.touch_screen())?;
        let spot = (self.memory)
            .get(memory::TOUCH, Remember::Saved(memory::TOUCH), m.origin)
            .unwrap_or(FIRST);
        let d = sized_on(Some(m), diameter);
        Some(put(screen::work_area(m), spot, d))
    }

    fn open_touch(&mut self) -> Task<Windows_> {
        let Some(place) = self.touch_place() else {
            return Task::none();
        };
        self.touch.monitor = screen_of(&screen::all(), self.touch_screen());
        let d = sized_on(self.touch.monitor, diameter);
        #[allow(unused_mut)]
        let mut settings = window::Settings {
            size: Size::new(d, d),
            resizable: false,
            position: spawn::position(Some(place), window::Position::Default),
            visible: false,
            ..window::Settings::default()
        };
        // X11: a window the window manager never gets: it takes no focus and no taskbar entry
        #[cfg(target_os = "linux")]
        {
            settings.platform_specific.override_redirect = true;
        }
        let radius = shape::radius(d / 2.0);
        let (id, open) = host::open(WidgetKind::TouchButton, settings, radius, POPUP);
        self.touch.shown = Some(Shown {
            id,
            origin: place.logical_origin(),
            d,
            scale: place.scale,
            at: place,
        });
        (self.touch.press, self.touch.over, self.touch.dim) = (None, false, false);
        // its face is painted before it shows (a paint asked before the window exists is lost)
        self.touch.painted = None;
        let open = match self.touch_face() {
            Some((_, px, face)) => {
                open.then(move |id| os::picture(id, (px, px), face.clone()).chain(Task::done(id)))
            }
            None => open,
        };
        Task::batch([
            // (showing it rewrites the window's style: never-activated is asked again after)
            spawn::placed(id, open, Some(place), POPUP)
                .chain(focus::lock(id))
                .chain(os::watch_cancel(id)),
            self.touch_idle(),
        ])
    }

    /// The button's window goes.
    fn close_touch(&mut self) -> Task<Windows_> {
        self.touch.press = None;
        let bin = (self.touch.bin.take()).map_or(Task::none(), |b| super::gone_now(b.id));
        let button = match self.touch.shown.take() {
            Some(s) => super::gone_now(s.id),
            None => Task::none(),
        };
        Task::batch([bin, button])
    }

    /// The window is being closed by the caller (`leave_frame`).
    pub(super) fn forget_touch(&mut self) {
        (self.touch.shown, self.touch.press, self.touch.bin) = (None, None, None);
    }

    /// The button and its slices leave the screen (the caller closes the windows).
    pub(super) fn take_touch(&mut self) -> Vec<window::Id> {
        let mut ids: Vec<_> = self.touch_window().into_iter().collect();
        ids.extend(self.touch.bin.map(|b| b.id));
        self.forget_touch();
        if self.tray_menu.as_ref().is_some_and(|(_, m)| m.is_touch()) {
            ids.extend(self.tray_menu.take().map(|(id, _)| id));
        }
        ids
    }

    /// The window `id` is gone by another hand.
    pub(super) fn touch_closed(&mut self, id: window::Id) {
        if self.touch.bin.is_some_and(|b| b.id == id) {
            self.touch.bin = None;
        }
        if self.touch.shown.is_some_and(|s| s.id == id) {
            (self.touch.shown, self.touch.press) = (None, None);
        }
    }

    pub(crate) fn touch_window(&self) -> Option<window::Id> {
        self.touch.shown.map(|s| s.id)
    }

    /// Where the last tap was (physical px), once: the capture it asked for opens there.
    pub(crate) fn take_tap(&mut self) -> Option<(i32, i32)> {
        self.touch.tapped.take()
    }

    /// A tap at `at`, as if the button saw it.
    #[cfg(test)]
    pub(crate) fn set_tap(&mut self, at: (i32, i32)) {
        self.touch.tapped = Some(at);
    }

    pub(super) fn touch_subscription(&self) -> Subscription<Msg> {
        Subscription::batch([
            match self.touch.on {
                true => motion::watch().map(|_| Msg::Watch),
                false => Subscription::none(),
            },
            match self.touch_window() {
                Some(id) => events(id),
                None => Subscription::none(),
            },
            match self.touch.press.is_some_and(|p| p.dragging) {
                true => motion::frames().map(|_| Msg::DragTick),
                false => Subscription::none(),
            },
        ])
    }

    pub(super) fn touch_view(&self, window: window::Id) -> Option<Element<'_, Windows_>> {
        if let Some(b) = self.touch.bin.filter(|b| b.id == window) {
            let d = sized_on(self.touch.monitor, || bin_diameter(b.near));
            return Some(bin_disc(d, b.near));
        }
        let s = self.touch.shown.filter(|s| s.id == window)?;
        Some(touch_disc(s.d, self.touch_status()))
    }

    /// Touched: whole again, and the idle time starts over.
    fn touch_wake(&mut self) -> Task<Windows_> {
        self.touch.idle = self.touch.idle.wrapping_add(1);
        match (std::mem::take(&mut self.touch.dim), self.touch_window()) {
            (true, Some(id)) => os::opacity(id, 1.0),
            _ => Task::none(),
        }
    }

    fn touch_hold(&mut self) -> Task<Windows_> {
        let n = self.touch.holds.wrapping_add(1);
        self.touch.holds = n;
        background(move |tx| {
            std::thread::sleep(HOLD);
            let _ = tx.unbounded_send(n);
        })
        .map(|n| Windows_::Touch(Msg::Held(n)))
    }

    /// The capture asked for next opens on the button's screen.
    pub(super) fn touch_aim(&mut self) {
        let at = self.touch.around.or(self.touch.shown.map(|s| s.at));
        if let Some(at) = at {
            let half = (at.px.0 / 2) as i32;
            self.touch.tapped = Some((at.origin.0 + half, at.origin.1 + half));
        }
    }

    fn touch_act(&mut self, action: Action) -> Task<Windows_> {
        // Windows: a tap on the button takes the menu's focus before the tap is seen, so
        // the menu it saw go is not one to open (or bring back)
        let lost = self.touch.menu_lost.take();
        if action == Action::Menu && lost.is_some_and(|at| at.elapsed() < HOLD) {
            self.touch_give_back();
            return Task::none();
        }
        // a tap while they go back brings them out again
        if action == Action::Menu
            && let Some((_, menu)) = self.tray_menu.as_mut()
            && menu.closing()
        {
            menu.reopen();
            return Task::none();
        }
        let open = self.tray_menu.as_ref().is_some_and(|(_, m)| m.is_touch());
        let close = match open {
            true => self.leave_tray_menu(None),
            false => Task::none(),
        };
        let act = match action {
            Action::Circle => {
                self.touch.around = None;
                self.touch_aim();
                Task::done(Windows_::Run(crate::Trigger::Capture(Instant::now())))
            }
            Action::Menu if !open => self.open_touch_menu(),
            Action::Menu => Task::none(),
        };
        Task::batch([close, act])
    }

    /// The slices closed with nothing picked and the user went nowhere else: the keyboard
    /// goes back to the app that had it.
    pub(super) fn touch_give_back(&mut self) {
        give(self.touch.back.take());
    }

    /// Whether the slices lost the focus by a tap elsewhere.
    pub(super) fn touch_went_elsewhere(&self) -> bool {
        self.touch.menu_lost.is_some()
    }

    /// The menu lost the focus: a tap outside it.
    pub(super) fn touch_menu_lost(&mut self) {
        self.touch.menu_lost = Some(Instant::now());
    }

    fn open_touch_menu(&mut self) -> Task<Windows_> {
        let Some(button) = self.touch.shown.map(|s| s.at) else {
            return Task::none();
        };
        let Some(m) = self.touch.monitor else {
            return Task::none();
        };
        self.open_slices(button, m)
    }

    /// The shortcut (S-08): the slices at the pointer, whether the button shows or not; pressed
    /// again they close.
    pub(crate) fn quick_tools(&mut self) -> Task<Windows_> {
        // open: they close; on their way back: out again
        if let Some((_, menu)) = self.tray_menu.as_mut().filter(|(_, m)| m.is_touch()) {
            if menu.closing() {
                menu.reopen();
                return Task::none();
            }
            return self.leave_tray_menu(None);
        }
        let Some(at) = pointer() else {
            return Task::none();
        };
        let Some(m) = screen::holding_px(&screen::all(), at, Size::new(1.0, 1.0), 1.0) else {
            return Task::none();
        };
        // (as if the button stood under the pointer)
        let d = (sized_on(Some(m), diameter) * m.scale).round();
        let half = (d / 2.0) as i32;
        let button = Place {
            origin: (at.0 - half, at.1 - half),
            px: (d as u32, d as u32),
            scale: m.scale,
        };
        self.open_slices(button, m)
    }

    fn open_slices(&mut self, button: Place, m: Place) -> Task<Windows_> {
        self.touch.around = Some(button);
        let work = screen::work_area(m);
        // at the button's size (its view too: `Menu::at`)
        let at = size_on(Some(m));
        let (menu, size, place, cut) = widget_scale::with(at, || {
            let (fan, place) = fan_place(button, work);
            let menu = tray_menu::Menu::touch(fan).at(at);
            let size = menu.size();
            // where nothing is see-through, the window is cut to the slices
            let cut = (!shape::smooth()).then(|| fan.pieces(place.scale));
            (menu, size, place, cut)
        });
        // the keyboard goes back to where it was (`touch_give_back`)
        (self.touch.back, self.touch.menu_lost) = (front(), None);
        let open = self.open_menu(menu, size, place);
        if let Some((_, menu)) = self.tray_menu.as_mut() {
            menu.start();
        }
        match (cut, self.tray_menu.as_ref()) {
            (Some(pieces), Some((id, _))) => open.chain(os::pieces(*id, pieces)),
            _ => open,
        }
    }

    fn touch_idle(&mut self) -> Task<Windows_> {
        let n = self.touch.idle.wrapping_add(1);
        self.touch.idle = n;
        // (X11 stays solid: without a compositor there is nothing to dim with)
        if !cfg!(windows) {
            return Task::none();
        }
        background(move |tx| {
            std::thread::sleep(IDLE);
            let _ = tx.unbounded_send(n);
        })
        .map(|n| Windows_::Touch(Msg::Idle(n)))
    }

    pub(super) fn touch_message(&mut self, msg: Msg) -> Task<Windows_> {
        match msg {
            Msg::Event(event) => self.touch_event(event),
            Msg::DragTick => {
                // the mouse's release can be lost (the lock screen, an elevation prompt):
                // twice in a row, as a tick may come before the release it saw
                let up = self.touch.press.is_some_and(|p| p.by.is_none()) && !button_down();
                match escape() || (up && std::mem::replace(&mut self.touch.up, up)) {
                    true => self.touch_give_up(),
                    false => {
                        self.touch.up = up;
                        Task::none()
                    }
                }
            }
            Msg::Idle(n) => match self.touch_window() {
                Some(id) if n == self.touch.idle && self.touch.press.is_none() => {
                    self.touch.dim = true;
                    os::opacity(id, IDLE_ALPHA)
                }
                _ => Task::none(),
            },
            Msg::Held(n) => match self.touch.press {
                Some(p) if n == self.touch.holds && !p.dragging => {
                    self.touch.press = None; // (its lift then does nothing)
                    self.touch_act(ON_HOLD)
                }
                _ => Task::none(),
            },
            Msg::Watch => {
                self.look_around();
                // a screen turned, scaled or gone: back to its place
                let place = self.touch.press.is_none().then(|| self.touch_place());
                match (self.touch.shown.as_mut(), place.flatten()) {
                    (Some(s), Some(place)) if s.at != place => {
                        (s.at, s.origin, s.scale) = (place, place.logical_origin(), place.scale);
                        place_window(s.id, place)
                    }
                    _ => Task::none(),
                }
            }
        }
    }

    fn touch_event(&mut self, event: iced::Event) -> Task<Windows_> {
        use iced::Event;
        use mouse::Button::Left;
        let t = &mut self.touch;
        let Some(shown) = t.shown.as_mut() else {
            return Task::none();
        };
        let (origin, scale) = (shown.origin, shown.scale);
        // the contact's new place, or its end (cancelled or not); others are ignored
        let (at, end) = match event {
            Event::Window(window::Event::Moved(to)) => {
                shown.origin = to;
                return Task::none();
            }
            Event::Window(window::Event::Rescaled(scale)) => {
                shown.scale = scale;
                return Task::none();
            }
            Event::Touch(touch::Event::FingerPressed { id, position }) => {
                if t.press.is_some_and(|p| !p.lost(Some(id))) {
                    return Task::none();
                }
                let now = on_screen(origin, position, scale, true);
                return self.touch_press(Press::down(Some(id), position, now));
            }
            Event::Mouse(mouse::Event::ButtonPressed(Left)) => {
                if t.press.is_some_and(|p| !p.lost(None)) {
                    return Task::none();
                }
                let now = on_screen(origin, t.cursor, scale, false);
                let press = Press::down(None, t.cursor, now);
                return self.touch_press(press);
            }
            Event::Touch(touch::Event::FingerMoved { id, position }) => {
                (Some((Some(id), position)), None)
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                t.cursor = position;
                if !std::mem::replace(&mut t.over, true) && t.press.is_none() {
                    return self.touch_wake();
                }
                (Some((None, position)), None)
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                t.over = false;
                return match t.press {
                    None => self.touch_idle(),
                    Some(_) => Task::none(),
                };
            }
            Event::Touch(touch::Event::FingerLifted { id, .. }) => {
                (None, Some((Some(id), os::take_cancelled())))
            }
            Event::Touch(touch::Event::FingerLost { id, .. }) => (None, Some((Some(id), true))),
            Event::Mouse(mouse::Event::ButtonReleased(Left)) => (None, Some((None, false))),
            _ => return Task::none(),
        };
        if let Some((by, at)) = at {
            let Some(press) = t.press.as_mut().filter(|p| p.by == by) else {
                return Task::none();
            };
            let Some(to) = press.moved(on_screen(origin, at, scale, by.is_some())) else {
                return Task::none();
            };
            if escape() {
                return self.touch_give_up();
            }
            let menu = match self.tray_menu.as_ref().is_some_and(|(_, m)| m.is_touch()) {
                true => self.leave_tray_menu(None),
                false => Task::none(),
            };
            let drawn = self.touch_drag(to);
            return Task::batch([menu, drawn]);
        }
        match end {
            Some((by, cancelled)) => match t.press.filter(|p| p.by == by) {
                Some(mut press) => {
                    t.press = None;
                    // the drop is where the pointer is now: the mouse's last move may never
                    // come (the window moving under it swallows it)
                    let last = pointer()
                        .filter(|_| !cancelled && by.is_none())
                        .and_then(|(x, y)| press.moved(logical((x, y), scale)));
                    let moved = last.map_or_else(Task::none, |to| self.touch_drag(to));
                    let to = press.dragging.then(|| last.unwrap_or(origin));
                    Task::batch([moved, self.touch_up(to, cancelled)])
                }
                None => Task::none(),
            },
            None => Task::none(),
        }
    }

    /// A contact went down; a drag whose release was lost ends first.
    fn touch_press(&mut self, press: Press) -> Task<Windows_> {
        let lost = match self.touch.press.is_some_and(|p| p.dragging) {
            true => self.touch_give_up(),
            false => Task::none(),
        };
        (self.touch.press, self.touch.armed, self.touch.up) = (Some(press), false, false);
        Task::batch([lost, self.touch_wake(), self.touch_hold()])
    }

    /// The contact is up: a drag stays where it is (on the target: switched off); a tap does
    /// `ON_TAP`.
    fn touch_up(&mut self, dragged: Option<Point>, cancelled: bool) -> Task<Windows_> {
        let Some(s) = self.touch.shown else {
            return Task::none();
        };
        let Some(to) = dragged else {
            let idle = self.touch_idle();
            if cancelled {
                return idle;
            }
            return Task::batch([idle, self.touch_act(ON_TAP)]);
        };
        let bin = self.touch.bin.take();
        let gone = bin.map_or(Task::none(), |b| super::close(b.id));
        if bin.is_some_and(|b| b.near) {
            // (taken back by the system: as if it had not been dragged)
            return match cancelled {
                true => Task::batch([gone, self.touch_back_to_place()]),
                false => Task::batch([gone, self.touch_dismiss()]),
            };
        }
        let px = |v: f32| (v * s.scale).round() as i32;
        let at = (px(to.x), px(to.y));
        let size = Size::new(s.d, s.d);
        let Some(m) = screen::holding_px(&screen::all(), at, size, s.scale) else {
            return Task::none();
        };
        let work = screen::work_area(m);
        let d = (s.d * m.scale).round() as u32;
        let spot = spot_of(work, at, d);
        self.memory.set(
            memory::TOUCH,
            Remember::Saved(memory::TOUCH),
            m.origin,
            spot,
        );
        (self.touch.screen, self.touch.monitor) = (Some(m.origin), Some(m));
        let place = put(work, spot, s.d);
        if let Some(s) = self.touch.shown.as_mut() {
            (s.at, s.origin, s.scale) = (place, place.logical_origin(), place.scale);
        }
        Task::batch([gone, place_window(s.id, place), self.touch_idle()])
    }

    /// The dragged button goes to `to` (its origin, logical px), or is drawn to the target at
    /// the top of the screen it is on, which opens, follows and grows with it.
    fn touch_drag(&mut self, to: Point) -> Task<Windows_> {
        let Some(s) = self.touch.shown else {
            return Task::none();
        };
        let at = (
            (to.x * s.scale).round() as i32,
            (to.y * s.scale).round() as i32,
        );
        let size = Size::new(s.d, s.d);
        let (mut to, mut bin) = (to, Task::none());
        let mut near_it = false;
        if let Some(m) = screen::holding_px(&screen::all(), at, size, s.scale) {
            let work = screen::work_area(m);
            let place = sized_on(self.touch.monitor, || bin_place(work, bin_diameter(false)));
            let half = |len: u32| len as f32 / 2.0;
            let centre = (
                place.origin.0 as f32 + half(place.px.0),
                place.origin.1 as f32 + half(place.px.1),
            );
            let own = s.d * s.scale / 2.0;
            let off = (at.0 as f32 + own - centre.0).hypot(at.1 as f32 + own - centre.1);
            let reach = sized_on(self.touch.monitor, || len(REACH)) * m.scale;
            // a short drag that starts beside the x is not a drop on it: armed once the
            // button has been outside its reach (where it rested, or on the way)
            let rested = (s.at.origin.0 as f32 + own - centre.0)
                .hypot(s.at.origin.1 as f32 + own - centre.1);
            self.touch.armed |= off > reach || rested > reach;
            let near = off <= reach && self.touch.armed;
            if near {
                to = Point::new((centre.0 - own) / s.scale, (centre.1 - own) / s.scale);
            }
            bin = self.touch_bin(work, near);
            near_it = near;
        }
        // (X11 sends no Moved for it)
        if let Some(s) = self
            .touch
            .shown
            .as_mut()
            .filter(|_| cfg!(target_os = "linux"))
        {
            s.origin = to;
        }
        let mut moved = window::move_to(s.id, to);
        if near_it {
            // on the target, not under it (it may have been opened or grown over the button)
            moved = moved.chain(os::raise(s.id));
        }
        Task::batch([bin, moved])
    }

    /// The target on `work`, `near` or not: opened, moved or drawn again as needed.
    fn touch_bin(&mut self, work: Place, near: bool) -> Task<Windows_> {
        let (d, place) = sized_on(self.touch.monitor, || {
            let d = bin_diameter(near);
            (d, bin_place(work, d))
        });
        let px = place.px.0;
        let face = || crate::app::offscreen::alone(bin_disc::<()>(d, near), (px, px), work.scale);
        let painted = cfg!(windows) || cfg!(test);
        if let Some(b) = self.touch.bin.as_mut() {
            if (b.screen, b.near) == (work, near) {
                return Task::none();
            }
            (b.screen, b.near) = (work, near);
            let id = b.id;
            let paint = match painted {
                true => os::picture(id, (px, px), face()),
                false => Task::none(),
            };
            return Task::batch([place_window(id, place), paint]);
        }
        #[allow(unused_mut)]
        let mut settings = window::Settings {
            size: Size::new(d, d),
            resizable: false,
            position: spawn::position(Some(place), window::Position::Default),
            visible: false,
            ..window::Settings::default()
        };
        #[cfg(target_os = "linux")]
        {
            settings.platform_specific.override_redirect = true;
        }
        let radius = shape::radius(bin_diameter(true) / 2.0);
        let (id, open) = host::open(WidgetKind::TouchBin, settings, radius, POPUP);
        self.touch.bin = Some(Bin {
            id,
            screen: work,
            near,
        });
        let open = match painted {
            true => {
                let face = face();
                open.then(move |id| os::picture(id, (px, px), face.clone()).chain(Task::done(id)))
            }
            false => open,
        };
        // the button stays on top of it
        let button = (self.touch_window()).map_or(Task::none(), os::raise);
        spawn::placed(id, open, Some(place), POPUP)
            .chain(focus::lock(id))
            .chain(button)
    }

    /// Back where it was before this drag.
    fn touch_back_to_place(&mut self) -> Task<Windows_> {
        let Some(s) = self.touch.shown.as_mut() else {
            return Task::none();
        };
        s.origin = s.at.logical_origin();
        let (id, at) = (s.id, s.at);
        Task::batch([place_window(id, at), self.touch_idle()])
    }

    /// Escape during a drag: nothing happens (the contact's lift is then nobody's).
    fn touch_give_up(&mut self) -> Task<Windows_> {
        self.touch.press = None;
        let gone = (self.touch.bin.take()).map_or(Task::none(), |b| super::close(b.id));
        Task::batch([gone, self.touch_back_to_place()])
    }

    /// Dropped on the target: the button goes and its setting is off; the pill offers Undo.
    fn touch_dismiss(&mut self) -> Task<Windows_> {
        let off = self.touch_set(false);
        // (an older Undo's pill goes: a click on it would be taken for this one's)
        let gone = Task::batch([self.close_touch(), self.close_action_toasts()]);
        let pill = self.toast_with(
            t!(l_touch_off),
            true,
            None,
            super::NOTICE_MS,
            Some(t!(sn_undo)),
        );
        self.touch.undo = self.toasts.last().map(|t| t.0);
        Task::batch([off, gone, pill])
    }

    /// The switch, turned from here: an open Settings window turns with it (and saves it).
    pub(crate) fn touch_set(&mut self, on: bool) -> Task<Windows_> {
        crate::shared::config::set_touch_button(on);
        match self.settings.is_some() {
            true => self.update(Windows_::Settings(
                crate::features::settings::Message::TouchButton(on),
            )),
            false => Task::none(),
        }
    }

    /// The "is off" pill is up: a toast's action is its Undo.
    pub(crate) fn touch_undo_pending(&self) -> bool {
        (self.touch.undo).is_some_and(|id| self.toasts.iter().any(|t| t.0 == id))
    }

    pub(crate) fn touch_undo(&mut self) -> Task<Windows_> {
        self.touch.undo = None;
        let on = self.touch_set(true);
        Task::batch([on, self.close_action_toasts()])
    }
}

/// The mouse's button held (tests say so themselves; X11 is not asked).
fn button_down() -> bool {
    #[cfg(test)]
    return !tests::UP.get();
    #[cfg(not(test))]
    crate::shared::platform::sys::pointer::left_button_down()
}

/// Escape held (tests say so themselves).
fn escape() -> bool {
    #[cfg(test)]
    return tests::ESCAPE.get();
    #[cfg(not(test))]
    crate::shared::platform::sys::pointer::escape_down()
}

#[cfg(test)]
#[path = "touch_button_tests.rs"]
mod tests;
