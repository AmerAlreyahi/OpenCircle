//! The recording bar's window and the corner thumbnail's (R-02): two floating
//! windows (`floating`: no box behind them, out of captures like every widget of
//! ours). The state machine and the fake recorder live in the App
//! (`features::snip::app::record`); this only shows what it is told to.
use iced::window::{self, Position};
use iced::{Point, Rectangle, Size, Task};

use super::host::{self, WidgetKind};
use super::{Msg, POPUP, Windows, close, platform, shape};
use crate::features::snip::screens::record_bar::{self, Bar};
use crate::features::snip::screens::record_result::{self, Thumb};
use crate::features::snip::screens::trim_player::{self, TrimPlayer};
use crate::shared::kit::{popover, recording as parts};
use crate::shared::widget::spot::{self, Corner, Spot};
use crate::shared::widget::{screen, spawn};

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

/// Where the recording bar opens on `screen` (logical px at `scale`): next to the recorded
/// `area` (outside its pixels, as Snip's toolbar docks), or, with a whole screen, at the top
/// centre of `screen` (`TOP` down).
pub fn bar_spot(size: Size, screen: Rectangle, scale: f32, area: Option<Rectangle>) -> Point {
    let spot = match area {
        Some(a) => Spot::BesideArea(physical(a, scale).rect()),
        None => Spot::Corner(Corner::TopCentre, 0.0, record_bar::TOP),
    };
    spot.place(physical(screen, scale), size, false)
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
        let size = bar.size();
        let scale = self.record_place.scale;
        let default_at = |sz: Size| bar_spot(sz, screen, scale, area);
        let spot = self.record_spot;
        // the bar's own place is where it sits with nothing under it; its list or card goes on
        // the side with room, and the window stays inside the work area (`kit::popover`)
        let work = match self.record_work.area() > 0.0 {
            true => self.record_work,
            false => screen,
        };
        let closed = Size::new(size.width, parts::BAR_H);
        let under = size.height - closed.height;
        let base = spot.unwrap_or_else(|| default_at(closed));
        bar.above = popover::opens_above(base.y, closed.height, under, work.y + work.height);
        let held = Point::new(base.x, base.y - if bar.above { under } else { 0.0 });
        let held = spot::inside(held, size, work);
        match &mut self.record_bar {
            Some((id, shown)) => {
                let resized = shown.size() != size;
                *shown = bar;
                let id = *id;
                let at = held;
                // it moves when its size changed or its docked spot is not where it is
                // (a dragged bar's spot is where it already is)
                let moved = self.record_placed != Some(at);
                self.record_placed = Some(at);
                // in physical px: a logical move is read at the scale of the monitor the window is on
                match resized || moved {
                    true => platform::monitor::place_window(
                        id,
                        physical(Rectangle::new(at, size), scale),
                    ),
                    false => Task::none(),
                }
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
                    record_bar::RADIUS,
                    POPUP,
                );
                self.record_bar = Some((id, bar));
                spawn::placed(id, open, Some(place), POPUP)
            }
        }
    }

    pub fn close_record_bar(&mut self) -> Task<Msg> {
        match self.record_bar.take() {
            Some((id, _)) => close(id),
            None => Task::none(),
        }
    }

    /// The bar's window is dragged by its body.
    pub fn grab_record_bar(&mut self) -> Task<Msg> {
        self.record_grabbed = true;
        match self.record_bar_window() {
            Some(id) => window::drag(id),
            None => Task::none(),
        }
    }

    /// The window moved: after a drag of the bar began, its spot is kept for the session (the
    /// moves of opening and resizing are ours).
    pub(super) fn bar_moved(&mut self, at: Point) {
        // (the spot is the bar's own top: with a list or card open ABOVE it the window's top is
        // that much higher)
        let lift = self
            .record_bar
            .as_ref()
            .map_or(0.0, |(_, b)| match b.above {
                true => b.size().height - parts::BAR_H,
                false => 0.0,
            });
        if self.record_grabbed {
            self.record_spot = Some(Point::new(at.x, at.y + lift));
            self.record_placed = Some(at); // where it is: no move back under the drag
        }
    }

    /// Shows the thumbnail in the bottom-end corner of `screen`.
    pub fn grab_record_thumb(&mut self) -> Task<Msg> {
        self.thumb_grabbed = true;
        if let Some((_, t)) = &mut self.record_thumb {
            t.pinned = true;
        }
        match self.record_thumb_window() {
            Some(id) => window::drag(id),
            None => Task::none(),
        }
    }

    pub(super) fn thumb_moved(&mut self, at: Point) {
        if self.thumb_grabbed {
            self.thumb_spot = Some(at);
        }
    }

    pub fn show_record_thumb(&mut self, thumb: Thumb, screen: Rectangle) -> Task<Msg> {
        self.thumb_screen = screen;
        let size = thumb.size();
        let scale = self.record_place.scale;
        // where it was dragged to, else the bottom-end corner of the work area
        let spot = match self.thumb_spot {
            Some(at) => Spot::At(physical(Rectangle::new(at, size), scale).origin),
            None => Spot::Corner(Corner::BottomEnd, CORNER, CORNER),
        };
        let place = spot.place(
            physical(screen, scale),
            size,
            crate::shared::kit::dir::rtl(),
        );
        let radius = thumb.radius();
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
        Task::batch([gone, spawn::placed(id, open, Some(place), POPUP)])
    }

    pub fn close_record_thumb(&mut self) -> Task<Msg> {
        self.thumb_grabbed = false;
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
            tasks.push(
                spawn::placed::<Msg>(id, open, Some(area), POPUP)
                    .chain(window::enable_mouse_passthrough(id)),
            );
        }
        Task::batch(tasks)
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
        if self.zone_outlines.iter().any(|(w, _)| *w == window) {
            return Some(crate::shared::kit::recording::zone_outline(shape::radius(
                ZONE_CORNERS,
            )));
        }
        if let Some((_, bar)) = self.record_bar.as_ref().filter(|(w, _)| *w == window) {
            return Some(bar.view(shape::radius(record_bar::RADIUS)).map(Msg::Record));
        }
        if let Some((_, tp)) = self.trim_player.as_ref().filter(|(w, _)| *w == window) {
            return Some(
                tp.view(shape::radius(trim_player::RADIUS))
                    .map(Msg::TrimPlayer),
            );
        }
        let (_, thumb) = self.record_thumb.as_ref().filter(|(w, _)| *w == window)?;
        Some(
            thumb
                .view(shape::radius(thumb.radius()))
                .map(Msg::RecordResult),
        )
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

    /// Opens the simple trim player centred on `screen` (replacing any open one).
    pub fn show_trim_player(&mut self, player: TrimPlayer, screen: Rectangle) -> Task<Msg> {
        let size = player.size();
        let scale = self.record_place.scale;
        let place = Spot::Centre.place(physical(screen, scale), size, false);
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
            trim_player::RADIUS,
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
