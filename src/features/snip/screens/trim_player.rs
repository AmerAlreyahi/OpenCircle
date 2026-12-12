//! Simple trim player (C-03, D-07 B): opened from the video result widget's Play
//! and from the audio chip's open/expand. Nothing else (no editor): video or
//! real audio waveform, Play/Pause, time, ONE timeline with two trim handles,
//! and Cancel | Save as copy | Save trimmed (or Saving progress + Stop).
use std::time::Duration;

use iced::widget::image;
use iced::{Element, Size};

use crate::features::snip::record::clock;
use crate::features::snip::record::export_menu::{self, Item, Place};
use crate::features::snip::record::trim::{Handle, NUDGE, NUDGE_COARSE, TrimRange};
use crate::features::snip::screens::export_menu as menu;
use crate::shared::kit::recording::{self as parts, TrimTarget, TrimTimeline};
use crate::shared::kit::scale::len;
use crate::shared::kit::{dir, popover};
use crate::t;

pub const WIDTH: f32 = 860.0;
pub const VIDEO_HEIGHT: f32 = 624.0;
pub const AUDIO_HEIGHT: f32 = 434.0;
pub const RADIUS: f32 = crate::shared::kit::tokens::settings::PREVIEW_MAX_RADIUS;
/// Number of bars in the audio trim player's full-width waveform.
pub const WAVE_BARS: usize = 110;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrimKey {
    Space,
    Esc,
    Left { coarse: bool },
    Right { coarse: bool },
    Tab,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Msg {
    TogglePlay,
    DragStart(TrimTarget, f32),
    DragMove(f32),
    DragEnd,
    FocusHandle(Handle),
    Cancel,
    /// The header's empty space was pressed: the window moves (the App starts the drag).
    Drag,
    SaveCopy,
    SaveTrimmed,
    /// Save trimmed with a frame-exact re-encode (slower): the export menu's "Exact cut".
    SaveExact,
    /// The export menu opens (or closes) from the Save area.
    OpenMenu,
    CloseMenu,
    /// A row of the export menu (R-18).
    Export(Item),
    StopSaving,
    /// The discard question's answers (Esc with the range changed).
    Discard,
    KeepEditing,
    Key(TrimKey),
}

/// Side effect returned by `TrimPlayer::update` so the App can drive playback,
/// seeking, closing, or the background re-encoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    TogglePlay,
    Seek(Duration),
    Cancel,
    SaveCopy,
    SaveTrimmed,
    SaveExact,
    /// Write the kept range the way the menu row says (not Save / Exact cut: those have their own).
    Export(Item),
    StopSaving,
}

#[derive(Debug, Clone)]
pub struct TrimPlayer {
    pub audio_only: bool,
    pub range: TrimRange,
    pub resolution: Option<(u32, u32)>,
    pub frame: Option<image::Handle>,
    pub wave: Vec<f32>,
    pub playing: bool,
    pub focused: Handle,
    pub dragging: Option<TrimTarget>,
    /// `Some(0.0..=1.0)` while re-encoding (handles and play locked).
    pub saving: Option<f32>,
    /// Esc after the range changed asked "Discard the trim?"; only Cancel / x close it unasked.
    pub asking: bool,
    /// The export menu is open.
    pub menu: bool,
    /// What is being saved is an export of the menu (its words say "Saving…", not "the trimmed
    /// recording").
    pub exporting: bool,
    /// The recording's length is known. Unknown (a file whose header does not say it and the
    /// probe has not answered): the handles stay put and nothing is cut, the whole file is
    /// kept; the length reaches an open player when it is read (`set_length`).
    pub known: bool,
}

impl TrimPlayer {
    pub fn new(audio_only: bool, duration: Duration) -> Self {
        Self {
            audio_only,
            range: TrimRange::full(duration),
            resolution: None,
            frame: None,
            wave: Vec::new(),
            playing: false,
            focused: Handle::Start,
            dragging: None,
            saving: None,
            asking: false,
            menu: false,
            exporting: false,
            known: true,
        }
    }

