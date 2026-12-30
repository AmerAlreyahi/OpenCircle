//! The recording bar's window and the corner thumbnail's (R-02): two floating
//! windows (`floating`: no box behind them, out of captures like every widget of
//! ours). The state machine and the fake recorder live in the App
//! (`features::snip::app::record`); this only shows what it is told to.
use iced::window::{self, Position};
use iced::{Point, Rectangle, Size, Task};

use super::host::{self, WidgetKind};
use super::{Msg, POPUP, Windows, close, platform, shape};
use crate::features::snip::screens::area_border::Ring;
use crate::features::snip::screens::record_bar::{self, Bar};
use crate::features::snip::screens::record_result::{self, Thumb};
use crate::features::snip::screens::steps;
use crate::features::snip::screens::trim_player::{self, TrimPlayer};
use crate::shared::kit::scale::{half, len};
use crate::shared::kit::{popover, recording as parts};
use crate::shared::widget::spot::{self, Corner, Spot};
use crate::shared::widget::{click_through, drag, memory, screen, spawn};

/// The recording bar's window size at the Widget size.
fn bar_size(bar: &Bar) -> Size {
    host::sized(WidgetKind::RecordBar, || bar.size())
}

/// Its bar's height at the Widget size (the window is this tall with nothing under the bar).
fn bar_h() -> f32 {
    host::sized(WidgetKind::RecordBar, || len(parts::BAR_H))
}

/// The corners of a zone's outline.
const ZONE_CORNERS: f32 = 8.0;

/// The result widget's margin from the monitor work area's bottom-end corner.
const CORNER: f32 = 16.0;

/// The monitor's work area (taskbar and panels excluded, all four edges) in logical px.
pub fn work_rect(place: platform::monitor::Place) -> Rectangle {
    let work = screen::work_area(place);
    Rectangle::new(work.logical_origin(), work.size())
}

/// `r` (logical px at `scale`) as a physical `Place` at that scale.
fn physical(r: Rectangle, scale: f32) -> platform::monitor::Place {
    let px = |v: f32| (v * scale).round();
    platform::monitor::Place {
        origin: (px(r.x) as i32, px(r.y) as i32),
        px: (px(r.width) as u32, px(r.height) as u32),
        scale,
    }
}

/// The screen holding the window at `at` (physical px) of `size` (logical px at `scale`).
fn screen_of(at: (i32, i32), size: Size, scale: f32) -> Option<platform::monitor::Place> {
    screen::holding_px(&screen::all(), at, size, scale)
}

/// Where the recording bar opens on `screen` (logical px at `scale`): next to the recorded
/// `area` (outside its pixels, as Snip's toolbar docks), or, with a whole screen, at the top
/// centre of `screen` (`TOP` down). It keeps off `strip` (the Steps strip's window, physical px)
/// while another side of the area is free.
pub fn bar_spot(
    size: Size,
    screen: Rectangle,
    scale: f32,
    area: Option<Rectangle>,
    strip: Option<Rectangle>,
) -> Point {
    let spot = match area {
        Some(a) => Spot::BesideArea(physical(a, scale).rect()),
        None => Spot::Corner(Corner::TopCentre, 0.0, record_bar::TOP),
    };
    spot.place_clear(physical(screen, scale), size, false, strip.as_slice())
        .logical_origin()
}

impl Windows {
    #[cfg(test)]
    pub fn record_bar(&self) -> Option<&Bar> {
        self.record_bar.as_ref().map(|(_, bar)| bar)
    }

    pub fn record_bar_window(&self) -> Option<window::Id> {
        self.record_bar.as_ref().map(|(id, _)| *id)
    }

    pub fn record_thumb(&self) -> Option<&Thumb> {
        self.record_thumb.as_ref().map(|(_, t)| t)
    }

    pub fn record_thumb_mut(&mut self) -> Option<&mut Thumb> {
        self.record_thumb.as_mut().map(|(_, t)| t)
    }

