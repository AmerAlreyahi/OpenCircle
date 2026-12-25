//! The Steps strip (STEPS_BOARD_SPEC, simplified, owner approved 2026-11-02):
//! a slim column of numbered thumbnails docked at a screen edge, in its own
//! floating window (`Windows::add_step`). Snip's More "Add to steps" puts the
//! capture here and the overlay closes; each next snip's "Add step N" adds
//! the next one. Click a step = copy it, double-click = edit it, hover x =
//! delete, drag = reorder; x on the strip clears it ("Steps cleared · Undo");
//! Copy all = ONE image of every step stacked and numbered (`stack_numbered`).
//!
//! Steps live in memory only and go when the strip is cleared or closed:
//! each keeps its capture as PNG bytes (a screenshot packs to a few % of its
//! raw pixels) and a thumbnail of at most `THUMB` px (92 KB), so 12 steps of
//! 1080p screens hold a few MB instead of 100.
use crate::shared::kit::dir;
use crate::shared::kit::scale::len;
use crate::t;
use std::sync::Arc;

use iced::widget::tooltip::Position as Side;
use iced::widget::{Space, column, container, image, mouse_area};
use iced::{Center, Element, Fill, Point, Rectangle, Size};

use crate::shared::kit::button::{self, Kind};
use crate::shared::kit::icon::Icon;
use crate::shared::kit::icon_button;
use crate::shared::kit::surface::{Material, hanging};
use crate::shared::kit::thumb::{self, Look, STRIP_WELL};
use crate::shared::kit::tokens::{radius, widget_e};
use crate::shared::kit::tooltip::tip;
use crate::shared::kit::{grip, scroll, toast};
use crate::shared::picture::{Crop, fit_long_edge_par};
use crate::shared::platform::monitor::{self, Place};
use crate::shared::widget::{scale, screen, spot};

/// Steps at most (open point 3: 12).
pub const MAX: usize = crate::features::snip::annotate::STEPS_MAX;
/// The strip's distance from the screen's edges.
const MARGIN: f32 = 12.0;
/// A press moves this far (logical px) before it drags a step.
const DRAG: f32 = 4.0;
/// A thumbnail's pixels at most: twice the well, sharp at 200 %.
pub const THUMB: (u32, u32) = (192, 128);
/// The window's corners (`floating`).
pub const RADIUS: f32 = radius::DRAWER;
/// lucide "copy"
const COPY: char = '\u{e0a2}';
/// lucide "plus"
const PLUS: char = '\u{e140}';
/// The strip's foot: Copy all and Open in OpenCircle Studio, one under the other.
fn foot() -> f32 {
    2.0 * len(widget_e::STRIP_BTN_H) + pad()
}
/// The strip's padding and the gap between its parts (`.strip`), its header row.
fn pad() -> f32 {
    len(widget_e::STRIP_PAD)
}
fn rim() -> f32 {
    len(widget_e::STRIP_RIM)
}
fn top_h() -> f32 {
    len(widget_e::STRIP_TOP)
}
/// The thumbnail's well at the Widget size.
fn well() -> Size {
    Size::new(len(STRIP_WELL.width), len(STRIP_WELL.height))
}
/// The strip's width: SPEC B's "Steps strip width" (the well and its two sides at M: 112), as
/// a length of its own so S / L / XL read the table (95 / 129 / 146).
fn width() -> f32 {
    len(STRIP_WELL.width + 2.0 * (widget_e::STRIP_PAD + widget_e::STRIP_RIM))
}
/// What is left of `width` either side of the well.
fn side() -> f32 {
    (width() - well().width) / 2.0
}
/// Where the first thumbnail starts, and the pitch between two.
fn first() -> f32 {
    pad() + top_h() + pad()
}
fn pitch() -> f32 {
    well().height + pad()
}
/// "Steps cleared · Undo" stays this long, then the steps are gone.
pub const UNDO_MS: u64 = 5000;

#[cfg(test)]
thread_local! {
    /// Tests: the PNG decodes this thread made (the UI thread must make none for a Copy).
    pub(crate) static DECODES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// One step: its capture (annotated, flattened) as PNG, and its thumbnail.
pub struct Step {
    png: Vec<u8>,
    thumb: image::Handle,
    /// The strip's rounded, well-shaped copy of `thumb` (made once).
    strip: image::Handle,
}

impl std::fmt::Debug for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Step({} B)", self.bytes())
    }
}

impl Step {
    /// Packs `crop` (slow for a big one: off the UI thread).
    pub fn new(crop: &Crop) -> Result<Step, String> {
        // a step is for pasting and a folder of pictures, not an archive: written fast
        let png = crate::shared::picture::encode_png_with(
            crop.width,
            crop.height,
            &crop.rgba,
            png::Compression::Fast,
        )?;
        let thumb = thumbnail(crop);
        Ok(Step {
            png,
            strip: thumb::strip_picture(&thumb),
            thumb,
        })
    }

    /// The capture again.
    pub fn crop(&self) -> Option<Crop> {
        #[cfg(test)]
        DECODES.with(|n| n.set(n.get() + 1));
        let frame =
            crate::shared::platform::capture::decode_png(std::io::Cursor::new(&self.png)).ok()?;
        Some(Crop {
            width: frame.width,
            height: frame.height,
            rgba: frame.rgba,
        })
    }

    /// The capture as the compact (balanced) PNG a folder export writes: the step is kept as a fast,
    /// bigger PNG, so this decodes and packs it again. Blocking: off the UI thread.
    pub fn balanced_png(&self) -> Option<Vec<u8>> {
        let crop = self.crop()?;
        crate::shared::picture::encode_png(crop.width, crop.height, &crop.rgba).ok()
    }

    /// About how many bytes `balanced_png` has (the kept fast PNG is ~1.8x that): for the size line.
    pub fn png_estimate(&self) -> usize {
        self.png.len() * 5 / 9
    }

    /// Its thumbnail (cheap to clone: shared pixels).
    pub fn thumb(&self) -> image::Handle {
        self.thumb.clone()
    }

    /// What it holds in memory (PNG + thumbnail pixels, plain and for the strip).
    pub fn bytes(&self) -> usize {
        let pixels = |h: &image::Handle| match h {
            image::Handle::Rgba { pixels, .. } => pixels.len(),
            _ => 0,
        };
        self.png.len() + pixels(&self.thumb) + pixels(&self.strip)
    }
}

