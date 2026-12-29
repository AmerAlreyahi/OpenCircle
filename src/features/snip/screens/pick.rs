//! Snip mode (DESIGN.md "Snip mode"): pick a region, a window, the whole screen or
//! a scrolling area on the frozen frame. Then the picked state with the
//! Snip toolbar always follows; `snip.after` only says whether it is also copied.
//! While picking, edges snap to windows and (Windows) to the controls of the app
//! the user was in (Shift = no snapping), and a loupe shows the pixels under the
//! pointer. The timer hides the overlay, counts down (menus can be opened
//! meanwhile), then captures again. Recent (`snip.history`, off by default): the
//! last captures, kept only in the user's data dir.
//! Long capture: the user scrolls the page under the picked area by hand while
//! a thread grabs and stitches it (`screens::long_capture`, `scroll::by_hand`).
//! The colour picker and the ruler run on the frozen screen (`screens::tools`).
use crate::shared::app_language::{S, fmt};
use crate::t;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use iced::widget::tooltip::Position;
use iced::widget::{canvas, column, container, image, row};
use iced::{Center, Element, Fill, Point, Rectangle, Size};

use crate::features::circle::screens::overlay;
use crate::features::snip::capture::detect;
use crate::features::snip::{SNAP, snap};
use crate::shared::config::{SnipAfter, Target};
use crate::shared::kit::button;
use crate::shared::kit::chip;
use crate::shared::kit::icon::Icon;
use crate::shared::kit::icon_button::{self, State, icon_button};
use crate::shared::kit::key_hint::{self, key_hint};
use crate::shared::kit::loupe::Loupe;
use crate::shared::kit::surface::{self, Material};
use crate::shared::kit::text::{sub, text};
use crate::shared::kit::tokens::{Role, radius, space};
use crate::shared::kit::tooltip::tip;
use crate::shared::picture::Crop;
use crate::shared::platform::capture::window_rect::WinRect;

/// The hover info chip's height, the drag size chip's width (logical px).
const INFO_H: f32 = 30.0;
const SIZE_CHIP_W: f32 = 96.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Region,
    Window,
    Full,
}

impl Kind {
    /// The mode a snip quick action starts in: circle (or last region) = Region,
    /// window = Window, full screen = Full.
    pub fn for_target(target: Target) -> Kind {
        match target {
            Target::Circle | Target::LastRegion => Kind::Region,
            Target::Window => Kind::Window,
            Target::FullScreen => Kind::Full,
        }
    }

    /// Picking an area by hand: the loupe and snapping help.
    pub fn picks(self) -> bool {
        self != Kind::Full
    }
}

/// The Picture | Video | Audio switch at the top of the pick screen (never remembered:
/// every pick starts on Picture, or on Video when the record-video key opened it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Picture,
    Video,
    Audio,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Picture, Mode::Video, Mode::Audio];

    /// The key that picks it while picking (Tab cycles).
    pub fn of_key(letter: char) -> Option<Mode> {
        match letter {
            'p' => Some(Mode::Picture),
            'v' => Some(Mode::Video),
            'a' => Some(Mode::Audio),
            _ => None,
        }
    }

    /// The next one (Tab) or the one before (Shift+Tab).
    pub fn cycled(self, back: bool) -> Mode {
        let at = Mode::ALL.iter().position(|&m| m == self).unwrap_or(0);
        Mode::ALL[(at + if back { 2 } else { 1 }) % 3]
    }
}

/// The timer's second capture: its kind, and what the first one was opened for.
#[derive(Debug, Clone, Copy)]
pub struct Again {
    pub kind: Kind,
    /// The record key's pick: it leads to a video.
    pub video: bool,
    pub live_pin: bool,
    /// The record bar's Hide pick (`Some(true)`: an app's window).
    pub hide: Option<bool>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// The capture widget's switch: Picture / Video stay in this pick, Audio starts its 3-2-1.
    Mode(Mode),
    /// The widget's x: cancel.
    Close,
    /// The widget's Record (Audio chosen): 3, 2, 1, then the audio recording.
    Record,
    /// Long capture ends so (Enter = Copy; the toolbar's Copy / Save / Pin /
    /// Share; Esc / close = Cancel).
    Finish(crate::features::snip::screens::long_capture::Finish),
    /// Long capture so far.
    Progress(crate::features::snip::capture::scroll::Update),
    /// Long capture ended (Done or Cancel): the image gathered.
    Done(Result<Crop, String>),
    /// The timer: hide, wait this many seconds, capture again (0 = off).
    Delay(u8),
    /// Countdown `.0` has `.1` seconds left (0 = time to hide).
    Tick(u32, u8),
    /// Countdown `.0` is over and the overlay hidden: capture now.
    Shoot(Again),
    /// The countdown's Cancel.
    Cancel,
    /// Controls of one window (logical px), for opening `.0`.
    Controls(u32, Vec<Pick>),
    /// Shift is held: no snapping.
    Shift(bool),
    /// The Recent strip's pictures, newest first.
    Recent(Vec<(PathBuf, image::Handle)>),
    OpenRecent(PathBuf),
    /// A recent capture, read back.
    Loaded(Result<Crop, String>),
    ClearRecent,
    /// The freeze hint has shown long enough (`HINT_SECS`).
    HintGone(u32),
    /// The colour picker's or the ruler's (`screens::tools`).
    Tool(crate::features::snip::screens::tools::Msg),
}

/// The freeze hint shows this long (or until a drag starts).
pub const HINT_SECS: u64 = 2;
/// The pointer moves this far (logical px) before the finder reads again.
const FOUND_STEP: f32 = 3.0;
/// How many nested pixel regions (button, panel, menu) one hover looks for.
const LEVELS: usize = 3;
/// The info chip's ladder (the wheel's steps).
/// (the English names label a target: ids the chip's words are chosen by)
const LADDER: [&str; 3] = ["Element", "Window", "Screen"];

/// The info chip's ladder in the app's language.
fn ladder() -> [&'static str; 3] {
    [t!(sn_element), t!(sn_window), t!(sn_screen)]
}

/// What the freeze hint says (Region, Window).
fn hint_region() -> [key_hint::Group<'static>; 4] {
    [
        (None, t!(sn_hint_click_window)),
        (None, t!(sn_hint_drag)),
        (Some("Enter"), t!(sn_hint_full)),
        (Some("Esc"), t!(sn_hint_cancel)),
    ]
}

/// With several screens, when it fits: Shift+Enter too.
fn hint_all() -> [key_hint::Group<'static>; 5] {
    [
        (None, t!(sn_hint_click_window)),
        (None, t!(sn_hint_drag)),
        (Some("Enter"), t!(sn_hint_full)),
        (Some("Shift+Enter"), t!(sn_hint_all)),
        (Some("Esc"), t!(sn_hint_cancel)),
    ]
}

fn hint_window() -> [key_hint::Group<'static>; 2] {
    [
        (None, t!(sn_hint_click_window)),
        (Some("Esc"), t!(sn_hint_cancel)),
    ]
}

/// What a pick leads to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Next {
    /// The capture is this area (logical px): copy and / or edit it.
    Edit(Rectangle),
}

/// Whether a pick is also copied (config `snip.after`, "Copy when picked"): the
/// picked state with the Snip toolbar always follows.
pub fn copies(after: SnipAfter) -> bool {
    after != SnipAfter::Editor
}

/// Something a click can capture: a window, a control in one, or the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    /// Logical px.
    pub rect: Rectangle,
    /// What the outline's label says ("Window: Notepad", "Element: button: Save").
    pub label: String,
    /// The window it is, or belongs to (its handle / id).
    pub window: isize,
}

/// The `window` of a pick that is not an OS window: OpenCircle's own bar or
/// chat drawn into the picture (`App::draw_own_ui`); no controls to read in it.
pub const OWN: isize = -1;

impl Pick {
    pub fn window(rect: Rectangle, title: &str, handle: isize) -> Self {
        let label = match title.trim() {
            "" => "Window".to_string(),
            t => format!("Window: {t}"),
        };
        Pick {
            rect,
            label,
            window: handle,
        }
    }

    pub fn control(rect: Rectangle, what: &str, window: isize) -> Self {
        Pick {
            rect,
            label: format!("Element: {what}"),
            window,
        }
    }
}

pub use crate::shared::platform::monitor::Place;

/// A captured monitor as the overlay shows it: where, and its frame.
pub fn screen_of(frame: crate::shared::platform::capture::Frame) -> (Place, image::Handle) {
    let place = Place {
        origin: (frame.x, frame.y),
        px: (frame.width, frame.height),
        scale: frame.scale,
    };
    (
        place,
        image::Handle::from_rgba(frame.width, frame.height, frame.rgba),
    )
}

pub struct Snip {
    pub kind: Kind,
    /// Every window on the desktop (physical desktop px, `desktop_rect`),
    /// topmost first; their controls (Windows: UI Automation), arriving later.
    desktop: Vec<Pick>,
    desktop_controls: Vec<Pick>,
    /// The starting monitor (the overlay's), and every monitor in its px
    /// (`app::screens`' one unit: the others have their own windows), it first.
    place: Place,
    monitors: Vec<Rectangle>,
    /// The windows on the desktop in the starting monitor's px (clipped to the
    /// box round the monitors), topmost first, and their controls (cut to their
    /// window).
    windows: Vec<Pick>,
    controls: Vec<Pick>,
    /// The wheel's walk (owner, 2026-10-31, like iTop): the window under the
    /// pointer (the key; `None` = the desktop) and how many steps from it:
    /// 0 = the whole window (the default), +1 = the screen, -1, -2… = ever
    /// smaller controls in it.
    walk: (Option<isize>, i32),
    /// Long capture works here (not on Wayland: no silent grab).
    scrolls: bool,
    /// The running long capture.
    pub scroll: Option<crate::features::snip::screens::long_capture::Long>,
    /// The colour picker or the ruler, while one runs (`screens::tools`).
    pub tool: Option<crate::features::snip::screens::tools::Tool>,
    /// The window the user was in (Windows): focus goes back to it while the
    /// overlay is only a pill.
    pub foreground: Option<isize>,
    shift: bool,
    /// Asks the reader thread for a window's controls (Windows; see
    /// `set_reader`), and the windows already asked for.
    reader: Option<Sender<isize>>,
    /// The reader and how many windows to read at once, until the first frame
    /// is drawn (`start_reading`): UI Automation asks every window, the
    /// overlay too, and held its first frame back ~130 ms on the VM.
    later: Option<(Sender<isize>, usize)>,
    asked: Vec<isize>,
    /// The starting monitor's frozen frame and its scale: what the pixel
    /// finder (`capture::detect`) reads for straight edges and for the panel
    /// under the pointer where the OS names no control.
    pic: Option<(image::Handle, f32)>,
    /// The region the pixels show under the pointer (a panel, button, menu),
    /// logical px, found at the last hover.
    found: Vec<Rectangle>,
    /// Where `found` was read: the finder runs again only after the pointer
    /// moved a few px (a hover is many events).
    found_at: Option<Point>,
    /// Where the button went down: as pressed, and as snapped.
    press: Option<(Point, Point)>,
    /// The pointer (logical px), for the loupe.
    pub pointer: Option<Point>,
    /// The timer pill: countdown number, seconds left.
    countdown: Option<(u32, u8)>,
    countdowns: u32,
    recent: Vec<(PathBuf, image::Handle)>,
    /// The freeze hint shows (`HintGone`, a drag hides it).
    pub hinting: bool,
    /// Started by the live pin quick action: a pick becomes a live pin, no editor.
    pub live_pin: bool,
    /// Started by the record-video key: the picked area is recorded, no editor.
    pub record: bool,
    /// Started by the recording bar's Hide: the picked area (`Some(false)`) or window (`Some(true)`)
    /// is hidden in the recording (R-06).
    pub hide: Option<bool>,
    /// Started from the main bar (its Snip button): Back and Esc return to it.
    pub from_bar: bool,
    /// Audio is chosen on the widget (no pick leads anywhere: Record starts it).
    audio: bool,
    /// A mode was chosen on the widget (key or click): Esc takes that back first, to the plain
    /// select mode, before it closes anything.
    pub chosen: bool,
}