    #[cfg(test)]
    pub fn zone_outlines(&self) -> Vec<platform::monitor::Place> {
        self.zone_outlines.iter().map(|(_, a)| *a).collect()
    }

    /// Where the recording bar's window was FIRST put, when it opened.
    #[cfg(test)]
    pub fn record_bar_opened_at(&self) -> Option<Point> {
        self.record_opened_at
    }

    /// Where the recording bar's window was last put.
    #[cfg(test)]
    pub fn record_bar_at(&self) -> Option<Point> {
        self.record_placed
    }

    pub fn record_thumb_window(&self) -> Option<window::Id> {
        self.record_thumb.as_ref().map(|(id, _)| *id)
    }

    /// Shows `bar`: opens its window, or updates it and resizes the window to what it shows now.
    /// Docks next to `area` (the recorded area, logical desktop px: outside its pixels) when
    /// there is one, else at the top centre of `screen`; a spot the user dragged it to is kept
    /// for the session and wins.
    pub fn show_record_bar(
        &mut self,
        bar: Bar,
        screen: Rectangle,
        area: Option<Rectangle>,
    ) -> Task<Msg> {
        let mut bar = bar;
        self.record_bar_for = Some((screen, area));
        let size = bar_size(&bar);
        // a dragged bar keeps its centre when what it shows changes its width (a docked one is
        // docked by its new size)
        let grew = size.width - self.record_bar_size.width;
        if let (Some(_), Some((x, _))) = (&self.record_bar, &mut self.record_spot)
            && !self.bar_drag.moving()
        {
            *x -= (grew * self.bar_scale / 2.0).round() as i32;
        }
        let closed = Size::new(size.width, bar_h());
        if self.record_bar.is_none() && self.record_spot.is_none() {
            // a new bar opens where one was left on this screen
            let how = host::behaviours(WidgetKind::RecordBar).remember;
            self.record_spot = self
                .memory
                .get(memory::RECORD_BAR, how, self.record_place.origin);
        }
        // The bar stays where the user put it, on whichever screen that is (G1): it is the
        // screen holding the spot whose scale and work area apply, not the recording's.
        let there = self
            .record_spot
            .and_then(|at| screen_of(at, closed, self.record_place.scale));
        let scale = there.map_or(self.record_place.scale, |p| p.scale);
        self.bar_scale = scale;
        let strip = self.steps_rect();
        let default_at = |sz: Size| bar_spot(sz, screen, scale, area, strip);
        let spot = (self.record_spot).map(|(x, y)| Point::new(x as f32 / scale, y as f32 / scale));
        // the bar's own place is where it sits with nothing under it; its list or card goes on
        // the side with room, and the window stays inside the work area of ITS screen
        // (`kit::popover`)
        let work = match (there, self.record_work.area() > 0.0) {
            (Some(p), _) => work_rect(p),
            (None, true) => self.record_work,
            (None, false) => screen,
        };
        let base = spot.unwrap_or_else(|| default_at(closed));
        // (kept inside by the whole px the window takes: at 150 % an odd width is half a px more)
        let taken = |side: f32| (side * scale).ceil() / scale;
        // where the window of `size` goes, its list or card on the given side of the bar
        let held_at = |above: bool, size: Size| {
            let under = size.height - closed.height;
            let held = Point::new(base.x, base.y - if above { under } else { 0.0 });
            spot::inside(held, Size::new(taken(size.width), taken(size.height)), work)
        };
        let side = |size: Size| {
            let under = size.height - closed.height;
            popover::opens_above(base.y, closed.height, under, work.y + work.height)
        };
        let mut size = size;
        bar.above = side(size);
        let mut held = held_at(bar.above, size);
        // U-1: the silent-mic card opens by itself: never over an area where it would be filmed
        let filmed = area.filter(|_| !crate::shared::platform::windows::keeps_out());
        let hits =
            |at: Point, size: Size| filmed.is_some_and(|a| a.intersects(&Rectangle::new(at, size)));
        let mut unheard = false;
        if bar.shows_silent_card() && hits(held, size) {
            // the other side of the bar, else no card
            bar.above = !bar.above;
            held = held_at(bar.above, size);
            if hits(held, size) {
                unheard = true;
                bar.mic_silent = false;
                size = bar_size(&bar);
                bar.above = side(size);
                held = held_at(bar.above, size);
            }
        }
        if matches!(
            bar.phase,
            record_bar::Phase::Recording | record_bar::Phase::Paused
        ) {
            self.mic_unheard = unheard;
        }
        // X11 (U-3's counterpart): the bar takes keys while it waits, so Esc ends the start
        let waits = bar.phase == record_bar::Phase::Ready;
        match &mut self.record_bar {
            Some((id, shown)) => {
                let keys = match (shown.phase == record_bar::Phase::Ready, waits) {
                    _ if !cfg!(target_os = "linux") => Task::none(),
                    (true, false) => platform::windows::no_activate(*id),
                    (false, true) => platform::windows::activatable(*id),
                    _ => Task::none(),
                };
                let resized = self.record_bar_size != size;
                *shown = bar;
                let id = *id;
                self.record_bar_size = size;
                let at = held;
                // it moves when its size changed or its docked spot is not where it is
                // (a dragged bar's spot is where it already is)
                // (not while it is being dragged: the window is the user's)
                let moved = self.record_placed != Some(at) && !self.bar_drag.moving();
                self.record_placed = Some(at);
                // in physical px: a logical move is read at the scale of the monitor the window is on
                let place = || {
                    platform::monitor::place_window(id, physical(Rectangle::new(at, size), scale))
                };
                let placed = match (resized, moved) {
                    // (a new size cuts the window to its new corners too)
                    (true, _) => {
                        let radius =
                            host::sized(WidgetKind::RecordBar, || half(record_bar::RADIUS));
                        place().chain(platform::windows::cut(id, radius))
                    }
                    (_, true) => place(),
                    _ => Task::none(),
                };
                Task::batch([keys, placed])
            }
            None => {
                let at = held;
                self.record_placed = Some(at);
                #[cfg(test)]
                {
                    self.record_opened_at = Some(at);
                }
                let place = physical(Rectangle::new(at, size), scale);
                let (id, open) = host::open(
                    WidgetKind::RecordBar,
                    window::Settings {
                        size,
                        position: spawn::position(Some(place), Position::Default),
                        visible: false,
                        resizable: false,
                        ..window::Settings::default()
                    },
                    host::sized(WidgetKind::RecordBar, || half(record_bar::RADIUS)),
                    POPUP,
                );
                self.record_bar = Some((id, bar));
                self.record_bar_size = size;
                // (asked before it is mapped, so the window manager gives it the keys)
                let mut keys = (waits && cfg!(target_os = "linux"))
                    .then(|| platform::windows::activatable::<window::Id>(id));
                let open = open
                    .then(move |id| keys.take().unwrap_or_else(Task::none).chain(Task::done(id)));
                spawn::placed(id, open, Some(place), POPUP)
            }
        }
    }