/// `crop` scaled down (area average) to fit `THUMB`, never up.
fn thumbnail(crop: &Crop) -> image::Handle {
    let k = (THUMB.0 as f32 / crop.width as f32)
        .min(THUMB.1 as f32 / crop.height as f32)
        .min(1.0);
    let (w, h) = (
        ((crop.width as f32 * k).round() as u32).max(1),
        ((crop.height as f32 * k).round() as u32).max(1),
    );
    let src = ::image::ImageBuffer::<::image::Rgba<u8>, &[u8]>::from_raw(
        crop.width,
        crop.height,
        &crop.rgba[..],
    );
    match src {
        Some(src) => {
            let small = ::image::imageops::thumbnail(&src, w, h);
            image::Handle::from_rgba(w, h, small.into_raw())
        }
        None => image::Handle::from_rgba(1, 1, vec![0; 4]),
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// A press on the grip or a bare part: the OS moves the window.
    Grab,
    /// The strip's x: the strip turns into "Steps cleared · Undo".
    Clear,
    /// The pill's Undo.
    Undo,
    /// A click on the failed step's placeholder: it goes.
    FailedSeen,
    CopyAll,
    /// Open in OpenCircle Studio: the Studio takes the steps over.
    OpenStudio,
    /// The strip's "+": a new Snip whose pick is the next step.
    AddStep,
    Hover(usize, bool),
    Press(usize),
    /// The pointer over the strip (window px).
    Move(Point),
    Release,
    /// A double-click: edit the step in Snip.
    Edit(usize),
    Delete(usize),
    /// Snip Studio's Steps list moved a step (`to` past the end = the last).
    Reorder(usize, usize),
    Key(Key),
    /// A step is packed and joins the strip, or takes the `i`th's place
    /// (`Windows::add_step`).
    Ready(Arc<Step>, Option<usize>),
    /// The step could not be made (the Studio's place for it goes).
    Failed(String),
    /// The window moved (logical desktop px): it docks once it stops.
    Moved(Point),
    /// No move since the `n`th: dock now.
    Settle(u32),
    /// The same, with the scale its window has by now (it changes on a
    /// monitor of another DPI): dock on the monitor it was left on.
    Docked(u32, f32),
    /// The `n`th clear's undo time is over.
    Expire(u32),
    /// Copy all is on the clipboard (`false`: it failed).
    Copied(bool),
}

/// The strip's keys (while it has the focus, after a click).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    /// Ctrl+Up / Ctrl+Down: move the selected step.
    MoveUp,
    MoveDown,
    Enter,
    Delete,
    Copy,
    CopyAll,
    Undo,
}

/// What the strip asks of its window's owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    /// Let the OS move the window.
    Drag,
    /// Copy this step.
    Copy(usize),
    CopyAll,
    /// Open the Studio with the steps (the strip closes).
    OpenStudio,
    /// Start a Snip for the next step.
    AddStep,
    /// Edit this step in Snip.
    Edit(usize),
    /// The strip changed size (resize and place the window).
    Resize,
    /// Cleared: wait `UNDO_MS`, then close.
    Cleared,
    /// It is being moved: settle (`Msg::Settle`) after a pause unless it
    /// moves again.
    Wait(u32),
}

pub struct Strip {
    steps: Vec<Arc<Step>>,
    /// The steps before the last remove or move (Ctrl+Z), or before Clear
    /// (the pill's Undo).
    undo: Option<Vec<Arc<Step>>>,
    hover: Option<usize>,
    /// The keyboard's step.
    focus: Option<usize>,
    /// A press on a step, or one being dragged.
    pick: Reorder,
    /// "Steps cleared · Undo" shows instead of the strip.
    pub cleared: bool,
    /// A step could not be made (F12): its red placeholder stays under the last one
    /// until a step is added, the strip is cleared or the user clicks it.
    pub failed: bool,
    /// Clears so far (an old clear's expiry does nothing).
    pub clears: u32,
    /// Moves so far (only the last one's settle docks), and where the last went.
    moves: u32,
    moved_to: Point,
    /// Right to left (Arabic): docks left, mirrored.
    pub rtl: bool,
    /// Docked at the left edge.
    left: bool,
    /// Where it was dragged to (logical px from the monitor's origin); else docked
    /// at its edge, centred.
    spot: Option<Point>,
    /// Its monitor and what the taskbar and panels take of its edges
    /// (`[left, top, right, bottom]`, logical px).
    monitor: Place,
    insets: [f32; 4],
}

impl Strip {
    /// An empty strip on `monitor` (`insets`: the taskbar's and panels', `screen::insets`).
    pub fn new(monitor: Place, insets: [f32; 4], rtl: bool) -> Strip {
        Strip {
            steps: Vec::new(),
            undo: None,
            hover: None,
            focus: None,
            pick: Reorder::default(),
            cleared: false,
            failed: false,
            clears: 0,
            moves: 0,
            moved_to: Point::ORIGIN,
            rtl,
            left: rtl,
            spot: None,
            monitor,
            insets,
        }
    }

    /// Lets go of the picked step (Snip starts, the overlay is clicked).
    pub fn unpick(&mut self) {
        self.focus = None;
    }