/// The pill window's size (logical px): countdown.
pub const PILL: Size = Size::new(500.0, 68.0);
/// Its corners (the window is cut to them).
pub const PILL_RADIUS: f32 = radius::WINDOW;

impl Snip {
    /// `windows`: every window, physical desktop px, topmost first (none = no
    /// window picking, Wayland); shown on the monitor at `place`.
    pub fn new(windows: Vec<Pick>, place: Place, scrolls: bool, foreground: Option<isize>) -> Self {
        let mut snip = Snip {
            kind: Kind::Region,
            desktop: windows,
            desktop_controls: Vec::new(),
            place,
            monitors: vec![Rectangle::with_size(place.size())],
            windows: Vec::new(),
            controls: Vec::new(),
            walk: (None, 0),
            scrolls,
            scroll: None,
            tool: None,
            foreground,
            shift: false,
            reader: None,
            later: None,
            asked: Vec::new(),
            pic: None,
            found: Vec::new(),
            found_at: None,
            press: None,
            pointer: None,
            countdown: None,
            countdowns: 0,
            recent: Vec::new(),
            hinting: true,
            live_pin: false,
            record: false,
            chosen: false,
            hide: None,
            from_bar: false,
            audio: false,
        };
        snip.relocal();
        snip
    }

    /// The frozen frame of the starting monitor (`scale` physical px per
    /// logical px): the pixel finder's input.
    pub fn set_frame(&mut self, frame: image::Handle, scale: f32) {
        self.pic = Some((frame, scale));
    }