    /// The Widget size changed: every open widget takes its new size now (its window, its corner
    /// cut and its place), not at its next change.
    pub fn widget_size_changed(&mut self) -> Task<Msg> {
        let mut tasks = Vec::new();
        if let (Some((_, bar)), Some((screen, area))) = (&self.record_bar, self.record_bar_for) {
            let bar = bar.clone();
            tasks.push(self.show_record_bar(bar, screen, area));
        }
        // the update card through its own path (Wayland opens a new window for a new size)
        if let Some((_, card)) = &self.update_card {
            let card = card.clone();
            tasks.push(self.update_card(card));
        }
        // every other open sized window, from the one list (`sized_windows`): sized, re-cut and
        // put back at its spot (a docked one grows from its corner, not off it)
        for (id, place, radius) in self.sized_windows() {
            tasks.push(platform::monitor::place_window(id, place));
            tasks.push(platform::windows::cut(id, radius));
        }
        if let Some((Some(id), strip)) = &self.steps {
            let id = *id;
            let radius = host::sized(WidgetKind::StepsStrip, || half(steps::RADIUS));
            tasks.push(platform::monitor::place_window(id, strip.place()));
            tasks.push(platform::windows::cut(id, radius));
        }
        Task::batch(tasks)
    }

    /// Every open window of a sized widget, bar, strip and update card apart (they have their own
    /// lines in `widget_size_changed`), with the place (its spot, at the size it has now) and
    /// the corner radius it gets: the one list that resizes them. Not in it, and why: the
    /// toasts and the Exported card go within seconds (the next one has the new size); the AI
    /// chat is drawn as a card in the overlay, which lays it out again each frame; the live
    /// controller is the live layer's own window (`fit_controller` sizes it on its next change);
    /// the overlay's widgets are laid out again by the overlay; a pin keeps its picture's size; the
    /// area border (a 2 px ring) and the zone outlines are not sized at all.
    fn sized_windows(&self) -> Vec<(window::Id, platform::monitor::Place, f32)> {
        use super::spoken_as;
        let scale = self.record_place.scale;
        let centred = |size: Size| {
            Spot::Centre
                .place_active(None, size, false)
                .unwrap_or_else(|| physical(Rectangle::new(Point::ORIGIN, size), scale))
        };
        let mut all = Vec::new();
        if let Some((id, t)) = &self.record_thumb {
            let k = WidgetKind::ResultWidget;
            let size = host::sized(k, || t.size());
            all.push((*id, self.thumb_place(size), host::sized(k, || t.radius())));
        }
        if let Some((id, p)) = &self.trim_player {
            let k = WidgetKind::TrimPlayer;
            let radius = host::sized(k, || half(trim_player::RADIUS));
            let (_, place) = self.trim_fit(host::sized(k, || p.size()), self.thumb_screen);
            all.push((*id, place, radius));
        }
        if let Some((id, p, _)) = &self.update_pill {
            let k = WidgetKind::UpdatePill;
            let radius = host::sized(k, || half(super::update_pill::RADIUS));
            let size = spoken_as(k, || p.size());
            let place = super::pill_place(size).unwrap_or_else(|| centred(size));
            all.push((*id, place, radius));
        }
        if let Some((id, f, open)) = &self.failure {
            let k = WidgetKind::Failure;
            let radius = host::sized(k, || half(super::failure::RADIUS));
            all.push((*id, centred(spoken_as(k, || f.size(*open))), radius));
        }
        all
    }