    /// The step picked (a click, the arrows): the keys act on it.
    pub fn focus(&self) -> Option<usize> {
        self.focus
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_full(&self) -> bool {
        self.steps.len() >= MAX
    }

    /// Adds `step` at the end (none past `MAX`).
    pub fn push(&mut self, step: Arc<Step>) -> bool {
        if self.is_full() {
            return false;
        }
        self.steps.push(step);
        true
    }

    /// Puts `step` in place of the `i`th (Update step N).
    pub fn replace(&mut self, i: usize, step: Arc<Step>) {
        if let Some(s) = self.steps.get_mut(i) {
            *s = step;
        }
    }

    /// The steps, in order (Snip Studio shows and exports the same ones).
    pub fn steps(&self) -> &[Arc<Step>] {
        &self.steps
    }

    /// The `i`th step's capture.
    pub fn crop(&self, i: usize) -> Option<Crop> {
        self.steps.get(i)?.crop()
    }

    /// Every step's capture, in order.
    #[cfg(test)]
    pub fn crops(&self) -> Vec<Crop> {
        self.steps.iter().filter_map(|s| s.crop()).collect()
    }

    /// The `i`th step, to decode somewhere else than the UI thread.
    pub fn step(&self, i: usize) -> Option<Arc<Step>> {
        self.steps.get(i).cloned()
    }

    /// Every step, to decode somewhere else than the UI thread (`decode_all`).
    pub fn held(&self) -> Vec<Arc<Step>> {
        self.steps.clone()
    }

    /// What the steps hold in memory (with an undo's).
    pub fn bytes(&self) -> usize {
        let held = self.steps.iter().chain(self.undo.iter().flatten());
        let mut seen: Vec<*const Step> = Vec::new();
        held.filter(|s| {
            let p = Arc::as_ptr(s);
            let new = !seen.contains(&p);
            seen.push(p);
            new
        })
        .map(|s| s.bytes())
        .sum()
    }

    fn remember(&mut self) {
        self.undo = Some(self.steps.clone());
    }

    fn remove(&mut self, i: usize) -> Option<Do> {
        if i >= self.steps.len() {
            return None;
        }
        self.remember();
        self.steps.remove(i);
        self.hover = None;
        self.focus = self.focus.filter(|_| !self.steps.is_empty());
        self.focus = self
            .focus
            .map(|f| f.min(self.steps.len().saturating_sub(1)));
        if self.steps.is_empty() {
            return self.clear(); // no empty state: the strip goes (with Undo)
        }
        Some(Do::Resize)
    }

    fn move_step(&mut self, from: usize, to: usize) {
        if from == to || from >= self.steps.len() || to >= self.steps.len() {
            return;
        }
        self.remember();
        let step = self.steps.remove(from);
        self.steps.insert(to, step);
    }

    fn clear(&mut self) -> Option<Do> {
        self.failed = false;
        if !self.cleared {
            if !self.steps.is_empty() {
                self.remember();
            }
            self.steps.clear();
        }
        self.cleared = true;
        self.clears += 1;
        (self.hover, self.focus) = (None, None);
        self.pick.cancel();
        Some(Do::Cleared)
    }

    fn undo(&mut self) -> Option<Do> {
        let before = self.undo.take()?;
        self.steps = before;
        self.cleared = false;
        Some(Do::Resize)
    }

    pub fn update(&mut self, msg: Msg) -> Option<Do> {
        match msg {
            Msg::Grab => return Some(Do::Drag),
            Msg::Clear => return self.clear(),
            Msg::FailedSeen => {
                self.failed = false;
                return Some(Do::Resize);
            }
            Msg::Undo => return self.undo(),
            Msg::CopyAll => return (!self.steps.is_empty()).then_some(Do::CopyAll),
            Msg::OpenStudio => return Some(Do::OpenStudio),
            Msg::AddStep => return (!self.is_full()).then_some(Do::AddStep),
            Msg::Hover(i, on) => {
                self.hover = match on {
                    true => Some(i),
                    false => self.hover.filter(|&h| h != i),
                }
            }
            Msg::Press(i) => {
                self.pick.press(i);
                self.focus = Some(i);
            }
            Msg::Move(at) => {
                scale::sized(|| self.pick.moved(at, first(), pitch(), self.steps.len()))
            }
            Msg::Release => match self.pick.release()? {
                Released::Moved(from, to) => {
                    self.move_step(from, to);
                    self.focus = Some(to);
                }
                Released::Click(i) => return Some(Do::Copy(i)),
            },
            Msg::Edit(i) => {
                // the press before the double-click copied it already; no second copy
                self.pick.cancel();
                return (i < self.steps.len()).then_some(Do::Edit(i));
            }
            Msg::Delete(i) => {
                self.pick.cancel();
                return self.remove(i);
            }
            Msg::Reorder(from, to) => {
                self.move_step(from, to.min(self.steps.len().saturating_sub(1)));
                self.focus = None;
            }
            Msg::Key(key) => return self.key(key),
            Msg::Moved(at) => {
                self.moves = self.moves.wrapping_add(1);
                self.moved_to = at;
                return Some(Do::Wait(self.moves));
            }
            Msg::Docked(n, k) if n == self.moves && !self.cleared => {
                return self
                    .dock_on(self.moved_to, k, &monitor::places())
                    .then_some(Do::Resize);
            }
            Msg::Settle(_)
            | Msg::Docked(..)
            | Msg::Ready(..)
            | Msg::Failed(_)
            | Msg::Expire(_)
            | Msg::Copied(_) => {}
        }
        None
    }

    fn key(&mut self, key: Key) -> Option<Do> {
        let n = self.steps.len();
        if n == 0 {
            return None;
        }
        let at = self.focus.unwrap_or(0).min(n - 1);
        match key {
            Key::Up => self.focus = Some(at.saturating_sub(1)),
            Key::Down => self.focus = Some((at + 1).min(n - 1)),
            Key::MoveUp | Key::MoveDown => {
                let to = match key {
                    Key::MoveUp => at.saturating_sub(1),
                    _ => (at + 1).min(n - 1),
                };
                self.move_step(at, to);
                self.focus = Some(to);
            }
            Key::Enter => return Some(Do::Edit(at)),
            Key::Delete => return self.remove(at),
            // the step picked (a click, the arrows); none: the strip's
            // own Copy button, Copy all
            Key::Copy if self.focus.is_some() => return Some(Do::Copy(at)),
            Key::Copy | Key::CopyAll => return Some(Do::CopyAll),
            Key::Undo => return self.undo(),
        }
        None
    }

    /// The steps in the order shown (a dragged one at its new place).
    fn shown(&self) -> Vec<usize> {
        self.pick.order(self.steps.len())
    }

    /// The window's size (logical px): the strip, or the cleared pill.
    pub fn size(&self) -> Size {
        scale::sized(|| self.sized_size())
    }

    fn sized_size(&self) -> Size {
        if self.cleared {
            let (label, action) = self.cleared_words();
            return toast::size_with_action(label, action);
        }
        let n = (self.steps.len() + usize::from(self.failed)).max(1) as f32;
        let thumbs = n * well().height + (n - 1.0) * pad();
        let room = self.work().height - 2.0 * MARGIN;
        let h = first() + thumbs + pad() + foot() + pad() + 2.0 * rim();
        Size::new(width(), h.min(room))
    }

    /// The thumbnails' room (they scroll when the strip would not fit).
    fn thumbs_height(&self) -> f32 {
        self.size().height - first() - 2.0 * pad() - foot() - 2.0 * rim()
    }

    /// Its monitor's work area, logical px from the monitor's origin.
    fn work(&self) -> Rectangle {
        let s = self.monitor.size();
        let [l, t, r, b] = self.insets;
        Rectangle::new(
            Point::new(l, t),
            Size::new(s.width - l - r, s.height - t - b),
        )
    }

    /// Where the window goes: at its edge, 12 px in, centred (or where it was
    /// dragged to), kept inside the work area. Physical px.
    pub fn place(&self) -> Place {
        place(self.monitor, self.work(), self.left, self.spot, self.size())
    }

    /// The window stopped at `at` (logical desktop px): dragged there, it
    /// docks to the nearer side and keeps its height from then on (`true`:
    /// place it). Where it was placed already (its own placement settling,
    /// 1 px rounding): nothing changes, it stays centred until dragged.
    ///
    /// First moving to the monitor of `monitors` holding the strip
    /// (`at` is logical px at its window's `scale`): dragged to another
    /// screen it docks to that screen's edge (its work area, its DPI).
    pub fn dock_on(&mut self, at: Point, scale: f32, monitors: &[Place]) -> bool {
        if let Some(m) = screen::holding_place(monitors, at, self.size(), scale)
            && m != self.monitor
        {
            self.insets = screen::insets(m);
            self.monitor = m;
        }
        let now = self.place().origin;
        let k = scale;
        let here = ((at.x * k).round() as i32, (at.y * k).round() as i32);
        if (here.0 - now.0).abs() <= 1 && (here.1 - now.1).abs() <= 1 {
            return false;
        }
        let origin = Point::new(
            self.monitor.origin.0 as f32 / k,
            self.monitor.origin.1 as f32 / k,
        );
        self.spot = Some(Point::new(at.x - origin.x, at.y - origin.y));
        true
    }

    /// Its monitor's origin and where it was dragged to there (to remember per screen).
    pub fn spot(&self) -> Option<((i32, i32), Point)> {
        Some((self.monitor.origin, self.spot?))
    }

    /// Opens where the user left a strip on this screen before.
    pub fn set_spot(&mut self, spot: Point) {
        self.spot = Some(spot);
    }

    /// Where a pill under the strip goes (`size` logical): centred under it,
    /// or over it when there is no room under it. Physical px.
    pub fn under(&self, size: Size) -> Place {
        let strip = self.place();
        let k = self.monitor.scale;
        let (w, h) = (
            (size.width * k).round() as i32,
            (size.height * k).round() as i32,
        );
        let gap = (8.0 * k).round() as i32;
        let x = strip.origin.0 + strip.px.0 as i32 / 2 - w / 2;
        let work = self.work();
        let bottom = self.monitor.origin.1 + ((work.y + work.height) * k) as i32;
        let below = strip.origin.1 + strip.px.1 as i32 + gap;
        let y = match below + h <= bottom {
            true => below,
            false => strip.origin.1 - gap - h,
        };
        let left = self.monitor.origin.0;
        let right = left + self.monitor.px.0 as i32 - w;
        Place {
            origin: (x.clamp(left, right.max(left)), y),
            px: (w as u32, h as u32),
            scale: k,
        }
    }

    fn cleared_words(&self) -> (&'static str, &'static str) {
        (t!(sn_steps_cleared), t!(sn_undo))
    }

    /// The strip (or the cleared pill), drawn in its window.
    pub fn view(&self, corners: f32) -> Element<'_, Msg> {
        if self.cleared {
            let (label, action) = self.cleared_words();
            let tone = toast::Tone::Neutral;
            return toast::with_action(label, tone, corners, action, Msg::Undo);
        }
        let top = vec![
            grip::small(Msg::Grab),
            Space::new().width(Fill).into(),
            tip(
                icon_button::quiet_small(PLUS, false, (!self.is_full()).then_some(Msg::AddStep)),
                match self.is_full() {
                    true => t!(sn_steps_full_tip),
                    false => t!(sn_add_step),
                },
                Side::Bottom,
            ),
            tip(
                icon_button::quiet_small(Icon::Close.glyph(), false, Some(Msg::Clear)),
                self.words().clear,
                Side::Bottom,
            ),
        ];
        let top = container(iced::widget::Row::with_children(dir::order(top)).align_y(Center))
            .height(top_h());
        let thumbs = self.shown().into_iter().enumerate().map(|(place, i)| {
            let look = Look {
                hover: self.hover == Some(i) && !self.pick.dragging(),
                lifted: self.pick.lifted() == Some(i),
                focused: self.focus == Some(i) && !self.pick.dragging(),
                rtl: dir::rtl(),
            };
            let picture = thumb::strip_step(
                self.steps[i].strip.clone(),
                place + 1,
                look,
                Some(Msg::Delete(i)),
                len(thumb::strip_badge(
                    self.monitor.px.1 as f32,
                    self.monitor.scale,
                )),
            );
            let step = mouse_area(picture)
                .on_press(Msg::Press(i))
                .on_double_click(Msg::Edit(i))
                .on_enter(Msg::Hover(i, true))
                .on_exit(Msg::Hover(i, false));
            tip(step, self.words().step, Side::Bottom)
        });
        let lost = self.failed.then(|| {
            let hole = mouse_area(thumb::failed(well())).on_press(Msg::FailedSeen);
            tip(hole, t!(sn_step_failed), Side::Bottom)
        });
        let thumbs =
            scroll::quiet(column(thumbs.chain(lost)).spacing(pad())).height(self.thumbs_height());
        let words = self.words();
        let copy = button::strip_action(
            COPY,
            words.copy_all,
            well().width,
            Kind::Accent,
            false,
            Some(Msg::CopyAll),
        );
        let studio = button::strip_action(
            Icon::Picture.glyph(),
            t!(sn_step_studio),
            well().width,
            Kind::Quiet,
            false,
            Some(Msg::OpenStudio),
        );
        let studio = tip(studio, t!(sn_studio_btn), Side::Top);
        let strip = column![top, thumbs, copy, studio].spacing(pad());
        let strip = hanging(Material::Widget, corners, strip)
            .padding(iced::Padding {
                top: pad() + rim(),
                bottom: pad() + rim(),
                left: side(),
                right: side(),
            })
            .width(Fill)
            .height(Fill);
        mouse_area(strip)
            .on_press(Msg::Grab)
            .on_move(Msg::Move)
            .on_release(Msg::Release)
            .into()
    }