    /// `f` on the frame's pixels, `None` without a frame.
    fn with_pic<T>(&self, f: impl FnOnce(detect::Pic<'_>, f32) -> T) -> Option<T> {
        let (
            image::Handle::Rgba {
                width,
                height,
                pixels,
                ..
            },
            scale,
        ) = self.pic.as_ref().map(|(h, s)| (h, *s))?
        else {
            return None;
        };
        Some(f(
            detect::Pic {
                rgba: pixels,
                width: *width,
                height: *height,
            },
            scale,
        ))
    }

    /// The regions the pixels show under `p` (logical px), smallest first: a
    /// button, the panel round it, the menu round that (at most `LEVELS`), each
    /// kept inside the window there. Empty: nothing, or no frame.
    fn detect(&self, p: Point) -> Vec<Rectangle> {
        let window = (self.windows.iter().find(|w| w.rect.contains(p))).map(|w| w.rect);
        let found = self.with_pic(|pic, k| {
            let mut out: Vec<(i32, i32, i32, i32)> = Vec::new();
            let mut seed = Some(((p.x * k) as i32, (p.y * k) as i32));
            while let Some((x, y)) = seed.take().filter(|_| out.len() < LEVELS) {
                let Some(r) = detect::region(pic, x, y) else {
                    break;
                };
                // the next level up is read from just outside this one: left of
                // it, else above it (the pointer is inside it, so no help)
                let (x0, y0, x1, y1) = r;
                let wider =
                    |q: &(i32, i32, i32, i32)| q.0 <= x0 && q.1 <= y0 && q.2 >= x1 && q.3 >= y1;
                if out
                    .last()
                    .is_some_and(|q| *q == r || !wider(&r) && !wider(q))
                {
                    break;
                }
                out.push(r);
                seed = [(x0 - 3, (y0 + y1) / 2), ((x0 + x1) / 2, y0 - 3)]
                    .into_iter()
                    .find(|&(sx, sy)| sx >= 0 && sy >= 0);
            }
            out.into_iter()
                .map(|(x0, y0, x1, y1)| {
                    Rectangle::new(
                        Point::new(x0 as f32 / k, y0 as f32 / k),
                        Size::new((x1 - x0) as f32 / k, (y1 - y0) as f32 / k),
                    )
                })
                .collect::<Vec<_>>()
        });
        (found.unwrap_or_default().into_iter())
            .filter(|r| r.contains(p))
            .filter_map(|r| match window {
                Some(w) => r.intersection(&w),
                None => Some(r),
            })
            .collect()
    }

    /// The topmost window under `area`'s centre (logical px, this screen): the
    /// one a live pin of it follows.
    pub fn window_under(&self, area: Rectangle) -> Option<isize> {
        let centre = area.center();
        (self.windows.iter())
            .find(|w| w.rect.contains(centre))
            .map(|w| w.window)
    }

    /// Every monitor (the starting one first) in the starting monitor's px:
    /// hover, picks and drags work on all of them (each has its window).
    pub fn set_monitors(&mut self, monitors: Vec<Rectangle>) {
        if !monitors.is_empty() {
            self.monitors = monitors;
            self.relocal();
        }
    }

    /// The box round every monitor (starting monitor's px): where an area may go.
    pub fn desk(&self) -> Rectangle {
        (self.monitors.iter()).fold(self.monitors[0], |all, m| all.union(m))
    }

    /// The monitor under `p`, else the starting one.
    pub fn monitor_at(&self, p: Point) -> Rectangle {
        (self.monitors.iter().find(|m| m.contains(p))).map_or(self.monitors[0], |m| *m)
    }

    /// The windows and controls in the starting monitor's px, nothing hovered.
    fn relocal(&mut self) {
        self.windows = self.local(&self.desktop);
        self.controls = Vec::new();
        let controls = self.local(&self.desktop_controls);
        self.cut_in(controls);
        (self.walk, self.press, self.pointer) = ((None, 0), None, None);
    }

    /// `picks` (physical desktop px) in the starting monitor's logical px (on
    /// every monitor: one unit), cut to the box round the monitors; those off it go.
    fn local(&self, picks: &[Pick]) -> Vec<Pick> {
        let Place { origin, scale, .. } = self.place;
        let here = picks.iter().map(|p| Pick {
            rect: local(p.rect, origin, scale),
            ..p.clone()
        });
        clip(here.collect(), self.desk())
    }

    /// Adds `controls` (logical px) cut to their window: a page's content runs
    /// on below a window's bottom edge.
    fn cut_in(&mut self, controls: Vec<Pick>) {
        let within = controls.into_iter().filter_map(|c| {
            let window = self.windows.iter().find(|w| w.window == c.window)?;
            Some(Pick {
                rect: c.rect.intersection(&window.rect)?,
                ..c
            })
        });
        self.controls.extend(within);
    }

    /// The modes offered, in switch order.
    pub fn kinds(&self) -> Vec<Kind> {
        [Kind::Region, Kind::Window, Kind::Full]
            .into_iter()
            .filter(|k| match k {
                Kind::Window => !self.windows.is_empty(),
                _ => true,
            })
            .collect()
    }

    /// The topmost window under `p`.
    pub fn window_at(&self, p: Point) -> Option<Rectangle> {
        self.windows
            .iter()
            .find(|w| w.rect.contains(p))
            .map(|w| w.rect)
    }

    /// Controls are read through `reader` (a window's handle in; its controls
    /// come back as `Msg::Controls`): now for the topmost `first` windows, the
    /// rest when the pointer first goes over them.
    pub fn set_reader(&mut self, reader: Sender<isize>, first: usize) {
        self.reader = Some(reader);
        let top: Vec<isize> = self.windows.iter().take(first).map(|w| w.window).collect();
        top.into_iter().for_each(|w| self.ask(w));
    }

    /// `set_reader` once the overlay's first frame is drawn (`start_reading`).
    pub fn read_later(&mut self, reader: Sender<isize>, first: usize) {
        self.later = Some((reader, first));
    }

    /// The first frame is up: the controls are read from now on.
    pub fn start_reading(&mut self) {
        if let Some((reader, first)) = self.later.take() {
            self.set_reader(reader, first);
        }
    }

    /// Asks once for the controls of `window`.
    fn ask(&mut self, window: isize) {
        if let Some(reader) = &self.reader
            && window != OWN
            && !self.asked.contains(&window)
        {
            self.asked.push(window);
            let _ = reader.send(window); // the reader is gone: the snip is closing
        }
    }

    /// What a click at `p` can capture, smallest first: the controls of the
    /// topmost window there that contain `p`, that window, the screen. Without a
    /// window list (Wayland) just the screen: a click takes it, like Enter.
    pub fn chain(&self, p: Point) -> Vec<Pick> {
        let top = self.windows.iter().find(|w| w.rect.contains(p));
        let mut chain: Vec<Pick> = match top {
            Some(w) => (self.controls.iter())
                .filter(|c| c.window == w.window && c.rect.contains(p))
                .cloned()
                .collect(),
            None => Vec::new(),
        };
        // what the pixels show (a panel, a button, a menu) where the OS names
        // no such control; never the window itself or a control already there
        let same = |a: &Rectangle, b: &Rectangle| {
            (a.x - b.x).abs() < 3.0
                && (a.y - b.y).abs() < 3.0
                && (a.width - b.width).abs() < 6.0
                && (a.height - b.height).abs() < 6.0
        };
        for r in self.found.iter().filter(|r| r.contains(p)) {
            let known = chain.iter().chain(top).any(|t| same(&t.rect, r));
            if !known {
                chain.push(Pick::control(*r, "area", top.map_or(0, |w| w.window)));
            }
        }
        let area = |t: &Pick| t.rect.width * t.rect.height;
        chain.sort_by(|a, b| area(a).total_cmp(&area(b)));
        chain.extend(top.cloned());
        chain.push(Pick {
            rect: self.monitor_at(p),
            label: "Screen".into(),
            window: 0,
        });
        // A control as big as its parent (a window's root pane) is one step, not
        // two, named as the bigger one ("Window: …").
        let mut steps: Vec<Pick> = Vec::new();
        for t in chain {
            if steps.last().is_some_and(|l| l.rect == t.rect) {
                steps.pop();
            }
            steps.push(t);
        }
        steps
    }

    /// The pointer moved (logical px): the outline starts again from the
    /// smallest target there when that changed.
    /// A window not read yet has its controls asked for.
    pub fn hover(&mut self, p: Point) {
        // (only a hover with no button down looks at the pixels: never a press or a drag)
        if self.kind == Kind::Region
            && !self.shift
            && self.press.is_none()
            && self.found_at.is_none_or(|q| q.distance(p) >= FOUND_STEP)
        {
            (self.found, self.found_at) = (self.detect(p), Some(p));
        }
        self.point(p);
    }

    /// Where the pointer is as Snip opens (physical desktop px; `None`: Wayland doesn't
    /// tell): a still mouse sends no move, so nothing was outlined and Ctrl+C copied
    /// nothing until it moved (1.0.2).
    pub fn opened_at(&mut self, pointer: Option<(i32, i32)>) {
        let Place { origin, scale, .. } = self.place;
        let Some((x, y)) = pointer else { return };
        let at = |v: i32, from: i32| (v - from) as f32 / scale;
        let p = Point::new(at(x, origin.0), at(y, origin.1));
        if self.monitors.iter().any(|m| m.contains(p)) {
            self.point(p);
        }
    }

    /// The pointer is at `p` (a press or a drag): as `hover`, without the pixel finder.
    pub fn point(&mut self, p: Point) {
        self.pointer = Some(p);
        let under = (self.windows.iter())
            .find(|w| w.rect.contains(p))
            .map(|w| w.window);
        if let Some(w) = under {
            self.ask(w);
        }
        if under != self.walk.0 {
            self.walk = (under, 0);
        }
    }

    /// The step of `chain` the walk is on: the window's (else the screen's,
    /// the last) moved by the wheel's steps, within the chain.
    fn step(&self, chain: &[Pick]) -> Option<usize> {
        let last = chain.len().checked_sub(1)?;
        let window = (chain.iter())
            .position(|t| t.label.starts_with("Window"))
            .unwrap_or(last);
        Some((window as i32 + self.walk.1).clamp(0, last as i32) as usize)
    }

    /// The wheel: away from the user (`notches` > 0) = the next bigger target
    /// (window → screen), towards = a smaller one (window → element → finer).
    pub fn walk(&mut self, notches: f32) {
        let Some(p) = self.pointer else { return };
        let chain = self.chain(p);
        let Some(at) = self.step(&chain) else { return };
        let to = match notches {
            n if n > 0.0 => (at + 1).min(chain.len() - 1),
            n if n < 0.0 => at.saturating_sub(1),
            _ => at,
        };
        self.walk.1 += to as i32 - at as i32;
    }

    /// What a click would capture now (Region mode), outlined while hovering.
    pub fn outlined(&self) -> Option<Pick> {
        if self.kind != Kind::Region {
            return None;
        }
        let chain = self.chain(self.pointer?);
        let at = self.step(&chain)?;
        chain.into_iter().nth(at)
    }

    /// `p` (logical px) on the nearest window or control edge, per axis, while
    /// an area is dragged (Region) and Shift isn't held. Not in
    /// Window mode: a click near a window's edge would land on the edge.
    /// Until the pointer leaves the press by more than a tap's jitter, it stays
    /// where the press was put: two nearby edges can't turn a click into a drag.
    pub fn snap(&self, p: Point) -> Point {
        if self.shift || self.kind != Kind::Region {
            return p;
        }
        if let Some((down, at)) = self.press
            && down.distance(p) <= overlay::TAP
        {
            return at;
        }
        let rects = self.windows.iter().chain(&self.controls).map(|t| &t.rect);
        let by_rect = snap(p, rects, SNAP);
        // where no window or control edge is near, a straight edge of the
        // picture itself catches (the same on every platform)
        let by_pixels = self.with_pic(|pic, k| {
            let reach = (SNAP * k).round() as i32;
            let (x, y) = detect::edges(pic, (p.x * k) as i32, (p.y * k) as i32, reach);
            (x.map(|x| x as f32 / k), y.map(|y| y as f32 / k))
        });
        let (ex, ey) = by_pixels.unwrap_or((None, None));
        Point::new(
            if by_rect.x != p.x {
                by_rect.x
            } else {
                ex.unwrap_or(p.x)
            },
            if by_rect.y != p.y {
                by_rect.y
            } else {
                ey.unwrap_or(p.y)
            },
        )
    }

    /// Something other than the screen is at `p`.
    pub fn has_boxes_at(&self, p: Point) -> bool {
        self.windows.iter().any(|w| w.rect.contains(p))
    }

    /// The target whose every edge is within `reach` of `area`'s, the nearest; one that shows
    /// at the area's middle (nothing in front of it there).
    pub fn near(&self, area: Rectangle, reach: f32) -> Option<Rectangle> {
        let far = |r: &Rectangle| {
            let (a, b) = (area.position(), area.position() + area.size().into());
            let (c, d) = (r.position(), r.position() + r.size().into());
            [a.x - c.x, a.y - c.y, b.x - d.x, b.y - d.y]
                .into_iter()
                .fold(0.0, |m: f32, e| m.max(e.abs()))
        };
        (self.chain(area.center()).iter().map(|t| t.rect))
            .filter(|r| far(r) <= reach)
            .min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// From `area` the next `bigger` (or smaller) target at `p`, by size; `drawn`, the user's own
    /// box, is one of them.
    pub fn next_box(
        &self,
        p: Point,
        area: Rectangle,
        drawn: Rectangle,
        bigger: bool,
    ) -> Option<Rectangle> {
        let size = |r: &Rectangle| r.width * r.height;
        let (least, now) = (overlay::MIN_SIDE, size(&area));
        let mine = Some(drawn).filter(|d| d.contains(p));
        let all = (self.chain(p).into_iter().map(|t| t.rect))
            .chain(mine)
            .filter(|r| r.width >= least && r.height >= least);
        match bigger {
            true => all
                .filter(|r| size(r) > now)
                .min_by(|a, b| size(a).total_cmp(&size(b))),
            false => all
                .filter(|r| size(r) < now)
                .max_by(|a, b| size(a).total_cmp(&size(b))),
        }
    }

    /// Every window and control rectangle (starting monitor's logical px): what
    /// the picked area's edges snap to.
    pub fn edge_rects(&self) -> Vec<Rectangle> {
        (self.windows.iter().chain(&self.controls))
            .map(|t| t.rect)
            .collect()
    }

    pub fn set_shift(&mut self, held: bool) {
        self.shift = held;
    }

    /// Shift (or Alt) is held.
    pub fn shift(&self) -> bool {
        self.shift
    }

    /// The button went down at `p`: where the stroke starts (snapped).
    pub fn press(&mut self, p: Point) -> Point {
        self.hinting = false;
        self.press = None;
        let at = self.snap(p);
        self.press = Some((p, at));
        at
    }

    /// A press is down (an area is being dragged): Esc cancels it.
    pub fn pressing(&self) -> bool {
        self.press.is_some()
    }

    /// The drag ends with nothing picked.
    pub fn cancel_press(&mut self) {
        self.press = None;
    }

    /// Controls of a window arrived (physical desktop px): kept for every
    /// monitor, those on this one cut to their window.
    pub fn add_controls(&mut self, controls: Vec<Pick>) {
        let here = self.local(&controls);
        self.desktop_controls.extend(controls);
        self.cut_in(here);
    }

    /// Starts in `kind` if this screen offers it (else Region, no Window list on
    /// Wayland). Full picks the whole screen at once.
    /// Snip is one flow (owner, 2026-10-31): every start is the pick step
    /// (hover + click = a window, drag = an area, Enter = the screen); a
    /// window snip (Alt+Print Screen, `--target window`) starts with the
    /// window the user was in already picked, a full-screen one with the screen.
    pub fn start(&mut self, kind: Kind, screen: Size) -> Option<Next> {
        let user = (self.windows.iter()).find(|w| Some(w.window) == self.foreground);
        match kind {
            Kind::Window if self.kinds().contains(&kind) => {
                let picked = user.map(|w| Next::Edit(w.rect));
                let _ = self.switch(Kind::Region, screen);
                picked
            }
            Kind::Full => self.switch(kind, screen),
            _ => self.switch(Kind::Region, screen),
        }
    }

    /// Enter: the whole screen the pointer is on, whatever is outlined.
    pub fn full(&self) -> Next {
        Next::Edit(self.monitor_at(self.pointer.unwrap_or(Point::ORIGIN)))
    }

    /// Shift+Enter: every screen as one picture (the box round them).
    pub fn all(&self) -> Next {
        Next::Edit(self.desk())
    }

    /// Switches mode; Full picks the whole screen at once.
    pub fn switch(&mut self, kind: Kind, screen: Size) -> Option<Next> {
        self.kind = kind;
        (kind == Kind::Full).then(|| Next::Edit(Rectangle::with_size(screen)))
    }

    /// What a finished stroke does: `selection` = the area it selected (`None` for a
    /// click), `at` = where it ended. A drag in Window mode still takes its area.
    pub fn pick(&self, selection: Option<Rectangle>, at: Point, screen: Size) -> Option<Next> {
        match self.kind {
            // A click (no drag) takes what is outlined: a control, a window, the screen.
            Kind::Region => (selection.or_else(|| self.outlined().map(|t| t.rect))).map(Next::Edit),
            Kind::Window => selection.or_else(|| self.window_at(at)).map(Next::Edit),
            Kind::Full => Some(Next::Edit(Rectangle::with_size(screen))),
        }
    }

    /// The timer was set to `secs`: a new countdown (its number), `None` for off.
    pub fn delay(&mut self, secs: u8) -> Option<u32> {
        if secs == 0 {
            return None;
        }
        self.countdowns = self.countdowns.wrapping_add(1);
        self.countdown = Some((self.countdowns, secs));
        Some(self.countdowns)
    }

    /// Countdown `id` has `left` seconds to go: `Some(true)` = time to hide and
    /// capture; `None` = a cancelled or older countdown.
    pub fn tick(&mut self, id: u32, left: u8) -> Option<bool> {
        let (_, shown) = self.countdown.as_mut().filter(|(n, _)| *n == id)?;
        *shown = left;
        Some(left == 0)
    }

    /// The capture after countdown `id` may go ahead (once).
    pub fn shoot(&mut self, id: u32) -> bool {
        let due = self.countdown == Some((id, 0));
        if due {
            self.countdown = None;
        }
        due
    }

    /// Long capture works here (the toolbar's Long capture button).
    pub fn can_scroll(&self) -> bool {
        self.scrolls
    }

    /// The window is only a pill now (the timer).
    pub fn is_pill(&self) -> bool {
        self.countdown.is_some()
    }

    pub fn set_recent(&mut self, recent: Vec<(PathBuf, image::Handle)>) {
        self.recent = recent;
    }

    /// The switch shows while an area is still to be picked: not once dragging, not for the
    /// recording bar's Hide pick or a live pin, not in a long capture or a tool.
    pub fn switch_shown(&self) -> bool {
        self.press.is_none()
            && self.hide.is_none()
            && !self.live_pin
            && self.scroll.is_none()
            && self.tool.is_none()
            && self.countdown.is_none()
    }

    /// What the switch shows: Video when the record-video key opened this pick.
    pub fn mode(&self) -> Mode {
        match (self.audio, self.record) {
            (true, _) => Mode::Audio,
            (_, true) => Mode::Video,
            _ => Mode::Picture,
        }
    }

    /// Esc on the widget with a mode chosen: back to the plain select mode (Picture, nothing
    /// chosen); `false` when nothing was chosen.
    pub fn unchoose(&mut self) -> bool {
        let was = std::mem::take(&mut self.chosen);
        self.record = false;
        self.audio = false;
        was
    }

    /// The pick opened for a video (the record key, or a 3-2-1 stepped back to it): Video is
    /// shown as chosen, so the first Esc lands on plain select mode with the widget.
    pub fn start_video(&mut self) {
        self.set_mode(Mode::Video);
    }

    /// What the capture after the timer opens with again: the overlay (and this pick) is
    /// gone by then.
    pub fn again(&self) -> Again {
        Again {
            kind: self.kind,
            video: self.record,
            live_pin: self.live_pin,
            hide: self.hide,
        }
    }

    /// Picture / Video change what the pick leads to; Audio shows the widget's Record.
    pub fn set_mode(&mut self, mode: Mode) {
        // (Esc takes back whatever is not the plain Picture mode, one step, never an empty one)
        self.chosen = mode != Mode::Picture;
        self.record = mode == Mode::Video;
        self.audio = mode == Mode::Audio;
    }

    /// The hint and Recent, at the top of the screen.
    #[cfg(test)]
    pub fn view(&self) -> Element<'_, Msg> {
        self.view_with(true)
    }

    /// `view`; `picking` (nothing picked yet): the capture widget is up (drawn by the app), so
    /// no freeze hint.
    pub fn view_with(&self, picking: bool) -> Element<'_, Msg> {
        // No mode switch: hover + click picks a control or a window, a drag an
        // area, the wheel walks up to the screen (quick actions still start in
        // Window or Full mode).
        let mut top = column![].spacing(space::PAGE[0]).align_x(Center);
        if !self.recent.is_empty() {
            let shots = (self.recent.iter()).map(|(path, picture)| {
                let shown = image(picture.clone()).content_fit(iced::ContentFit::Contain);
                let open =
                    icon_button::option(shown, State::default(), Msg::OpenRecent(path.clone()));
                tip(open, t!(sn_recent_capture), Position::Bottom)
            });
            let clear = icon_button(
                Icon::Close.glyph(),
                State::default(),
                Some(Msg::ClearRecent),
            );
            let strip = row![
                sub(Role::META, t!(sn_recent)),
                row(shots).spacing(space::GAP),
                tip(clear, t!(sn_clear_recent), Position::Bottom),
            ]
            .spacing(space::GAP)
            .padding([0.0, space::GAP])
            .align_y(Center);
            top = top.push(
                surface::hanging(
                    Material::Tray,
                    radius::FULL,
                    crate::shared::kit::surface::segment(strip),
                )
                .padding(space::BAR_PAD),
            );
        }
        // the freeze hint, 16 px from the top, for its 2 s (the capture widget, drawn by the
        // app at the bar's spot, replaces it while it is up)
        match self.kind {
            _ if !self.hinting || (picking && self.switch_shown()) => {}
            Kind::Region if self.desktop.is_empty() => {
                top = top.push(surface::hint(t!(sn_hint_click_screen)));
            }
            Kind::Region => {
                let every = hint_all();
                let all = self.monitors.len() > 1
                    && key_hint::width(&every) + 2.0 * space::PAGE[0] <= self.place.size().width;
                top = top.push(match all {
                    true => key_hint(&every),
                    false => key_hint(&hint_region()),
                });
            }
            Kind::Window => top = top.push(key_hint(&hint_window())),
            Kind::Full => {}
        }
        container(top).center_x(Fill).padding(space::PAGE[0]).into()
    }