    pub fn close_record_bar(&mut self) -> Task<Msg> {
        match self.record_bar.take() {
            Some((id, _)) => {
                self.bar_drag.release();
                self.record_spot = None;
                close(id)
            }
            None => Task::none(),
        }
    }

    /// The bar's window is dragged by its body.
    pub fn grab_record_bar(&mut self) -> Task<Msg> {
        self.bar_drag.grab();
        match self.record_bar_window() {
            Some(id) => drag::start(id),
            None => Task::none(),
        }
    }

    /// The window moved: after a drag of the bar began, its spot is kept (the moves of opening
    /// and resizing are ours), here at the scale it was on until the drag settles.
    pub(super) fn bar_moved(&mut self, at: Point) -> Task<Msg> {
        let Some(n) = self.bar_drag.moved(at) else {
            return Task::none();
        };
        self.record_placed = Some(at); // where it is: no move back under the drag
        let scale = match self.bar_scale > 0.0 {
            true => self.bar_scale,
            false => self.record_place.scale,
        };
        // (live only: what a drag passes over is no spot; `bar_settled` keeps it)
        self.put_bar(at, scale);
        crate::app::background::settle(n, Msg::BarSettle)
    }

    /// The bar's spot is the bar's own top: with a list or card open ABOVE it the window's top
    /// is that much higher.
    fn bar_lift(&self) -> f32 {
        (self.record_bar.as_ref()).map_or(0.0, |(_, b)| match b.above {
            true => bar_size(b).height - bar_h(),
            false => 0.0,
        })
    }