    /// A player for a recording of unknown length: the whole file, handles locked.
    pub fn unknown(audio_only: bool) -> Self {
        Self {
            known: false,
            ..Self::new(audio_only, crate::features::snip::record::length::OPEN_END)
        }
    }

    /// The length was read: the handles work from now on (the range was the whole file).
    pub fn set_length(&mut self, duration: Duration) {
        // (a zero length is no length: the handles stay locked)
        if !self.known && !duration.is_zero() {
            self.known = true;
            self.range = TrimRange::full(duration);
        }
    }

    /// The trim handles are not where they started (what Esc would lose).
    pub fn changed(&self) -> bool {
        self.range.start > Duration::ZERO || self.range.end < self.range.duration
    }

    pub fn size(&self) -> Size {
        let (w, h) = match self.audio_only {
            true => (WIDTH, AUDIO_HEIGHT),
            false => (WIDTH, VIDEO_HEIGHT),
        };
        crate::shared::widget::scale::sized(|| Size::new(len(w), len(h)))
    }

    pub fn is_saving(&self) -> bool {
        self.saving.is_some()
    }

    fn subtitle(&self) -> String {
        let dur = match self.known {
            true => clock::short(self.range.duration),
            false => t!(trim_len_unknown).to_string(),
        };
        let kind = if self.audio_only {
            t!(trim_audio_kind)
        } else {
            t!(trim_video_kind)
        };
        crate::features::snip::record::trim::subtitle(
            kind,
            &dur,
            (!self.audio_only).then_some(self.resolution).flatten(),
        )
    }