    fn words(&self) -> Words {
        Words {
            copy_all: t!(sn_step_copy_all),
            clear: t!(sn_step_clear),
            step: t!(sn_step_tip),
        }
    }
}

/// A press on a step of a column of thumbnails, and dragging it to another
/// place: the strip's and Snip Studio's Steps list's one logic.
#[derive(Debug, Default)]
pub struct Reorder {
    /// The pressed step, and where.
    press: Option<(usize, Point)>,
    /// A step being dragged: from, to.
    drag: Option<(usize, usize)>,
    cursor: Point,
}

/// How a press ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Released {
    /// Not moved: a click on this step.
    Click(usize),
    /// Dragged from, to.
    Moved(usize, usize),
}

impl Reorder {
    /// A press on step `i` (at the pointer's last place).
    pub fn press(&mut self, i: usize) {
        self.press = Some((i, self.cursor));
    }

    /// The pointer at `at` over a column of `n` steps that starts at `top`,
    /// one every `pitch` px: past `DRAG` a press drags its step.
    pub fn moved(&mut self, at: Point, top: f32, pitch: f32, n: usize) {
        self.cursor = at;
        if let Some((i, from)) = self.press {
            let far = (at.x - from.x).hypot(at.y - from.y) >= DRAG;
            if self.drag.is_some() || far {
                let slot = ((at.y - top) / pitch).floor().max(0.0) as usize;
                self.drag = Some((i, slot.min(n.saturating_sub(1))));
            }
        }
    }

    /// `moved` over a grid of `cols` cells (`cell` = a cell and its gap) that
    /// starts at the origin; `rtl` counts columns from the right (the grid is
    /// `width` wide then).
    pub fn moved_grid(&mut self, at: Point, cell: iced::Size, cols: usize, n: usize, rtl: bool) {
        self.cursor = at;
        if let Some((i, from)) = self.press {
            let far = (at.x - from.x).hypot(at.y - from.y) >= DRAG;
            if self.drag.is_some() || far {
                let x = if rtl {
                    cell.width * cols as f32 - at.x
                } else {
                    at.x
                };
                let col = ((x / cell.width).floor().max(0.0) as usize).min(cols - 1);
                let row = (at.y / cell.height).floor().max(0.0) as usize;
                self.drag = Some((i, (row * cols + col).min(n.saturating_sub(1))));
            }
        }
    }

    /// The press ends (`None`: there was none).
    pub fn release(&mut self) -> Option<Released> {
        let press = self.press.take();
        match self.drag.take() {
            Some((from, to)) => Some(Released::Moved(from, to)),
            None => press.map(|(i, _)| Released::Click(i)),
        }
    }