    /// The bar's window is at `at` (logical px at `scale`): that is its spot now.
    fn put_bar(&mut self, at: Point, scale: f32) -> (i32, i32) {
        let spot = drag::physical(Point::new(at.x, at.y + self.bar_lift()), scale);
        self.record_spot = Some(spot);
        self.bar_scale = scale;
        spot
    }

    /// It has not moved for a while: its window's scale says which screen it is on.
    pub(super) fn bar_settle(&mut self, n: u32) -> Task<Msg> {
        match (self.bar_drag.settle(n), self.record_bar_window()) {
            (true, Some(id)) => {
                let at = self.bar_drag.at;
                window::scale_factor(id)
                    .map(move |k| Msg::BarSettled(drag::Settled::new(id, at, k)))
            }
            _ => Task::none(),
        }
    }

    pub(super) fn bar_settled(&mut self, s: drag::Settled) {
        if self.record_bar_window() == Some(s.id) {
            let at = Point::new(
                s.at_physical.0 as f32 / s.scale,
                s.at_physical.1 as f32 / s.scale,
            );
            // it stopped: on the screen holding it, what the next bar there opens at
            let spot = self.put_bar(at, s.scale);
            let side = bar_h();
            let size = Size::new(side, side);
            let origin =
                screen_of(spot, size, s.scale).map_or(self.record_place.origin, |p| p.origin);
            let how = host::behaviours(WidgetKind::RecordBar).remember;
            self.memory.set(memory::RECORD_BAR, how, origin, spot);
        }
    }

    /// Shows the thumbnail in the bottom-end corner of `screen`.
    pub fn grab_record_thumb(&mut self) -> Task<Msg> {
        self.thumb_drag.grab();
        if let Some((_, t)) = &mut self.record_thumb {
            t.pinned = true;
        }
        match self.record_thumb_window() {
            Some(id) => drag::start(id),
            None => Task::none(),
        }
    }

    pub(super) fn thumb_moved(&mut self, at: Point) -> Task<Msg> {
        match self.thumb_drag.moved(at) {
            Some(n) => crate::app::background::settle(n, Msg::ThumbSettle),
            None => Task::none(),
        }
    }

    pub(super) fn thumb_settle(&mut self, n: u32) -> Task<Msg> {
        match (self.thumb_drag.settle(n), self.record_thumb_window()) {
            (true, Some(id)) => {
                let at = self.thumb_drag.at;
                window::scale_factor(id)
                    .map(move |k| Msg::ThumbSettled(drag::Settled::new(id, at, k)))
            }
            _ => Task::none(),
        }
    }

    /// Where the result widget was left: kept under the screen holding it (physical px).
    pub(super) fn thumb_settled(&mut self, s: drag::Settled) {
        if self.record_thumb_window() != Some(s.id) {
            return;
        }
        let size = (self.record_thumb()).map_or(Size::ZERO, |t| {
            host::sized(WidgetKind::ResultWidget, || t.size())
        });
        let origin =
            screen_of(s.at_physical, size, s.scale).map_or(self.record_place.origin, |p| p.origin);
        let how = host::behaviours(WidgetKind::ResultWidget).remember;
        self.memory.set(memory::RESULT, how, origin, s.at_physical);
    }

    /// Where the result widget of `size` goes on its screen: where it was left (kept on the
    /// screen), else the bottom-end corner.
    fn thumb_place(&self, size: Size) -> platform::monitor::Place {
        let scale = self.record_place.scale;
        let how = host::behaviours(WidgetKind::ResultWidget).remember;
        let left = self
            .memory
            .get(memory::RESULT, how, self.record_place.origin);
        let work = physical(self.thumb_screen, scale);
        let spot = match left {
            Some(at) => {
                let at = Point::new(at.0 as f32, at.1 as f32);
                let to = Size::new(size.width * scale, size.height * scale);
                let kept = spot::inside(at, to, work.rect());
                Spot::At((kept.x.round() as i32, kept.y.round() as i32))
            }
            None => Spot::Corner(Corner::BottomEnd, CORNER, CORNER),
        };
        let place = spot.place(work, size, crate::shared::kit::dir::rtl());
        // off the Steps strip and any toast (W-G)
        let blocked: Vec<Rectangle> = (self.steps_rect().into_iter())
            .chain(
                (self.toast_at.iter())
                    .filter(|(t, _)| self.toasts.iter().any(|(i, ..)| i == t))
                    .map(|(_, p)| p.rect()),
            )
            .collect();
        let to = spot::clear_of(place.rect(), work.rect(), scale, &blocked);
        platform::monitor::Place {
            origin: (to.x.round() as i32, to.y.round() as i32),
            ..place
        }
    }