    pub fn update(&mut self, msg: Msg) -> Action {
        let locked = self.is_saving();
        match msg {
            // Esc never closes the player (it would lose the trim): saving stops, a changed
            // range asks first, an unchanged one does nothing; Cancel / x close it
            Msg::Key(TrimKey::Esc) if locked => Action::StopSaving,
            // an open menu closes first
            Msg::Key(TrimKey::Esc) if self.menu => {
                self.menu = false;
                Action::None
            }
            Msg::Key(TrimKey::Esc) => {
                self.asking = self.changed() && !self.asking;
                Action::None
            }
            Msg::Discard => Action::Cancel,
            Msg::KeepEditing => {
                self.asking = false;
                Action::None
            }
            Msg::Cancel => {
                if locked {
                    Action::StopSaving
                } else {
                    Action::Cancel
                }
            }
            Msg::Drag => Action::None,
            Msg::StopSaving => Action::StopSaving,
            _ if locked => Action::None,
            Msg::OpenMenu => {
                self.menu = !self.menu && !self.audio_only;
                Action::None
            }
            Msg::CloseMenu => {
                self.menu = false;
                Action::None
            }
            // (the row is off with nothing trimmed; a stray one does nothing)
            Msg::Export(Item::Mp4) if self.range.is_full() => Action::None,
            Msg::Export(Item::Exact) => self.update(Msg::SaveExact),
            Msg::Export(item) => {
                self.menu = false;
                if item == Item::Gif && export_menu::gif_too_long(self.range.keeping()) {
                    return Action::None;
                }
                self.playing = false;
                self.dragging = None;
                self.saving = Some(0.0);
                self.exporting = true;
                Action::Export(item)
            }
            // (an unknown length has no timeline to move on: the whole file is kept)
            Msg::DragStart(..) | Msg::Key(TrimKey::Left { .. } | TrimKey::Right { .. })
                if !self.known =>
            {
                Action::None
            }
            Msg::TogglePlay | Msg::Key(TrimKey::Space) => {
                if self.range.playhead >= self.range.end || self.range.playhead < self.range.start {
                    self.range.playhead = self.range.start;
                }
                Action::TogglePlay
            }
            Msg::FocusHandle(h) => {
                self.focused = h;
                Action::None
            }
            Msg::Key(TrimKey::Tab) => {
                self.focused = match self.focused {
                    Handle::Start => Handle::End,
                    Handle::End => Handle::Start,
                };
                Action::None
            }
            Msg::Key(TrimKey::Left { coarse }) => {
                let step = if coarse { NUDGE_COARSE } else { NUDGE };
                self.range.nudge(self.focused, false, dir::rtl(), step);
                Action::Seek(self.range.playhead)
            }
            Msg::Key(TrimKey::Right { coarse }) => {
                let step = if coarse { NUDGE_COARSE } else { NUDGE };
                self.range.nudge(self.focused, true, dir::rtl(), step);
                Action::Seek(self.range.playhead)
            }
            Msg::DragStart(target, vf) => {
                self.dragging = Some(target);
                match target {
                    TrimTarget::Start => self.focused = Handle::Start,
                    TrimTarget::End => self.focused = Handle::End,
                    TrimTarget::Playhead => {}
                }
                self.apply_drag(target, vf)
            }
            Msg::DragMove(vf) => {
                if let Some(target) = self.dragging {
                    self.apply_drag(target, vf)
                } else {
                    Action::None
                }
            }
            Msg::DragEnd => {
                self.dragging = None;
                Action::None
            }
            Msg::SaveCopy => {
                self.playing = false;
                self.menu = false;
                self.exporting = false;
                self.dragging = None;
                self.saving = Some(0.0);
                Action::SaveCopy
            }
            // nothing trimmed (both handles at the ends): nothing to save, no processing
            Msg::SaveTrimmed | Msg::SaveExact if self.range.is_full() => Action::None,
            Msg::SaveTrimmed => {
                self.playing = false;
                self.menu = false;
                self.exporting = false;
                self.dragging = None;
                self.saving = Some(0.0);
                Action::SaveTrimmed
            }
            Msg::SaveExact => {
                self.playing = false;
                self.menu = false;
                self.exporting = false;
                self.dragging = None;
                self.saving = Some(0.0);
                Action::SaveExact
            }
        }
    }

    fn apply_drag(&mut self, target: TrimTarget, visual_frac: f32) -> Action {
        let t = self.range.time_at(visual_frac, dir::rtl());
        match target {
            TrimTarget::Start => {
                self.range.set_start(t);
                Action::Seek(self.range.start)
            }
            TrimTarget::End => {
                self.range.set_end(t);
                Action::Seek(self.range.playhead)
            }
            TrimTarget::Playhead => {
                self.range.set_playhead(t);
                Action::Seek(self.range.playhead)
            }
        }
    }

    pub fn view(&self, corners: f32) -> Element<'_, Msg> {
        let locked = self.is_saving();
        let header = parts::trim_header(
            t!(trim_eyebrow),
            if self.audio_only {
                t!(trim_audio_title)
            } else {
                t!(trim_video_title)
            },
            self.subtitle(),
            Msg::Cancel,
            Msg::Drag,
        );

        let bubble = self.dragging.map(|target| {
            let t = match target {
                TrimTarget::Start => self.range.start,
                TrimTarget::End => self.range.end,
                TrimTarget::Playhead => self.range.playhead,
            };
            clock::short(t)
        });

        let timeline_spec = TrimTimeline {
            wave: self.audio_only.then_some(self.wave.as_slice()),
            start_frac: self.range.frac(self.range.start),
            end_frac: self.range.frac(self.range.end),
            playhead_frac: self.range.frac(self.range.playhead),
            focused_start: self.focused == Handle::Start,
            dragging: self.dragging,
            bubble,
            locked,
            on_press: Msg::DragStart,
            on_move: Msg::DragMove,
            on_release: Msg::DragEnd,
        };