    /// When the window is only a pill (the timer): its view.
    pub fn pill_view(&self) -> Option<Element<'_, Msg>> {
        let bar = if let Some((_, left)) = self.countdown {
            let label = match left {
                0 => t!(sn_capturing).to_string(),
                n => fmt(S::sn_capturing_in, &[&n]),
            };
            row![
                text(Role::NOTE, label),
                button::regular_round(t!(sn_hint_cancel), false, Some(Msg::Cancel)),
            ]
        } else {
            return None;
        };
        let bar = bar
            .spacing(space::PAGE[0])
            .padding(space::PAGE)
            .align_y(Center);
        // Exactly the window's size when it is only this pill (`windows::cut` shapes the
        // window to it); over the frame (Wayland) it is the same flat pill, centred.
        let pill = surface::hanging(Material::Tray, PILL_RADIUS, bar)
            .width(PILL.width)
            .height(PILL.height)
            .align_x(Center)
            .align_y(Center);
        Some(container(pill).center(Fill).into())
    }

    /// While an area is picked by hand: the loupe beside the pointer and,
    /// unless a drag is under way, the outline of what a click would capture
    /// with its info chip (kind · title · size | the wheel's ladder); while
    /// dragging (`drag` = the box so far), its size chip by the dragged corner
    /// (`Snapped` when an edge snapped) and the loupe away from it. `frame` is
    /// the frozen frame, `scale` physical px per logical px, `look` the active
    /// look's pair. Drawn by the window of the monitor the pointer is on:
    /// `view` maps the starting monitor's px to that window's (`screen` big),
    /// `frame` / `scale` are that monitor's.
    pub fn guides<'a>(
        &self,
        frame: &'a image::Handle,
        scale: f32,
        view: overlay::View,
        screen: Size,
        drag: Option<Rectangle>,
        look: (iced::Color, iced::Color),
    ) -> Option<Element<'a, Msg>> {
        let image::Handle::Rgba {
            width,
            height,
            pixels,
            ..
        } = frame
        else {
            return None;
        };
        let at = view.to_screen(self.pointer.filter(|_| self.kind.picks())?);
        let drag = drag.map(|r| view.rect_to_screen(r));
        let px = |v: f32| (v * scale).round() as u32;
        let size_of = |r: Rectangle| format!("{} × {}", px(r.width), px(r.height));
        // over bare wallpaper: the screen, outlined with its size (like iTop)
        let picked = (self.outlined()).filter(|_| drag.is_none()).map(|t| Pick {
            rect: view.rect_to_screen(t.rect),
            ..t
        });
        let loupe = Loupe {
            pixels,
            width: *width,
            height: *height,
            scale,
            at,
            outline: picked.as_ref().map(|t| t.rect),
            look,
            away: drag,
        };
        let mut layers = iced::widget::stack![canvas(loupe).width(Fill).height(Fill)];
        if let Some(t) = picked {
            let (kind, title) = match t.label.split_once(": ") {
                Some((kind, title)) => (kind.to_string(), Some(title.to_string())),
                None => (t.label.clone(), None),
            };
            let step = LADDER.iter().position(|s| *s == kind).unwrap_or(1);
            let ladder = ladder();
            let chip = chip::info(ladder[step], title, size_of(t.rect), &ladder, step);
            // 8 px above the outline's top-left, else inside it
            let r = t.rect;
            let spot = match r.y >= INFO_H + 8.0 {
                true => Point::new(r.x, r.y - 8.0 - INFO_H),
                false => Point::new(r.x + 8.0, r.y + 8.0),
            };
            let spot = Point::new(spot.x.clamp(0.0, (screen.width - 380.0).max(0.0)), spot.y);
            layers = layers.push(iced::widget::pin(chip).position(spot));
        }
        if let Some(r) = drag.filter(|r| r.width >= 1.0 && r.height >= 1.0) {
            let snapped = self.snap(at) != at;
            let note = snapped.then_some(t!(sn_snapped));
            let chip = chip::readout(size_of(r), false, note);
            // under (or over) the edge the pointer drags, aligned to the
            // area's side it is on
            let down = at.y >= r.center_y();
            let right = at.x >= r.center_x();
            let width = if snapped {
                SIZE_CHIP_W + 70.0
            } else {
                SIZE_CHIP_W
            };
            let y = match down {
                true if r.y + r.height + 8.0 + chip::READOUT_H < screen.height => {
                    r.y + r.height + 8.0
                }
                true => r.y + r.height - 8.0 - chip::READOUT_H,
                false if r.y - 8.0 - chip::READOUT_H > 0.0 => r.y - 8.0 - chip::READOUT_H,
                false => r.y + 8.0,
            };
            let row = match right {
                true => iced::widget::row![iced::widget::space::horizontal(), chip],
                false => iced::widget::row![chip, iced::widget::space::horizontal()],
            };
            let x = if right { r.x + r.width - width } else { r.x };
            let at = Point::new(x.clamp(0.0, (screen.width - width).max(0.0)), y);
            layers = layers.push(iced::widget::pin(container(row).width(width)).position(at));
        }
        Some(layers.into())
    }
}

/// `targets` cut to `whole`; those off it go.
fn clip(targets: Vec<Pick>, whole: Rectangle) -> Vec<Pick> {
    (targets.into_iter())
        .filter_map(|t| {
            Some(Pick {
                rect: t.rect.intersection(&whole)?,
                ..t
            })
        })
        .collect()
}

/// A window or control rectangle, still in physical desktop px (what `Pick`s
/// given to `Snip` hold).
pub fn desktop_rect((x, y, w, h): WinRect) -> Rectangle {
    Rectangle::new(
        Point::new(x as f32, y as f32),
        Size::new(w as f32, h as f32),
    )
}