    pub fn show_record_thumb(&mut self, thumb: Thumb, screen: Rectangle) -> Task<Msg> {
        self.thumb_screen = screen;
        let size = host::sized(WidgetKind::ResultWidget, || thumb.size());
        let place = self.thumb_place(size);
        let radius = host::sized(WidgetKind::ResultWidget, || thumb.radius());
        let gone = self.close_record_thumb();
        let (id, open) = host::open(
            WidgetKind::ResultWidget,
            window::Settings {
                size,
                position: spawn::position(Some(place), Position::Default),
                visible: false,
                resizable: false,
                ..window::Settings::default()
            },
            radius,
            POPUP,
        );
        self.record_thumb = Some((id, thumb));
        self.thumb_at = Some(place.rect());
        Task::batch([gone, spawn::placed(id, open, Some(place), POPUP)])
    }

    pub fn close_record_thumb(&mut self) -> Task<Msg> {
        self.thumb_drag.release();
        let away = std::mem::take(&mut self.thumb_away);
        match self.record_thumb.take() {
            Some((id, _)) if !away => close(id),
            _ => Task::none(),
        }
    }

    /// The result widget is up (its window is open, not away under the trim player).
    #[cfg(test)]
    pub fn record_thumb_shown(&self) -> bool {
        self.record_thumb.is_some() && !self.thumb_away
    }

    /// Shows `areas` (physical px, each at its monitor's scale) as the outlines of the zones
    /// hidden in the recording: one click-through window each, replaced only when the list changed.
    pub fn show_zone_outlines(&mut self, areas: &[platform::monitor::Place]) -> Task<Msg> {
        if self
            .zone_outlines
            .iter()
            .map(|(_, a)| *a)
            .eq(areas.iter().copied())
        {
            return Task::none();
        }
        let mut tasks: Vec<Task<Msg>> = (self.zone_outlines.drain(..))
            .map(|(id, _)| close(id))
            .collect();
        for &area in areas {
            let (id, open) = host::open(
                WidgetKind::ZoneOutline,
                window::Settings {
                    size: area.size(),
                    position: spawn::position(Some(area), Position::Default),
                    visible: false,
                    resizable: false,
                    ..window::Settings::default()
                },
                ZONE_CORNERS,
                POPUP,
            );
            self.zone_outlines.push((id, area));
            tasks.push(spawn::placed::<Msg>(id, open, Some(area), POPUP).chain(
                click_through::on_open(host::behaviours(WidgetKind::ZoneOutline), id),
            ));
        }
        Task::batch(tasks)
    }