        let play_btn = parts::trim_play_button(self.playing, locked, Msg::TogglePlay);
        let time_el = parts::trim_time_readout(
            clock::short(self.range.playhead),
            clock::short(self.range.duration),
        );

        let (media, controls) = if self.audio_only {
            (
                parts::trim_timeline(timeline_spec),
                parts::trim_controls_row(play_btn, time_el, None),
            )
        } else {
            (
                parts::trim_video_stage(self.frame.as_ref(), self.playing, locked, Msg::TogglePlay),
                parts::trim_controls_row(
                    play_btn,
                    time_el,
                    Some(parts::trim_timeline(timeline_spec)),
                ),
            )
        };

        let info = parts::trim_info_row(
            t!(trim_start),
            clock::short(self.range.start),
            t!(trim_end),
            clock::short(self.range.end),
            locked,
            t!(trim_keeping),
            clock::short(self.range.keeping()),
            t!(trim_of),
            clock::short(self.range.duration),
            Msg::FocusHandle(Handle::Start),
            Msg::FocusHandle(Handle::End),
        );

        let actions = match (self.saving, self.asking) {
            (Some(progress), _) => parts::trim_saving_row(
                match self.exporting {
                    true => t!(export_saving),
                    false => t!(trim_saving),
                },
                progress,
                t!(trim_stop),
                Msg::StopSaving,
            ),
            (None, true) => parts::trim_actions(
                t!(win_keep_editing),
                None,
                t!(win_discard),
                Some(t!(trim_discard_ask)),
                Msg::KeepEditing,
                Some(Msg::Discard),
                None,
            ),
            (None, false) => parts::trim_actions(
                t!(rec_cancel),
                Some((t!(trim_save_copy), Msg::SaveCopy)),
                t!(trim_save),
                None,
                Msg::Cancel,
                // stays off until a handle has moved
                (!self.range.is_full()).then_some(Msg::SaveTrimmed),
                (!self.audio_only).then_some(Msg::OpenMenu),
            ),
        };