    pub fn cancel(&mut self) {
        (self.press, self.drag) = (None, None);
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The step being dragged.
    pub fn lifted(&self) -> Option<usize> {
        self.drag.map(|(from, _)| from)
    }

    /// `n` steps in the order shown (a dragged one at its new place).
    pub fn order(&self, n: usize) -> Vec<usize> {
        let mut order: Vec<usize> = (0..n).collect();
        if let Some((from, to)) = self.drag.filter(|&(f, t)| f < n && t < n) {
            let i = order.remove(from);
            order.insert(to, i);
        }
        order
    }
}

struct Words {
    copy_all: &'static str,
    clear: &'static str,
    step: &'static str,
}

/// The strip's window on `monitor` (work area `work`, logical px from its origin): `size`
/// (logical) at the left or right edge, `MARGIN` in, or at `spot` (dragged), centred
/// vertically, kept `MARGIN` inside the work area. Physical px.
fn place(monitor: Place, work: Rectangle, left: bool, spot: Option<Point>, size: Size) -> Place {
    let x = match left {
        true => work.x + MARGIN,
        false => work.x + work.width - MARGIN - size.width,
    };
    let centred = work.y + (work.height - size.height) / 2.0;
    let kept = Rectangle::new(
        Point::new(work.x + MARGIN, work.y + MARGIN),
        Size::new(work.width - 2.0 * MARGIN, work.height - 2.0 * MARGIN),
    );
    let at = spot::inside(spot.unwrap_or(Point::new(x, centred)), size, kept);
    let k = monitor.scale;
    Place {
        origin: (
            monitor.origin.0 + (at.x * k).round() as i32,
            monitor.origin.1 + (at.y * k).round() as i32,
        ),
        px: (
            (size.width * k).round() as u32,
            (size.height * k).round() as u32,
        ),
        scale: k,
    }
}

/// Every step's capture in order, decoded on all the cores (10 full-screen steps are ~1 s on
/// one). Worker threads only.
pub fn decode_all(steps: &[Arc<Step>]) -> Vec<Crop> {
    crate::shared::picture::par_filter_map(steps, |s| s.crop())
}

/// Copy all's image (s5): one column on `ground`, 40 px round it; each step
/// = a 44 px `accent` number disc at the start side, 16 px, then the capture
/// (radius 8, a 1 px `rim` edge), 32 px between steps; narrower captures keep
/// to the start side (right to left: the numbers at the right). Natural px,
/// never scaled up; scaled down to 8,000 px on the long side.
pub fn stack_numbered(crops: &[Crop], colours: [[u8; 4]; 3], rtl: bool) -> Option<Crop> {
    use tiny_skia::{FillRule, Paint, Pattern, Pixmap, PixmapPaint, SpreadMode, Transform};
    const SIDE: u32 = 40;
    const DISC: u32 = 44;
    const GAP: u32 = 16;
    const BETWEEN: u32 = 32;
    const CORNER: f32 = 8.0;
    const LONG: u32 = 8000;
    let [ground, accent, rim] = colours;
    let widest = crops.iter().map(|c| c.width).max()?;
    let rows: u32 = crops.iter().map(|c| c.height.max(DISC)).sum();
    let width = 2 * SIDE + DISC + GAP + widest;
    let height = 2 * SIDE + rows + BETWEEN * (crops.len() as u32 - 1);
    let mut pm = Pixmap::new(width, height)?;
    for px in pm.data_mut().as_chunks_mut::<4>().0 {
        *px = [ground[0], ground[1], ground[2], 255];
    }
    let mut y = SIDE;
    for (i, crop) in crops.iter().enumerate() {
        let (disc_x, x) = match rtl {
            false => (SIDE, SIDE + DISC + GAP),
            true => (width - SIDE - DISC, width - SIDE - DISC - GAP - crop.width),
        };
        // opaque captures: their pixels are already premultiplied
        let picture = tiny_skia::PixmapRef::from_bytes(&crop.rgba, crop.width, crop.height)?;
        let frame = iced::Rectangle::new(
            Point::new(x as f32, y as f32),
            Size::new(crop.width as f32, crop.height as f32),
        );
        if let Some(path) = crate::features::snip::annotate::rounded_path(frame, CORNER) {
            let paint = Paint {
                shader: Pattern::new(
                    picture,
                    SpreadMode::Pad,
                    tiny_skia::FilterQuality::Nearest,
                    1.0,
                    Transform::from_translate(x as f32, y as f32),
                ),
                ..Paint::default()
            };
            pm.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            let mut edge = Paint::default();
            edge.set_color_rgba8(rim[0], rim[1], rim[2], rim[3]);
            edge.anti_alias = true;
            let stroke = tiny_skia::Stroke {
                width: 1.0,
                ..Default::default()
            };
            pm.stroke_path(&path, &edge, &stroke, Transform::identity(), None);
        } else {
            pm.draw_pixmap(
                x as i32,
                y as i32,
                picture,
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
        let r = DISC as f32 / 2.0;
        let at = Point::new(disc_x as f32 + r, y as f32 + r);
        pm = crate::features::snip::annotate::badge(pm, at, r, i as u32 + 1, accent);
        y += crop.height.max(DISC) + BETWEEN;
    }
    let rgba = pm.take(); // opaque: premultiplied = straight
    Some(fit_long_edge_par(
        Crop {
            width,
            height,
            rgba,
        },
        LONG,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::kit::scale::half;
    use crate::shared::kit::testing::golden;

    /// P4 round 2: a step is kept as a fast PNG, a folder export writes the compact one (same
    /// pixels), and the size line's estimate is the compact size.
    #[test]
    fn p4_r2_a_step_is_kept_fast_and_the_export_is_the_compact_png() {
        let crop = crate::shared::picture::screenshot_like(640, 400, 3);
        let step = Step::new(&crop).unwrap();
        let compact = step.balanced_png().unwrap();
        let base = crate::shared::picture::encode_png(640, 400, &crop.rgba).unwrap();
        assert_eq!(compact, base, "the file in the folder is what Save writes");
        assert!(step.png.len() > compact.len());
        let (est, real) = (step.png_estimate() as f32, compact.len() as f32);
        assert!((est / real - 1.0).abs() < 0.4, "{est} vs {real}");
        assert_eq!(step.crop().unwrap().rgba, crop.rgba);
    }

    /// A taskbar of 40 px at the bottom.
    const BAR40: [f32; 4] = [0.0, 0.0, 0.0, 40.0];

    /// A 1080p monitor at 100 %.
    const MONITOR: Place = Place {
        origin: (0, 0),
        px: (1920, 1080),
        scale: 1.0,
    };

    /// A capture of `w` x `h` in one colour, a darker band across it.
    fn capture(w: u32, h: u32, shade: u8) -> Crop {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for _ in 0..w {
                let v = if y % 20 < 4 { shade / 2 } else { shade };
                rgba.extend([v, v.saturating_add(30), 255 - v, 255]);
            }
        }
        Crop {
            width: w,
            height: h,
            rgba,
        }
    }

    fn step(w: u32, h: u32, shade: u8) -> Arc<Step> {
        Arc::new(Step::new(&capture(w, h, shade)).unwrap())
    }

    fn strip(n: usize) -> Strip {
        let mut s = Strip::new(MONITOR, BAR40, false);
        for i in 0..n {
            assert!(s.push(step(400 + 40 * i as u32, 250, (40 + 15 * i) as u8)));
        }
        s
    }

    /// Which capture each place holds (by its width).
    fn order(s: &Strip) -> Vec<u32> {
        s.crops().iter().map(|c| c.width).collect()
    }

    /// Where windows can be placed (X11, Windows) the strip sits at its edge, clear of
    /// a pin opened at the screen centre. Wayland (GNOME) places every new toplevel
    /// itself, centred, and gives an app no say: there both overlap (known, no fix).
    #[test]
    fn the_strip_at_its_edge_is_clear_of_a_centred_pin() {
        let p = strip(1).place();
        let cx = MONITOR.px.0 as i32 / 2;
        assert!(
            p.origin.0 > cx + 300,
            "right of a 600 px wide pin at the centre"
        );
    }

    #[test]
    fn sizes_and_place_follow_the_spec() {
        // style E: 112 wide, 1 step 112 x 202, 4 steps 112 x 418 (the foot: Copy all, Studio)
        assert_eq!(strip(1).size(), Size::new(112.0, 202.0));
        assert_eq!(strip(4).size(), Size::new(112.0, 418.0));
        // at the right edge, 12 px in, centred in the work area (1040 high)
        let p = strip(1).place();
        assert_eq!(p.origin, (1920 - 12 - 112, (1040 - 202) / 2));
        // right to left: the left edge
        let mut rtl = Strip::new(MONITOR, BAR40, true);
        rtl.push(step(10, 10, 1));
        assert_eq!(rtl.place().origin.0, 12);
        // 12 steps on a 720 px screen: the strip fits, its thumbnails scroll
        let small = Place {
            px: (1280, 720),
            ..MONITOR
        };
        let mut s = Strip::new(small, BAR40, false);
        for _ in 0..MAX {
            s.push(step(8, 8, 1));
        }
        assert_eq!(s.size().height, 680.0 - 24.0);
        assert_eq!(s.place().origin.1, 12);
    }

    /// W-01 K2 (G12): a taskbar on the LEFT (and a bar on top) takes the strip's room too: before,
    /// only the bottom edge counted, and the strip sat under a left taskbar.
    #[test]
    fn k2_the_strip_keeps_off_a_left_and_a_top_taskbar() {
        let side = [48.0, 30.0, 0.0, 0.0];
        let mut left = Strip::new(MONITOR, side, true);
        left.push(step(10, 10, 1));
        let p = left.place();
        assert_eq!(
            p.origin.0,
            48 + 12,
            "12 px in from the taskbar, not the screen's edge"
        );
        // centred in what is left under the top bar: (1080 - 30 - h) / 2 below it
        let h = left.size().height as i32;
        assert_eq!(p.origin.1, 30 + (1080 - 30 - h) / 2);
        // dragged to the very corner: kept 12 px inside the work area
        left.set_spot(Point::new(0.0, 0.0));
        assert_eq!(left.place().origin, (48 + 12, 30 + 12));
        let mut right = Strip::new(MONITOR, [0.0, 0.0, 64.0, 0.0], false);
        right.push(step(10, 10, 1));
        assert_eq!(right.place().origin.0, 1920 - 64 - 12 - 112);
    }

    /// Copy all sits inside the window at every scale and step count, and the
    /// physical window is the logical size times the scale.
    #[test]
    fn copy_all_always_fits_the_window() {
        let icon = foot();
        for k in [1.0, 1.25, 1.5, 2.0] {
            for n in 1..=MAX {
                let mut s = strip(n);
                s.monitor.scale = k;
                s.monitor.px = ((1280.0 * k) as u32, (720.0 * k) as u32);
                let h = s.size().height;
                assert!(
                    first() + s.thumbs_height() + pad() + icon + pad() + 2.0 * rim() <= h + 0.001,
                    "k {k} n {n}"
                );
                let p = s.place();
                assert_eq!(p.px.1, (h * k).round() as u32, "k {k} n {n}");
            }
        }
    }

    /// Dragged anywhere it stays where it was dropped, inside the screen.
    #[test]
    fn a_dragged_strip_stays_where_it_is_dropped() {
        let mut s = strip(2);
        // its own placement settling: it stays centred as it grows (VM: it
        // grew down from a pinned top before)
        let p = s.place().origin;
        assert!(!s.dock_on(Point::new(p.0 as f32, p.1 as f32), 1.0, &[]));
        s.push(step(8, 8, 1));
        assert_eq!(s.place().origin.1, (1040 - 346) / 2);
        s.update(Msg::Delete(2));
        assert!(s.dock_on(Point::new(300.0, 200.0), 1.0, &[]));
        let p = s.place();
        assert_eq!(p.origin, (300, 200));
        // its own placement settling: no second move
        assert!(!s.dock_on(Point::new(300.0, 200.0), 1.0, &[]));
        // dragged off the bottom and the right: kept inside
        s.dock_on(Point::new(1500.0, 5000.0), 1.0, &[]);
        assert_eq!(s.place().origin, (1500, 1040 - 12 - 274));
        s.dock_on(Point::new(5000.0, 400.0), 1.0, &[]);
        assert_eq!(s.place().origin, (1920 - 12 - 112, 400));
    }

    /// Dragged onto another monitor (another DPI) it docks to THAT monitor's
    /// edge and work area, not back to the one it opened on (#125).
    #[test]
    fn a_strip_dragged_to_another_screen_docks_there() {
        let mut s = strip(2);
        let right = Place {
            origin: (1920, 0),
            px: (3840, 2160),
            scale: 2.0,
        };
        let monitors = [s.monitor, right];
        // logical px at 200 %: its middle (x 1100 -> 2200 + 52 px) is on `right`
        assert!(s.dock_on(Point::new(1100.0, 300.0), 2.0, &monitors));
        assert_eq!(s.monitor, right);
        let p = s.place();
        // where it was dropped on the right monitor (140 logical px in, at 200 %)
        assert_eq!(p.origin, (1920 + 280, 600));
        assert_eq!(p.scale, 2.0);
        // and back
        assert!(s.dock_on(Point::new(500.0, 300.0), 1.0, &monitors));
        assert_eq!(s.place().origin, (500, 300));
    }

    #[test]
    fn add_stops_at_the_limit() {
        let mut s = strip(MAX - 1);
        assert!(!s.is_full());
        assert!(s.push(step(8, 8, 1)));
        assert!(s.is_full());
        assert!(!s.push(step(8, 8, 1)), "13th refused");
        assert_eq!(s.len(), MAX);
    }

    #[test]
    fn click_copies_double_click_edits_drag_reorders() {
        let mut s = strip(3);
        // a click
        s.update(Msg::Move(Point::new(50.0, 40.0)));
        s.update(Msg::Press(0));
        assert_eq!(s.update(Msg::Release), Some(Do::Copy(0)));
        // a double-click: the second press edits, its release copies nothing
        s.update(Msg::Press(1));
        assert_eq!(s.update(Msg::Edit(1)), Some(Do::Edit(1)));
        assert_eq!(s.update(Msg::Release), None);
        // a drag of step 3 to the top (past the 4 px threshold)
        let y3 = first() + 2.0 * pitch() + 30.0;
        s.update(Msg::Move(Point::new(50.0, y3)));
        s.update(Msg::Press(2));
        s.update(Msg::Move(Point::new(50.0, y3 - 2.0)));
        assert!(!s.pick.dragging(), "under the threshold: still a click");
        s.update(Msg::Move(Point::new(50.0, first() + 10.0)));
        assert_eq!(s.pick.drag, Some((2, 0)));
        assert_eq!(s.shown(), vec![2, 0, 1], "renumbered live");
        assert_eq!(s.update(Msg::Release), None, "a drag copies nothing");
        assert_eq!(order(&s), vec![480, 400, 440]);
        // Ctrl+Z puts it back
        s.update(Msg::Key(Key::Undo));
        assert_eq!(order(&s), vec![400, 440, 480]);
    }

    #[test]
    fn the_studios_reorder_moves_the_same_steps_with_undo() {
        let mut s = strip(3);
        assert_eq!(s.update(Msg::Reorder(0, 2)), None);
        assert_eq!(order(&s), vec![440, 480, 400]);
        // past the end: the last place
        s.update(Msg::Reorder(0, 99));
        assert_eq!(order(&s), vec![480, 400, 440]);
        s.update(Msg::Key(Key::Undo));
        assert_eq!(order(&s), vec![440, 480, 400]);
    }

    #[test]
    fn delete_and_clear_undo() {
        let mut s = strip(3);
        assert_eq!(s.update(Msg::Delete(1)), Some(Do::Resize));
        assert_eq!(order(&s), vec![400, 480]);
        s.update(Msg::Key(Key::Undo));
        assert_eq!(order(&s), vec![400, 440, 480]);
        // clear: the pill, then Undo brings every step back
        assert_eq!(s.update(Msg::Clear), Some(Do::Cleared));
        assert!(s.cleared && s.len() == 0);
        assert_eq!(s.update(Msg::Undo), Some(Do::Resize));
        assert!(!s.cleared);
        assert_eq!(order(&s), vec![400, 440, 480]);
        // deleting the last step clears the strip (no empty state)
        let mut one = strip(1);
        assert_eq!(one.update(Msg::Delete(0)), Some(Do::Cleared));
        assert!(one.cleared);
    }

    #[test]
    fn keys_walk_move_and_act() {
        let mut s = strip(3);
        // nothing picked: Ctrl+C is the strip's Copy button (Copy all)
        assert_eq!(s.update(Msg::Key(Key::Copy)), Some(Do::CopyAll));
        s.update(Msg::Key(Key::Down));
        s.update(Msg::Key(Key::MoveDown));
        assert_eq!(order(&s), vec![400, 480, 440]);
        assert_eq!(s.update(Msg::Key(Key::Enter)), Some(Do::Edit(2)));
        assert_eq!(s.update(Msg::Key(Key::Copy)), Some(Do::Copy(2)));
        assert_eq!(s.update(Msg::Key(Key::CopyAll)), Some(Do::CopyAll));
        assert_eq!(s.update(Msg::Key(Key::Delete)), Some(Do::Resize));
        assert_eq!(s.len(), 2);
    }

    /// A step keeps its capture exactly, in far less memory than its pixels;
    /// cleared steps go once the undo is gone.
    #[test]
    fn steps_are_packed_and_freed() {
        let crop = capture(1920, 1080, 120);
        let raw = crop.rgba.len();
        let s = Arc::new(Step::new(&crop).unwrap());
        assert_eq!(s.crop().unwrap().rgba, crop.rgba, "lossless");
        assert!(s.bytes() < raw / 20, "{} of {raw} B", s.bytes());
        assert!(
            matches!(
                &s.thumb,
                image::Handle::Rgba {
                    width: 192,
                    height: 108,
                    ..
                }
            ),
            "thumbnail fits 192 x 120"
        );
        let weak = Arc::downgrade(&s);
        let mut strip = Strip::new(MONITOR, BAR40, false);
        strip.push(s);
        strip.update(Msg::Clear);
        assert!(weak.upgrade().is_some(), "kept for Undo");
        drop(strip); // the pill's time is over: the window and its strip go
        assert!(weak.upgrade().is_none(), "freed");
    }

    /// Copy all: one column, numbers at the start side, 40 px round, 32
    /// between, natural size; right to left mirrored.
    #[test]
    fn copy_all_stacks_numbered_steps() {
        let crops = [capture(300, 100, 200), capture(200, 30, 60)];
        let colours = [[11, 18, 32, 255], [56, 189, 248, 255], [40, 50, 70, 255]];
        let img = stack_numbered(&crops, colours, false).unwrap();
        let (w, h) = (40 + 44 + 16 + 300 + 40, 40 + 100 + 32 + 44 + 40);
        assert_eq!((img.width, img.height), (w, h));
        let px = |x: u32, y: u32| {
            let i = ((y * img.width + x) * 4) as usize;
            [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]]
        };
        assert_eq!(px(5, 5), [11, 18, 32], "ground");
        assert_eq!(px(40 + 8, 40 + 22), [56, 189, 248], "disc 1 at the start");
        assert_eq!(px(100 + 150, 40 + 50), [200, 230, 55], "step 1");
        assert_eq!(px(100 + 100, 172 + 15), [60, 90, 195], "step 2 under it");
        assert_eq!(
            px(100 + 250, 172 + 15),
            [11, 18, 32],
            "narrower: start side"
        );
        let rtl = stack_numbered(&crops, colours, true).unwrap();
        let i = ((40 + 22) * w + (w - 40 - 8)) as usize * 4;
        assert_eq!(rtl.rgba[i..i + 3], [56, 189, 248], "disc at the right");
        // huge: scaled to 8,000 px on the long side
        let tall: Vec<Crop> = (0..3).map(|_| capture(10, 3000, 90)).collect();
        let img = stack_numbered(&tall, colours, false).unwrap();
        assert_eq!(img.height, 8000);
    }

    /// The strip with 1 and 4 steps, a step under the cursor, one lifted,
    /// the keyboard's, the cleared pill: Sapphire and Daylight, Latin and
    /// Arabic.
    #[test]
    fn the_plus_asks_for_a_snip_and_says_full_at_twelve() {
        let mut s = strip(2);
        assert_eq!(s.update(Msg::AddStep), Some(Do::AddStep));
        let mut full = strip(MAX);
        assert_eq!(
            full.update(Msg::AddStep),
            None,
            "full: the plus does nothing"
        );
    }

    #[test]
    fn open_in_studio_asks_the_window_owner() {
        let mut s = strip(2);
        assert_eq!(s.update(Msg::OpenStudio), Some(Do::OpenStudio));
    }

    #[test]
    fn a_strip_remembers_where_it_was_left_on_its_screen() {
        let mut s = strip(2);
        assert_eq!(s.spot(), None);
        s.dock_on(Point::new(700.0, 300.0), 1.0, &[]);
        let (screen, at) = s.spot().unwrap();
        assert_eq!((screen, at), ((0, 0), Point::new(700.0, 300.0)));
        let mut next = strip(1);
        next.set_spot(at);
        assert_eq!(next.place().origin, (700, 300));
    }

    /// The pixel at (x, y) of a rendered strip, within a channel of `want` (D03-1..D03-4).
    fn near(px: &[u8], width: u32, (x, y): (u32, u32), want: [u8; 4]) -> bool {
        let at = ((y * width + x) * 4) as usize;
        (0..3).all(|k| px[at + k].abs_diff(want[k]) <= 3)
    }

    /// D03-1: thumbnails are rounded (the corner shows the tray), 8 px apart (the gap
    /// is the tray), and fill the strip's 96 px width.
    #[test]
    fn d03_1_thumbnails_are_rounded_with_even_gaps() {
        golden::each_theme(|theme, _| {
            let s = strip(2);
            let px = crate::shared::kit::testing::shot::render(s.view(RADIUS), 112, 272);
            let tray = crate::shared::kit::themes::c().widget.into_rgba8();
            let ok = |at| near(&px, 112, at, tray);
            assert!(
                ok((9, first() as u32 + 1)),
                "{}: the corner shows the tray",
                theme.id
            );
            assert!(
                ok((104 - 2, first() as u32 + 1)),
                "{}: the end corner too",
                theme.id
            );
            assert!(
                ok((56, first() as u32 + 64 + 4)),
                "{}: an 8 px gap",
                theme.id
            );
            assert!(!ok((56, first() as u32 + 32)), "{}: the picture", theme.id);
            assert!(
                !ok((9, first() as u32 + 32)),
                "{}: fills the width",
                theme.id
            );
        });
    }

    /// D03-2: the number badge (accent, ringed in the widget colour) sits in the
    /// thumbnail's top-start corner of the design (`inset-inline-start: 5px`).
    #[test]
    fn d03_2_the_badge_is_accent_with_a_ring_at_the_start() {
        let c = crate::shared::kit::themes::c();
        let s = strip(1);
        let badge = thumb::strip_badge(s.monitor.px.1 as f32, s.monitor.scale) as u32;
        let px = crate::shared::kit::testing::shot::render(s.view(RADIUS), 112, 202);
        let (x0, y) = (
            (rim() + pad()) as u32,
            (rim()) as u32 + first() as u32 + 5 + badge / 2,
        );
        assert!(near(&px, 112, (x0 + 5 + 2, y), c.accent.into_rgba8()));
        assert!(
            near(&px, 112, (x0 + 5 - 1, y), c.widget.into_rgba8()),
            "the ring"
        );
        let end = x0 + 94 - 5 - badge + 2;
        assert!(
            !near(&px, 112, (end, y), c.accent.into_rgba8()),
            "not at the end"
        );
        let _ar = crate::shared::kit::testing::arabic();
        let mut rtl = strip(1);
        rtl.rtl = true;
        let px = crate::shared::kit::testing::shot::render(rtl.view(RADIUS), 112, 202);
        assert!(near(&px, 112, (end, y), c.accent.into_rgba8()), "mirrored");
    }

    /// D03-3: Copy all is the accent button, Studio the quiet track-filled one.
    #[test]
    fn d03_3_copy_all_is_accent_and_studio_is_quiet() {
        let c = crate::shared::kit::themes::c();
        let px = crate::shared::kit::testing::shot::render(strip(1).view(RADIUS), 112, 202);
        assert!(near(&px, 112, (8 + 3, 112 + 18), c.accent.into_rgba8()));
        // `hover` is a veil: it lies over the widget
        let (h, t) = (c.hover, c.widget);
        let mix = |a: f32, b: f32| ((h.a * a + (1.0 - h.a) * b) * 255.0).round() as u8;
        let over = [mix(h.r, t.r), mix(h.g, t.g), mix(h.b, t.b), 255];
        assert_ne!(over, c.widget.into_rgba8(), "visible against the strip");
        assert!(near(&px, 112, (8 + 3, 156 + 18), over));
    }

    /// F-04 (owner: bigger on a 5K monitor): on a 5K screen at 200 % the badge's disc is 40 physical
    /// px across at 2x, against 18 x 2 = 36 physical px of the design's badge.
    #[test]
    fn f04_the_badge_on_a_5k_monitor_at_2x_is_40_physical_px() {
        let mut s = Strip::new(
            Place {
                origin: (0, 0),
                px: (5120, 2880),
                scale: 2.0,
            },
            BAR40,
            false,
        );
        assert!(s.push(step(400, 250, 40)));
        let size = s.size();
        let (_, px) = crate::shared::kit::testing::shot::redrawn(
            |i| (i == 0).then(|| s.view(RADIUS)),
            size,
            2.0,
        );
        let width = (size.width * 2.0) as usize;
        let accent = crate::shared::kit::themes::c().accent.into_rgba8();
        // the row through the badge's middle: top-start corner, 5 px in, 2x
        let y = ((rim() + first() + 5.0 + 10.0) * 2.0) as usize;
        let run = (0..width)
            .filter(|&x| px[(y * width + x) * 4..(y * width + x) * 4 + 4] == accent)
            .count();
        assert!((36..=40).contains(&run), "{run}");
    }

    /// W02-7: the strip's window is SPEC B's width at each Widget size (95 / 112 / 129 / 146), its
    /// thumbnails follow, and the strip drawn at S and XL matches its golden images (light,
    /// English and Arabic).
    #[test]
    fn w02_7_the_strip_follows_the_widget_size() {
        use crate::shared::config::WidgetSize::{L, M, S, Xl};
        use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
        use crate::shared::widget::scale;
        for (size, w, thumb) in [
            (S, 95.0, (80.0, 54.0)),
            (M, 112.0, (94.0, 64.0)),
            (L, 129.0, (108.0, 74.0)),
            (Xl, 146.0, (122.0, 83.0)),
        ] {
            let (got, well) = scale::with(size, || (strip(2).size().width, well()));
            assert_eq!((got, (well.width, well.height)), (w, thumb), "{size:?}");
        }
        themes::set(&DAYLIGHT);
        let mut failed = Vec::new();
        for rtl in [false, true] {
            let _ar = rtl.then(crate::shared::kit::testing::arabic);
            let ar = if rtl { "-ar" } else { "" };
            for (size, tag) in [(S, "s"), (Xl, "xl")] {
                let mut s = strip(4);
                s.rtl = rtl;
                s.update(Msg::Hover(1, true));
                let at = scale::with(size, || s.size());
                let file = format!("w02-steps-four-{tag}{ar}-daylight");
                failed.extend(golden::check("screens", &file, at, &[1.0], || {
                    scale::view(size, || s.view(scale::with(size, || half(RADIUS))))
                }));
            }
        }
        themes::set(&SAPPHIRE);
        assert!(failed.is_empty(), "{failed:#?}");
    }

    #[test]
    fn the_strip_matches_its_golden_images() {
        golden::each_theme(|theme, failed| {
            for rtl in [false, true] {
                // the Arabic goldens are drawn in Arabic, mirrored (D03)
                let _ar = rtl.then(crate::shared::kit::testing::arabic);
                let make = |n: usize| {
                    let mut s = strip(n);
                    s.rtl = rtl;
                    s
                };
                let mut hover = make(4);
                hover.update(Msg::Hover(1, true));
                let mut lifted = make(4);
                lifted.update(Msg::Press(3));
                lifted.update(Msg::Move(Point::new(50.0, first() + 70.0)));
                let mut focused = make(4);
                focused.update(Msg::Key(Key::Down));
                let mut cleared = make(2);
                cleared.update(Msg::Clear);
                let cases = [
                    ("one", make(1)),
                    ("four", make(4)),
                    ("hover", hover),
                    ("drag", lifted),
                    ("focus", focused),
                    ("cleared", cleared),
                ];
                let dir = if rtl { "-ar" } else { "" };
                // F-04: a 5K monitor at 200 %: the badge is 20 logical = 40 physical px, drawn at 2x
                let mut big = Strip::new(
                    Place {
                        origin: (0, 0),
                        px: (5120, 2880),
                        scale: 2.0,
                    },
                    BAR40,
                    rtl,
                );
                big.push(step(400, 250, 40));
                big.rtl = rtl;
                let file = format!("steps-big-badge{dir}-{}", theme.id);
                failed.extend(golden::check("screens", &file, big.size(), &[2.0], || {
                    big.view(RADIUS)
                }));
                for (name, s) in cases {
                    let file = format!("steps-{name}{dir}-{}", theme.id);
                    failed.extend(golden::check("screens", &file, s.size(), &[1.0], || {
                        s.view(RADIUS)
                    }));
                }
            }
        });
    }

    /// L-01: the strip and "Steps cleared · Undo".
    #[test]
    fn l01_the_strip_and_its_cleared_pill_are_readable_in_every_language() {
        let bad = crate::shared::kit::testing::every_language(|| {
            let mut s = strip(3);
            let mut bad = crate::shared::kit::testing::shot::unreadable(|| s.view(8.0), s.size());
            s.update(Msg::Clear);
            bad.extend(crate::shared::kit::testing::shot::unreadable(
                || s.view(8.0),
                s.size(),
            ));
            bad
        });
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