    /// Shows `ring` (R-19) around what is recorded, or removes it (`None`): a click-through window
    /// a side; the same sides (paused, going on) are only painted again.
    pub fn show_area_border(&mut self, ring: Option<Ring>) -> Task<Msg> {
        if self.area_border.as_ref().map(|(_, r)| r) == ring.as_ref() {
            return Task::none();
        }
        let look = crate::shared::config::look();
        let glow = crate::shared::theme::edge_glow(&look).map(|c| [c.r, c.g, c.b, c.a]);
        let paint = |id, ring: &Ring, side: &platform::monitor::Place| {
            // (Windows shows the picture with its alpha; X11 a window cut to the line)
            platform::windows::picture::<Msg>(id, side.px, ring.picture(side, glow))
        };
        if let (Some((ids, old)), Some(ring)) = (&mut self.area_border, &ring)
            && old.sides == ring.sides
        {
            let again = ids
                .iter()
                .zip(&ring.sides)
                .map(|(id, s)| paint(*id, ring, s));
            let again = Task::batch(again.collect::<Vec<_>>());
            *old = ring.clone();
            return again;
        }
        let gone = self.area_border.take().map_or(Vec::new(), |(ids, _)| ids);
        let mut tasks: Vec<Task<Msg>> = gone.into_iter().map(close).collect();
        let Some(ring) = ring else {
            return Task::batch(tasks);
        };
        let mut ids = Vec::new();
        for side in &ring.sides {
            let (id, open) = host::open(
                WidgetKind::AreaBorder,
                window::Settings {
                    size: side.size(),
                    position: spawn::position(Some(*side), Position::Default),
                    visible: false,
                    resizable: false,
                    ..window::Settings::default()
                },
                0.0,
                POPUP,
            );
            ids.push(id);
            // placed, then cut to the line, then painted, then shown: never a filled box
            let shown = open
                .discard()
                .chain(platform::monitor::place_window(id, *side))
                .chain(platform::windows::pieces(id, ring.line(side)))
                .chain(paint(id, &ring, side))
                .chain(platform::windows::appear(id, POPUP));
            tasks.push(shown.chain(click_through::on_open(
                host::behaviours(WidgetKind::AreaBorder),
                id,
            )));
        }
        self.area_border = Some((ids, ring));
        Task::batch(tasks)
    }

    #[cfg(test)]
    pub fn area_border(&self) -> Option<&Ring> {
        self.area_border.as_ref().map(|(_, r)| r)
    }

    /// The thumbnail's own messages (hover): the timer waits while it is on it.
    pub fn on_record_result(&mut self, msg: record_result::Msg) {
        if let Some((_, thumb)) = &mut self.record_thumb {
            thumb.update(msg);
        }
    }

    /// Pins the result widget so it stays put while another app has focus (Play video,
    /// Show in folder, Open with).
    pub fn pin_record_thumb(&mut self) {
        if let Some((_, thumb)) = &mut self.record_thumb {
            thumb.pinned = true;
        }
    }

    /// Puts `wave` on the audio result chip (decoded after it opened), in place.
    pub fn set_record_wave(&mut self, wave: Vec<f32>) {
        if let Some((_, thumb)) = &mut self.record_thumb
            && thumb.audio_only
        {
            thumb.wave = wave;
        }
    }

    /// Syncs the audio result chip's playback state and progress with the in-process player.
    pub fn sync_record_audio(&mut self, playing: bool, pos: std::time::Duration) {
        if let Some((_, thumb)) = &mut self.record_thumb
            && thumb.audio_only
        {
            thumb.loading = false;
            thumb.playing = playing;
            thumb.play_pos = pos;
        }
    }

    /// The audio result chip waits for its player to open: Pause shows, the time stands still.
    pub fn record_audio_loading(&mut self) {
        if let Some((_, thumb)) = &mut self.record_thumb
            && thumb.audio_only
        {
            thumb.loading = true;
            thumb.playing = true;
            if thumb.duration > std::time::Duration::ZERO && thumb.play_pos >= thumb.duration {
                thumb.play_pos = std::time::Duration::ZERO;
            }
        }
    }

    /// `dt` passed: the thumbnail's timer runs. `true` once it has slid away (closed here).
    pub fn tick_record_thumb(&mut self, dt: std::time::Duration) -> (bool, Task<Msg>) {
        let gone = self.record_thumb.as_mut().is_some_and(|(_, t)| t.tick(dt));
        match gone {
            true => (true, self.close_record_thumb()),
            false => (false, Task::none()),
        }
    }