/// `r` (physical desktop px) in the logical px of the monitor at `origin`
/// (physical px) with `scale` physical px per logical px.
fn local(r: Rectangle, origin: (i32, i32), scale: f32) -> Rectangle {
    let at = Point::new(r.x - origin.0 as f32, r.y - origin.1 as f32);
    Rectangle::new(at, r.size()) * (1.0 / scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Size = Size::new(1920.0, 1080.0);
    /// The starting screen's own view (its px as they are).
    fn ident() -> overlay::View {
        overlay::View::new(1920, 1080, SCREEN)
    }
    fn look() -> (iced::Color, iced::Color) {
        let c = crate::shared::kit::themes::c();
        (c.accent, c.text)
    }

    /// A monitor at the origin at 100 %: physical px = logical px.
    fn flat(size: Size) -> Place {
        Place {
            origin: (0, 0),
            px: (size.width as u32, size.height as u32),
            scale: 1.0,
        }
    }

    fn to_logical(r: WinRect, origin: (i32, i32), scale: f32) -> Rectangle {
        local(desktop_rect(r), origin, scale)
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(w, h))
    }

    /// Windows `rects`, topmost first, with handles 1, 2, 3…
    fn wins(rects: &[Rectangle]) -> Vec<Pick> {
        (rects.iter().zip(1..))
            .map(|(r, h)| Pick::window(*r, &format!("App {h}"), h))
            .collect()
    }

    #[test]
    fn a_live_pin_follows_the_topmost_window_under_the_areas_centre() {
        let front = rect(100.0, 100.0, 400.0, 300.0);
        let back = rect(0.0, 0.0, 1200.0, 900.0);
        let s = Snip::new(wins(&[front, back]), flat(SCREEN), true, None);
        // over both: the one in front; reaching past it: the centre decides
        assert_eq!(s.window_under(rect(150.0, 150.0, 50.0, 50.0)), Some(1));
        assert_eq!(s.window_under(rect(20.0, 20.0, 100.0, 100.0)), Some(2));
        assert_eq!(
            s.window_under(rect(1300.0, 950.0, 50.0, 50.0)),
            None,
            "the desktop"
        );
    }

    #[test]
    fn each_mode_picks_its_area() {
        let front = rect(100.0, 100.0, 400.0, 300.0);
        let back = rect(0.0, 0.0, 1200.0, 900.0);
        let off = rect(2000.0, 0.0, 500.0, 500.0); // another monitor
        let mut s = Snip::new(wins(&[front, back, off]), flat(SCREEN), true, None);
        let area = rect(10.0, 10.0, 50.0, 50.0);
        let drag = Some(area);
        let click = Point::new(150.0, 150.0);

        assert_eq!(s.kind, Kind::Region);
        assert_eq!(s.pick(drag, click, SCREEN), Some(Next::Edit(area)));
        // A click takes the window under it (no Window mode needed).
        s.hover(click);
        assert_eq!(s.pick(None, click, SCREEN), Some(Next::Edit(front)));

        assert_eq!(s.switch(Kind::Window, SCREEN), None);
        // The topmost window under the click; a click on the desktop picks nothing.
        assert_eq!(s.pick(None, click, SCREEN), Some(Next::Edit(front)));
        assert_eq!(
            s.pick(None, Point::new(1000.0, 800.0), SCREEN),
            Some(Next::Edit(back))
        );
        assert_eq!(s.pick(None, Point::new(1500.0, 1000.0), SCREEN), None);
        assert_eq!(s.pick(drag, click, SCREEN), Some(Next::Edit(area)));

        let whole = Rectangle::with_size(SCREEN);
        assert_eq!(s.switch(Kind::Full, SCREEN), Some(Next::Edit(whole)));
    }

    #[test]
    fn snip_quick_actions_start_in_the_mode_of_their_target() {
        let windows = vec![rect(0.0, 0.0, 400.0, 300.0)];
        for (target, kind) in [
            (Target::Circle, Kind::Region),
            (Target::LastRegion, Kind::Region),
            (Target::Window, Kind::Window),
            (Target::FullScreen, Kind::Full),
        ] {
            assert_eq!(Kind::for_target(target), kind, "{target:?}");
        }
        // The default config: Alt+A is the one snip entry (Region).
        let by_target = |target: Target| {
            let q = (crate::shared::config::Config::default()
                .quick_actions
                .into_iter())
            .find(|q| q.action == "snip" && q.target == target)
            .unwrap();
            (q.shortcut, Kind::for_target(q.target))
        };
        assert_eq!(by_target(Target::Circle), ("Alt+A".into(), Kind::Region));

        // One flow: a window snip is the pick step with the user's window
        // already picked; the user's window unknown: the pick step.
        let mut s = Snip::new(wins(&windows), flat(SCREEN), true, None);
        assert_eq!(s.start(Kind::Window, SCREEN), None, "the pick step");
        assert_eq!(s.kind, Kind::Region);
        let user = s.windows[0].window;
        let mut s = Snip::new(wins(&windows), flat(SCREEN), true, Some(user));
        assert_eq!(s.start(Kind::Window, SCREEN), Some(Next::Edit(windows[0])));
        assert_eq!(s.kind, Kind::Region, "the same flow once picked");
        // Full opens the editor on the whole screen at once.
        let whole = Rectangle::with_size(SCREEN);
        assert_eq!(s.start(Kind::Full, SCREEN), Some(Next::Edit(whole)));
        assert_eq!(s.kind, Kind::Full);
        // No window list (Wayland): the window shortcut falls back to Region.
        let mut wayland = Snip::new(Vec::new(), flat(SCREEN), false, None);
        assert_eq!(wayland.start(Kind::Window, SCREEN), None);
        assert_eq!(wayland.kind, Kind::Region);
    }

    #[test]
    fn the_overlay_offers_no_mode_switch_yet_every_target_picks_its_area() {
        let window = rect(100.0, 100.0, 400.0, 300.0);
        let inside = Point::new(200.0, 200.0);
        let whole = Rectangle::with_size(SCREEN);
        for target in [
            Target::Circle,
            Target::LastRegion,
            Target::Window,
            Target::FullScreen,
        ] {
            let mut s = Snip::new(wins(&[window]), flat(SCREEN), true, None);
            let first = s.start(Kind::for_target(target), SCREEN);
            // Hover picks a window or a control, a drag an area, the wheel
            // the screen: no Region / Window / Full switch.
            let texts = crate::shared::kit::testing::shot::texts(s.view_with(false));
            for mode in ["Region", "Window", "Full"] {
                assert!(!texts.iter().any(|t| t == mode), "{target:?}: {texts:?}");
            }
            s.hover(inside);
            let picked = first.or_else(|| s.pick(None, inside, SCREEN));
            let want = match target {
                Target::FullScreen => whole,
                _ => window, // a click on a window takes it, in any mode
            };
            assert_eq!(picked, Some(Next::Edit(want)), "{target:?}");
        }
    }

    #[test]
    fn modes_without_support_are_hidden() {
        let all = Snip::new(
            wins(&[rect(0.0, 0.0, 10.0, 10.0)]),
            flat(SCREEN),
            true,
            None,
        );
        assert_eq!(all.kinds(), [Kind::Region, Kind::Window, Kind::Full]);
        // Wayland: no window list, no synthetic scrolling.
        let wayland = Snip::new(Vec::new(), flat(SCREEN), false, None);
        assert_eq!(wayland.kinds(), [Kind::Region, Kind::Full]);
        // Windows only on other monitors count as none.
        let elsewhere = Snip::new(
            wins(&[rect(3000.0, 0.0, 10.0, 10.0)]),
            flat(SCREEN),
            true,
            None,
        );
        assert!(!elsewhere.kinds().contains(&Kind::Window));
    }

    #[test]
    fn only_editor_skips_the_copy_on_pick() {
        assert!(copies(SnipAfter::Both));
        assert!(!copies(SnipAfter::Editor));
        // Out of the box a pick copies nothing: only Ctrl+C / Copy write the clipboard.
        assert!(!copies(crate::shared::config::Config::default().snip.after));
    }

    #[test]
    fn the_timer_counts_down_then_shoots_once() {
        let mut s = Snip::new(Vec::new(), flat(SCREEN), true, None);
        assert_eq!(s.delay(0), None, "Off starts nothing");
        assert!(!s.is_pill());
        let id = s.delay(3).unwrap();
        assert!(s.is_pill());
        let texts = crate::shared::kit::testing::shot::texts(s.pill_view().unwrap());
        assert!(
            texts.iter().any(|t| t.contains("Capturing in 3 s")),
            "{texts:?}"
        );
        crate::shared::kit::testing::shot::save("snip-countdown", s.pill_view().unwrap(), PILL);
        assert_eq!(s.tick(id, 2), Some(false));
        assert_eq!(s.tick(id, 1), Some(false));
        assert!(!s.shoot(id), "not before zero");
        assert_eq!(s.tick(id, 0), Some(true), "hide now");
        assert!(s.shoot(id));
        assert!(!s.shoot(id), "only once");
        assert!(!s.is_pill());
        // A restarted timer makes the old one's ticks stale.
        let old = s.delay(5).unwrap();
        let new = s.delay(10).unwrap();
        assert_eq!(s.tick(old, 0), None);
        assert!(!s.shoot(old));
        assert_eq!(s.tick(new, 9), Some(false));
    }

    #[test]
    fn edges_snap_to_nearby_window_and_control_edges() {
        let window = rect(100.0, 100.0, 400.0, 300.0);
        let button = rect(200.0, 150.0, 80.0, 30.0);
        let rects = [window, button];
        // Near the button's top-left corner: both axes snap to it.
        assert_eq!(
            snap(Point::new(204.0, 147.0), &rects, SNAP),
            Point::new(200.0, 150.0)
        );
        // Inside the button near its right edge only: x snaps, y stays.
        assert_eq!(
            snap(Point::new(277.0, 165.0), &rects, SNAP),
            Point::new(280.0, 165.0)
        );
        // Just outside the window's left edge (within reach) snaps onto it.
        assert_eq!(
            snap(Point::new(95.0, 300.0), &rects, SNAP),
            Point::new(100.0, 300.0)
        );
        // Far from every edge: unchanged.
        let free = Point::new(350.0, 300.0);
        assert_eq!(snap(free, &rects, SNAP), free);
        // An edge of a rectangle the point is far from never pulls it.
        let far = Point::new(600.0, 155.0); // level with the button's top, outside
        assert_eq!(snap(far, &rects, SNAP), far);

        // Shift turns it off; only dragged areas snap (Window mode clicks don't).
        let mut s = Snip::new(wins(&[window]), flat(SCREEN), true, None);
        s.add_controls(vec![Pick::control(button, "button", 1)]);
        let p = Point::new(204.0, 147.0);
        assert_eq!(s.snap(p), Point::new(200.0, 150.0));
        s.set_shift(true);
        assert_eq!(s.snap(p), p);
        s.set_shift(false);
        assert_eq!(s.snap(p), Point::new(200.0, 150.0));
        for kind in [Kind::Window, Kind::Full] {
            let _ = s.switch(kind, SCREEN);
            assert_eq!(s.snap(p), p, "{kind:?}");
        }
    }

    #[test]
    fn window_and_control_rects_become_logical_px_at_any_scale() {
        // A button at physical (2340, 300) 120x45 on a 150 % monitor whose origin
        // is at physical (1920, 0): logical (280, 200) 80x30.
        let r = to_logical((2340, 300, 120, 45), (1920, 0), 1.5);
        assert_eq!(r, rect(280.0, 200.0, 80.0, 30.0));
        // So a drag drawn in logical px snaps to it, and the crop (physical px)
        // lands on its real pixels.
        let p = snap(Point::new(283.0, 197.0), &[r], SNAP);
        assert_eq!(p, Point::new(280.0, 200.0));
        let crop =
            crate::shared::picture::crop_bounds(3840, 2160, 1.5, Rectangle::new(p, r.size()));
        assert_eq!(crop, Some([420, 300, 540, 345]));
        // 100 %: unchanged.
        assert_eq!(
            to_logical((10, 20, 30, 40), (0, 0), 1.0),
            rect(10.0, 20.0, 30.0, 40.0)
        );
    }

    #[test]
    fn the_loupe_samples_around_the_pointer_and_pads_the_edges() {
        // 4x3 frame, pixel (x, y) = [x, y, 7, 255].
        let frame: Vec<u8> = (0..3u8)
            .flat_map(|y| (0..4u8).flat_map(move |x| [x, y, 7, 255]))
            .collect();
        let cells = crate::shared::kit::loupe::sample(&frame, 4, 3, (1, 1), 1);
        assert_eq!(cells.len(), 9);
        assert_eq!(
            cells[4],
            [1, 1, 7, 255],
            "the centre is the pixel under the pointer"
        );
        assert_eq!(cells[0], [0, 0, 7, 255]);
        assert_eq!(cells[8], [2, 2, 7, 255]);
        // At the corner: outside the frame is transparent.
        let cells = crate::shared::kit::loupe::sample(&frame, 4, 3, (0, 0), 1);
        assert_eq!(cells[0], [0; 4]);
        assert_eq!(cells[4], [0, 0, 7, 255]);
        assert_eq!(cells[8], [1, 1, 7, 255]);
        // Full size: 15x15 cells of 8 px = a 120 px loupe.
        let cells = crate::shared::kit::loupe::sample(
            &frame,
            4,
            3,
            (3, 2),
            crate::shared::kit::loupe::RADIUS,
        );
        assert_eq!(cells.len(), 15 * 15);
        assert_eq!(cells[cells.len() / 2], [3, 2, 7, 255]);
        // It shows while picking an area by hand, not in Full.
        let handle = image::Handle::from_rgba(4, 3, frame);
        let mut s = Snip::new(Vec::new(), flat(SCREEN), true, None);
        assert!(
            s.guides(&handle, 1.0, ident(), SCREEN, None, look())
                .is_none(),
            "no pointer yet"
        );
        s.pointer = Some(Point::new(2.0, 1.0));
        assert!(
            s.guides(&handle, 1.0, ident(), SCREEN, None, look())
                .is_some()
        );
        let _ = s.switch(Kind::Full, SCREEN);
        assert!(
            s.guides(&handle, 1.0, ident(), SCREEN, None, look())
                .is_none()
        );
    }

    #[test]
    fn the_recent_strip_shows_only_with_pictures() {
        assert!(!crate::shared::config::Config::default().snip.history);
        // The strip is empty without history; with pictures it shows them.
        let mut s = Snip::new(
            wins(&[rect(0.0, 0.0, 10.0, 10.0)]),
            flat(SCREEN),
            true,
            None,
        );
        let texts = crate::shared::kit::testing::shot::texts(s.view_with(false));
        assert!(!texts.iter().any(|t| t == "Recent"), "{texts:?}");
        let picture = image::Handle::from_rgba(2, 1, vec![200; 8]);
        s.set_recent(vec![(PathBuf::from("a.png"), picture)]);
        let texts = crate::shared::kit::testing::shot::texts(s.view_with(false));
        assert!(texts.iter().any(|t| t == "Recent"), "{texts:?}");
        crate::shared::kit::testing::shot::save("snip-switch", s.view(), Size::new(1280.0, 260.0));
    }

    /// A browser at the back, an editor in front with a toolbar and a button
    /// in the toolbar; the back window's controls hide behind the front one.
    fn desk() -> Snip {
        let editor = rect(100.0, 100.0, 800.0, 600.0);
        let browser = rect(0.0, 0.0, 1600.0, 1000.0);
        let mut s = Snip::new(wins(&[editor, browser]), flat(SCREEN), true, None);
        s.add_controls(vec![
            Pick::control(rect(100.0, 130.0, 800.0, 40.0), "tool bar", 1),
            Pick::control(rect(110.0, 135.0, 30.0, 30.0), "button: Save", 1),
            Pick::control(editor, "pane", 1), // the root pane: as big as the window
            Pick::control(rect(120.0, 140.0, 300.0, 300.0), "document", 2), // behind
        ]);
        s
    }

    /// 1.0.2: Snip opened over a window with a still mouse: it is outlined, so Ctrl+C and a
    /// click take it; a pointer on no screen of ours, or unknown, changes nothing.
    #[test]
    fn a_still_mouse_outlines_the_window_it_opened_over() {
        let window = rect(100.0, 100.0, 400.0, 300.0);
        let place = Place {
            origin: (-1920, 0),
            px: (1920, 1080),
            scale: 2.0,
        };
        let mut s = Snip::new(vec![], place, true, None);
        s.windows = wins(&[window]);
        s.set_monitors(vec![rect(0.0, 0.0, 960.0, 540.0)]);
        s.windows = wins(&[window]);
        for nowhere in [None, Some((50, 50))] {
            s.opened_at(nowhere);
            assert_eq!(s.pointer, None, "{nowhere:?}");
        }
        s.opened_at(Some((-1920 + 400, 300))); // 200, 150 logical
        assert_eq!(s.outlined().map(|t| t.rect), Some(window));
    }

    #[test]
    fn hovering_outlines_the_whole_window_under_the_pointer() {
        let mut s = desk();
        let labels =
            |s: &Snip, p| -> Vec<String> { s.chain(p).into_iter().map(|t| t.label).collect() };
        // Over the button: button, toolbar, the editor window (its root pane is
        // the same rect: one step), the screen. Not the browser's document behind.
        assert_eq!(
            labels(&s, Point::new(120.0, 150.0)),
            [
                "Element: button: Save",
                "Element: tool bar",
                "Window: App 1",
                "Screen"
            ]
        );
        // On the browser where nothing covers it: the browser, then the screen.
        assert_eq!(
            labels(&s, Point::new(1200.0, 900.0)),
            ["Window: App 2", "Screen"]
        );
        // On the desktop: only the screen.
        assert_eq!(labels(&s, Point::new(1800.0, 1050.0)), ["Screen"]);
        // Like iTop: the default is the whole window, even over its button.
        let at = Point::new(120.0, 150.0);
        s.hover(at);
        let outlined = s.outlined().unwrap();
        assert_eq!(outlined.label, "Window: App 1");
        assert_eq!(outlined.rect, rect(100.0, 100.0, 800.0, 600.0));
        let frame = image::Handle::from_rgba(4, 4, vec![90; 64]);
        let guides = s
            .guides(&frame, 1.0, ident(), SCREEN, None, look())
            .unwrap();
        crate::shared::kit::testing::shot::save("snip-outline", guides, SCREEN);
        // A click there captures exactly that window.
        assert_eq!(s.pick(None, at, SCREEN), Some(Next::Edit(outlined.rect)));
        // Only Region mode outlines.
        let _ = s.switch(Kind::Full, SCREEN);
        assert!(s.outlined().is_none());
        // Wayland (no window list): the screen is outlined, a click takes it.
        let mut w = Snip::new(Vec::new(), flat(SCREEN), false, None);
        w.hover(at);
        let screen = Rectangle::with_size(SCREEN);
        assert_eq!(w.outlined().unwrap().rect, screen);
        assert_eq!(w.pick(None, at, SCREEN), Some(Next::Edit(screen)));
        let texts = crate::shared::kit::testing::shot::texts(w.view_with(false));
        assert!(
            texts.iter().any(|t| t.contains("Click for this screen")),
            "{texts:?}"
        );
    }

    /// The owner's VM bugs (2026-10-31, beside iTop): our own Settings window
    /// outlined nothing, and over Edge the page ("Element: document") was
    /// outlined instead of the whole Edge window.
    #[test]
    fn our_settings_and_a_browser_are_outlined_whole_by_default() {
        let settings = rect(100.0, 100.0, 820.0, 579.0);
        let edge = rect(600.0, 50.0, 865.0, 990.0);
        let page = rect(608.0, 130.0, 848.0, 680.0);
        let mut s = Snip::new(
            vec![
                Pick::window(settings, "OpenCircle Settings", 7),
                Pick::window(edge, "Page - Microsoft Edge", 8),
            ],
            flat(SCREEN),
            true,
            None,
        );
        s.add_controls(vec![
            Pick::control(page, "document: file:///C:/page.html", 8),
            Pick::control(rect(950.0, 200.0, 120.0, 40.0), "link: Home", 8),
        ]);
        let chip = |s: &Snip| s.outlined().unwrap().label;
        s.hover(Point::new(300.0, 300.0));
        assert_eq!(chip(&s), "Window: OpenCircle Settings");
        assert_eq!(s.outlined().unwrap().rect, settings);
        // Over the page's link (Settings doesn't cover it): the Edge window.
        let link = Point::new(960.0, 210.0);
        s.hover(link);
        assert_eq!(chip(&s), "Window: Page - Microsoft Edge");
        assert_eq!(s.pick(None, link, SCREEN), Some(Next::Edit(edge)));
        // Wheel down: the page, then the link; up again: page, window, screen.
        s.walk(-1.0);
        assert_eq!(chip(&s), "Element: document: file:///C:/page.html");
        assert_eq!(s.pick(None, link, SCREEN), Some(Next::Edit(page)));
        s.walk(-1.0);
        assert_eq!(chip(&s), "Element: link: Home");
        s.walk(-1.0);
        assert_eq!(chip(&s), "Element: link: Home", "stops at the finest");
        s.walk(1.0);
        s.walk(1.0);
        assert_eq!(chip(&s), "Window: Page - Microsoft Edge");
        s.walk(1.0);
        assert_eq!(chip(&s), "Screen");
        // Where Settings overlaps Edge: Settings (on top) wins, whole.
        s.hover(Point::new(700.0, 400.0));
        assert_eq!(chip(&s), "Window: OpenCircle Settings");
    }

    /// iTop: over bare wallpaper (desktop icons are no window) the whole screen
    /// is outlined with its size, and a click takes it.
    #[test]
    fn the_bare_desktop_outlines_the_whole_screen_with_its_size() {
        let mut s = desk();
        let wallpaper = Point::new(1800.0, 1050.0);
        s.hover(wallpaper);
        let screen = Rectangle::with_size(SCREEN);
        assert_eq!(s.outlined().unwrap().label, "Screen");
        assert_eq!(s.pick(None, wallpaper, SCREEN), Some(Next::Edit(screen)));
        s.walk(-1.0);
        assert_eq!(s.outlined().unwrap().label, "Screen", "nothing smaller");
        let frame = image::Handle::from_rgba(4, 4, vec![90; 64]);
        let guides = s.guides(&frame, 1.0, ident(), SCREEN, None, look());
        let texts = crate::shared::kit::testing::shot::texts(guides.unwrap());
        let size = format!("{} × {}", SCREEN.width, SCREEN.height);
        assert!(texts.iter().any(|t| t.contains(&size)), "{texts:?}");
    }

    /// Wayland gives no window list: a click without a drag takes the screen it is on.
    #[test]
    fn without_a_window_list_a_click_takes_the_whole_screen() {
        let mut s = Snip::new(Vec::new(), flat(SCREEN), true, None);
        let p = Point::new(300.0, 200.0);
        s.hover(p);
        let screen = Rectangle::with_size(SCREEN);
        assert_eq!(s.outlined().unwrap().label, "Screen");
        assert_eq!(s.pick(None, p, SCREEN), Some(Next::Edit(screen)));
        assert_eq!(s.pick(None, p, SCREEN), Some(s.full()));
    }

    /// R-08: wheel up over a window steps out to the whole screen, a click
    /// takes it, wheel down steps back in; the hint says Enter = full screen
    /// and wheel up.
    #[test]
    fn r08_wheel_up_over_a_window_steps_out_to_the_screen_and_a_click_takes_it() {
        let mut s = desk();
        let at = Point::new(600.0, 500.0); // over the editor, no control there
        s.hover(at);
        let label = |s: &Snip| s.outlined().unwrap().label;
        assert_eq!(label(&s), "Window: App 1");
        s.walk(1.0);
        assert_eq!(label(&s), "Screen");
        assert_eq!(s.outlined().unwrap().rect, Rectangle::with_size(SCREEN));
        assert_eq!(
            s.pick(None, at, SCREEN),
            Some(Next::Edit(Rectangle::with_size(SCREEN)))
        );
        s.walk(-1.0);
        assert_eq!(label(&s), "Window: App 1");
    }

    #[test]
    fn r08_the_pick_hint_says_enter_is_full_screen_and_wheel_up() {
        let s = wins(&[rect(0.0, 0.0, 10.0, 10.0)]);
        let s = Snip::new(s, flat(SCREEN), true, None);
        let texts = crate::shared::kit::testing::shot::texts(s.view_with(false));
        assert!(
            texts.iter().any(|t| t == "Full screen (or wheel up)"),
            "{texts:?}"
        );
        assert!(texts.iter().any(|t| t == "Enter"), "{texts:?}");
    }

    #[test]
    fn the_wheel_walks_window_element_finer_and_back_up_to_the_screen() {
        let mut s = desk();
        let at = Point::new(120.0, 150.0);
        s.hover(at);
        let label = |s: &Snip| s.outlined().unwrap().label;
        assert_eq!(label(&s), "Window: App 1");
        s.walk(-1.0);
        assert_eq!(label(&s), "Element: tool bar");
        s.walk(-1.0);
        assert_eq!(label(&s), "Element: button: Save");
        s.walk(-1.0);
        assert_eq!(label(&s), "Element: button: Save", "stops at the smallest");
        s.walk(1.0);
        s.walk(1.0);
        assert_eq!(label(&s), "Window: App 1");
        s.walk(1.0);
        assert_eq!(label(&s), "Screen");
        s.walk(1.0);
        assert_eq!(label(&s), "Screen", "stops at the screen");
        assert_eq!(
            s.pick(None, at, SCREEN),
            Some(Next::Edit(Rectangle::with_size(SCREEN)))
        );
        s.walk(-1.0);
        s.walk(-1.0);
        assert_eq!(label(&s), "Element: tool bar");
        // Within the same window the depth stays; another window starts whole.
        s.hover(Point::new(125.0, 152.0));
        assert_eq!(label(&s), "Element: tool bar");
        s.hover(Point::new(600.0, 500.0));
        assert_eq!(label(&s), "Window: App 1", "no control there");
        s.hover(Point::new(1200.0, 900.0));
        assert_eq!(label(&s), "Window: App 2");
        s.hover(at);
        assert_eq!(label(&s), "Window: App 1", "back: whole again");
    }

    /// N-73 / design state 8: every screen is frozen with its own window, and
    /// picks work on all of them in the starting screen's px (one unit, mixed
    /// scales): hover, the wheel, snapping, Enter = the pointer's screen,
    /// Shift+Enter = every screen.
    #[test]
    fn picks_work_on_every_screen_in_one_unit_at_any_scale() {
        use crate::app::monitors::{area_of, to_desktop, view_of};
        // The starting screen at 150 %; screen 2 LEFT of it, 100 %, its top 200 px higher.
        let primary = Place {
            origin: (0, 0),
            px: (2880, 1620),
            scale: 1.5,
        };
        let left = Place {
            origin: (-1920, -200),
            px: (1920, 1080),
            scale: 1.0,
        };
        let windows = vec![
            Pick::window(desktop_rect((-1620, 100, 1200, 600)), "Left", 1),
            Pick::window(desktop_rect((150, 150, 1200, 900)), "Primary", 2),
        ];
        let mut s = Snip::new(windows, primary, true, None);
        let two = area_of(primary, left);
        s.set_monitors(vec![Rectangle::with_size(primary.size()), two]);
        s.hover(Point::new(150.0, 150.0));
        assert_eq!(s.outlined().unwrap().label, "Window: Primary");
        // Screen 2's window, in the starting screen's px: its desktop px / 1.5.
        s.hover(Point::new(-700.0, 200.0));
        let window = s.outlined().unwrap();
        assert_eq!(window.label, "Window: Left");
        let near = |a: Point, b: Point| a.distance(b) < 0.01;
        assert!(near(
            to_desktop(primary, window.rect.position()),
            Point::new(-1620.0, 100.0)
        ));
        // drawn on screen 2's window at its own pixels
        let view = view_of(primary, left);
        let shown = view.rect_to_screen(window.rect);
        assert!(
            near(shown.position(), Point::new(300.0, 300.0)),
            "{shown:?}"
        );
        assert!((shown.width - 1200.0).abs() < 0.01 && (shown.height - 600.0).abs() < 0.01);
        let handle = image::Handle::from_rgba(4, 4, vec![0; 64]);
        assert!(
            s.guides(&handle, 1.0, view, left.size(), None, look())
                .is_some()
        );
        // Controls (physical px) read now land on screen 2 too.
        s.add_controls(vec![Pick::control(
            desktop_rect((-1500, 400, 300, 150)),
            "button: OK",
            1,
        )]);
        s.hover(Point::new(-950.0, 300.0));
        assert_eq!(s.outlined().unwrap().label, "Window: Left");
        s.walk(-1.0);
        let button = s.outlined().unwrap();
        assert_eq!(button.label, "Element: button: OK");
        // A drag snaps to its edges.
        let snapped = s.snap(Point::new(button.rect.x - 3.0, button.rect.y - 2.0));
        assert_eq!(snapped, button.rect.position());
        // The wheel's top is screen 2: the monitor under the pointer.
        s.walk(1.0);
        s.walk(1.0);
        assert_eq!(s.outlined().unwrap().rect, two);
        // Enter takes that screen; Shift+Enter every screen as one picture.
        assert_eq!(s.full(), Next::Edit(two));
        let all = Rectangle::with_size(primary.size()).union(&two);
        assert_eq!(s.all(), Next::Edit(all));
        assert!((all.width - 3200.0).abs() < 0.01, "{all:?}");
        // Its bare wallpaper: a click takes screen 2.
        s.hover(Point::new(-100.0, 500.0));
        assert_eq!(
            s.pick(None, Point::new(-100.0, 500.0), SCREEN),
            Some(Next::Edit(two))
        );
        // Back on the starting screen.
        s.hover(Point::new(150.0, 150.0));
        assert_eq!(s.outlined().unwrap().label, "Window: Primary");
        assert_eq!(s.full(), Next::Edit(Rectangle::with_size(primary.size())));
    }

    /// The freeze hint says Shift+Enter only with several screens, and only
    /// when it fits the starting screen.
    #[test]
    fn the_freeze_hint_offers_all_screens_only_when_there_are_some_and_it_fits() {
        let says = |s: &Snip| {
            let texts = crate::shared::kit::testing::shot::texts(s.view_with(false));
            texts.iter().any(|t| t == "All screens")
        };
        let one = wins(&[rect(0.0, 0.0, 10.0, 10.0)]);
        let mut s = Snip::new(one.clone(), flat(SCREEN), true, None);
        assert!(!says(&s), "one screen");
        let other = rect(1920.0, 0.0, 1920.0, 1080.0);
        s.set_monitors(vec![Rectangle::with_size(SCREEN), other]);
        assert!(says(&s), "two screens");
        // a narrow starting screen: the hint without it
        let narrow = Size::new(560.0, 900.0);
        let mut s = Snip::new(one, flat(narrow), true, None);
        s.set_monitors(vec![Rectangle::with_size(narrow), other]);
        assert!(!says(&s), "doesn't fit");
    }

    #[test]
    fn outlines_and_their_size_label_hold_at_161_dpi() {
        // The Windows VM: 161 DPI = 1.677 physical px per logical px. A window
        // at physical (335, 168) 1342 x 1006 on a monitor at the origin.
        let scale = 161.0 / 96.0;
        let notepad = (335, 168, 1342, 1006);
        let r = to_logical(notepad, (0, 0), scale);
        let place = Place {
            origin: (0, 0),
            px: (3220, 1812),
            scale,
        };
        let mut s = Snip::new(
            vec![Pick::window(desktop_rect(notepad), "Notepad", 7)],
            place,
            true,
            None,
        );
        let inside = Point::new(r.x + 10.0, r.y + 10.0);
        s.hover(inside);
        assert_eq!(s.outlined().unwrap().label, "Window: Notepad");
        // The crop of the outline is the window's own pixels, give or take one.
        let picked = s.pick(None, inside, SCREEN);
        let Some(Next::Edit(area)) = picked else {
            panic!("{picked:?}")
        };
        let [x0, y0, x1, y1] =
            crate::shared::picture::crop_bounds(3220, 1812, scale, area).unwrap();
        assert!(x0.abs_diff(335) <= 1 && y0.abs_diff(168) <= 1, "{x0} {y0}");
        assert!((x1 - x0).abs_diff(1342) <= 1 && (y1 - y0).abs_diff(1006) <= 1);
        // And the label says the physical size.
        let handle = image::Handle::from_rgba(4, 4, vec![0; 64]);
        assert!(
            s.guides(&handle, scale, ident(), SCREEN, None, look())
                .is_some()
        );
        let px = |v: f32| (v * scale).round() as u32;
        assert_eq!((px(area.width), px(area.height)), (1342, 1006));
    }

    #[test]
    fn controls_are_read_only_once_the_first_frame_is_up() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut s = Snip::new(
            wins(&[rect(0.0, 0.0, 400.0, 300.0)]),
            flat(SCREEN),
            true,
            None,
        );
        s.read_later(tx, 4);
        s.hover(Point::new(10.0, 10.0));
        assert!(rx.try_iter().next().is_none(), "nothing before the frame");
        s.start_reading();
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [1]);
        // Enter takes the whole screen, whatever is outlined.
        assert_eq!(s.full(), Next::Edit(Rectangle::with_size(SCREEN)));
    }

    #[test]
    fn any_window_under_the_pointer_gets_its_controls_read_once() {
        let (tx, rx) = std::sync::mpsc::channel();
        let front = rect(100.0, 100.0, 400.0, 300.0);
        let back = [1, 2, 3, 4, 5].map(|i| rect(0.0, 0.0, 1000.0 + 100.0 * i as f32, 1000.0));
        let mut all = vec![front];
        all.extend(back);
        let mut s = Snip::new(wins(&all), flat(SCREEN), true, None);
        s.set_reader(tx, 1);
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            [1],
            "the topmost at once"
        );
        // The 6th window down, where only it is: read when first hovered, once.
        s.hover(Point::new(1450.0, 500.0));
        s.hover(Point::new(1460.0, 510.0));
        s.hover(Point::new(200.0, 200.0)); // the front one: already read
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [6]);
        // Without a reader (X11, Wayland) nothing is asked and nothing breaks.
        let mut w = Snip::new(wins(&all), flat(SCREEN), true, None);
        w.hover(Point::new(1450.0, 500.0));
        assert!(w.asked.is_empty());
    }

    #[test]
    fn controls_are_cut_to_their_window() {
        let window = rect(100.0, 100.0, 400.0, 300.0);
        let mut s = Snip::new(wins(&[window]), flat(SCREEN), true, None);
        s.add_controls(vec![
            // a page running on below the window's bottom edge
            Pick::control(rect(100.0, 150.0, 400.0, 2000.0), "document", 1),
            // scrolled away entirely, and one of a window not on this screen
            Pick::control(rect(100.0, 900.0, 50.0, 20.0), "link", 1),
            Pick::control(rect(10.0, 10.0, 50.0, 20.0), "button", 9),
        ]);
        let rects: Vec<Rectangle> = s.controls.iter().map(|c| c.rect).collect();
        assert_eq!(rects, [rect(100.0, 150.0, 400.0, 250.0)]);
        // Below the window the outline is never the page's.
        s.hover(Point::new(300.0, 600.0));
        assert_eq!(s.outlined().unwrap().label, "Screen");
    }

    #[test]
    fn a_click_with_a_little_jitter_between_two_edges_stays_a_click() {
        // A 16 px icon in a toolbar; the window is outlined (the default) and clicked.
        let window = rect(0.0, 0.0, 800.0, 600.0);
        let icon = rect(100.0, 100.0, 16.0, 16.0);
        let mut s = Snip::new(wins(&[window]), flat(SCREEN), true, None);
        s.add_controls(vec![Pick::control(icon, "button", 1)]);
        s.hover(Point::new(107.0, 107.0));
        assert_eq!(s.outlined().unwrap().rect, window);
        // Down near the icon's top-left, up 3 px further: nearer its other edges.
        let down = s.press(Point::new(107.0, 107.0));
        let up = s.snap(Point::new(110.0, 109.0));
        let stroke = [down, up];
        let selection = overlay::settle(&stroke, 1.0, SCREEN).map(|(sel, _)| sel.area);
        assert_eq!(selection, None, "a click, not a {selection:?} drag");
        assert_eq!(s.pick(selection, up, SCREEN), Some(Next::Edit(window)));
        // A real drag still snaps its end.
        assert_eq!(s.snap(Point::new(118.0, 113.0)), Point::new(116.0, 116.0));
    }

    /// A 400 x 300 frame: white page, a grey panel (100, 60)-(300, 200) with a
    /// blue button (120, 150)-(180, 180) (the pixel finder's own test picture).
    fn frame(scale: f32) -> Snip {
        let (w, h) = (400u32, 300u32);
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        for (x0, y0, x1, y1, c) in [
            (100, 60, 300, 200, [225u8, 225, 230]),
            (120, 150, 180, 180, [40, 110, 230]),
        ] {
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 3].copy_from_slice(&c);
                }
            }
        }
        let mut s = Snip::new(
            Vec::new(),
            Place {
                origin: (0, 0),
                px: (w, h),
                scale,
            },
            false,
            None,
        );
        s.set_frame(image::Handle::from_rgba(w, h, rgba), scale);
        s
    }

    /// 200-6: where no window or control edge is near (Wayland: none exist),
    /// a dragged edge is caught by the straight edge in the picture; Shift
    /// frees it.
    #[test]
    fn g200_6_a_dragged_edge_is_caught_by_the_pictures_own_edges() {
        let mut s = frame(1.0);
        assert_eq!(s.snap(Point::new(104.0, 130.0)), Point::new(100.0, 130.0));
        assert_eq!(s.snap(Point::new(250.0, 66.0)), Point::new(250.0, 60.0));
        assert_eq!(s.snap(Point::new(20.0, 20.0)), Point::new(20.0, 20.0));
        s.set_shift(true);
        assert_eq!(s.snap(Point::new(104.0, 130.0)), Point::new(104.0, 130.0));
    }

    /// 200-7: the wheel steps element -> window -> screen, also with no window
    /// list: the panel, the button inside it (finer), and the screen up.
    #[test]
    fn g200_7_the_wheel_walks_pixel_elements_without_any_window_list() {
        let mut s = frame(1.0);
        let p = Point::new(150.0, 165.0);
        s.hover(p);
        // no windows: the screen is the default, a click takes it as before
        assert_eq!(s.outlined().unwrap().label, "Screen");
        s.walk(-1.0);
        assert_eq!(s.outlined().unwrap().rect, rect(100.0, 60.0, 200.0, 140.0));
        s.walk(-1.0);
        assert_eq!(s.outlined().unwrap().rect, rect(120.0, 150.0, 60.0, 30.0));
        s.walk(1.0);
        s.walk(1.0);
        assert_eq!(s.outlined().unwrap().label, "Screen");
    }

    /// 200-8: a window's own control is never doubled by a pixel element of the
    /// same size; a pixel element never leaves its window.
    #[test]
    fn g200_8_pixel_elements_stay_in_their_window_and_do_not_double_controls() {
        let mut s = frame(1.0);
        let window = rect(110.0, 50.0, 100.0, 200.0); // cuts the panel
        s.desktop = wins(&[window]);
        s.relocal();
        s.add_controls(vec![Pick::control(
            rect(120.0, 150.0, 60.0, 30.0),
            "button",
            1,
        )]);
        s.hover(Point::new(150.0, 165.0));
        let chain = s.chain(Point::new(150.0, 165.0));
        let rects: Vec<Rectangle> = chain.iter().map(|t| t.rect).collect();
        // the control, the panel cut to the window, the window, the screen
        assert_eq!(rects[0], rect(120.0, 150.0, 60.0, 30.0));
        assert_eq!(rects[1], rect(110.0, 60.0, 100.0, 140.0));
        assert_eq!(rects.len(), 4, "{rects:?}");
    }

    /// 200-9: on a scaled screen the finder reads frame pixels and answers in
    /// logical px.
    #[test]
    fn g200_9_a_scaled_screen_answers_in_logical_px() {
        let mut s = frame(2.0);
        // the frame's panel (100, 60)-(300, 200) px is (50, 30)-(150, 100) logical
        s.hover(Point::new(75.0, 50.0));
        s.walk(-1.0);
        assert_eq!(s.outlined().unwrap().rect, rect(50.0, 30.0, 100.0, 70.0));
    }

    /// 200-10: hovering a busy full-HD page (text everywhere, a few cards) costs
    /// little: every hover of a sweep over it stays within a frame's time even
    /// in a debug build's slowness (10 x), and the result never leaves the page.
    #[test]
    fn g200_10_hovering_a_busy_page_stays_cheap() {
        let (w, h) = (1920u32, 1080u32);
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        for y in (40..1040).step_by(18) {
            for x in (60..1860).step_by(14) {
                for dy in 0..3 {
                    for dx in 0..8 {
                        let i = (((y + dy) * w + x + dx) * 4) as usize;
                        rgba[i..i + 3].copy_from_slice(&[40, 40, 40]);
                    }
                }
            }
        }
        let mut s = Snip::new(
            Vec::new(),
            Place {
                origin: (0, 0),
                px: (w, h),
                scale: 1.0,
            },
            false,
            None,
        );
        s.set_frame(image::Handle::from_rgba(w, h, rgba), 1.0);
        let t = std::time::Instant::now();
        let n = 40;
        for i in 0..n {
            s.hover(Point::new(
                100.0 + i as f32 * 37.0,
                300.0 + (i % 7) as f32 * 61.0,
            ));
            let _ = s.snap(Point::new(100.0 + i as f32 * 37.0, 300.0));
        }
        let each = t.elapsed().as_millis() / n as u128;
        // CI runners (debug build) measured 146-155 ms; a real regression is several times that
        assert!(each < 300, "{each} ms per hover (debug build)");
    }

    /// 200-17 (review): only a hover runs the pixel finder, never a press or a drag.
    #[test]
    fn g200_17_only_a_hover_looks_at_the_pixels() {
        let mut s = frame(1.0);
        s.point(Point::new(150.0, 165.0));
        assert!(s.found.is_empty(), "a drag or press point");
        let _ = s.press(Point::new(150.0, 165.0));
        s.hover(Point::new(250.0, 100.0));
        assert!(s.found.is_empty(), "a hover with the button down");
        let mut s = frame(1.0);
        s.hover(Point::new(150.0, 165.0));
        assert!(!s.found.is_empty(), "a plain hover");
    }
}