        let panel = parts::trim_panel(corners, header, media, controls, info, actions);
        match self.menu {
            false => panel,
            true => {
                let rows = export_menu::rows(
                    Place::Trim {
                        moved: !self.range.is_full(),
                    },
                    self.audio_only,
                    self.range.keeping(),
                    false,
                );
                let menu = menu::view(&rows, self.range.keeping(), false, Msg::Export);
                // opens upward from the Save area: above the action row, at the end edge
                popover::over_bare(
                    panel,
                    menu,
                    popover::Corner::BottomEnd,
                    iced::Padding {
                        top: 0.0,
                        right: len(24.0),
                        bottom: len(22.0 + 40.0 + 8.0),
                        left: len(24.0),
                    },
                    Msg::CloseMenu,
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// M3 (round 3): a length of zero never unlocks the handles.
    #[test]
    fn m3_a_zero_length_keeps_the_handles_locked() {
        let mut tp = TrimPlayer::unknown(false);
        tp.set_length(Duration::ZERO);
        assert!(!tp.known);
        tp.set_length(Duration::from_secs(9));
        assert!(tp.known && tp.range.duration == Duration::from_secs(9));
    }

    use super::*;
    use crate::shared::kit::testing::{arabic, golden, shot};

    fn sample_wave() -> Vec<f32> {
        (0..WAVE_BARS)
            .map(|i| {
                let f = i as f32;
                let h = 0.14
                    + 0.70 * (f * 0.37).sin().abs() * (f * 0.11 + 1.0).sin().abs()
                    + 0.12 * (f * 1.7).sin().abs();
                h.clamp(0.08, 1.0)
            })
            .collect()
    }

    fn video_ready() -> TrimPlayer {
        let mut p = TrimPlayer::new(false, Duration::from_secs(80));
        p.resolution = Some((1920, 1080));
        p.range.set_start(Duration::from_secs(8));
        p.range.set_end(Duration::from_secs(62));
        p.range.set_playhead(Duration::from_secs(20));
        p
    }

    fn video_trimming() -> TrimPlayer {
        let mut p = video_ready();
        p.range.set_start(Duration::from_secs(14));
        p.dragging = Some(TrimTarget::Start);
        p
    }

    fn audio_ready() -> TrimPlayer {
        let mut p = TrimPlayer::new(true, Duration::from_secs(80));
        p.wave = sample_wave();
        p.range.set_start(Duration::from_secs(8));
        p.range.set_end(Duration::from_secs(62));
        p.range.set_playhead(Duration::from_secs(20));
        p
    }

    fn video_saving() -> TrimPlayer {
        let mut p = video_ready();
        p.range.set_playhead(p.range.start);
        p.saving = Some(0.62);
        p
    }

    /// U-06 item 6: Esc never closes the player. Unchanged range: nothing. Changed range: it
    /// asks "Discard the trim?"; Keep editing (or Esc again) goes on, Discard closes. Only
    /// Cancel / x close it unasked.
    #[test]
    fn u06_6_esc_asks_when_the_range_changed_and_never_closes() {
        let esc = Msg::Key(TrimKey::Esc);
        let mut p = TrimPlayer::new(false, Duration::from_secs(60));
        assert!(!p.changed());
        assert_eq!(p.update(esc), Action::None);
        assert!(!p.asking, "nothing to lose: no question");
        p.range.set_start(Duration::from_secs(5));
        assert!(p.changed());
        assert_eq!(p.update(esc), Action::None);
        assert!(p.asking, "the question shows");
        assert_eq!(p.update(esc), Action::None);
        assert!(!p.asking, "Esc again keeps editing");
        let _ = p.update(esc);
        assert_eq!(p.update(Msg::KeepEditing), Action::None);
        assert!(!p.asking);
        let _ = p.update(esc);
        assert_eq!(p.update(Msg::Discard), Action::Cancel);
        assert_eq!(
            p.update(Msg::Cancel),
            Action::Cancel,
            "x / Cancel close at once"
        );
    }

    /// R-18: the Save area opens the one menu (video only); Esc closes the menu before it asks
    /// anything; a row closes it and starts its save: MP4 is an export of the range (stays open), Exact cut is R-16's,
    /// the rest are exports with the progress row ("Saving…") and Stop.
    #[test]
    fn r18_the_menu_opens_from_the_save_area_and_its_rows_start_their_saves() {
        let mut p = video_ready();
        assert_eq!(p.update(Msg::OpenMenu), Action::None);
        assert!(p.menu);
        assert_eq!(p.update(Msg::Key(TrimKey::Esc)), Action::None);
        assert!(
            !p.menu && !p.asking,
            "Esc closes the menu first, asks nothing"
        );
        let _ = p.update(Msg::OpenMenu);
        assert_eq!(p.update(Msg::Export(Item::Mp4)), Action::Export(Item::Mp4));
        assert!(
            !p.menu && p.is_saving() && p.exporting,
            "Save as MP4 is an export: the view stays open"
        );
        let mut p = video_ready();
        assert_eq!(p.update(Msg::Export(Item::Exact)), Action::SaveExact);
        for item in [Item::NoSound, Item::Gif, Item::SoundOnly] {
            let mut p = video_ready();
            let _ = p.update(Msg::OpenMenu);
            assert_eq!(p.update(Msg::Export(item)), Action::Export(item));
            assert!(!p.menu && p.is_saving() && p.exporting, "{item:?}");
            assert_eq!(p.update(Msg::Key(TrimKey::Esc)), Action::StopSaving);
        }
        let mut a = audio_ready();
        assert_eq!(a.update(Msg::OpenMenu), Action::None);
        assert!(!a.menu, "audio keeps its own Save");
    }

    /// R-18: the exports also work with nothing trimmed (the whole recording); a GIF of more
    /// than a minute of it does nothing.
    #[test]
    fn r18_exports_of_the_whole_recording_and_the_gif_bound() {
        let mut whole = TrimPlayer::new(false, Duration::from_secs(60));
        assert_eq!(
            whole.update(Msg::Export(Item::NoSound)),
            Action::Export(Item::NoSound)
        );
        let mut whole = TrimPlayer::new(false, Duration::from_secs(60));
        assert_eq!(
            whole.update(Msg::Export(Item::Gif)),
            Action::Export(Item::Gif)
        );
        let mut long = TrimPlayer::new(false, Duration::from_secs(61));
        assert_eq!(long.update(Msg::Export(Item::Gif)), Action::None);
        assert!(!long.is_saving());
        long.range.set_end(Duration::from_secs(60));
        assert_eq!(
            long.update(Msg::Export(Item::Gif)),
            Action::Export(Item::Gif)
        );
    }

    /// R-18: the chevron beside Save opens the menu; open, the rows are the video's for this
    /// state (Exact cut once a handle moved); the audio player has no chevron.
    #[test]
    fn r18_the_trim_view_menu_rows_are_reachable() {
        let clicks = |p: &TrimPlayer| {
            let size = p.size();
            let mut all = Vec::new();
            for x in (0..size.width as u32).step_by(8) {
                for y in (0..size.height as u32).step_by(8) {
                    all.extend(shot::click(
                        p.view(RADIUS),
                        size,
                        iced::Point::new(x as f32, y as f32),
                    ));
                }
            }
            all
        };
        let mut p = video_ready();
        assert!(clicks(&p).contains(&Msg::OpenMenu));
        assert!(!clicks(&audio_ready()).contains(&Msg::OpenMenu));
        p.menu = true;
        let open = clicks(&p);
        for item in [
            Item::Mp4,
            Item::NoSound,
            Item::Gif,
            Item::SoundOnly,
            Item::Exact,
        ] {
            assert!(open.contains(&Msg::Export(item)), "{item:?}: {open:?}");
        }
        let mut still = TrimPlayer::new(false, Duration::from_secs(40));
        still.menu = true;
        let open = clicks(&still);
        assert!(!open.contains(&Msg::Export(Item::Exact)), "no handle moved");
        assert!(!open.contains(&Msg::Export(Item::Mp4)), "Save stays off");
        assert!(open.contains(&Msg::Export(Item::Gif)));
    }

    /// A2: the header's empty space is the window's grip (Drag), the close button still closes.
    #[test]
    fn a2_the_header_is_a_grip_and_close_still_works() {
        let p = video_ready();
        let size = p.size();
        let mut all = Vec::new();
        for x in (0..size.width as u32).step_by(6) {
            for y in (0..60u32).step_by(6) {
                all.extend(shot::click(
                    p.view(RADIUS),
                    size,
                    iced::Point::new(x as f32, y as f32),
                ));
            }
        }
        assert!(all.contains(&Msg::Drag), "{all:?}");
        assert!(all.contains(&Msg::Cancel), "{all:?}");
        let mid = shot::click(
            p.view(RADIUS),
            size,
            iced::Point::new(size.width / 2.0, 40.0),
        );
        assert_eq!(mid, [Msg::Drag], "empty header space");
    }

    #[test]
    fn c03_keyboard_controls_play_pause_cancel_and_nudge() {
        let mut p = video_ready();
        assert_eq!(p.update(Msg::Key(TrimKey::Space)), Action::TogglePlay);
        assert_eq!(p.update(Msg::Cancel), Action::Cancel);

        // Focus starts on Start; Right nudges +1s in LTR
        let start_before = p.range.start;
        assert!(matches!(
            p.update(Msg::Key(TrimKey::Right { coarse: false })),
            Action::Seek(_)
        ));
        assert_eq!(p.range.start, start_before + Duration::from_secs(1));

        // Tab switches to End; Left nudges -1s in LTR
        assert_eq!(p.update(Msg::Key(TrimKey::Tab)), Action::None);
        assert_eq!(p.focused, Handle::End);
        let end_before = p.range.end;
        assert!(matches!(
            p.update(Msg::Key(TrimKey::Left { coarse: false })),
            Action::Seek(_)
        ));
        assert_eq!(p.range.end, end_before - Duration::from_secs(1));

        // While saving, Space and Arrows are locked, Esc stops saving
        // nothing trimmed (R-16): Save does nothing until a handle has moved
        let mut whole = video_saving();
        whole.saving = None;
        whole.range = TrimRange::full(Duration::from_secs(60));
        assert_eq!(whole.update(Msg::SaveTrimmed), Action::None);
        assert_eq!(whole.update(Msg::SaveExact), Action::None);
        assert!(!whole.is_saving());
        assert_eq!(
            whole.update(Msg::SaveCopy),
            Action::SaveCopy,
            "a copy of it all is allowed"
        );
        assert_eq!(p.update(Msg::SaveTrimmed), Action::SaveTrimmed);
        assert!(p.is_saving());
        assert_eq!(p.update(Msg::Key(TrimKey::Space)), Action::None);
        assert_eq!(
            p.update(Msg::Key(TrimKey::Left { coarse: false })),
            Action::None
        );
        assert_eq!(p.update(Msg::Key(TrimKey::Esc)), Action::StopSaving);
    }

    #[test]
    fn c03_arabic_mirrors_arrow_nudge() {
        let _ar = arabic();
        let mut p = video_ready();
        let start_before = p.range.start;
        // In RTL, Right moves visually right = earlier in time (-1s)
        let _ = p.update(Msg::Key(TrimKey::Right { coarse: false }));
        assert_eq!(p.range.start, start_before - Duration::from_secs(1));
        // Left moves visually left = later in time (+1s)
        let _ = p.update(Msg::Key(TrimKey::Left { coarse: false }));
        assert_eq!(p.range.start, start_before);
    }

    #[test]
    fn c03_trim_player_matches_its_golden_images() {
        golden::each_theme(|theme, failed| {
            for rtl in [false, true] {
                let _ar = rtl.then(arabic);
                let cases = [
                    ("video", video_ready()),
                    ("trimming", video_trimming()),
                    ("audio", audio_ready()),
                    ("saving", video_saving()),
                ];
                let ar = if rtl { "-ar" } else { "" };
                for (name, p) in cases {
                    let file = format!("trim-player-{name}{ar}-{}", theme.id);
                    failed.extend(golden::check("screens", &file, p.size(), &[1.0], || {
                        p.view(RADIUS)
                    }));
                }
            }
        });
    }

    /// U-06 (owner, d07-b-trim): the Start / End chips' words sit on the chip's middle line and
    /// the "Keeping" readout shares that line, as the sheet draws them.
    #[test]
    fn u06_start_end_and_keeping_share_one_centred_line() {
        let p = video_ready();
        let texts = shot::texts_at(p.view(8.0).map(|_| ()), p.size());
        let cy = |want: &str| {
            let r = texts
                .iter()
                .find(|(_, t)| t == want)
                .unwrap_or_else(|| panic!("{want}: {texts:?}"))
                .0;
            r.y + r.height / 2.0
        };
        let (start, end) = (cy(t!(trim_start)), cy(t!(trim_end)));
        assert!((start - end).abs() < 1.0, "{start} vs {end}");
        let keep = cy(t!(trim_keeping));
        assert!(
            (start - keep).abs() < 2.0,
            "chips {start} vs keeping {keep}"
        );
        // and the words inside a chip share its line (label and time)
        let time = cy(&clock::short(p.range.end));
        assert!(
            (end - time).abs() < 1.5,
            "End label {end} vs its time {time}"
        );
    }
}