    pub(super) fn record_bar_view(&self, window: window::Id) -> Option<iced::Element<'_, Msg>> {
        if let Some((_, ring)) = self
            .area_border
            .as_ref()
            .filter(|(w, _)| w.contains(&window))
        {
            let line = crate::shared::theme::accent_of(&crate::shared::config::look()).0;
            return Some(crate::shared::kit::recording::area_border(
                line,
                ring.paused,
            ));
        }
        if self.zone_outlines.iter().any(|(w, _)| *w == window) {
            return Some(crate::shared::kit::recording::zone_outline(shape::radius(
                ZONE_CORNERS,
            )));
        }
        if let Some((_, bar)) = self.record_bar.as_ref().filter(|(w, _)| *w == window) {
            let view = host::sized_view(WidgetKind::RecordBar, || {
                bar.view(shape::radius(half(record_bar::RADIUS)))
            });
            return Some(view.map(Msg::Record));
        }
        if let Some((_, tp)) = self.trim_player.as_ref().filter(|(w, _)| *w == window) {
            let view = host::sized_view(WidgetKind::TrimPlayer, || {
                tp.view(shape::radius(half(trim_player::RADIUS)))
            });
            return Some(view.map(Msg::TrimPlayer));
        }
        let (_, thumb) = self.record_thumb.as_ref().filter(|(w, _)| *w == window)?;
        let view = host::sized_view(WidgetKind::ResultWidget, || {
            thumb.view(shape::radius(thumb.radius()))
        });
        Some(view.map(Msg::RecordResult))
    }

    pub fn trim_player(&self) -> Option<&TrimPlayer> {
        self.trim_player.as_ref().map(|(_, tp)| tp)
    }

    pub fn trim_player_mut(&mut self) -> Option<&mut TrimPlayer> {
        self.trim_player.as_mut().map(|(_, tp)| tp)
    }

    pub fn trim_player_window(&self) -> Option<window::Id> {
        self.trim_player.as_ref().map(|(id, _)| *id)
    }

    /// The trim view of `size` (logical px): centred in the work area of the ACTIVE screen (else
    /// of `screen`, where the desktop cannot say), and shrunk to it (less a margin) when that
    /// screen holds less than the view.
    fn trim_fit(&self, size: Size, screen: Rectangle) -> (Size, platform::monitor::Place) {
        let work = (screen::active(None).map(screen::work_area))
            .unwrap_or_else(|| physical(screen, self.record_place.scale));
        let room = work.size();
        let size = Size::new(
            size.width.min(room.width - 2.0 * spot::GAP),
            size.height.min(room.height - 2.0 * spot::GAP),
        );
        (size, Spot::Centre.place(work, size, false))
    }

    /// Opens the simple trim player centred on the active screen (replacing any open one).
    pub fn show_trim_player(&mut self, player: TrimPlayer, screen: Rectangle) -> Task<Msg> {
        let (size, place) = self.trim_fit(player.size(), screen);
        let gone = self.close_trim_player();
        // the result widget steps aside: one widget at a time
        let aside = match (&self.record_thumb, self.thumb_away) {
            (Some((id, _)), false) => {
                self.thumb_away = true;
                close(*id)
            }
            _ => Task::none(),
        };
        let gone = Task::batch([gone, aside]);
        let (id, open) = host::open(
            WidgetKind::TrimPlayer,
            window::Settings {
                size,
                position: spawn::position(Some(place), Position::Default),
                visible: false,
                resizable: false,
                ..window::Settings::default()
            },
            host::sized(WidgetKind::TrimPlayer, || half(trim_player::RADIUS)),
            POPUP,
        );
        self.trim_player = Some((id, player));
        Task::batch([gone, spawn::placed(id, open, Some(place), POPUP)])
    }

    /// Closes the trim player; the result widget comes back at its spot (with what it holds
    /// now: a saved trim's duration and poster).
    pub fn close_trim_player(&mut self) -> Task<Msg> {
        let closed = match self.trim_player.take() {
            Some((id, _)) => close(id),
            None => return Task::none(),
        };
        match (self.thumb_away, self.record_thumb.take()) {
            (true, Some((_, thumb))) => {
                self.thumb_away = false;
                let screen = self.thumb_screen;
                Task::batch([closed, self.show_record_thumb(thumb, screen)])
            }
            (_, thumb) => {
                self.record_thumb = thumb;
                closed
            }
        }
    }
}
