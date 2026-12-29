//! Recording (R-02, R-04), the App's part: the bar's and the thumbnail's messages go to the state
//! machine (`record::state`), its effects to the real recorder (`record::real`; the fake one in
//! tests that only drive the bar), and what
//! it says to the windows. Where the controls live (the bar's window, or the tray where the whole
//! screen is recorded and our window cannot be kept out of it) is `record::placement`'s rule.
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use iced::{Point, Rectangle, Size, Task};

use super::tools;
use crate::app::App;
use crate::app::background::background;
use crate::app::message::Message;
use crate::app::screens::toast::Tone;
use crate::features::snip::record::clock::{self, Clock};
use crate::features::snip::record::export_menu::{self, Item};
use crate::features::snip::record::fake::Fake;
use crate::features::snip::record::files;
use crate::features::snip::record::length;
use crate::features::snip::record::placement::{self, Ctx, Row, Surface, Target};
use crate::features::snip::record::real::{Failure, Flushed, Real, Request};
use crate::features::snip::record::repair;
use crate::features::snip::record::state::{Effect, Event, Fault, State};
use crate::features::snip::record::trim;
use crate::features::snip::record::zones::{Zone, Zones};
use crate::features::snip::screens::area_border;
use crate::features::snip::screens::record_bar::{self, Bar, Menu, Phase};
use crate::features::snip::screens::record_result::{self as thumb, Thumb};
use crate::features::snip::screens::trim_player::{self, TrimPlayer};
use crate::shared::platform::audio::player::{Open, Player, VideoPlayer, WAVE_BARS};
use crate::shared::platform::encode::Cut;
use crate::shared::platform::{self, CAN_KEEP_WINDOWS_OUT_OF_CAPTURE};
use crate::shared::widget::dismiss::{Countdown, Hold};
use crate::shared::widget::{Dismiss, screen};
use crate::t;

/// The recording the App holds (`App::rec`): its state, clock and what shows it.
pub(crate) struct Recording {
    pub(crate) state: State,
    clock: Clock,
    fake: Fake,
    /// The real recorder (none: the fake one answers, as in the tests of the bar).
    real: Option<Real>,
    /// The area being recorded (physical desktop px), video.
    region: Option<(i32, i32, u32, u32)>,
    /// When the countdown last ticked.
    count_at: Instant,
    /// Time zero of `clock` and the beat.
    t0: Instant,
    last_beat: Instant,
    /// What the bar shows (the window gets a copy at every change).
    bar: Bar,
    target: Target,
    surface: Surface,
    pub(crate) screen: Rectangle,
    pub(crate) place: platform::monitor::Place,
    /// The finished file, until it is saved or deleted.
    file: Option<PathBuf>,
    /// The file is in use (copied to the clipboard, opened elsewhere): it stays where it is.
    in_use: bool,
    /// The tray's last label (the tray is told only when it changes).
    tray: Option<String>,
    /// The last screen was an error card (a toast for it comes once, on entering it).
    err_seen: bool,
    /// The ids of the microphones the bar lists (same order as `bar.mics`).
    mic_ids: Vec<String>,
    /// The recorder's worker is closing the file: its answer comes here.
    flushing: Option<Receiver<Flushed>>,
    /// The input raised a write failure: the end says so instead of a silent success.
    write_failed: bool,
    /// The thumbnail offers a recording an earlier run left: it is never deleted, only kept.
    offered: bool,
    /// More set-aside recordings wait for their offer: the next shows when this card is answered.
    offer_more: Option<(PathBuf, Option<PathBuf>, bool)>, // (the temp folder, Recent's, Recent on)
    /// A recording whose thumbnail slid away with Recent off: still on disk until the
    /// "Recording discarded . Undo" pill `.0` is over (`Message::RecDiscardGone`).
    discard: Option<(u32, PathBuf, bool)>, // (pill number, file, audio only)
    discards: u32,
    /// The unsaved recordings the History page's Clear moved aside, until its Undo pill `.0` is
    /// over (it shares the discard pill's count and end).
    cleared: Option<(u32, crate::shared::history::Aside)>,
    /// That pill's count: its number and the time left (`App::lapse`).
    discard_count: Option<(u32, Countdown)>,
    /// What is hidden in the recording (R-06), shared with the recorder.
    pub(crate) zones: Zones,
    /// The user dismissed the silent-microphone notice for the current mic/recording.
    mic_silent_dismissed: bool,
    /// Folder label when the recording was auto-saved on Stop (e.g. Videos/OpenCircle).
    saved_label: Option<String>,
    /// First captured video frame (w, h, rgba) for the video result poster.
    poster: Option<(u32, u32, Vec<u8>)>,
    /// Real waveform bars captured from the recording's audio (or decoded from an offered file).
    wave: Vec<f32>,
    /// The file whose waveform was asked for off the UI thread (once per file).
    wave_for: Option<PathBuf>,
    /// The folder pill's file: its "Show in folder" action opens the folder with it selected.
    saved_show: Option<PathBuf>,
    /// In-process audio player for the audio result chip (U-04 item 3).
    player: Option<Player>,
    /// The next audio start counts 3, 2, 1 (the capture widget's Audio).
    count_audio: bool,
    /// The picked area (logical desktop px) the bar docks next to; none = top centre.
    pub(crate) area: Option<Rectangle>,
    /// Windows here can be cut to a ring (R-19; asked at start, tests set it).
    border_cut: bool,
    /// Where the pick put this recording (its screen and area), for `record_start_on`: set by
    /// `record_picked`, cleared by every start that has no pick (audio, a whole-screen key).
    pick: Option<(platform::monitor::Place, Option<Rectangle>)>,
    /// The screen of whatever started a recording that has no pick (the capture widget's
    /// Record): its widgets open there; none = the screen under the pointer.
    pub(crate) start_on: Option<platform::monitor::Place>,
    /// Hide an area chosen WHILE recording: it paused the recording for the pick; `Some(false)`
    /// until the pick's overlay is up, `Some(true)` once it is (it ends the pause when it goes).
    hide_resume: Option<bool>,
    /// The encoder's last reading of the recorded time (`recorded`).
    kept: Option<Duration>,
    /// In-process playback and background re-encode for the simple trim player (C-03).
    trim_video: Option<VideoPlayer>,
    trim_audio: Option<Player>,
    trim_wave: Option<Receiver<Vec<f32>>>,
    /// Reads the first frame of a just-trimmed video, for the result widget's new poster.
    poster_probe: Option<Receiver<PosterRead>>,
    /// A save that copies the file across drives, on a worker (`move_away`): the card says
    /// "Saving…" and nothing may move, delete or close the file until it answers.
    moving: Option<Moving>,
    /// Reads the length of the offered file whose header did not give it (`length_probe_of`).
    length_probe: Option<(PathBuf, Receiver<Option<Duration>>)>,
    trim_job: Option<TrimJob>,
}

/// What a background save writes: a cut of the recording (Save, Save as copy, Exact cut) or one
/// of the export menu's other rows (R-18).
#[derive(Debug, Clone, Copy)]
enum Write {
    Cut(Cut),
    Export(Item),
}

impl From<Cut> for Write {
    fn from(cut: Cut) -> Self {
        Write::Cut(cut)
    }
}

/// A save into the save folder that runs (an export, or the trim view's "Save as copy"): the
/// folder it writes into (named in the "Saved" words), whether the result widget started it
/// (else the trim player did), and whether it is a copy (the player closes after it; an export
/// leaves it open).
struct ExportInfo {
    folder: String,
    widget: bool,
    copy: bool,
}

struct TrimJob {
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    progress: Receiver<f32>,
    done: Receiver<Result<PathBuf, String>>,
    replace_original: bool,
    kept_duration: Duration,
    export: Option<ExportInfo>,
}

impl Default for Recording {
    fn default() -> Self {
        Recording {
            state: State::Idle,
            clock: Clock::default(),
            fake: Fake::default(),
            real: None,
            region: None,
            count_at: Instant::now(),
            t0: Instant::now(),
            last_beat: Instant::now(),
            bar: Bar::new(false),
            target: Target::WholeScreen,
            surface: Surface::Bar,
            screen: Rectangle::new(Point::ORIGIN, Size::new(1920.0, 1080.0)),
            place: platform::monitor::Place::default(),
            file: None,
            in_use: false,
            tray: None,
            err_seen: false,
            mic_ids: Vec::new(),
            flushing: None,
            write_failed: false,
            offered: false,
            offer_more: None,
            discard: None,
            discards: 0,
            cleared: None,
            discard_count: None,
            zones: Zones::default(),
            mic_silent_dismissed: false,
            saved_label: None,
            poster: None,
            wave: Vec::new(),
            wave_for: None,
            saved_show: None,
            player: None,
            count_audio: false,
            area: None,
            border_cut: false,
            pick: None,
            start_on: None,
            hide_resume: None,
            kept: None,
            trim_video: None,
            trim_audio: None,
            trim_wave: None,
            poster_probe: None,
            length_probe: None,
            moving: None,
            trim_job: None,
        }
    }
}

/// What the thumbnail's actions do (all routed to `App::record_action`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Play,
    Copy,
    Save,
    ShowInFolder,
    Delete,
    OpenWith,
}

/// What a press-and-drag on the thumbnail does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragOut {
    /// This platform cannot drag a file out.
    Unsupported,
    /// It can, but there is no file yet.
    WaitsForFile,
    Go,
}

/// The smallest picked area (physical px, a side) that is recorded: under it a pick is a slip of
/// the hand, and the encoder would be given a picture of nothing.
const MIN_PICK: u32 = 16;

/// `area` is not wholly on the screen `monitor` (image px): the recording takes its part there.
fn crosses(area: Rectangle, monitor: Rectangle) -> bool {
    area.intersection(&monitor)
        .is_none_or(|part| part.width * part.height < area.width * area.height - 0.5)
}

/// The first frame of `file` for the result widget's poster, read on a worker thread: only a
/// picture scaled to about the poster's size (no sound is decoded, no output device opened).
fn poster_of(file: PathBuf) -> Receiver<PosterRead> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("poster".into())
        .spawn(move || {
            let _ = tx.send(platform::audio::player::first_frame(&file, POSTER_READ_W));
        });
    if let Err(e) = spawned {
        crate::log!("[opencircle] cannot start the poster thread: {e}");
    }
    rx
}

/// The length of `file`, read from its streams on a worker thread (`platform::encode::length_of`).
fn length_probe_of(file: PathBuf) -> Receiver<Option<Duration>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("length".into())
        .spawn(move || {
            let _ = tx.send(platform::encode::length_of(&file));
        });
    if let Err(e) = spawned {
        crate::log!("[opencircle] cannot start the length thread: {e}");
    }
    rx
}

/// A poster's first frame: width, height, RGBA (or why none).
type PosterRead = Result<(u32, u32, Vec<u8>), String>;

/// How wide the poster's picture is read (px): the poster box (760) cover-cropped from it.
const POSTER_READ_W: u32 = 960;

/// Whether the zones' outlines are on screen: never where windows cannot be placed and closed at
/// will (native Wayland); while recording only where the OS keeps our windows out of the capture.
fn shows_outlines(phase: Option<Phase>, keeps_out: bool, can_place: bool) -> bool {
    can_place
        && match phase {
            Some(Phase::Ready | Phase::Paused) => true,
            Some(Phase::Recording) => keeps_out,
            _ => false,
        }
}

/// Where the zones are on screen: physical px, at the scale of the monitor holding each
/// (`screen::holding_place`; scale 1 with no monitor known).
fn zone_areas(
    zones: &[Zone],
    places: &[platform::monitor::Place],
) -> Vec<platform::monitor::Place> {
    zones
        .iter()
        .map(|z| {
            let (x, y, w, h) = z.rect();
            let scale = screen::holding_place(
                places,
                Point::new(x as f32, y as f32),
                Size::new(w as f32, h as f32),
                1.0, // (physical px: scale 1 reads them as they are)
            )
            .map_or(1.0, |p| p.scale);
            platform::monitor::Place {
                origin: (x, y),
                px: (w, h),
                scale,
            }
        })
        .collect()
}

fn drag_out(supported: bool, has_file: bool) -> DragOut {
    match (supported, has_file) {
        (false, _) => DragOut::Unsupported,
        (true, false) => DragOut::WaitsForFile,
        (true, true) => DragOut::Go,
    }
}

/// Short human label for a save directory (e.g. Videos/OpenCircle or Music/OpenCircle).
fn folder_short_label(dir: &Path) -> String {
    let tail = dir.file_name().map(|n| n.to_string_lossy());
    let parent = dir
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy());
    match (parent, tail) {
        (Some(p), Some(t)) => format!("{p}/{t}"),
        (None, Some(t)) => t.into_owned(),
        _ => dir.display().to_string(),
    }
}

impl Recording {
    /// The video's pick was made on the pick screen (an area picked, 3-2-1 running): Esc goes
    /// back to it.
    pub(crate) fn picked_video(&self) -> bool {
        !self.bar.audio_only && self.pick.is_some()
    }

    /// The time recorded so far, as the bar shows it and the result keeps it: the encoder's own
    /// clock (the one that stamps every frame, so it is the file's length, pauses not counted)
    /// while a session runs, remembered once it is over; else the machine's clock (`now`: since
    /// `t0`; a fake recording, an offered file).
    pub(crate) fn recorded(&mut self, now: Duration) -> Duration {
        if let Some(real) = self.real.as_ref().and_then(Real::elapsed) {
            self.kept = Some(real);
        }
        match (self.state, self.kept) {
            (State::Recording { .. } | State::Paused { .. } | State::Stopping { .. }, Some(k))
            | (State::Result { .. }, Some(k)) => k,
            _ => self.clock.elapsed(now),
        }
    }
}

impl App {
    /// The screen of a recording that has no pick (audio, a whole-screen key): where it was
    /// started from (`start_on`), else the one under the pointer, else the first. Its widgets
    /// (bar, result, trim player) open on it whole: never across two screens.
    fn record_place(&mut self) -> platform::monitor::Place {
        screen::active_of(
            &platform::monitor::places(),
            self.rec.start_on.take(),
            platform::capture::pointer(),
        )
        .unwrap_or_default()
    }

    /// Starts a recording of `target` (audio only: no pick): the machine's start event and the
    /// bar in its Ready phase (a video's Record starts its 3, 2, 1 through `record_go`).
    /// Its callers are R-04's start keys (and the tests).
    pub(crate) fn record_start(&mut self, audio_only: bool, target: Target) -> Task<Message> {
        self.record_start_on(audio_only, target, CAN_KEEP_WINDOWS_OUT_OF_CAPTURE)
    }

    /// Starts a REAL recording (`Request::audio_only` or the picked `region`, physical px); the
    /// pick and the countdown come before it for video (`Ready`, then Record).
    pub(crate) fn record_begin(
        &mut self,
        audio_only: bool,
        target: Target,
        region: Option<(i32, i32, u32, u32)>,
    ) -> Task<Message> {
        // a pending discard is final now (its pill goes: an Undo over a new recording means nothing);
        // the card of the last one is moved to Recent, or kept for the next start's offer (once;
        // one already used is kept quietly, see record_offer_leftovers_in)
        let closed = Task::batch([self.record_discard_now(), self.record_unsaved(false, false)]);
        self.rec.real = Some(Real::default());
        self.rec.region = region;
        if region.is_none() {
            self.rec.pick = None; // no pick: the first screen, the bar at the top centre
        }
        self.rec.in_use = false;
        self.rec.offered = false;
        self.rec.write_failed = false;
        self.rec.saved_label = None;
        self.rec.poster = None;
        self.rec.wave.clear();
        self.rec.player = None;
        self.rec.saved_show = None;
        Task::batch([closed, self.record_start(audio_only, target)])
    }

    /// `record_start` as an OS that can (`can_keep_out`) or cannot keep our window out of the capture.
    fn record_start_on(
        &mut self,
        audio_only: bool,
        target: Target,
        can_keep_out: bool,
    ) -> Task<Message> {
        let unpicked = self.record_place();
        let rec = &mut self.rec;
        rec.target = target;
        rec.surface = placement::surface(can_keep_out, target);
        // the picked screen and area when a pick led here (the bar opens beside the area), else
        // the screen it was started on
        let (place, area) = rec.pick.unwrap_or((unpicked, None));
        rec.area = area;
        rec.border_cut = platform::shape::available();
        rec.place = place;
        rec.screen = Rectangle::new(place.logical_origin(), place.size());
        rec.bar = Bar::new(audio_only);
        // what is written (scaled over the encoders' limit, never cut), before the bar is first
        // shown: its window is as wide as its words
        if let Some((_, _, w, h)) = rec.region {
            let v = crate::shared::platform::encode::VideoFmt::of(w & !1, h & !1, 30);
            rec.bar.size = (v.width, v.height);
        }
        // (areas always; an app only where the desktop can name its windows)
        rec.bar.can_hide_app = !audio_only && !platform::capture::window_rect::list().is_empty();
        let mics = platform::audio::devices(platform::audio::Kind::Mic(None)).unwrap_or_default();
        rec.mic_ids = mics.iter().map(|d| d.id.clone()).collect();
        rec.bar.mics = mics.into_iter().map(|d| d.name).collect();
        let rc = crate::shared::config::current().snip.recording;
        // Settings > Capture: the chosen microphone (else the system default, listed first)
        rec.bar.mic = chosen_mic(&rec.mic_ids, &rc.mic_device);
        rec.bar.muted = !rc.mic_on;
        rec.bar.sound = platform::audio::devices(platform::audio::Kind::System)
            .ok()
            .and_then(|d| d.into_iter().next())
            .map(|d| d.name);
        rec.bar.sound_on = rc.sound_on && rec.bar.sound.is_some();
        rec.bar.fps = rc.fps;
        rec.bar.show_cursor = rc.show_cursor;
        rec.bar.countdown = rc.countdown;
        rec.mic_silent_dismissed = false;
        self.windows.mic_unheard = false;
        rec.t0 = Instant::now();
        rec.last_beat = rec.t0;
        rec.clock = Clock::default(); // Ready: the timer stands at 00:00
        let ev = match (audio_only, std::mem::take(&mut self.rec.count_audio)) {
            (true, true) => Event::StartAudioCounted { secs: rc.countdown },
            (true, false) => Event::StartAudio,
            (false, _) => Event::StartVideo,
        };
        self.record_event(ev, Instant::now())
    }

    /// The record-video / record-audio key (`audio`), or the SAME key again: stop and save.
    /// Audio starts at once; video opens Snip's pick (area, window or screen), then the Ready
    /// bar and the countdown (`record_picked`). The other kind's key during a recording does
    /// nothing (Alt+Shift+M never stops a video).
    pub(crate) fn record_key(&mut self, audio: bool, at: Instant) -> Task<Message> {
        if matches!(
            self.rec.state,
            State::Idle | State::Result { .. } | State::Error(_)
        ) && self.save_runs()
        {
            return self.busy_toast();
        }
        match self.rec.state {
            State::Idle | State::Result { .. } | State::Error(_) if audio => {
                self.record_begin(true, Target::WholeScreen, None)
            }
            State::Idle | State::Result { .. } | State::Error(_) => {
                // a card of the last one may still be up: Recent, or kept for the next start
                let closed =
                    Task::batch([self.record_discard_now(), self.record_unsaved(false, false)]);
                self.next = crate::app::message::Purpose::Search;
                self.live_next = false;
                let task =
                    self.capture(at, Some(crate::features::snip::screens::pick::Kind::Region));
                self.record_next = true; // (after: every capture clears it)
                Task::batch([closed, task])
            }
            // the key of what runs: stop and save
            State::Recording { audio_only } | State::Paused { audio_only }
                if audio_only == audio =>
            {
                self.record_event(Event::Key, at)
            }
            // the record key in Ready is Record: 3, 2, 1 (owner, 2026-12-04)
            State::Picking | State::Asking if !audio => self.record_go(at),
            // the same key during 3, 2, 1 skips it (C-01)
            State::Countdown(_) if !audio => self.record_skip(at),
            State::AudioCountdown(_) if audio => self.record_skip(at),
            _ => Task::none(),
        }
    }

    /// The pick is done: the overlay closes and the bar opens beside the area, Ready (nothing is
    /// recorded, the timer stands at 00:00) until Record (`record_go`).
    pub(crate) fn record_picked(&mut self, area: Rectangle) -> Task<Message> {
        let Some((on, region)) = self.pin_place(area) else {
            return self.close();
        };
        // a pick under a few px a side cannot be recorded: it stays in the pick, with its hint
        if region.2 < MIN_PICK || region.3 < MIN_PICK {
            return self.refuse_pick();
        }
        // an area across screens is recorded on the one holding the larger part: said once
        let one_screen = match crosses(area, self.monitor_of(&on)) {
            true => (self.windows)
                .toast(t!(rec_one_screen), Tone::Neutral, None, 5000)
                .map(Message::Windows),
            false => Task::none(),
        };
        let whole = on.place.size() == area.size();
        let target = if whole {
            Target::WholeScreen
        } else {
            Target::Area
        };
        let closed = self.close();
        self.rec.zones.clear(); // a new recording starts with nothing hidden
        // the bar docks next to the picked area (a whole screen: the top centre); known before
        // the bar's first show
        let area = (!whole).then(|| {
            let (x, y, w, h) = region;
            let k = on.place.scale;
            Rectangle::new(
                Point::new(x as f32 / k, y as f32 / k),
                Size::new(w as f32 / k, h as f32 / k),
            )
        });
        self.rec.pick = Some((on.place, area));
        let begun = self.record_begin(false, target, Some(region));
        // the pick does NOT start it (owner's call, 2026-12-04): the bar is Ready (timer still,
        // Hide / mic / sound / options to set up); Record, or the record key, starts the countdown
        Task::batch([closed, begun, self.record_show(Instant::now()), one_screen])
    }

    /// A pick too small to record: nothing is kept, and the pick's own hint is up again (its
    /// words say what a pick is).
    fn refuse_pick(&mut self) -> Task<Message> {
        let _ = self.snip_next(None); // (the selection and its stroke go)
        if let crate::app::message::Purpose::Snip(snip) = &mut self.o.purpose {
            snip.hinting = true;
        }
        self.snip_hint_timer()
    }

    /// The widget's Audio (or A): 3, 2, 1, then the audio recording; the same flow as the
    /// record-audio key apart from the countdown.
    pub(crate) fn record_audio_counted(&mut self, at: Instant) -> Task<Message> {
        if !matches!(
            self.rec.state,
            State::Idle | State::Result { .. } | State::Error(_)
        ) {
            return Task::none();
        }
        if self.save_runs() {
            return self.busy_toast();
        }
        self.rec.count_audio = true;
        let began = self.record_begin(true, Target::WholeScreen, None);
        self.rec.count_at = at;
        let go = match self.rec.bar.countdown > 0 {
            true => Task::none(),
            false => self.record_event(Event::Skip, at),
        };
        Task::batch([began, self.record_show(at), go])
    }

    /// A pick is open over the screen (a Hide pick, started from the bar): nothing may start
    /// under it, or the recording would be of its dimmed, frozen overlay (A3).
    fn hide_pick_up(&self) -> bool {
        self.capturing.is_some() || self.o.is_some()
    }

    /// Skips the 3, 2, 1: the recording starts now.
    fn record_skip(&mut self, at: Instant) -> Task<Message> {
        if self.hide_pick_up() {
            return Task::none();
        }
        self.rec.count_at = at;
        self.record_event(Event::Skip, at)
    }

    /// Record: 3, 2, 1 (a press during the countdown skips it); the fake recorder (the bar's
    /// own tests) starts at once. A pick does not start it: it opens the Ready bar (`record_picked`).
    fn record_go(&mut self, at: Instant) -> Task<Message> {
        if self.hide_pick_up() {
            return Task::none();
        }
        let ready = matches!(self.rec.state, State::Picking | State::Asking);
        let picked = match ready {
            true => self.record_event(
                Event::Picked {
                    ask: false,
                    secs: self.rec.bar.countdown,
                },
                at,
            ),
            false => Task::none(),
        };
        self.rec.count_at = at;
        let count = self.rec.bar.countdown > 0;
        // countdown off: a message of ours leaves first, the recording starts once it has
        // surely gone (B-12)
        if ready
            && !count
            && let Some(gone) = self.windows.clear_for_picture()
        {
            let started = crate::app::background::background(|tx| {
                std::thread::sleep(crate::app::capture::LEAVE_FRAME);
                let _ = tx.unbounded_send(());
            })
            .map(|()| Message::RecStart);
            return Task::batch([picked, gone.map(Message::Windows), started]);
        }
        match self.rec.real.is_some() && ready && count {
            true => picked,
            false => Task::batch([picked, self.record_event(Event::Skip, at)]),
        }
    }

    /// Countdown off, our message gone: the recording starts (`record_go`).
    pub(crate) fn record_start_cleared(&mut self) -> Task<Message> {
        self.record_skip(Instant::now())
    }

    /// The bar's Hide an area / Hide an app (before Record, or paused): Snip's pick opens over the
    /// screen (drag an area, or click a window); `record_hide_picked` adds the zone.
    fn record_hide_pick(&mut self, app: bool) -> Task<Message> {
        let at = Instant::now();
        self.rec.bar.menu = Menu::None;
        // while recording: pause for the pick; the pick's end resumes (`resume_after_hide`)
        let paused = match self.rec.state {
            State::Recording { audio_only: false } => {
                self.rec.hide_resume = Some(false);
                self.record_event(Event::Pause, at)
            }
            _ => Task::none(),
        };
        self.next = crate::app::message::Purpose::Search;
        self.live_next = false;
        let kind = match app {
            true => crate::features::snip::screens::pick::Kind::Window,
            false => crate::features::snip::screens::pick::Kind::Region,
        };
        let task = self.capture(at, Some(kind));
        self.hide_next = Some(app); // (after: every capture clears it)
        Task::batch([paused, task, self.record_show(at)])
    }

    /// The pick is done: `area` becomes a zone (an app's window is followed), the overlay closes.
    pub(crate) fn record_hide_picked(&mut self, area: Rectangle) -> Task<Message> {
        use crate::features::snip::record::zones::Zone;
        let (app, window) = match &self.o.purpose {
            crate::app::message::Purpose::Snip(s) => (s.hide == Some(true), s.window_under(area)),
            _ => (false, None),
        };
        let Some((_, region)) = self.pin_place(area) else {
            return self.close();
        };
        match (app, window) {
            (false, _) => self.rec.zones.add(Zone::Area(region)),
            (true, Some(handle)) => self.rec.zones.add(Zone::app(handle, region)),
            (true, None) => return self.close(), // not on a window: nothing to follow
        }
        let closed = self.close();
        Task::batch([closed, self.record_show(Instant::now())])
    }

    /// A Hide pick chosen while recording ends (picked or cancelled with Esc: its overlay is
    /// gone): the recording goes on by itself.
    fn resume_after_hide(&mut self, at: Instant) -> Task<Message> {
        let up = self.o.is_some();
        let resume = match (self.rec.hide_resume, up) {
            (Some(false), true) => {
                self.rec.hide_resume = Some(true);
                false
            }
            (Some(true), false) => true,
            // the pick never opened (the grab failed): not stuck paused
            (Some(false), false) if self.capturing.is_none() => true,
            _ => false,
        };
        if !resume {
            return Task::none();
        }
        self.rec.hide_resume = None;
        match self.rec.state {
            State::Paused { audio_only: false } => self.record_event(Event::Resume, at),
            _ => Task::none(),
        }
    }

    /// Esc: cancels a pick, the countdown or an error card; while recording or paused it does nothing
    /// (but ends a recording still waiting for the desktop's screen share).
    pub(crate) fn record_esc(&mut self) -> Task<Message> {
        // Before the screen source's first frame (the desktop's share dialog still up) nothing is
        // recorded, so Esc ends the attempt (U-A); once pictures flow it stays inert.
        let waiting =
            self.rec.state.is_live() && self.rec.real.as_ref().is_some_and(|r| r.waiting());
        let ev = if waiting { Event::Discard } else { Event::Esc };
        self.record_event(ev, Instant::now())
    }

    /// One event into the machine, its effect into the fake, the answer back in; then the screen.
    fn record_event(&mut self, ev: Event, at: Instant) -> Task<Message> {
        // a save that runs owns the file: nothing closes the card or starts another recording
        // over it (its answer would land on the wrong recording)
        if self.save_runs()
            && matches!(
                ev,
                Event::Dismiss
                    | Event::Esc
                    | Event::Discard
                    | Event::Key
                    | Event::StartVideo
                    | Event::StartAudio
                    | Event::StartAudioCounted { .. }
            )
        {
            return self.busy_toast();
        }
        let leaving = matches!(self.rec.state, State::Result { .. });
        let audio_only = matches!(self.rec.state, State::Result { audio_only: true });
        let rec = &mut self.rec;
        // (a reason belongs to the failure that gave it: a new attempt starts without one)
        if matches!(
            ev,
            Event::StartVideo | Event::StartAudio | Event::StartAudioCounted { .. }
        ) {
            rec.bar.note.clear();
        }
        let (next, effect) = rec.state.on(ev);
        rec.state = next;
        if next == State::Idle {
            rec.kept = None; // the next result is its own
        }
        let discarded = match leaving && next == State::Idle {
            true => self.record_unsaved(true, audio_only),
            false => Task::none(),
        };
        let rec = &mut self.rec;
        let now = at.saturating_duration_since(rec.t0);
        match effect {
            Some(Effect::Begin) => {
                rec.bar.note.clear();
                rec.clock = Clock::start(now);
                rec.kept = None;
            }
            Some(Effect::Pause) => rec.clock.pause(now),
            Some(Effect::Resume) => rec.clock.resume(now),
            _ => {}
        }
        let answer = effect.and_then(|e| match rec.real.is_some() {
            true => Self::run_real(rec, e),
            false => rec.fake.run(e),
        });
        let shown = Task::batch([discarded, self.record_show(at)]);
        match answer {
            Some(ev) => Task::batch([shown, self.record_event(ev, at)]),
            None => shown,
        }
    }

    /// What the real recorder does for an effect, and what it answers. Nothing here waits: the
    /// file is closed on a worker (`Real::flush_async`), its end comes in `record_flushed`.
    fn build_request(rec: &Recording, rc: &crate::shared::config::RecordingConfig) -> Request {
        let (audio_only, region) = (rec.bar.audio_only, rec.region);
        let mic = rec
            .bar
            .mic
            .map(|i| Some(rec.mic_ids.get(i).cloned()).flatten());
        Request {
            audio_only,
            region,
            mic,
            sound: rec.bar.sound_on,
            mic_muted: rec.bar.muted,
            show_cursor: rec.bar.show_cursor,
            fps: rec.bar.fps,
            quality: crate::shared::platform::encode::RecordQuality::from_config(rc),
            zones: rec.zones.clone(),
        }
    }

    fn run_real(rec: &mut Recording, effect: Effect) -> Option<Event> {
        let rc = crate::shared::config::current().snip.recording;
        let req = Self::build_request(rec, &rc);
        let real = rec.real.as_mut()?;
        match effect {
            Effect::Begin => match real.begin(&req) {
                Ok(()) => None, // (the mute state was the session's start state)
                Err(Failure { fault, note }) => {
                    // (the cards that name something: the hint's words, never a raw error)
                    if matches!(fault, Fault::Encoder | Fault::DiskLow | Fault::TempFolder) {
                        rec.bar.note = note;
                    }
                    Some(Event::StartFailed(fault))
                }
            },
            Effect::Pause => {
                real.pause();
                None
            }
            Effect::Resume => {
                real.resume();
                None
            }
            Effect::Flush => {
                // the encoder's last reading, before the worker takes the session: the beat is
                // up to a quarter second old
                rec.kept = real.elapsed().or(rec.kept);
                match real.flush_async() {
                    Some(rx) => {
                        rec.flushing = Some(rx);
                        None
                    }
                    None => Some(Event::Flushed),
                }
            }
            Effect::DeleteTemp => {
                real.discard();
                None
            }
        }
    }

    /// The worker closed the file: the thumbnail, or the card that says what went wrong (what
    /// is valid is kept: the card saves it, else it is offered once at the next start).
    fn record_flushed(&mut self, done: Flushed, at: Instant) -> Task<Message> {
        // nothing to keep and nothing wrong: stopped before the source ever answered (P-08)
        if done.nothing && !self.rec.write_failed {
            self.rec.file = None;
            self.rec.player = None;
            return self.record_event(Event::Fault(Fault::Cancelled), at);
        }
        self.rec.file = done.file;
        self.rec.poster = done.poster;
        self.rec.wave = done.wave;
        self.rec.player = None;
        let failed = done.error.is_some() || self.rec.write_failed;
        if failed {
            self.rec.in_use = true; // never routed to Recent / deleted: it is what we have
            // what was recorded before the failure is kept: the card's "Save what was recorded"
            // reaches it, and if the card is just closed the next start offers it ONCE (the
            // session note comes back, as for a crash leftover; P-12 only hides clean ends)
            if let Some(file) = &self.rec.file {
                files::unmark_offered(file);
                files::mark_live(file);
            }
            return self.record_event(Event::FlushFailed(Fault::WriteFailed), at);
        }
        let notice = match self.auto_save() {
            Auto::Off | Auto::Pending => Task::none(),
            Auto::Saved(label) => self.saved_in_toast(&label),
            // never dropped quietly: the thumbnail says "Not saved . Save" and the file stays
            // (the slide-away must not settle it), U-B; the same words as a failed manual Save
            Auto::Failed => (self.windows)
                .toast(t!(rec_save_failed), Tone::Error, None, 6000)
                .map(Message::Windows),
        };
        Task::batch([notice, self.record_event(Event::Flushed, at)])
    }

    /// "Save recordings when they stop" for the file just closed (`self.rec.file`): the file
    /// moves into the save folder and the card says where. Off, or no file: nothing happens.
    fn auto_save(&mut self) -> Auto {
        let rc = crate::shared::config::current().snip.recording;
        let Some(temp) = self.rec.file.clone().filter(|_| rc.save_on_stop) else {
            return Auto::Off;
        };
        let dir = files::save_folder(self.rec.bar.audio_only, &rc);
        self.rec.in_use = true;
        let moved = match save_on_stop_target(&temp, dir.as_deref()) {
            Ok(to) => move_away(temp.clone(), to),
            Err(e) => Moved::Now(Err(e)),
        };
        match moved {
            Moved::Now(res) => self.auto_saved(&temp, res),
            Moved::Later(done, cancel) => {
                self.rec.moving = Some(Moving {
                    from: temp,
                    done,
                    cancel,
                    kind: MoveKind::OnStop,
                });
                self.windows.record_beat = true; // (the beat takes the answer)
                Auto::Pending
            }
        }
    }

    /// The save on Stop of `temp` ended with `res`.
    fn auto_saved(&mut self, temp: &Path, res: std::io::Result<PathBuf>) -> Auto {
        match res {
            Ok(saved) => {
                crate::log!("[opencircle] recording saved on Stop: {}", saved.display());
                crate::shared::notices::saved(saved.clone());
                let label = folder_short_label(saved.parent().unwrap_or(&saved));
                if self.rec.file.as_deref() == Some(temp) {
                    self.rec.file = Some(saved);
                    self.rec.saved_label = Some(label.clone());
                }
                Auto::Saved(label)
            }
            Err(e) => {
                crate::log!("[opencircle] recording auto-save failed: {e}");
                files::unmark_offered(temp);
                Auto::Failed
            }
        }
    }

    /// "Saved in {folder}" (the save on Stop, at once or when its copy across drives ends).
    fn saved_in_toast(&mut self, label: &str) -> Task<Message> {
        (self.windows)
            .toast(
                &t!(rec_saved_in).replace("{}", label),
                Tone::Neutral,
                None,
                4000,
            )
            .map(Message::Windows)
    }

    /// The beat: a save on a worker that has answered is applied (the card says where the file
    /// went, or that it is kept: "Not saved . Save").
    fn tick_move(&mut self) -> Task<Message> {
        let Some(m) = &self.rec.moving else {
            return Task::none();
        };
        let res = match m.done.try_recv() {
            Ok(res) => res,
            Err(TryRecvError::Empty) => return Task::none(),
            Err(TryRecvError::Disconnected) => {
                Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe))
            }
        };
        let Some(Moving { from, kind, .. }) = self.rec.moving.take() else {
            return Task::none();
        };
        if let Some(t) = self.windows.record_thumb_mut() {
            t.moving = false;
        }
        self.rec.bar.saving = false;
        match kind {
            MoveKind::Save => self.saved(&from, res),
            MoveKind::OnStop => match self.auto_saved(&from, res) {
                Auto::Saved(label) => {
                    if let Some(t) = self.windows.record_thumb_mut() {
                        t.saved_label = Some(label.clone());
                    }
                    self.saved_in_toast(&label)
                }
                _ => (self.windows)
                    .toast(t!(rec_save_failed), Tone::Error, None, 6000)
                    .map(Message::Windows),
            },
        }
    }

    /// Waits (bounded) for a save on a worker, as the app exits (in whatever state): whether the
    /// file got where it was going. A copy that does not end in time is stopped (its worker
    /// deletes its `.part` copy) and the original is marked, so the next start offers it once.
    fn finish_move_for_exit(&mut self, wait: Duration) -> bool {
        let Some(Moving {
            from,
            done,
            cancel,
            kind,
        }) = self.rec.moving.take()
        else {
            return false;
        };
        let res = done.recv_timeout(wait).or_else(|_| {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            // (the worker looks between 4 MiB steps: it answers at once)
            done.recv_timeout(Duration::from_secs(2))
        });
        let saved = match (res, kind) {
            (Ok(res), MoveKind::OnStop) => matches!(self.auto_saved(&from, res), Auto::Saved(_)),
            (Ok(Ok(_)), MoveKind::Save) => {
                files::end_live(&from);
                true
            }
            _ => false,
        };
        if !saved {
            files::unmark_offered(&from);
            files::mark_live(&from);
        }
        saved
    }

    /// The windows (or the tray) as the state says.
    fn record_show(&mut self, at: Instant) -> Task<Message> {
        self.windows.record_beat = self.record_beating();
        let rec = &mut self.rec;
        let now = at.saturating_duration_since(rec.t0);
        let elapsed = rec.recorded(now);
        let phase = match rec.state {
            State::Picking | State::Asking | State::Countdown(_) | State::AudioCountdown(_) => {
                Some(Phase::Ready)
            }
            State::Recording { .. } => Some(Phase::Recording),
            State::Paused { .. } => Some(Phase::Paused),
            State::Stopping { .. } => Some(Phase::Saving),
            State::Error(f) => Some(Phase::Error(f)),
            State::Idle | State::Result { .. } => None,
        };
        rec.bar.count = match rec.state {
            State::Countdown(n) | State::AudioCountdown(n) => Some(n),
            _ => None,
        };
        let entering_error = matches!(phase, Some(Phase::Error(_))) && !rec.err_seen;
        rec.err_seen = matches!(phase, Some(Phase::Error(_)));
        let screen = rec.screen;
        let mut tasks = Vec::new();
        let mut wave = Task::none();
        match (phase, rec.surface) {
            (Some(phase), Surface::Bar) => {
                let b = &mut rec.bar;
                b.phase = phase;
                b.elapsed = elapsed;
                if !matches!(phase, Phase::Ready | Phase::Recording | Phase::Paused) {
                    b.menu = Menu::None;
                }
                if b.menu == Menu::Options && phase != Phase::Ready {
                    b.menu = Menu::None;
                }
                if b.menu == Menu::Hide && !b.hides() {
                    b.menu = Menu::None;
                }
                b.mic_silent = !rec.mic_silent_dismissed
                    && !b.muted
                    && rec.real.as_ref().is_some_and(|r| r.mic_silent());
                b.zones = rec.zones.list().len();
                b.mic_level = if b.muted {
                    0.0
                } else {
                    rec.real.as_ref().map_or(0.0, |r| r.mic_level())
                };
                b.sound_level = if !b.sound_on {
                    0.0
                } else {
                    rec.real.as_ref().map_or(0.0, |r| r.sound_level())
                };
                b.levels = match (b.audio_only, &rec.real) {
                    (false, _) => Vec::new(),
                    (true, None) => Fake::levels(elapsed),
                    // the real level moves the same bars
                    (true, Some(real)) => {
                        let gain = (0.12 + real.level() * 3.0).min(1.0);
                        (Fake::levels(elapsed).into_iter())
                            .map(|v| (v * gain).clamp(0.05, 1.0))
                            .collect()
                    }
                };
                let bar = b.clone();
                self.windows.record_work = crate::app::windows::work_rect(rec.place);
                self.windows.record_place = rec.place;
                tasks.push(self.windows.show_record_bar(bar, screen, rec.area));
            }
            (Some(phase), Surface::Tray) => {
                // the tray is the whole bar here: a start failure must reach the user as a
                // window too (P-07 B), once, on entering the error
                self.record_tray(phase, elapsed);
                if entering_error
                    && phase == Phase::Error(Fault::Encoder)
                    && !self.rec.bar.note.is_empty()
                {
                    let words = self.rec.bar.note.clone();
                    tasks.push(self.windows.toast(&words, Tone::Error, None, 12000));
                }
            }
            (None, _) => {
                tasks.push(self.windows.close_record_bar());
                self.record_tray_off();
            }
        }
        // (an OS that cannot keep our windows out of a capture shows no outline while it records)
        let live = shows_outlines(
            phase,
            CAN_KEEP_WINDOWS_OUT_OF_CAPTURE,
            platform::monitor::can_hide_windows(),
        );
        let areas = match live && !self.rec.bar.audio_only {
            true => zone_areas(&self.rec.zones.list(), &platform::monitor::places()),
            false => Vec::new(),
        };
        tasks.push(self.windows.show_zone_outlines(&areas));
        // R-19: the ring around an area that records (gone at stop, discard, whole screen)
        let ring = area_border::shown(
            self.rec.target,
            self.rec.region,
            self.rec.place,
            phase.filter(|_| !self.rec.bar.audio_only),
            self.rec.border_cut,
        );
        tasks.push(self.windows.show_area_border(ring));
        match self.rec.state {
            State::Result { audio_only } => {
                let mut t = Thumb::new(audio_only, self.rec.recorded(now));
                t.saved_label = self.rec.saved_label.clone();
                t.moving = self.rec.moving.is_some();
                if let Some((w, h, rgba)) = &self.rec.poster {
                    t.poster = Some(iced::widget::image::Handle::from_rgba(*w, *h, rgba.clone()));
                }
                if audio_only {
                    // a file with no waveform yet (an offered one): decoded once, off the UI
                    // thread, and put on the chip when it is ready (`record_wave`)
                    t.wave = self.rec.wave.clone();
                    if t.wave.is_empty() {
                        t.wave = crate::shared::platform::audio::player::wave_bars(&[], WAVE_BARS);
                        if let Some(file) = self.rec.file.clone()
                            && self.rec.wave_for.as_ref() != Some(&file)
                        {
                            self.rec.wave_for = Some(file.clone());
                            wave = self.record_wave_task(file);
                        }
                    }
                }
                let work = crate::app::windows::work_rect(self.rec.place);
                self.windows.record_place = self.rec.place;
                tasks.push(self.windows.show_record_thumb(t, work));
                // (U-1; an error's tone: the "Saved in" message doesn't take its place)
                if std::mem::take(&mut self.windows.mic_unheard) {
                    let words = t!(rec_mic_silent_h);
                    tasks.push(self.windows.toast(words, Tone::Error, None, 12000));
                }
            }
            _ => {
                self.rec.player = None;
                self.rec.poster_probe = None;
                self.stop_trim_session();
                tasks.push(self.windows.close_record_thumb());
                tasks.push(self.windows.close_trim_player());
            }
        }
        // (a card was answered and more recordings wait: the next one shows now)
        let next = self.record_offer_next();
        Task::batch([Task::batch(tasks).map(Message::Windows), wave, next])
    }

    /// Decodes `file`'s waveform on a worker thread (`Message::RecWave`).
    fn record_wave_task(&self, file: PathBuf) -> Task<Message> {
        crate::app::background::background(move |tx| {
            let wave = platform::audio::player::waveform(&file, WAVE_BARS);
            let _ = tx.unbounded_send(Message::RecWave(file, wave));
        })
    }

    /// The worker's waveform: on the chip if it is still `file`'s.
    pub(crate) fn record_wave(&mut self, file: PathBuf, wave: Vec<f32>) -> Task<Message> {
        if self.rec.file.as_ref() == Some(&file) {
            self.windows.set_record_wave(wave.clone());
            self.rec.wave = wave;
        }
        Task::none()
    }

    /// The tray as the recording's bar: the dot and time while it runs, the rows by the state.
    fn record_tray(&mut self, phase: Phase, elapsed: Duration) {
        let muted = self.rec.bar.muted;
        let label = match phase {
            // no running timer before the start, nor on a failed one (the tray names what
            // failed): neither shows "● 00:00"; the 3, 2, 1 shows its count
            Phase::Ready => (self.rec.bar.count).map_or_else(String::new, |n| n.to_string()),
            Phase::Error(_) => String::new(),
            _ => format!("● {}", clock::format(elapsed)),
        };
        let rows = placement::tray_rows(self.rec.state);
        let key = format!(
            "{label}{rows:?}{muted}{}",
            self.rec.bar.mic.unwrap_or(usize::MAX)
        );
        if self.rec.tray.as_ref() == Some(&key) {
            return;
        }
        self.rec.tray = Some(key);
        let bar = &self.rec.bar;
        let wanted = if bar.audio_only {
            "record-audio"
        } else {
            "record-video"
        };
        let key = crate::shared::config::current()
            .quick_key(wanted, false, None)
            .unwrap_or_default();
        // waiting for the key that starts it: the label says so
        let again = (phase == Phase::Ready && label.is_empty() && !key.is_empty()).then(|| {
            crate::shared::app_language::fmt(
                crate::shared::app_language::S::rec_press_again,
                &[&key],
            )
        });
        let label = again.unwrap_or(label);
        let ctx = Ctx {
            key,
            muted,
            audio_only: bar.audio_only,
            device: bar
                .mic
                .and_then(|i| bar.mics.get(i).cloned())
                .unwrap_or_default(),
        };
        let rows: Vec<_> = (rows.into_iter().map(|r| (r, r.label(&ctx)))).collect();
        let label = match rows.first() {
            Some((_, first)) if label.is_empty() => first.clone(),
            _ => label,
        };
        platform::tray::recording((phase != Phase::Saving).then_some((label, rows)));
    }

    fn record_tray_off(&mut self) {
        if self.rec.tray.take().is_some() {
            platform::tray::recording(None);
        }
    }

    /// The bar's own messages.
    pub(crate) fn on_record_bar(&mut self, msg: record_bar::Msg) -> Task<Message> {
        use record_bar::Msg as M;
        let at = Instant::now();
        let ev = match msg {
            M::Grab => return self.windows.grab_record_bar().map(Message::Windows),
            // Record: 3, 2, 1 (a press during the countdown skips it); the fake recorder (the
            // bar's own tests) starts at once
            M::Record => return self.record_go(at),
            M::Cancel => Event::Esc,
            M::Pause => Event::Pause,
            M::Resume => Event::Resume,
            M::Stop => Event::Stop,
            M::Discard => Event::Discard,
            M::HideArea => return self.record_hide_pick(false),
            M::HideApp => return self.record_hide_pick(true),
            M::HideClear => {
                self.rec.zones.clear();
                self.rec.bar.menu = Menu::None;
                return self.record_show(at);
            }
            M::ToggleMic => return self.record_mute(at),
            M::ToggleSound => {
                let on = !self.rec.bar.sound_on;
                return self.on_record_bar(M::Sound(on));
            }
            M::Menu => {
                self.rec.bar.menu = match self.rec.bar.menu == Menu::Audio {
                    true => Menu::None,
                    false => Menu::Audio,
                };
                return self.record_show(at);
            }
            M::MenuHide => {
                self.rec.bar.menu = match self.rec.bar.menu == Menu::Hide {
                    true => Menu::None,
                    false => Menu::Hide,
                };
                return self.record_show(at);
            }
            M::MenuOptions => {
                self.rec.bar.menu = match self.rec.bar.menu == Menu::Options {
                    true => Menu::None,
                    false => Menu::Options,
                };
                return self.record_show(at);
            }
            M::SetFps(fps) => {
                if crate::shared::config::FPS_CHOICES.contains(&fps) {
                    self.rec.bar.fps = fps;
                    self.rec.bar.menu = Menu::None;
                    crate::shared::config::update_in_background(move |c| {
                        c.snip.recording.fps = fps;
                    });
                }
                return self.record_show(at);
            }
            M::SetCursor(on) => {
                self.rec.bar.show_cursor = on;
                self.rec.bar.menu = Menu::None;
                crate::shared::config::update_in_background(move |c| {
                    c.snip.recording.show_cursor = on;
                });
                return self.record_show(at);
            }
            M::SetCountdown(secs) => {
                if [0, 3, 5, 10].contains(&secs) {
                    self.rec.bar.countdown = secs;
                    self.rec.bar.menu = Menu::None;
                    crate::shared::config::update_in_background(move |c| {
                        c.snip.recording.countdown = secs;
                    });
                }
                return self.record_show(at);
            }
            // "Off" mutes (the mic is kept, to come back to); a microphone unmutes and switches
            // the live audio input when another device is chosen mid-recording
            M::Mic(i) => {
                let prev = self.rec.bar.mic;
                let switching = i.is_some() && i != prev;
                self.rec.bar.muted = i.is_none();
                self.rec.bar.mic = i.or(self.rec.bar.mic);
                self.rec.bar.menu = Menu::None;
                self.rec.tray = None;
                if switching {
                    self.rec.mic_silent_dismissed = false;
                }
                if let Some(real) = &self.rec.real {
                    if switching
                        && matches!(
                            self.rec.state,
                            State::Recording { .. } | State::Paused { .. }
                        )
                    {
                        let id = self
                            .rec
                            .bar
                            .mic
                            .and_then(|idx| self.rec.mic_ids.get(idx).cloned());
                        if let Err(e) = real.switch_mic(id) {
                            crate::log!("[opencircle] recording: switch microphone failed ({e})");
                        }
                    }
                    real.mute_mic(self.rec.bar.muted);
                }
                return self.record_show(at);
            }
            M::Sound(on) => {
                self.rec.bar.sound_on = on;
                self.rec.bar.menu = Menu::None;
                crate::shared::config::update_in_background(move |c| {
                    c.snip.recording.sound_on = on;
                });
                if let Some(real) = &self.rec.real {
                    real.mute_sound(!on);
                }
                return self.record_show(at);
            }
            M::MicSettings => {
                if let Err(e) = platform::sys::open::open_mic_privacy_settings() {
                    crate::log!("[opencircle] cannot open microphone settings: {e}");
                }
                return Task::none();
            }
            M::DismissSilent => {
                self.rec.mic_silent_dismissed = true;
                return self.record_show(at);
            }
            M::Keep => return self.record_keep(),
            // the error card's buttons: without the microphone / again, from the start
            M::Fix | M::Retry => {
                if self.save_runs() {
                    return self.busy_toast();
                }
                if msg == M::Fix {
                    self.rec.bar.mic = None;
                }
                let audio_only = self.rec.bar.audio_only;
                let target = self.rec.target;
                let (bar, mic) = (self.rec.bar.clone(), self.rec.bar.mic);
                let gone = self.record_event(Event::Dismiss, at);
                let again = match self.rec.real.is_some() {
                    true => self.record_begin(audio_only, target, self.rec.region),
                    false => self.record_start(audio_only, target),
                };
                // the same devices as before, the chosen one off or on
                self.rec.bar.mics = bar.mics;
                self.rec.bar.mic = mic;
                return Task::batch([gone, again]);
            }
        };
        self.record_event(ev, at)
    }

    fn record_mute(&mut self, at: Instant) -> Task<Message> {
        self.rec.bar.muted = !self.rec.bar.muted;
        if let Some(real) = &self.rec.real {
            real.mute_mic(self.rec.bar.muted);
        }
        self.rec.tray = None; // the mic row's words changed
        self.record_show(at)
    }

    /// A row of the tray's recording menu.
    pub(crate) fn on_record_row(&mut self, row: Row) -> Task<Message> {
        let at = Instant::now();
        match row {
            Row::Pause => self.record_event(Event::Pause, at),
            Row::Resume => self.record_event(Event::Resume, at),
            Row::Stop => self.record_event(Event::Stop, at),
            Row::Discard => self.record_event(Event::Discard, at),
            Row::Mic => self.record_mute(at),
            Row::Record => self.on_record_bar(record_bar::Msg::Record),
            Row::Cancel => self.on_record_bar(record_bar::Msg::Cancel),
            Row::Retry => self.on_record_bar(record_bar::Msg::Retry),
            Row::Fix => self.on_record_bar(record_bar::Msg::Fix),
            Row::Keep => self.on_record_bar(record_bar::Msg::Keep),
            Row::Dismiss => self.record_event(Event::Dismiss, at),
            // notes: nothing to do
            Row::Device
            | Row::ErrMic
            | Row::ErrRefused
            | Row::ErrEncoder
            | Row::ErrWrite
            | Row::ErrDisk
            | Row::ErrFolder => Task::none(),
        }
    }

    /// The thumbnail's messages.
    pub(crate) fn on_record_result(&mut self, msg: thumb::Msg) -> Task<Message> {
        let act = match msg {
            thumb::Msg::Hover(_) => {
                self.windows.on_record_result(msg);
                return Task::none();
            }
            thumb::Msg::Grab => return self.windows.grab_record_thumb().map(Message::Windows),
            // (a save that runs is never cancelled or left without its file by a close: it says so)
            thumb::Msg::Close if self.save_runs() => return self.busy_toast(),
            thumb::Msg::Close => return self.record_event(Event::Dismiss, Instant::now()),
            thumb::Msg::DragOut => return self.record_drag_out(),
            thumb::Msg::Play => {
                self.windows.on_record_result(msg);
                Act::Play
            }
            thumb::Msg::Copy => Act::Copy,
            thumb::Msg::Save => Act::Save,
            thumb::Msg::ShowInFolder => Act::ShowInFolder,
            thumb::Msg::Delete => Act::Delete,
            thumb::Msg::OpenWith => Act::OpenWith,
            thumb::Msg::Expand => return self.open_trim_player(),
            thumb::Msg::OpenMenu | thumb::Msg::CloseMenu => {
                self.windows.on_record_result(msg);
                return Task::none();
            }
            thumb::Msg::Export(item) => {
                self.windows.on_record_result(msg);
                return self.export_from_result(item);
            }
            thumb::Msg::StopExport => {
                self.stop_job();
                return Task::none();
            }
            thumb::Msg::Seek(_) => {
                self.windows.on_record_result(msg);
                if let Some(pos) = self.windows.record_thumb().map(|t| t.play_pos)
                    && let Some(player) = self.rec.player.as_mut()
                    && !player.is_opening()
                {
                    player.seek(pos);
                    self.windows.sync_record_audio(player.is_playing(), pos);
                }
                return Task::none();
            }
        };
        self.record_action(act)
    }

    /// The result widget's export menu (R-18): Save is today's Save; the others are written
    /// straight from here (the whole recording), their progress and Stop in the status line.
    /// Never while another save runs (the rows are off; a stray one says so).
    fn export_from_result(&mut self, item: Item) -> Task<Message> {
        if item == Item::Mp4 {
            return self.record_action(Act::Save);
        }
        if self.save_runs() {
            return self.busy_toast();
        }
        let Some(dur) = self.windows.record_thumb().map(|t| t.duration) else {
            return Task::none();
        };
        if item == Item::Gif && export_menu::gif_too_long(dur) {
            return Task::none();
        }
        self.rec.in_use = true;
        self.windows.pin_record_thumb();
        let range = export_range(dur, item);
        let task = self.start_trim_save(false, range, false, Write::Export(item));
        if self.rec.trim_job.is_some()
            && let Some(t) = self.windows.record_thumb_mut()
        {
            t.saving = Some(0.0);
        }
        task
    }

    /// A save of the recording runs: an export or a cut on a worker, or the copy into the save
    /// folder across drives. Save, Delete and Close wait for it (`busy_toast`): they would cancel
    /// it, or take the file from under it.
    fn save_runs(&self) -> bool {
        self.rec.trim_job.is_some() || self.rec.moving.is_some()
    }

    /// "Another save is running": a save is never cancelled without saying so.
    fn busy_toast(&mut self) -> Task<Message> {
        // (a copy across drives has no Stop: its words only say to wait)
        let words = match self.rec.moving.is_some() {
            true => t!(rec_move_busy),
            false => t!(export_busy),
        };
        (self.windows)
            .toast(words, Tone::Neutral, None, 3200)
            .map(Message::Windows)
    }

    /// Copy / Save / Edit / Open with, the one place. Copy puts the file on the clipboard (it
    /// stays where it is, the clipboard points at it), Save moves it to the save folder, Open
    /// with asks the system. Edit in the Studio waits for the Studio's trim (S1, another branch).
    /// The thumbnail goes after it.
    fn record_action(&mut self, act: Act) -> Task<Message> {
        let Some(file) = self.rec.file.clone() else {
            crate::log!("[opencircle] recording {act:?}: there is no file");
            return self.record_event(Event::Dismiss, Instant::now());
        };
        // (while a copy across drives runs the file is about to move: nothing may use its path)
        if self.rec.moving.is_some() || (matches!(act, Act::Save | Act::Delete) && self.save_runs())
        {
            return self.busy_toast();
        }
        if !matches!(act, Act::Save | Act::Delete | Act::Copy) {
            files::mark_seen(&file); // seen and used: never offered at a later start
        }
        match act {
            Act::Play => {
                self.rec.in_use = true;
                if self.rec.bar.audio_only {
                    match self.rec.player.as_mut() {
                        // opened on a worker thread: the chip waits (`on_record_tick`)
                        None => {
                            self.rec.player = Some(Player::open(&file));
                            self.windows.record_audio_loading();
                        }
                        // Play again while it opens: cancels (the worker's result is dropped)
                        Some(player) if player.is_opening() => {
                            self.rec.player = None;
                            self.windows.sync_record_audio(false, Duration::ZERO);
                        }
                        Some(player) => {
                            if player.is_playing() {
                                player.pause();
                                self.windows.sync_record_audio(false, player.position());
                            } else if player.poll_finished() {
                                player.restart();
                                self.windows.sync_record_audio(true, Duration::ZERO);
                            } else {
                                player.resume();
                                self.windows.sync_record_audio(true, player.position());
                            }
                        }
                    }
                } else {
                    return self.open_trim_player();
                }
                Task::none()
            }
            Act::Copy => {
                if tools::copy_file(&file) {
                    files::mark_seen(&file);
                    self.rec.in_use = true;
                    return self
                        .windows
                        .toast(t!(rec_copied), Tone::Neutral, None, 2000)
                        .map(Message::Windows);
                }
                Task::none()
            }
            Act::Save => {
                let rc = crate::shared::config::current().snip.recording;
                let dir =
                    files::save_folder(self.rec.bar.audio_only, &rc).or_else(tools::save_folder);
                self.record_save(dir)
            }
            Act::ShowInFolder => {
                self.rec.in_use = true;
                self.windows.pin_record_thumb();
                std::thread::spawn(move || {
                    if let Err(e) = platform::sys::open::show_in_folder(&file) {
                        crate::log!("[opencircle] Show in folder failed: {e}");
                    }
                });
                Task::none()
            }
            Act::Delete => {
                let audio_only = self.rec.bar.audio_only;
                self.rec.player = None;
                self.rec.file = None;
                self.rec.in_use = false;
                self.rec.saved_label = None;
                let undo = self.record_discard_later(file, audio_only);
                Task::batch([undo, self.record_event(Event::Dismiss, Instant::now())])
            }
            Act::OpenWith => {
                self.rec.in_use = true;
                self.windows.pin_record_thumb();
                std::thread::spawn(move || {
                    if let Err(e) = platform::sys::open::open_with(&file) {
                        crate::log!("[opencircle] Open with failed: {e}");
                    }
                });
                Task::none()
            }
        }
    }

    /// Save: the file moves into `folder` (None: there is none). A failure keeps the card up and
    /// the file untouched (Save again is the retry): a failed save never loses a recording.
    fn record_save(&mut self, folder: Option<PathBuf>) -> Task<Message> {
        let Some(file) = self.rec.file.clone() else {
            return Task::none();
        };
        // (a second press, or one over an export, would start a second copy of the same file)
        if self.save_runs() {
            return self.busy_toast();
        }
        // already in the folder it is saved to: nothing to move, and no new name for it
        let here = file.parent().and_then(|p| p.canonicalize().ok());
        if here.is_some() && here == folder.as_ref().and_then(|f| f.canonicalize().ok()) {
            return self.saved(&file.clone(), Ok(file));
        }
        let ext = file
            .extension()
            .map_or("mp4".into(), |e| e.to_string_lossy());
        // the pictures' name (`OpenCircle-2026-10-26_19-37-28.mp4`): one function for both
        let name = format!("{}.{ext}", crate::features::circle::stamped_name(""));
        let target = folder
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
            .and_then(|f| {
                std::fs::create_dir_all(&f)?;
                Ok(files::free_name(&f, &name))
            });
        match target.map(|to| move_away(file.clone(), to)) {
            Ok(Moved::Later(done, cancel)) => {
                // copying across drives on a worker: pinned, "Saving…", and nothing else may
                // move or delete the file until it answers
                self.rec.in_use = true;
                self.windows.pin_record_thumb();
                if let Some(t) = self.windows.record_thumb_mut() {
                    t.moving = true;
                }
                self.rec.moving = Some(Moving {
                    from: file,
                    done,
                    cancel,
                    kind: MoveKind::Save,
                });
                self.rec.bar.saving = true; // (the error card says "Saving…" too)
                self.record_show(Instant::now())
            }
            Ok(Moved::Now(res)) => self.saved(&file, res),
            Err(e) => self.saved(&file, Err(e)),
        }
    }

    /// The card's Save of `file` ended with `res`: the card goes, or a failure keeps it up and
    /// the file untouched (Save again is the retry): a failed save never loses a recording.
    fn saved(&mut self, file: &Path, res: std::io::Result<PathBuf>) -> Task<Message> {
        match res {
            Ok(saved) => {
                crate::log!("[opencircle] recording saved: {}", saved.display());
                crate::shared::notices::saved(saved);
                files::end_live(file); // no longer a leftover to offer (a kept, failed write)
                files::unmark_offered(file); // its note goes with it (the file moved away)
                self.rec.file = None;
                self.rec.in_use = false;
                self.rec.offered = false;
                self.record_event(Event::Dismiss, Instant::now())
            }
            Err(e) => {
                crate::log!("[opencircle] recording not saved: {e}");
                // pinned: the thumbnail's slide-away must not settle (delete) a file that
                // could not be saved; it stays for the next start's offer, even if it was seen
                files::unmark_offered(file);
                self.rec.in_use = true;
                (self.windows)
                    .toast(t!(rec_save_failed), Tone::Error, None, 6000)
                    .map(Message::Windows)
            }
        }
    }

    /// The write-failed card's "Save what was recorded": the kept file moves into the save folder
    /// like Save, and the card goes. Nothing kept, or the save fails: the card stays (a failed
    /// save says so and keeps the file).
    fn record_keep(&mut self) -> Task<Message> {
        if self.rec.file.is_none() {
            return self.record_event(Event::Dismiss, Instant::now());
        }
        let rc = crate::shared::config::current().snip.recording;
        let dir = files::save_folder(self.rec.bar.audio_only, &rc).or_else(tools::save_folder);
        self.record_save(dir)
    }

    /// Q4 (owner's recommended default): a recording nobody saved goes to Recent captures when
    /// Recent captures are on (`snip.history`: `<recent>/recordings`, pruned like the pictures), else it is deleted. One in
    /// use (copied, opened elsewhere, a failed end) stays where it is: offered at the next start.
    /// A move that fails keeps the file: nothing is deleted because something else went wrong.
    fn record_unsaved(&mut self, notify: bool, audio_only: bool) -> Task<Message> {
        let Some(file) = self.rec.file.take() else {
            return Task::none();
        };
        if self.rec.in_use || !file.exists() {
            return Task::none();
        }
        let recent = crate::shared::history::recent::recordings_dir();
        let on = crate::shared::config::current().snip.history; // Recent captures on
        let offered = std::mem::take(&mut self.rec.offered);
        if notify && !on && !offered {
            return self.record_discard_later(file, audio_only);
        }
        // (a new recording starting: with Recent off the file is never deleted without an Undo,
        // it stays in the temp folder for the next start's offer, or quietly if already used)
        let keep = offered || !notify;
        settle_unsaved(&file, recent.as_deref(), on, keep, RECENT_LIMIT);
        if !file.exists() {
            files::unmark_offered(&file);
        } else if !on && !notify && !offered {
            // set aside for the next start's offer (owner 2026-12-13, H-03): the note makes
            // `record_offer_leftovers_in` show it once, Keep / Delete, whatever Recent says
            files::mark_live(&file);
        }
        Task::none()
    }

    /// Recent is off and nobody saved it: the file stays for `DISCARD_MS` behind the
    /// "Recording discarded . Undo" pill, and is deleted only then. Quit meanwhile deletes
    /// nothing: the next start offers it.
    fn record_discard_later(&mut self, file: PathBuf, audio_only: bool) -> Task<Message> {
        let (n, finished) = self.begin_discard();
        self.rec.discard = Some((n, file, audio_only));
        self.discard_pill(finished, t!(rec_discarded).to_string())
    }

    /// Settings > History's Clear moved the unsaved recordings aside: the same pill, Undo and
    /// count as a discarded recording (Undo puts them back, the end deletes them).
    pub(crate) fn record_history_aside(
        &mut self,
        aside: crate::shared::history::Aside,
    ) -> Task<Message> {
        let (n, finished) = self.begin_discard();
        let words = crate::shared::app_language::fmt(
            crate::shared::app_language::S::rec_cleared,
            &[&aside.count],
        );
        self.rec.cleared = Some((n, aside));
        self.discard_pill(finished, words)
    }

    /// A new discard pill: an older one is final (one pill, one Undo), and its number.
    fn begin_discard(&mut self) -> (u32, Task<Message>) {
        let finished = self.record_discard_now(); // one pill at a time: an older discard is final
        self.snip_undo = None; // (and one Undo: a pending Snip undo's pill is replaced below)
        self.rec.saved_show = None; // (the discard pill's Undo is the one action)
        self.rec.discards = self.rec.discards.wrapping_add(1);
        (self.rec.discards, finished)
    }

    fn discard_pill(&mut self, finished: Task<Message>, words: String) -> Task<Message> {
        let n = self.rec.discards;
        let older = self.windows.close_action_toasts().map(Message::Windows);
        let pill = (self.windows)
            .toast_with(&words, Tone::Neutral, None, DISCARD_MS, Some(t!(sn_undo)))
            .map(Message::Windows);
        // (its time runs out on the beat: `App::lapse`)
        let rule = Dismiss::once(DISCARD_MS);
        self.rec.discard_count = Some((n, Countdown::new(rule, Instant::now())));
        Task::batch([finished, older, pill])
    }

    /// A discard pill's count is running (the beat must).
    pub(crate) fn rec_discard_counting(&self) -> bool {
        self.rec.discard_count.is_some()
    }

    /// The beat came at `at`: the discard pill's time runs out (the file then goes for good).
    pub(crate) fn rec_discard_lapse(&mut self, at: Instant) -> Task<Message> {
        let done = match self.rec.discard_count.as_mut() {
            Some((n, count)) => count.tick(at, Hold::default()).then_some(*n),
            None => None,
        };
        match done {
            Some(n) => {
                self.rec.discard_count = None;
                Task::done(Message::RecDiscardGone(n))
            }
            None => Task::none(),
        }
    }

    /// A "Recording discarded" pill is up (its Undo is the pill's word).
    pub(crate) fn rec_discard_pending(&self) -> bool {
        self.rec.discard.is_some() || self.rec.cleared.is_some()
    }

    /// The pill is over (`n` is its number: an older pill's end changes nothing): the file goes.
    pub(crate) fn record_discard_gone(&mut self, n: u32) -> Task<Message> {
        let this = self.rec.discard.as_ref().is_some_and(|(k, ..)| *k == n)
            || self.rec.cleared.as_ref().is_some_and(|(k, _)| *k == n);
        match this {
            true => self.record_discard_now(),
            false => Task::none(),
        }
    }

    /// Deletes a pending discard now (a failed delete leaves the file for the next start).
    /// Its pill goes with it (the returned task).
    pub(crate) fn record_discard_now(&mut self) -> Task<Message> {
        let cleared = self.rec.cleared.take().map(|(_, a)| a.delete()).is_some();
        let Some((_, file, _)) = self.rec.discard.take() else {
            return match cleared {
                true => self.windows.close_action_toasts().map(Message::Windows),
                false => Task::none(),
            };
        };
        if let Err(e) = std::fs::remove_file(&file) {
            crate::log!("[opencircle] recording could not be deleted: {e}");
        }
        files::unmark_offered(&file);
        self.windows.close_action_toasts().map(Message::Windows)
    }

    /// The "Saved to ..." pill (the thumbnail slid away) is up: its action is Show in folder.
    pub(crate) fn rec_saved_show_pending(&self) -> bool {
        self.rec.saved_show.is_some() && self.snip_undo.is_none()
    }

    /// The pill's Show in folder: the folder opens with the file selected; the pill goes.
    pub(crate) fn record_saved_show(&mut self) -> Task<Message> {
        if let Some(file) = self.rec.saved_show.take() {
            std::thread::spawn(move || {
                if let Err(e) = platform::sys::open::show_in_folder(&file) {
                    crate::log!("[opencircle] Show in folder failed: {e}");
                }
            });
        }
        self.windows.close_action_toasts().map(Message::Windows)
    }

    /// The pill's Undo: the recording is back on the thumbnail (Save, Copy, ...).
    pub(crate) fn record_discard_undo(&mut self) -> Task<Message> {
        if let Some((_, aside)) = self.rec.cleared.take() {
            aside.undo();
            return self.windows.close_action_toasts().map(Message::Windows);
        }
        let Some((_, file, audio_only)) = self.rec.discard.take() else {
            return Task::none();
        };
        self.rec.file = Some(file);
        self.rec.in_use = false;
        let pill = self.windows.close_action_toasts().map(Message::Windows);
        let back = self.record_event(Event::Offer { audio_only }, Instant::now());
        Task::batch([pill, back])
    }

    /// Quit and Restart-to-update: a recording that runs is stopped and its file closed (bounded
    /// wait: a stuck encoder cannot hold the exit), then handled like a normal Stop: "Save
    /// recordings when they stop" moves it into the save folder. If that is off, or cannot
    /// finish, the file gets its session note back, so the next start offers it ONCE like a crash
    /// leftover (a recording that ran is never lost to the hidden temp folder). A file that was
    /// already stopped (its card is up) is left as it is; nothing is deleted here, whatever
    /// Recent says.
    pub(crate) fn record_shutdown(&mut self) {
        self.record_shutdown_within(Duration::from_secs(8));
    }

    /// `record_shutdown` with `wait` for each slow answer (the flush, a copy across drives).
    fn record_shutdown_within(&mut self, wait: Duration) {
        self.rec.player = None;
        // an export or a cut that runs is stopped: its worker deletes its `.trim-` file as it
        // stops (bounded wait; a worker that does not answer leaves it to the next start's sweep)
        if let Some(job) = self.rec.trim_job.take() {
            job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = job.done.recv_timeout(wait.min(Duration::from_secs(3)));
        }
        let ran = matches!(
            self.rec.state,
            State::Recording { .. } | State::Paused { .. } | State::Stopping { .. }
        );
        let session = self
            .rec
            .real
            .as_ref()
            .and_then(|r| r.session_path().map(Path::to_path_buf));
        let mut done = self
            .rec
            .flushing
            .take()
            .and_then(|rx| rx.recv_timeout(wait).ok());
        // (only a recording that runs is flushed: after a stop the flush has happened, and a second
        // `finish` would end the note again)
        if done.is_none()
            && ran
            && let Some(rx) = self.rec.real.as_mut().and_then(|r| r.flush_async())
        {
            done = rx.recv_timeout(wait).ok();
        }
        let answered = done.is_some();
        let failed = done
            .as_ref()
            .is_some_and(|d| d.error.is_some() || d.nothing);
        if let Some(done) = done {
            self.rec.file = done.file;
        }
        // a flush that never answered (a long finalize, a stuck encoder): the session's file is
        // what there is, and its `.live` note stays, so the next start offers it once
        let file = self
            .rec
            .file
            .clone()
            .or_else(|| session.clone().filter(|p| ran && !answered && p.exists()));
        // (not under the write-failed card: `record_flushed` marked the kept file live there, and
        // the session's path IS that file: ending the note would hide it from the next start)
        if let Some(p) = &session
            && (answered || !ran)
            && self.rec.state != State::Error(Fault::WriteFailed)
        {
            files::end_live(p); // (a slow `finish` must not leave it: that was the bug)
        }
        // a finished recording still on its thumbnail, Recent off: set aside for the next start's
        // offer (owner 2026-12-13, H-03): the note makes it show there once
        let on_card = (!ran && !self.rec.in_use && !self.rec.offered)
            .then(|| file.clone().filter(|f| f.exists()))
            .flatten()
            .filter(|_| !crate::shared::config::current().snip.history);
        self.rec.in_use = true;
        if let Some(file) = on_card {
            files::mark_live(&file);
        }
        if ran && let Some(file) = file {
            let saved = answered
                && !failed
                && match self.auto_save() {
                    Auto::Saved(_) => true,
                    Auto::Pending => self.finish_move_for_exit(wait),
                    _ => false,
                };
            if !saved {
                files::unmark_offered(&file);
                files::mark_live(&file);
            }
        }
        // a save on a worker in ANY state (the card's Save, a save on Stop after a normal Stop)
        self.finish_move_for_exit(wait);
    }

    /// After `record_shutdown`, when the process does NOT exit after all (a failed Restart now):
    /// the recording is over, so the state says so (the kept file's card, or idle): no bar and no
    /// timer going on over a file that is already closed.
    pub(crate) fn record_after_shutdown(&mut self) -> Task<Message> {
        if self.rec.state != State::Idle {
            let audio_only = self.rec.bar.audio_only;
            self.rec.state = match self.rec.file.is_some() {
                true => State::Result { audio_only },
                false => State::Idle,
            };
        }
        self.record_show(Instant::now())
    }

    /// Boot: the recordings an earlier run left in the temp folder. The newest is offered on the
    /// thumbnail (and marked `.offered`); the older ones go to Recent at once. A leftover that
    /// was seen already (offered once, or played / copied / opened by the user) is never shown
    /// again: into Recent when Recent is on and takes it, else it stays in temp quietly. Nothing
    /// is deleted. The ones the user discarded (a killed worker left them) are swept first.
    pub(crate) fn record_offer_leftovers(&mut self) -> Task<Message> {
        crate::shared::history::restore_cleared(); // (recordings a Clear set aside, its pill lost to a quit)
        // the temp files of saves that never ended (a quit, a crash) in the save folders
        // (on a worker: a save folder on an offline network drive or a USB stick must not hold
        // the first frame; the folders are named here, the worker reads no config)
        let rc = crate::shared::config::current().snip.recording;
        let dirs: Vec<PathBuf> = [
            Some(files::temp_dir()),
            files::save_folder(false, &rc),
            files::save_folder(true, &rc),
        ]
        .into_iter()
        .flatten()
        .collect();
        let swept = std::thread::Builder::new()
            .name("sweep".into())
            .spawn(move || dirs.iter().for_each(|d| trim::sweep_stale(d)));
        if let Err(e) = swept {
            crate::log!("[opencircle] cannot start the sweep thread: {e}");
        }
        let recent = crate::shared::history::recent::recordings_dir();
        let on = crate::shared::config::current().snip.history;
        self.record_repair_then_offer(files::temp_dir(), recent, on)
    }

    /// B-07: what a crash left unplayable is repaired first (on a worker: it reads the file),
    /// then offered (`record_repaired`).
    fn record_repair_then_offer(
        &mut self,
        dir: PathBuf,
        recent: Option<PathBuf>,
        on: bool,
    ) -> Task<Message> {
        // never beside a recording (the disk and the CPU are its own), never twice for a file
        let broken: Vec<PathBuf> = (files::leftovers(&dir).into_iter())
            .filter(|_| self.rec.state == State::Idle)
            .filter(|f| files::awaiting_offer(f) && !files::was_offered(f))
            .filter(|f| !files::was_tried(f) && repair::needed(f))
            .collect();
        if broken.is_empty() {
            return self.record_offer_leftovers_in(&dir, recent.as_deref(), on);
        }
        background(move |tx| {
            for f in &broken {
                // (failed: offered as it is, nothing is lost)
                if let Err(e) = repair::run(f) {
                    crate::log!("[opencircle] recording: {} not repaired: {e}", f.display());
                }
            }
            let _ = tx.unbounded_send(Message::RecRepaired(dir, recent, on));
        })
    }

    pub(crate) fn record_repaired(
        &mut self,
        dir: PathBuf,
        recent: Option<PathBuf>,
        on: bool,
    ) -> Task<Message> {
        // (the user may have begun something meanwhile: it then waits its turn)
        self.rec.offer_more = Some((dir, recent, on));
        self.record_offer_next()
    }

    fn record_offer_leftovers_in(
        &mut self,
        dir: &Path,
        recent: Option<&Path>,
        recent_on: bool,
    ) -> Task<Message> {
        files::sweep_discarded(dir);
        files::sweep_empty(dir);
        if !recent_on {
            files::cap_leftovers(dir, LEFTOVERS_KEPT);
        }
        let mut fresh = Vec::new();
        for f in files::leftovers(dir) {
            // a file with nothing in it (younger than the sweep's grace: a recording may still
            // wait at the desktop's dialog) is kept but never offered
            if std::fs::metadata(&f).is_ok_and(|m| m.len() == 0) {
                continue;
            }
            if repair::no_index(&f) {
                if !files::was_offered(&f) {
                    crate::log!(
                        "[opencircle] recording: {} has no index, kept and not offered",
                        f.display()
                    );
                    files::mark_offered(&f);
                }
                continue;
            }
            // only a session that never ended (a crash) is offered. Everything else (a cleanly
            // ended recording, a trim's `rec-*-trimmed` copy, a file from before the note, one
            // seen already) is never shown: Recent on: into it; off or unable: it stays in temp,
            // quietly (capped above)
            if !files::awaiting_offer(&f) || files::was_offered(&f) {
                if recent_on
                    && settle_unsaved(&f, recent, true, false, RECENT_LIMIT) == Settled::Moved
                {
                    files::unmark_offered(&f);
                }
                continue;
            }
            fresh.push(f);
        }
        let Some(newest) = fresh.pop() else {
            return Task::none();
        };
        match recent_on {
            // Recent on: the older ones go into it (it lists them)
            true => {
                for old in fresh {
                    settle_unsaved(&old, recent, true, true, RECENT_LIMIT);
                }
            }
            // Recent off: every one is offered, one after another (owner 2026-12-13, H-03): the
            // next shows when this card is answered (`record_offer_next_in`)
            false => {
                self.rec.offer_more = (!fresh.is_empty())
                    .then(|| (dir.to_path_buf(), recent.map(Path::to_path_buf), false))
            }
        }
        let audio_only = matches!(
            newest.extension().and_then(|e| e.to_str()),
            Some("ogg" | "m4a")
        );
        files::mark_offered(&newest);
        // its widget opens on a real screen (the pointer's), not the default 1920x1080 one
        self.rec.place = self.record_place();
        // no session timed this file: its length is read from the file (unreadable: stays 0:00)
        self.rec.kept = length::of_file(&newest);
        // its header does not say (a .webm, an unfinished MP4): its streams are read on a worker
        // and the widget gets the length when it is known (till then 0:00, and an export or a
        // trim covers the whole file, never a guessed second)
        self.rec.length_probe = match self.rec.kept {
            Some(_) => None,
            None => Some((newest.clone(), length_probe_of(newest.clone()))),
        };
        // Play, Save and the save folder read the bar's mode: an audio leftover is audio
        self.rec.bar.audio_only = audio_only;
        self.rec.file = Some(newest);
        self.rec.offered = true;
        self.rec.in_use = false;
        // (still unfinished: it could not be repaired, and the user should know what he gets)
        let note = match self.rec.file.as_deref().is_some_and(repair::needed) {
            true => (self.windows)
                .toast(t!(rec_partial), Tone::Neutral, None, 12000)
                .map(Message::Windows),
            false => Task::none(),
        };
        Task::batch([
            note,
            self.record_event(Event::Offer { audio_only }, Instant::now()),
        ])
    }

    /// The next waiting recording, once the card before it is answered (nothing shows, no pill
    /// is up, nothing records): where to look was kept when the first was offered. Costs nothing
    /// when none waits.
    fn record_offer_next(&mut self) -> Task<Message> {
        if self.rec.offer_more.is_none()
            || self.rec.state != State::Idle
            || self.rec.file.is_some()
            || self.rec_discard_pending()
        {
            return Task::none();
        }
        let Some((dir, recent, on)) = self.rec.offer_more.take() else {
            return Task::none();
        };
        self.record_offer_leftovers_in(&dir, recent.as_deref(), on)
    }

    /// A press and drag on the thumbnail takes the file out into another app, where Snip's
    /// drag-out can (`dragout::SUPPORTED`). The file is R-05's: until it exists there is nothing
    /// to drag (logged); with a file the drag itself is R-05's too.
    fn record_drag_out(&mut self) -> Task<Message> {
        if self.save_runs() {
            return self.busy_toast();
        }
        let supported = crate::features::snip::annotate::dragout::SUPPORTED;
        match drag_out(supported, self.rec.file.is_some()) {
            DragOut::Unsupported => {}
            DragOut::WaitsForFile => {
                crate::log!("[opencircle] recording drag-out: waits for R-05 (the file)");
            }
            // R-05: start Snip's drag-out with the file here
            DragOut::Go => crate::log!("[opencircle] recording drag-out: R-05 starts it"),
        }
        Task::none()
    }

    /// The beat: the bar's timer and the thumbnail's slide-away (`at` = when).
    pub(crate) fn on_record_tick(&mut self, at: Instant) -> Task<Message> {
        let main = self.tick_record(at);
        // (the fallback when a pill or a save kept the answer from showing the next one)
        let next = self.record_offer_next();
        Task::batch([main, next])
    }

    fn tick_record(&mut self, at: Instant) -> Task<Message> {
        let resumed = self.resume_after_hide(at);
        let dt = at.saturating_duration_since(self.rec.last_beat);
        self.rec.last_beat = at;
        let trim_task = self.tick_trim_player();
        self.tick_poster_probe();
        self.tick_length_probe();
        let moved = self.tick_move();
        let main = match self.rec.state {
            State::Result { audio_only } => {
                let mut failed = Task::none();
                if audio_only && let Some(player) = self.rec.player.as_mut() {
                    if player.is_opening() {
                        match player.poll_open() {
                            Open::Loading => {}
                            Open::Ready => {
                                let start = self
                                    .windows
                                    .record_thumb()
                                    .filter(|t| {
                                        t.play_pos > Duration::ZERO && t.play_pos < t.duration
                                    })
                                    .map_or(Duration::ZERO, |t| t.play_pos);
                                if start > Duration::ZERO {
                                    player.seek(start);
                                }
                                self.windows.sync_record_audio(true, start);
                            }
                            Open::Failed(e) => {
                                crate::log!("[opencircle] Play audio in-chip failed: {e}");
                                self.rec.player = None;
                                self.windows.sync_record_audio(false, Duration::ZERO);
                                failed = (self.windows)
                                    .toast(t!(rec_play_failed), Tone::Error, None, 4000)
                                    .map(Message::Windows);
                            }
                        }
                    } else if player.poll_finished() {
                        self.windows.sync_record_audio(false, Duration::ZERO);
                    } else if player.is_playing() {
                        self.windows.sync_record_audio(true, player.position());
                    }
                }
                match self.windows.tick_record_thumb(dt) {
                    // slid away by itself (an unsaved recording goes to Recent captures or
                    // Discard+Undo; an auto-saved one leaves a calm "Saved to ..." pill)
                    (true, closed) => {
                        self.rec.player = None;
                        let pill = match (self.rec.saved_label.clone(), self.rec.file.clone()) {
                            (Some(folder), Some(file)) => {
                                self.rec.saved_show = Some(file);
                                self.windows
                                    .toast_with(
                                        &t!(rec_saved_in).replace("{}", &folder),
                                        Tone::Neutral,
                                        None,
                                        4000,
                                        Some(t!(rec_show_folder)),
                                    )
                                    .map(Message::Windows)
                            }
                            _ => Task::none(),
                        };
                        let idle = self.record_event(Event::Dismiss, at);
                        Task::batch([closed.map(Message::Windows), pill, failed, idle])
                    }
                    // `failed` carries the play-error pill's window: never dropped
                    (false, task) => Task::batch([task.map(Message::Windows), failed]),
                }
            }
            // 3, 2, 1: one step a second
            // (it waits while a Hide pick is up: the pick's frozen overlay must never be what
            // the recording starts on, A3)
            s if s.is_counting() && self.rec.real.is_some() && self.hide_pick_up() => {
                self.rec.count_at = at;
                Task::none()
            }
            s if s.is_counting() && self.rec.real.is_some() => {
                match at.saturating_duration_since(self.rec.count_at) >= Duration::from_secs(1) {
                    true => {
                        self.rec.count_at = at;
                        self.record_event(Event::Tick, at)
                    }
                    false => Task::none(),
                }
            }
            // the worker closing the file: the end arrives here
            State::Stopping { .. } => match self.rec.flushing.as_ref().map(|r| r.try_recv()) {
                Some(Ok(done)) => {
                    self.rec.flushing = None;
                    self.record_flushed(done, at)
                }
                Some(Err(TryRecvError::Disconnected)) => {
                    self.rec.flushing = None;
                    self.record_flushed(
                        Flushed {
                            poster: None,
                            wave: Vec::new(),
                            file: None,
                            error: Some(TryRecvError::Disconnected.to_string()),
                            nothing: false,
                        },
                        at,
                    )
                }
                _ => self.record_show(at),
            },
            s if s.is_live() => {
                // the input ended by itself (disk low, stream ended, microphone gone, a write failed)
                let fault = (self.rec.real.as_ref()).and_then(|r| r.fault());
                if fault == Some(Fault::WriteFailed) {
                    self.rec.write_failed = true;
                }
                if fault == Some(Fault::NoFrames) {
                    // (the reason shows on the card)
                    self.rec.bar.note = (self.rec.real.as_ref())
                        .map(|r| r.why())
                        .unwrap_or_default();
                }
                match fault {
                    Some(f) => self.record_event(Event::Fault(f), at),
                    None => self.record_show(at),
                }
            }
            _ => Task::none(),
        };
        Task::batch([resumed, trim_task, moved, main])
    }

    /// A recording is on (or being picked / counted down): the beat must run, bar or no bar.
    pub(crate) fn record_beating(&self) -> bool {
        !matches!(self.rec.state, State::Idle)
            || self.rec.offer_more.is_some()
            || self.rec.moving.is_some()
            || self.rec.length_probe.is_some()
    }

    /// A fault, as the real recorder raises them: the tests raise one by hand.
    #[cfg(test)]
    pub(crate) fn record_fault(
        &mut self,
        f: crate::features::snip::record::state::Fault,
    ) -> Task<Message> {
        self.record_event(Event::Fault(f), Instant::now())
    }
}

/// Save on Stop: where the recording moves to in `dir` (made on demand, never over a file). No
/// folder at all is an error like any other, so the caller keeps the recording.
fn save_on_stop_target(temp: &Path, dir: Option<&Path>) -> std::io::Result<PathBuf> {
    let dir = dir.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
    let ext = temp
        .extension()
        .map_or("mp4".into(), |e| e.to_string_lossy());
    let name = format!("{}.{ext}", crate::features::circle::stamped_name(""));
    std::fs::create_dir_all(dir)?;
    Ok(files::free_name(dir, &name))
}

/// A save that moves `from` into the save folder on a worker; `kind` says which save it is.
struct Moving {
    from: PathBuf,
    done: Receiver<std::io::Result<PathBuf>>,
    /// Set when the app quits before the copy ends: the worker stops and deletes its `.part`.
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    kind: MoveKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MoveKind {
    /// "Save recordings when they stop".
    OnStop,
    /// The card's Save (or Save what was recorded).
    Save,
}

/// How `move_away` went: done at once (a rename on one drive), or still copying on a worker.
enum Moved {
    Now(std::io::Result<PathBuf>),
    Later(
        Receiver<std::io::Result<PathBuf>>,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    ),
}

/// Moves `from` to `to`. A rename (one drive) is instant and done here; the copy across drives
/// (a custom save folder on another disk: gigabytes and a flush to disk) runs on a worker so the
/// window never waits on it.
fn move_away(from: PathBuf, to: PathBuf) -> Moved {
    if std::fs::rename(&from, &to).is_ok() {
        return Moved::Now(Ok(to));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop = cancel.clone();
    let spawned = std::thread::Builder::new()
        .name("save-move".into())
        .spawn(move || {
            let _ = tx.send(files::save_as_cancellable(&from, &to, &stop));
        });
    match spawned {
        Ok(_) => Moved::Later(rx, cancel),
        Err(e) => Moved::Now(Err(e)),
    }
}

/// What `App::auto_save` did.
enum Auto {
    /// Save on Stop is off, or there is no file.
    Off,
    /// Moved into the save folder named by the label.
    Saved(String),
    /// Copying across drives on a worker (`App::tick_move` ends it).
    Pending,
    /// Could not move: the file stays in the temp folder.
    Failed,
}

/// "Recording discarded . Undo" shows this long (then the file goes).
const DISCARD_MS: u64 = 6000;

/// With Recent off, how many leftovers the temp folder keeps (the newest) at a start.
const LEFTOVERS_KEPT: usize = 5;

/// How many recordings Recent keeps (the same count as its pictures, oldest out first).
const RECENT_LIMIT: usize = crate::shared::history::recent::HISTORY;

/// Where an unsaved recording goes: into `recent` (then pruned to `limit`) when Recent is `on`;
/// when it is off nothing is ever moved there: the file is deleted, or, for one that must be
/// `keep`t (an offered leftover), left where it is. A failed move leaves the file too. What was
/// done is returned for the log and the tests.
fn settle_unsaved(
    file: &Path,
    recent: Option<&Path>,
    on: bool,
    keep: bool,
    limit: usize,
) -> Settled {
    if on {
        return match recent.map(|d| (d, files::save(file, d))) {
            Some((d, Ok(saved))) => {
                // its time is now: a moved file is the newest in Recent (a rename keeps the old
                // time, and the prune would drop it unseen)
                files::touch(&saved);
                crate::shared::history::recent::prune_recordings(d, limit);
                Settled::Moved
            }
            _ => {
                crate::log!("[opencircle] recording kept in {}", file.display());
                Settled::Kept
            }
        };
    }
    if keep {
        return Settled::Kept;
    }
    match std::fs::remove_file(file) {
        Ok(()) => Settled::Deleted,
        Err(e) => {
            crate::log!("[opencircle] recording could not be deleted: {e}");
            Settled::Kept
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Settled {
    Moved,
    Deleted,
    Kept,
}

impl App {
    /// Opens the simple trim player (C-03) for the current recording (video Play or audio expand).
    pub(crate) fn open_trim_player(&mut self) -> Task<Message> {
        let Some(file) = self.rec.file.clone() else {
            return Task::none();
        };
        // (a save that runs is never cancelled by opening the player: it says so instead)
        if self.save_runs() {
            return self.busy_toast();
        }
        files::mark_seen(&file);
        let audio_only = self.rec.bar.audio_only;
        self.rec.in_use = true;
        self.windows.pin_record_thumb();
        // Stop inline audio chip playback so the trim player owns audio output.
        if let Some(p) = &mut self.rec.player {
            p.pause();
            self.windows.sync_record_audio(false, p.position());
        }
        self.stop_trim_session();

        let dur = self
            .windows
            .record_thumb()
            .map(|t| t.duration)
            .unwrap_or_else(|| {
                self.rec
                    .clock
                    .elapsed(Instant::now().saturating_duration_since(self.rec.t0))
            });
        // (a length nobody could read: the whole file, handles locked until it is read)
        let mut tp = match dur.is_zero() {
            true => TrimPlayer::unknown(audio_only),
            false => TrimPlayer::new(audio_only, dur.max(Duration::from_secs(1))),
        };
        if audio_only {
            // Seed immediately from the chip's waveform (or quiet baseline), then decode 110 bars off the UI thread.
            tp.wave = if self.rec.wave.is_empty() {
                platform::audio::player::wave_bars(&[], trim_player::WAVE_BARS)
            } else {
                platform::audio::player::wave_bars(&self.rec.wave, trim_player::WAVE_BARS)
            };
            let (tx, rx) = std::sync::mpsc::channel();
            let path = file.clone();
            let _ = std::thread::Builder::new()
                .name("trim-wave".into())
                .spawn(move || {
                    let bars = platform::audio::player::waveform(&path, trim_player::WAVE_BARS);
                    let _ = tx.send(bars);
                });
            self.rec.trim_wave = Some(rx);
            self.rec.trim_audio = Some(Player::open(&file));
        } else {
            if let Some((w, h, px)) = &self.rec.poster {
                tp.frame = Some(iced::widget::image::Handle::from_rgba(*w, *h, px.clone()));
            }
            if let Some((_, _, w, h)) = self.rec.region {
                tp.resolution = Some((w, h));
            } else if self.rec.place.px.0 > 0 && self.rec.place.px.1 > 0 {
                tp.resolution = Some(self.rec.place.px);
            }
            self.rec.trim_video = Some(VideoPlayer::open(&file));
        }

        self.windows.record_place = self.rec.place;
        self.windows
            .show_trim_player(tp, self.rec.screen)
            .map(Message::Windows)
    }

    /// Handles UI and keyboard messages from the simple trim player.
    pub(crate) fn on_trim_player(&mut self, msg: trim_player::Msg) -> Task<Message> {
        if msg == trim_player::Msg::Drag {
            return match self.windows.trim_player_window() {
                Some(id) => crate::shared::widget::drag::start(id),
                None => Task::none(),
            };
        }
        let Some(tp) = self.windows.trim_player_mut() else {
            return Task::none();
        };
        let action = tp.update(msg);
        let range = tp.range;
        let audio_only = tp.audio_only;

        match action {
            trim_player::Action::None => Task::none(),
            trim_player::Action::TogglePlay => {
                if audio_only {
                    if let Some(p) = &mut self.rec.trim_audio {
                        if p.is_playing() {
                            p.pause();
                            if let Some(tp) = self.windows.trim_player_mut() {
                                tp.playing = false;
                            }
                        } else {
                            p.seek(range.playhead);
                            p.resume();
                            if let Some(tp) = self.windows.trim_player_mut() {
                                tp.playing = true;
                            }
                        }
                    }
                } else if let Some(v) = &mut self.rec.trim_video {
                    if v.is_playing() {
                        v.pause();
                        if let Some(tp) = self.windows.trim_player_mut() {
                            tp.playing = false;
                        }
                    } else {
                        v.seek(range.playhead);
                        v.play();
                        if let Some(tp) = self.windows.trim_player_mut() {
                            tp.playing = true;
                        }
                    }
                }
                Task::none()
            }
            trim_player::Action::Seek(to) => {
                if audio_only {
                    if let Some(p) = &mut self.rec.trim_audio {
                        p.seek(to);
                    }
                } else if let Some(v) = &mut self.rec.trim_video {
                    v.seek(to);
                }
                Task::none()
            }
            trim_player::Action::Cancel => {
                self.stop_trim_session();
                self.windows.close_trim_player().map(Message::Windows)
            }
            trim_player::Action::StopSaving => {
                self.stop_job();
                Task::none()
            }
            trim_player::Action::SaveCopy => {
                self.start_trim_save(false, range, audio_only, Cut::Copy)
            }
            // (nothing trimmed never gets here: the player answers None and the button is off)
            trim_player::Action::SaveTrimmed => {
                self.start_trim_save(true, range, audio_only, Cut::Copy)
            }
            trim_player::Action::SaveExact => {
                self.start_trim_save(true, range, audio_only, Cut::Exact)
            }
            trim_player::Action::Export(item) => {
                self.start_trim_save(false, range, audio_only, Write::Export(item))
            }
        }
    }

    fn start_trim_save(
        &mut self,
        replace_original: bool,
        range: trim::TrimRange,
        audio_only: bool,
        how: impl Into<Write>,
    ) -> Task<Message> {
        let how = how.into();
        let Some(src) = self.rec.file.clone() else {
            if let Some(tp) = self.windows.trim_player_mut() {
                tp.saving = None;
            }
            return self
                .windows
                .toast(t!(trim_failed), Tone::Error, None, 3200)
                .map(Message::Windows);
        };
        // Release open playback handles before replacing the original file (Windows locks open
        // files). A copy leaves it alone; a failed or stopped save reopens them.
        // (dropped by the worker, not here: closing a player can wait on its decoder or sound
        // device, and the window must never wait on that)
        let release = replace_original.then(|| {
            (
                self.rec.trim_video.take(),
                self.rec.trim_audio.take(),
                self.rec.player.take(),
            )
        });

        let target = match how {
            Write::Export(item) => match export_target(&src, item, audio_only) {
                Some(path) => path,
                None => {
                    crate::log!("[opencircle] export: there is no folder to save into");
                    if let Some(tp) = self.windows.trim_player_mut() {
                        tp.saving = None;
                    }
                    return (self.windows)
                        .toast(t!(export_failed), Tone::Error, None, 6000)
                        .map(Message::Windows);
                }
            },
            Write::Cut(_) if replace_original => src.clone(),
            // a copy goes where the user finds it: the save folder, not the hidden temp one
            Write::Cut(_) => match copy_target(&src, audio_only) {
                Some(path) => path,
                None => {
                    crate::log!("[opencircle] copy: there is no folder to save into");
                    if let Some(tp) = self.windows.trim_player_mut() {
                        tp.saving = None;
                    }
                    return (self.windows)
                        .toast(t!(trim_failed), Tone::Error, None, 6000)
                        .map(Message::Windows);
                }
            },
        };
        let target_dir = target.parent().map(Path::to_path_buf);
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancel_worker = cancel.clone();
        let (ptx, prx) = std::sync::mpsc::channel();
        let (dtx, drx) = std::sync::mpsc::channel();
        let start = range.start;
        let end = range.end;
        let _ = std::thread::Builder::new()
            .name("trim-encode".into())
            .spawn(move || {
                drop(release);
                let whole = range.is_full();
                let res = trim::run_safe_commit(
                    &target,
                    |tmp| {
                        let mut report = |p| {
                            let _ = ptx.send(p);
                        };
                        match how {
                            Write::Cut(cut) => platform::encode::save_cut(
                                cut,
                                whole,
                                &src,
                                tmp,
                                start,
                                end,
                                audio_only,
                                &cancel_worker,
                                &mut report,
                            ),
                            Write::Export(item) => match item.export() {
                                Some(kind) => platform::encode::export(
                                    kind,
                                    &src,
                                    tmp,
                                    start,
                                    end,
                                    &cancel_worker,
                                    &mut report,
                                ),
                                // "Save as MP4": the range as a new MP4, streams copied
                                None if item == Item::Mp4 => platform::encode::save_cut(
                                    Cut::Copy,
                                    whole,
                                    &src,
                                    tmp,
                                    start,
                                    end,
                                    audio_only,
                                    &cancel_worker,
                                    &mut report,
                                ),
                                None => Err(trim::WORKER_STOPPED.into()),
                            },
                        }
                    },
                    trim::commit_unless_stopped(&cancel_worker),
                );
                let _ = dtx.send(res);
            });
        self.rec.trim_job = Some(TrimJob {
            cancel,
            progress: prx,
            done: drx,
            replace_original,
            kept_duration: range.keeping(),
            export: match (how, replace_original) {
                (Write::Cut(_), true) => None,
                (how, _) => Some(ExportInfo {
                    folder: folder_short_label(target_dir.as_deref().unwrap_or(Path::new(""))),
                    widget: self.windows.trim_player().is_none(),
                    copy: matches!(how, Write::Cut(_)),
                }),
            },
        });
        Task::none()
    }

    fn tick_trim_player(&mut self) -> Task<Message> {
        // the result widget's menu knows whether another save runs
        let busy = self.save_runs();
        if let Some(t) = self.windows.record_thumb_mut()
            && t.busy != busy
        {
            t.busy = busy;
        }
        // (an export of the result widget runs with no player open)
        if self.windows.trim_player().is_none() && self.rec.trim_job.is_none() {
            return Task::none();
        }
        // 1. Poll 110-bar audio waveform decode
        if let Some(rx) = &self.rec.trim_wave
            && let Ok(bars) = rx.try_recv()
        {
            self.rec.trim_wave = None;
            if let Some(tp) = self.windows.trim_player_mut() {
                tp.wave = bars;
            }
        }
        // 2. Poll audio player
        if let Some(p) = &mut self.rec.trim_audio {
            if p.is_opening() {
                match p.poll_open() {
                    Open::Loading => {}
                    Open::Ready => {
                        // Start paused in the trim player until the user presses Play.
                        p.pause();
                        if let Some(tp) = self.windows.trim_player() {
                            p.seek(tp.range.playhead);
                        }
                    }
                    Open::Failed(e) => {
                        crate::log!("[opencircle] trim audio open failed: {e}");
                        self.rec.trim_audio = None;
                    }
                }
            } else if p.is_playing() {
                let pos = p.position();
                let finished = p.poll_finished();
                if let Some(tp) = self.windows.trim_player_mut() {
                    if finished || pos >= tp.range.end {
                        p.pause();
                        p.seek(tp.range.start);
                        tp.playing = false;
                        tp.range.playhead = tp.range.start;
                    } else {
                        tp.range.playhead = pos.clamp(tp.range.start, tp.range.end);
                    }
                }
            }
        }
        // 3. Poll video player
        if let Some(v) = &mut self.rec.trim_video {
            match v.poll_open() {
                Open::Loading => {}
                Open::Ready => {
                    if let Some((w, h, rgba)) = v.poll_frame()
                        && let Some(tp) = self.windows.trim_player_mut()
                    {
                        // the stream's real size, not the screen it was recorded on (a
                        // leftover has no region, and the pointer's screen is a guess)
                        // (the frame itself may be scaled down to the preview)
                        tp.resolution = Some(v.source_size().unwrap_or((w, h)));
                        tp.frame = Some(iced::widget::image::Handle::from_rgba(w, h, rgba));
                    }
                    if v.is_playing() {
                        let pos = v.position();
                        let finished = v.poll_finished();
                        if let Some(tp) = self.windows.trim_player_mut() {
                            if finished || pos >= tp.range.end {
                                v.pause();
                                v.seek(tp.range.start);
                                tp.playing = false;
                                tp.range.playhead = tp.range.start;
                            } else {
                                tp.range.playhead = pos.clamp(tp.range.start, tp.range.end);
                            }
                        }
                    }
                }
                Open::Failed(e) => {
                    crate::log!("[opencircle] trim video open failed: {e}");
                    self.rec.trim_video = None;
                    if e == platform::encode::NO_H264 {
                        return self
                            .windows
                            .toast(trim_failure_words(&e), Tone::Error, None, 8000)
                            .map(Message::Windows);
                    }
                }
            }
        }
        // 4. Poll background trim save job
        let mut finished_job = None;
        let mut finished_export: Option<(String, bool)> = None;
        if let Some(job) = &self.rec.trim_job {
            let mut latest_p = None;
            while let Ok(p) = job.progress.try_recv() {
                latest_p = Some(p);
            }
            if let Some(p) = latest_p {
                if let Some(tp) = self.windows.trim_player_mut() {
                    tp.saving = Some(p);
                }
                if job.export.as_ref().is_some_and(|e| e.widget)
                    && let Some(t) = self.windows.record_thumb_mut()
                {
                    t.saving = Some(p);
                }
            }
            match job.done.try_recv() {
                Ok(res) => {
                    finished_job = Some((res, job.replace_original, job.kept_duration));
                    finished_export = job.export.as_ref().map(|e| (e.folder.clone(), e.copy));
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    finished_job = Some((
                        Err(trim::WORKER_STOPPED.into()),
                        job.replace_original,
                        job.kept_duration,
                    ));
                    finished_export = job.export.as_ref().map(|e| (e.folder.clone(), e.copy));
                }
            }
        }
        match finished_job {
            Some((res, replace_original, kept_duration)) => {
                self.finish_trim_job(res, replace_original, kept_duration, finished_export)
            }
            None => Task::none(),
        }
    }

    /// Stop on a running save: it is asked to stop, and the job stays. Its answer comes on the
    /// beat like any save's: stopped (the player or the widget is back), or, if it had already
    /// committed in that instant, the file is written / replaced and says so: a save that is done
    /// is reported, never dropped.
    fn stop_job(&mut self) {
        if let Some(job) = &self.rec.trim_job {
            job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// A background save ended with `res` (`export`: the folder it wrote into and whether it was
    /// a copy, when it was one): the widgets say what happened. Also what a Stop pressed just
    /// after the commit runs (`stop_job`): a save that is done is reported, never dropped.
    fn finish_trim_job(
        &mut self,
        res: Result<PathBuf, String>,
        replace_original: bool,
        kept_duration: Duration,
        finished_export: Option<(String, bool)>,
    ) -> Task<Message> {
        self.rec.trim_job = None;
        // an export ends where it started: the player stays open (a second export works),
        // the widget's status line goes back; the words name the folder, or say it failed
        let copy_in = finished_export.as_ref().filter(|(_, copy)| *copy).cloned();
        if let Some((folder, false)) = finished_export {
            if let Some(tp) = self.windows.trim_player_mut() {
                tp.saving = None;
                tp.exporting = false;
            }
            if let Some(t) = self.windows.record_thumb_mut() {
                t.saving = None;
                t.busy = false;
            }
            return match res {
                Ok(_) => (self.windows)
                    .toast(
                        &t!(rec_saved_in).replace("{}", &folder),
                        Tone::Neutral,
                        None,
                        4000,
                    )
                    .map(Message::Windows),
                Err(why) if why == trim::CANCELLED => Task::none(),
                Err(why) => {
                    crate::log!("[opencircle] export failed: {why}");
                    (self.windows)
                        .toast(t!(export_failed), Tone::Error, None, 6000)
                        .map(Message::Windows)
                }
            };
        }
        match res {
            Ok(saved_path) => {
                if replace_original {
                    // the file's own length: a keyframe cut starts up to a GOP before the
                    // handle, so it is longer than `end - start` (the next trim must map
                    // its timeline on the real file; `kept` also feeds a later `record_show`)
                    let read = length::of_file(&saved_path);
                    let real = read.unwrap_or(kept_duration);
                    self.rec.kept = Some(real);
                    if read.is_none() {
                        // (a .webm: its header does not say; the planned length stands until
                        // the streams are read)
                        self.rec.length_probe =
                            Some((saved_path.clone(), length_probe_of(saved_path.clone())));
                    }
                    if let Some(thumb) = self.windows.record_thumb_mut() {
                        thumb.duration = real;
                        thumb.play_pos = Duration::ZERO;
                        thumb.playing = false;
                    }
                    if !self.rec.bar.audio_only {
                        self.rec.poster_probe = Some(poster_of(saved_path.clone()));
                    }
                    if self.rec.bar.audio_only {
                        self.rec.wave_for = Some(saved_path.clone());
                        let wave = self.record_wave_task(saved_path);
                        self.stop_trim_session();
                        return Task::batch([
                            self.windows.close_trim_player().map(Message::Windows),
                            self.windows
                                .toast(t!(trim_saved), Tone::Neutral, None, 2200)
                                .map(Message::Windows),
                            wave,
                        ]);
                    }
                }
                self.stop_trim_session();
                // a copy names the folder it landed in
                let (said, ms) = match copy_in {
                    Some((folder, _)) => (t!(rec_saved_in).replace("{}", &folder), 4000),
                    None => (t!(trim_saved).to_string(), 2200),
                };
                return Task::batch([
                    self.windows.close_trim_player().map(Message::Windows),
                    self.windows
                        .toast(&said, Tone::Neutral, None, ms)
                        .map(Message::Windows),
                ]);
            }
            Err(why) => {
                if let Some(tp) = self.windows.trim_player_mut() {
                    tp.saving = None;
                }
                self.reopen_trim_playback();
                if why != trim::CANCELLED {
                    crate::log!("[opencircle] trim save failed: {why}");
                    return self
                        .windows
                        .toast(trim_failure_words(&why), Tone::Error, None, 6000)
                        .map(Message::Windows);
                }
            }
        }
        Task::none()
    }

    /// Puts the trimmed video's first frame on the result widget as its poster.
    fn tick_poster_probe(&mut self) {
        let Some(rx) = &self.rec.poster_probe else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok((w, h, rgba))) => self.set_poster(w, h, rgba),
            Ok(Err(e)) => {
                crate::log!("[opencircle] poster after trim failed: {e}");
                self.rec.poster_probe = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.rec.poster_probe = None,
        }
    }

    /// The offered file's length, once the worker has read it: the widget and the next export
    /// or trim use it.
    fn tick_length_probe(&mut self) {
        let Some((file, rx)) = &self.rec.length_probe else {
            return;
        };
        let found = match rx.try_recv() {
            Ok(found) => found,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => None,
        };
        let same = self.rec.file.as_ref() == Some(file);
        self.rec.length_probe = None;
        match found {
            Some(len) if same => {
                self.rec.kept = Some(len);
                if let Some(t) = self.windows.record_thumb_mut() {
                    t.duration = len;
                }
                // an open trim view gets its timeline now (its handles were locked)
                if let Some(tp) = self.windows.trim_player_mut() {
                    tp.set_length(len);
                }
            }
            _ => crate::log!("[opencircle] offered recording: length unknown, cut whole"),
        }
    }

    /// The result widget's poster, now (and for the next time it is shown).
    fn set_poster(&mut self, w: u32, h: u32, rgba: Vec<u8>) {
        // cover-cropped to the poster box like the first one: a frame of another shape
        // (an 800x660 recording) would else be drawn over the widget's buttons
        let (w, h, rgba) = crate::features::snip::record::session::downscale_poster(&rgba, w, h);
        self.rec.poster_probe = None;
        if let Some(t) = self.windows.record_thumb_mut() {
            t.poster = Some(iced::widget::image::Handle::from_rgba(w, h, rgba.clone()));
        }
        self.rec.poster = Some((w, h, rgba));
    }

    /// The trim player's own playback again, after a save that was stopped or failed released it.
    /// (The audio chip's player opens itself on its next Play.)
    fn reopen_trim_playback(&mut self) {
        let (Some(file), true) = (self.rec.file.clone(), self.windows.trim_player().is_some())
        else {
            return;
        };
        match self.rec.bar.audio_only {
            true if self.rec.trim_audio.is_none() => {
                self.rec.trim_audio = Some(Player::open(&file));
            }
            false if self.rec.trim_video.is_none() => {
                self.rec.trim_video = Some(VideoPlayer::open(&file));
            }
            _ => {}
        }
    }

    fn stop_trim_session(&mut self) {
        if let Some(job) = self.rec.trim_job.take() {
            job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        // closed off the UI thread: a player's close can wait on its decoder
        let players = (self.rec.trim_video.take(), self.rec.trim_audio.take());
        let _ = std::thread::Builder::new()
            .name("trim-release".into())
            .spawn(move || drop(players));
        self.rec.trim_wave = None;
    }
}

/// The range an export of the result widget covers: the whole recording of `len`. A length that
/// is not known (0:00) is "to the end of the file", never a guessed second; a GIF there is the
/// first stretch its own rule allows (`gif_clip::MAX_LEN`).
fn export_range(len: Duration, item: Item) -> trim::TrimRange {
    match (len.is_zero(), item) {
        (false, _) => trim::TrimRange::full(len),
        (true, Item::Gif) => trim::TrimRange::full(platform::encode::gif_clip::MAX_LEN),
        (true, _) => trim::TrimRange::full(length::OPEN_END),
    }
}

/// Where an export of `src` is written: the save folder of the recordings (where Save puts a
/// recording), under the stamped name with the row's suffix, never over a file.
fn export_target(src: &Path, item: Item, audio_only: bool) -> Option<PathBuf> {
    let name = export_menu::file_name(&crate::features::circle::stamped_name(""), item, src);
    // the sound alone is a sound file wherever it comes from: the sound's folder
    save_slot(audio_only || item == Item::SoundOnly, &name)
}

/// Where the trim view's "Save as copy" of `src` is written: the same folder, `<stamp>-trimmed.<ext>`.
fn copy_target(src: &Path, audio_only: bool) -> Option<PathBuf> {
    let ext = src
        .extension()
        .map_or("mp4".into(), |e| e.to_string_lossy());
    save_slot(
        audio_only,
        &format!(
            "{}-trimmed.{ext}",
            crate::features::circle::stamped_name("")
        ),
    )
}

/// A free path called `name` (or a numbered one) in the save folder of the recordings: the
/// sound's (Music) for an audio recording, the video's for the rest.
fn save_slot(audio_only: bool, name: &str) -> Option<PathBuf> {
    let rc = crate::shared::config::current().snip.recording;
    let dir = files::save_folder(audio_only, &rc).or_else(tools::save_folder)?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(files::free_name(&dir, name))
}

/// What a failed trim says: the decoder hint when no H.264 decoder is installed, else the plain
/// failure.
fn trim_failure_words(why: &str) -> &'static str {
    match why == platform::encode::NO_H264 {
        true => t!(rec_err_h264),
        false => t!(trim_failed),
    }
}

/// The microphone Settings chose (by device id) among `ids`, else the first (the system default
/// is listed first); `None` when there is none.
fn chosen_mic(ids: &[String], wanted: &str) -> Option<usize> {
    (!ids.is_empty()).then(|| ids.iter().position(|id| id == wanted).unwrap_or(0))
}

#[cfg(test)]
#[path = "record_fix/tests.rs"]
mod fix_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::platform::tray::REC_SHOWN;
    use record_bar::Msg as B;

    /// A stopped save answers on the beat: polled, never a fixed wait.
    fn beat_until_job_ends(app: &mut App) {
        let mut at = app.rec.last_beat;
        let deadline = Instant::now() + Duration::from_secs(20);
        while app.rec.trim_job.is_some() && Instant::now() < deadline {
            at += Duration::from_millis(50);
            let _ = app.on_record_tick(at);
            std::thread::yield_now();
        }
        assert!(app.rec.trim_job.is_none(), "the stopped save ended");
    }

    fn app() -> App {
        App::idle(iced::window::Id::unique())
    }

    /// B-12: countdown off, a message up: it leaves first and the recording starts after.
    #[cfg(not(windows))]
    #[test]
    fn b12_with_no_countdown_a_message_leaves_before_the_recording() {
        for said in [true, false] {
            let mut app = app();
            let _ = app.record_event(Event::StartVideo, Instant::now());
            app.rec.bar.countdown = 0;
            if said {
                let _ = app.windows.toast("Saved", true, None, 60_000);
            }
            let _ = app.on_record_bar(B::Record);
            assert!(app.windows.toasts().is_empty());
            if said {
                assert!(app.rec.state.is_counting(), "{:?}", app.rec.state);
                let _ = app.update(Message::RecStart);
            }
            assert_eq!(app.rec.state, State::Recording { audio_only: false });
        }
    }

    /// B-12, through the app's own messages: no message opens while a video records, and it
    /// is shown once it stops.
    #[cfg(not(windows))]
    #[test]
    fn b12_messages_wait_while_a_video_records() {
        use crate::app::windows::Msg as W;
        let mut app = app();
        let _ = app.record_event(Event::StartVideo, Instant::now());
        let _ = app.update(Message::Windows(W::Record(B::Record)));
        assert_eq!(app.rec.state, State::Recording { audio_only: false });
        let _ = app.windows.toast("Copied", true, None, 60_000);
        assert!(app.windows.toasts().is_empty(), "recording");
        let _ = app.update(Message::Windows(W::Record(B::Stop)));
        assert!(app.windows.toasts().iter().any(|(t, _)| t == "Copied"));
    }

    fn bar_phase(app: &App) -> Option<Phase> {
        app.windows.record_bar().map(|b| b.phase)
    }

    /// Starts a video recording of an area (a bar on every OS) and presses Record.
    fn recording(app: &mut App) {
        let _ = app.record_start_on(false, Target::Area, true);
        assert_eq!(bar_phase(app), Some(Phase::Ready));
        let _ = app.on_record_bar(B::Record);
        assert_eq!(app.rec.state, State::Recording { audio_only: false });
    }

    /// R02-11: Record then Stop, with the fake recorder, opens the S2 thumbnail and the bar goes.
    #[test]
    fn r02_11_record_then_stop_opens_the_thumbnail() {
        let mut app = app();
        recording(&mut app);
        assert_eq!(bar_phase(&app), Some(Phase::Recording));
        let _ = app.on_record_bar(B::Stop);
        assert_eq!(app.rec.state, State::Result { audio_only: false });
        assert_eq!(app.rec.fake.log, [Effect::Begin, Effect::Flush]);
        assert!(app.windows.record_bar().is_none(), "the bar is gone");
        let thumb = app.windows.record_thumb().expect("the thumbnail is open");
        assert!(!thumb.audio_only);
    }

    /// R02-12: audio only starts at once (no pick) and ends in the small waveform chip.
    #[test]
    fn r02_12_audio_ends_in_the_chip() {
        let mut app = app();
        let _ = app.record_start_on(true, Target::Area, true);
        assert_eq!(bar_phase(&app), Some(Phase::Recording));
        let _ = app.on_record_bar(B::Stop);
        let thumb = app.windows.record_thumb().expect("the chip");
        assert!(thumb.audio_only && !thumb.wave.is_empty());
    }

    /// R02-13: the timer counts while recording, stands still while paused, goes on after.
    #[test]
    fn r02_13_the_timer_stops_while_paused() {
        let mut app = app();
        recording(&mut app);
        let t0 = app.rec.t0;
        let at = |s| t0 + Duration::from_secs(s);
        let shown = |app: &App| app.windows.record_bar().unwrap().elapsed;
        let _ = app.on_record_tick(at(5));
        let five = shown(&app);
        assert!(
            five > Duration::from_secs(4) && five <= Duration::from_secs(5),
            "{five:?}"
        );
        let _ = app.record_event(Event::Pause, at(5));
        let _ = app.on_record_tick(at(20));
        assert_eq!((bar_phase(&app), shown(&app)), (Some(Phase::Paused), five));
        let _ = app.record_event(Event::Resume, at(20));
        let _ = app.on_record_tick(at(23));
        assert_eq!(shown(&app), five + Duration::from_secs(3));
    }

    /// R02-14: the thumbnail slides away by itself after its time, but not while the pointer is on it.
    #[test]
    fn r02_14_the_thumbnail_slides_away_unless_hovered() {
        let mut app = app();
        recording(&mut app);
        let _ = app.on_record_bar(B::Stop);
        let t0 = Instant::now();
        app.rec.last_beat = t0;
        let _ = app.on_record_result(thumb::Msg::Hover(true));
        let _ = app.on_record_tick(t0 + thumb::SLIDE * 2);
        assert!(app.windows.record_thumb().is_some(), "held while hovered");
        let _ = app.on_record_result(thumb::Msg::Hover(false));
        let _ = app.on_record_tick(t0 + thumb::SLIDE * 4);
        assert!(app.windows.record_thumb().is_none());
        assert_eq!(app.rec.state, State::Idle);
    }

    /// R02-15: the bin discards (the temp file goes). R04C: Esc neither stops nor asks anything
    /// while recording or paused.
    #[test]
    fn r02_15_discard_and_esc_does_nothing_while_recording() {
        let mut app = app();
        recording(&mut app);
        let _ = app.record_esc();
        assert_eq!(app.rec.state, State::Recording { audio_only: false });
        let _ = app.on_record_bar(B::Pause);
        let _ = app.record_esc();
        assert_eq!(app.rec.state, State::Paused { audio_only: false });
        assert!(app.rec.fake.log.iter().all(|e| *e != Effect::Flush));
        let _ = app.on_record_bar(B::Resume);
        let _ = app.on_record_bar(B::Discard);
        assert_eq!(app.rec.state, State::Idle);
        assert!(app.windows.record_bar().is_none() && app.windows.record_thumb().is_none());
        assert_eq!(app.rec.fake.log.last(), Some(&Effect::DeleteTemp));
    }

    /// U-A: a share the desktop never answered ends the attempt on the error card; Stop, the bin
    /// and Esc each clear that card (the bar was frozen at 02:00 with nothing to press), and the
    /// card says the desktop did not answer.
    #[test]
    fn u_a_an_unanswered_share_ends_cleanly_and_every_exit_clears_it() {
        use crate::shared::platform::capture::NO_ANSWER;
        for exit in [0, 1, 2] {
            let mut a = app();
            recording(&mut a);
            a.rec.real = Some(Real::with_fault(
                Fault::NoFrames,
                &format!("Wayland screen cast: {NO_ANSWER}"),
            ));
            let _ = a.on_record_tick(Instant::now());
            assert_eq!(a.rec.state, State::Error(Fault::Refused));
            assert!(a.rec.bar.note.contains(NO_ANSWER));
            let _ = match exit {
                0 => a.on_record_bar(B::Stop),
                1 => a.on_record_bar(B::Discard),
                _ => a.record_esc(),
            };
            assert_eq!(a.rec.state, State::Idle, "exit {exit}");
            assert!(a.windows.record_bar().is_none(), "exit {exit}: bar closed");
        }
    }

    /// U-A: Esc (and the bin) end a recording still waiting for the desktop's share dialog: a
    /// source that never answers must not hold the bar.
    #[test]
    fn u_a_esc_ends_a_recording_the_desktop_has_not_answered() {
        let mut a = app();
        recording(&mut a);
        a.rec.real = Some(Real::with_silent_source());
        assert!(a.rec.real.as_ref().unwrap().waiting());
        let _ = a.record_esc();
        assert_eq!(a.rec.state, State::Idle);
        assert!(a.windows.record_bar().is_none());
    }

    /// R02-16: no microphone: the error card; "Record without microphone" starts again with it off.
    #[test]
    fn r02_16_a_missing_microphone_can_be_recorded_without() {
        let mut app = app();
        let _ = app.record_start_on(false, Target::Area, true);
        app.rec.fake.fail_start = Some(Fault::Mic);
        let _ = app.on_record_bar(B::Record);
        assert_eq!(bar_phase(&app), Some(Phase::Error(Fault::Mic)));
        let _ = app.on_record_bar(B::Fix);
        assert_eq!(app.rec.bar.mic, None);
        assert_eq!(bar_phase(&app), Some(Phase::Ready), "the pick comes again");
    }

    /// R02-17: "Off" in the device list mutes, a microphone unmutes.
    #[test]
    fn r02_17_off_mutes_and_a_microphone_unmutes() {
        let mut app = app();
        recording(&mut app);
        app.rec.bar.mics = vec!["Mic".into()];
        let _ = app.on_record_bar(B::Mic(None));
        assert!(app.windows.record_bar().unwrap().muted);
        let _ = app.on_record_bar(B::Mic(Some(0)));
        assert!(!app.windows.record_bar().unwrap().muted);
    }

    /// P-07 A: a video that cannot be opened for want of a decoder says so in a toast; a save
    /// that fails for it says the same, any other failure says the plain one.
    #[test]
    fn p07_a_the_decoder_hint_reaches_the_user_on_play_and_save() {
        let hint = t!(rec_err_h264);
        assert_eq!(trim_failure_words(platform::encode::NO_H264), hint);
        assert_eq!(
            trim_failure_words("the recording gave no picture"),
            t!(trim_failed)
        );
        let shown = |a: &App, words: &str| a.windows.toasts().iter().any(|(w, _)| w == words);
        // Play: the player's open fails with the decoder words
        let mut a = app();
        recording(&mut a);
        let _ = a.on_record_bar(B::Stop);
        a.rec.file = Some(PathBuf::from("/nowhere/p07a.mp4"));
        let _ = a.on_record_result(thumb::Msg::Play);
        a.rec.trim_video = Some(VideoPlayer::failed_for_test(platform::encode::NO_H264));
        let _ = a.on_record_tick(a.rec.last_beat + Duration::from_millis(250));
        assert!(shown(&a, hint), "{:?}", a.windows.toasts());
        assert!(a.rec.trim_video.is_none());
        // Save trimmed: the job ends with the decoder words, then with another failure
        for (why, want) in [
            (platform::encode::NO_H264, hint),
            ("the recording gave no picture", t!(trim_failed)),
        ] {
            let mut a = app();
            recording(&mut a);
            let _ = a.on_record_bar(B::Stop);
            a.rec.file = Some(PathBuf::from("/nowhere/p07a.mp4"));
            let _ = a.on_record_result(thumb::Msg::Play);
            let (_p, progress) = std::sync::mpsc::channel();
            let (done, done_rx) = std::sync::mpsc::channel();
            done.send(Err(why.to_string())).unwrap();
            a.rec.trim_job = Some(TrimJob {
                cancel: Default::default(),
                progress,
                done: done_rx,
                replace_original: true,
                kept_duration: Duration::from_secs(1),
                export: None,
            });
            let _ = a.on_record_tick(a.rec.last_beat + Duration::from_millis(250));
            assert!(shown(&a, want), "{why}: {:?}", a.windows.toasts());
        }
    }

    /// P-07 B: with the tray as the bar, an Encoder start failure is also a window (the toast
    /// with the hint) and the tray no longer shows the running "● 00:00".
    #[test]
    fn p07_b_a_tray_start_failure_reaches_the_user() {
        REC_SHOWN.with_borrow_mut(Vec::clear);
        let mut app = app();
        let _ = app.record_start_on(false, Target::WholeScreen, false);
        app.rec.fake.fail_start = Some(Fault::Encoder);
        let _ = app.on_record_bar(B::Record);
        assert_eq!(app.rec.state, State::Error(Fault::Encoder));
        // (the real recorder sets the note before the failure event; the fake cannot)
        app.rec.bar.note = "install the PipeWire plugin".into();
        app.rec.err_seen = false;
        let hints = |a: &App| {
            a.windows
                .toasts()
                .iter()
                .filter(|(w, _)| w.contains("PipeWire"))
                .count()
        };
        let _ = app.record_show(Instant::now());
        assert_eq!(hints(&app), 1, "{:?}", app.windows.toasts());
        // later updates of the same error (mic, mute, the beat) do not show it again
        app.rec.tray = None;
        let _ = app.record_show(Instant::now());
        app.rec.bar.muted = !app.rec.bar.muted;
        let _ = app.record_show(Instant::now());
        assert_eq!(hints(&app), 1, "{:?}", app.windows.toasts());
        let (label, _) = REC_SHOWN
            .with_borrow(|s| s.last().cloned())
            .flatten()
            .expect("the tray's state");
        assert!(!label.contains('●') && !label.contains("00:0"), "{label}");
    }

    /// R02-18 (Q1): where the window cannot be kept out of a whole-screen recording, no bar
    /// opens: the tray shows the dot and the time, its rows follow the state, and it is put
    /// back when the recording ends. An area keeps the bar.
    #[test]
    fn r02_18_the_tray_is_the_bar_where_the_screen_is_recorded_whole() {
        REC_SHOWN.with_borrow_mut(Vec::clear);
        let mut app = app();
        let _ = app.record_start_on(false, Target::WholeScreen, false);
        let _ = app.on_record_bar(B::Record);
        assert!(
            app.windows.record_bar().is_none(),
            "no window to be recorded"
        );
        let shown = |i: usize| REC_SHOWN.with_borrow(|s| s[i].clone());
        let (label, rows) = shown(REC_SHOWN.with_borrow(Vec::len) - 1).expect("the tray's state");
        assert!(label.starts_with("● 00:0"), "{label}");
        let kinds: Vec<Row> = rows.iter().map(|(r, _)| *r).collect();
        assert_eq!(
            kinds,
            [Row::Pause, Row::Stop, Row::Discard, Row::Mic, Row::Device]
        );
        let _ = app.on_record_row(Row::Pause);
        assert_eq!(app.rec.state, State::Paused { audio_only: false });
        let _ = app.on_record_row(Row::Stop);
        assert!(app.windows.record_thumb().is_some());
        assert_eq!(
            REC_SHOWN.with_borrow(|s| s.last().cloned()),
            Some(None),
            "the tray is put back"
        );
        // an area keeps the bar even there
        let _ = app.record_start_on(false, Target::Area, false);
        assert!(app.windows.record_bar().is_some());
    }

    /// U-4: a whole-screen recording that waits for its key looks ready, not running.
    #[test]
    fn u4_a_recording_that_waits_for_the_key_shows_no_timer() {
        REC_SHOWN.with_borrow_mut(Vec::clear);
        let mut app = app();
        let _ = app.record_start_on(false, Target::WholeScreen, false);
        let (label, rows) =
            (REC_SHOWN.with_borrow(|s| s.last().cloned()).flatten()).expect("the tray's state");
        assert_eq!(rows[0].0, Row::Record);
        assert!(!label.contains("00:00") && !label.contains('●'), "{label}");
        assert!(!crate::shared::platform::tray::running(Some(&(
            label, rows
        ))));
    }

    /// U-1: the silent-mic card never opens over an area that would film it: below the bar,
    /// else above it, else not at all (and then it is said after Stop, once).
    #[cfg(not(windows))]
    #[test]
    fn u1_the_silent_mic_card_is_not_filmed() {
        let screen = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(1920.0, 1080.0));
        let area = |y, height| {
            iced::Rectangle::new(iced::Point::new(99.0, y), iced::Size::new(1002.0, height))
        };
        for (area, card) in [
            (area(40.0, 300.0), true),
            (area(500.0, 540.0), true), // the bar above it: free space above the bar
            (area(100.0, 860.0), false),
        ] {
            let mut app = app();
            let mut bar = crate::features::snip::screens::record_bar::Bar::new(false);
            bar.phase = Phase::Recording;
            bar.mic_silent = true;
            app.windows.record_work = screen;
            let _ = app.windows.show_record_bar(bar, screen, Some(area));
            let shown = app.windows.record_bar().expect("the bar");
            assert_eq!(shown.shows_silent_card(), card, "{area:?}");
            let at = app.windows.record_bar_at().expect("placed");
            let window = iced::Rectangle::new(at, shown.size());
            assert!(!area.intersects(&window), "{window:?} over {area:?}");
            assert_eq!(app.windows.mic_unheard, !card);
            app.rec.state = State::Result { audio_only: false };
            let _ = app.record_show(Instant::now());
            assert!(!app.windows.mic_unheard);
            let said = app.windows.toasts().len();
            assert_eq!(said, usize::from(!card), "{area:?}");
        }
    }

    /// U-3: the record bar takes keys while it waits (Esc ends the start), not once it
    /// records.
    #[cfg(target_os = "linux")]
    #[test]
    fn u3_the_record_bar_takes_keys_until_the_recording_starts() {
        use crate::shared::platform::windows::{ACTIVATABLE, NO_ACTIVATED};
        let screen = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(1416.0, 780.0));
        let mut app = app();
        let mut bar = crate::features::snip::screens::record_bar::Bar::new(false);
        let _ = app.windows.show_record_bar(bar.clone(), screen, None);
        let id = app.windows.record_bar_window().expect("the bar");
        let count = |list: &[iced::window::Id]| list.iter().filter(|&&i| i == id).count();
        assert_eq!(ACTIVATABLE.with(|s| count(&s.borrow())), 1);
        let locked = NO_ACTIVATED.with(|s| count(&s.borrow()));
        bar.phase = Phase::Recording;
        let _ = app.windows.show_record_bar(bar, screen, None);
        assert_eq!(NO_ACTIVATED.with(|s| count(&s.borrow())), locked + 1);
    }

    /// U-4: the 3, 2, 1 shows its count in the tray, not the key to press.
    #[test]
    fn u4_the_tray_shows_the_countdown() {
        REC_SHOWN.with_borrow_mut(Vec::clear);
        let mut app = app();
        let _ = app.record_start_on(false, Target::WholeScreen, false);
        app.rec.state = State::Countdown(3);
        let _ = app.record_show(Instant::now());
        let label = |()| REC_SHOWN.with_borrow(|s| s.last().cloned().flatten().expect("tray").0);
        assert_eq!(label(()), "3");
        app.rec.state = State::Countdown(2);
        let _ = app.record_show(Instant::now());
        assert_eq!(label(()), "2");
    }

    /// R02-19: a fault while recording keeps what there is for a full disk, shows the card for a mic.
    #[test]
    fn r02_19_a_full_disk_keeps_the_recording() {
        let mut app = app();
        recording(&mut app);
        let _ = app.record_fault(Fault::DiskLow);
        assert!(app.windows.record_thumb().is_some(), "what we have is kept");
    }

    /// R02-23: a fault in the middle of a recording keeps what was recorded (the thumbnail
    /// opens, nothing is deleted); a fault before it shows the card, whose exits delete nothing real.
    #[test]
    fn r02_23_a_fault_mid_recording_keeps_the_file() {
        for fault in [Fault::Mic, Fault::Refused] {
            let mut app = app();
            recording(&mut app);
            let _ = app.record_fault(fault);
            assert_eq!(app.rec.state, State::Result { audio_only: false });
            assert_eq!(
                app.rec.fake.log,
                [Effect::Begin, Effect::Flush],
                "{fault:?}"
            );
            assert!(app.windows.record_thumb().is_some());
        }
        // before the first frame: the card, and leaving it runs the (harmless) cleanup
        let mut app = app();
        let _ = app.record_start_on(false, Target::Area, true);
        let _ = app.record_fault(Fault::Mic);
        assert_eq!(app.rec.state, State::Error(Fault::Mic));
        let _ = app.on_record_bar(B::Cancel);
        assert_eq!(app.rec.fake.log, [Effect::DeleteTemp]);
    }

    /// P-06: a source that failed before its first frame is a start failure (the card, the
    /// file deleted, no thumbnail); so is the portal's Cancel (F3); a late end still stops.
    #[test]
    fn p06_an_early_source_error_or_a_cancel_is_a_start_failure() {
        let mut a = app();
        recording(&mut a);
        let _ = a.record_fault(Fault::NoFrames);
        assert_eq!(a.rec.state, State::Error(Fault::Refused));
        assert_eq!(a.rec.fake.log, [Effect::Begin, Effect::DeleteTemp]);
        assert!(a.windows.record_thumb().is_none());
        let mut a = app();
        recording(&mut a);
        let _ = a.record_fault(Fault::Cancelled);
        // F3: the dialog's Cancel shows the Refused card too (it used to end silently)
        assert_eq!(a.rec.state, State::Error(Fault::Refused));
        assert_eq!(a.rec.fake.log, [Effect::Begin, Effect::DeleteTemp]);
        assert!(a.windows.record_thumb().is_none());
        let mut a = app();
        recording(&mut a);
        let _ = a.record_fault(Fault::StreamEnded);
        assert_eq!(a.rec.state, State::Result { audio_only: false });
        assert!(a.windows.record_thumb().is_some());
    }

    /// P-06: the tick that finds the session's early fault copies its reason onto the card
    /// (under the translated hint), deletes the file and shows no thumbnail; the reason is gone
    /// with the next attempt and never shows on another Refused card.
    #[test]
    fn p06_the_tick_puts_the_reason_on_the_card_and_it_does_not_stay() {
        let mut a = app();
        recording(&mut a);
        a.rec.real = Some(Real::with_fault(
            Fault::NoFrames,
            "the area is off the shared screens",
        ));
        let _ = a.on_record_tick(Instant::now());
        assert_eq!(a.rec.state, State::Error(Fault::Refused));
        assert!(a.windows.record_thumb().is_none());
        let hint = a.rec.bar.with_reason(Fault::Refused, t!(rec_err_refused_d));
        assert_eq!(
            hint,
            format!(
                "{}\nthe area is off the shared screens",
                t!(rec_err_refused_d)
            )
        );
        // a new attempt starts without the old reason
        a.rec.real = None;
        let _ = a.record_event(Event::StartVideo, Instant::now());
        assert_eq!(a.rec.bar.note, "");
        let plain = a.rec.bar.with_reason(Fault::Refused, t!(rec_err_refused_d));
        assert_eq!(
            plain,
            t!(rec_err_refused_d),
            "a plain refusal says only the hint"
        );
        // F3: the Cancel of the portal dialog is the Refused card, with no reason of its own
        let mut a = app();
        recording(&mut a);
        a.rec.real = Some(Real::with_fault(Fault::Cancelled, ""));
        let _ = a.on_record_tick(Instant::now());
        assert_eq!(a.rec.state, State::Error(Fault::Refused));
        assert!(a.windows.record_thumb().is_none());
        assert_eq!(a.rec.bar.note, "");
    }

    /// R02-24: in the tray (whole screen), Error has rows and a press on them leaves the state;
    /// Ready has Record / Cancel.
    #[test]
    fn r02_24_the_tray_has_a_way_out_of_every_card() {
        let rows = || {
            let last = REC_SHOWN.with_borrow(|s| s.last().cloned());
            last.flatten()
                .map(|(_, r)| r.into_iter().map(|(r, _)| r).collect::<Vec<_>>())
        };
        REC_SHOWN.with_borrow_mut(Vec::clear);
        let mut app = app();
        let _ = app.record_start_on(false, Target::WholeScreen, false);
        assert_eq!(rows(), Some(vec![Row::Record, Row::Cancel]));
        let _ = app.on_record_row(Row::Record);
        let _ = app.on_record_row(Row::Stop);
        assert!(app.windows.record_thumb().is_some());
        let mut app2 = App::idle(iced::window::Id::unique());
        let _ = app2.record_start_on(false, Target::WholeScreen, false);
        let _ = app2.record_event(Event::Picked { ask: true, secs: 3 }, Instant::now());
        let _ = app2.record_event(Event::Denied, Instant::now());
        assert_eq!(
            rows(),
            Some(vec![Row::ErrRefused, Row::Retry, Row::Dismiss])
        );
        let _ = app2.on_record_row(Row::Dismiss);
        assert_eq!(app2.rec.state, State::Idle);
    }

    /// R04-50: only the SAME key stops what runs: the audio key does not stop a video, the video
    /// key does not stop audio; the countdown swallows both. (The fake recorder: no device is opened.)
    #[test]
    fn r04_50_only_the_same_key_stops_a_recording() {
        let at = Instant::now();
        let mut video = app();
        let _ = video.record_start_on(false, Target::Area, true);
        let _ = video.on_record_bar(B::Record);
        assert_eq!(video.rec.state, State::Recording { audio_only: false });
        let _ = video.record_key(true, at);
        assert_eq!(
            video.rec.state,
            State::Recording { audio_only: false },
            "M keeps a video"
        );
        let _ = video.record_key(false, at);
        assert_eq!(
            video.rec.state,
            State::Result { audio_only: false },
            "R stops and saves it"
        );
        let mut audio = app();
        let _ = audio.record_start_on(true, Target::WholeScreen, true);
        assert_eq!(audio.rec.state, State::Recording { audio_only: true });
        let _ = audio.record_key(false, at);
        assert_eq!(
            audio.rec.state,
            State::Recording { audio_only: true },
            "R keeps audio"
        );
        let _ = audio.record_key(true, at);
        assert_eq!(audio.rec.state, State::Result { audio_only: true });
    }

    /// R04-51: with a real recorder Record counts 3, 2, 1 (the bar shows the number), a press
    /// during it skips, the start key during it is swallowed. (Stops before the first frame:
    /// no device is opened.)
    #[test]
    fn r04_51_the_countdown_counts_down_on_the_bar() {
        let mut app = app();
        app.rec.real = Some(Real::default());
        app.rec.region = Some((0, 0, 640, 360));
        let _ = app.record_start_on(false, Target::Area, true);
        assert_eq!(app.rec.state, State::Picking);
        let _ = app.on_record_bar(B::Record);
        assert_eq!(app.rec.state, State::Countdown(3));
        let at = app.rec.count_at;
        let _ = app.on_record_tick(at + Duration::from_millis(400));
        assert_eq!(app.rec.state, State::Countdown(3), "not a second yet");
        let _ = app.on_record_tick(at + Duration::from_secs(1));
        assert_eq!(app.rec.state, State::Countdown(2));
        let shown = app.windows.record_bar().unwrap().count;
        assert_eq!(shown, Some(2));
        // C01: the same key skips the countdown (a machine without the encoder: its error)
        let _ = app.record_key(false, at + Duration::from_secs(1));
        assert!(
            matches!(
                app.rec.state,
                State::Recording { audio_only: false } | State::Error(_)
            ),
            "the start key skips: {:?}",
            app.rec.state
        );
    }

    /// C-02: the bar's Options popover picks 5 and 10 s too; the pick is kept and the countdown
    /// counts from it (the chosen one is the selected row).
    #[test]
    fn c02_the_bar_options_offer_5_and_10_seconds() {
        let mut cfg = crate::shared::config::Config::default();
        cfg.snip.recording.countdown = 10;
        crate::shared::config::with_test_config(cfg, || {
            let mut app = app();
            app.rec.real = Some(Real::default());
            app.rec.region = Some((0, 0, 640, 360));
            let _ = app.record_start_on(false, Target::Area, true);
            assert_eq!(app.rec.bar.countdown, 10, "the chosen value is the bar's");
            let _ = app.on_record_bar(B::SetCountdown(5));
            assert_eq!(app.rec.bar.countdown, 5);
            let _ = app.on_record_bar(B::Record);
            assert_eq!(app.rec.state, State::Countdown(5));
        });
    }

    /// C-02 (review 5, 10): the recorder starts muted when Settings > Capture has the microphone off,
    /// uses the chosen device, and counts down from the chosen seconds.
    #[test]
    fn c02_the_recorder_follows_the_capture_settings() {
        let ids = ["default".to_string(), "usb".to_string()];
        assert_eq!(chosen_mic(&ids, "usb"), Some(1), "the chosen device");
        assert_eq!(chosen_mic(&ids, ""), Some(0), "none chosen: the first");
        assert_eq!(chosen_mic(&ids, "unplugged"), Some(0), "gone: the first");
        assert_eq!(chosen_mic(&[], "usb"), None, "no microphone");
        for (mic_on, secs) in [(false, 5u8), (true, 10), (true, 3)] {
            let mut cfg = crate::shared::config::Config::default();
            cfg.snip.recording.mic_on = mic_on;
            cfg.snip.recording.countdown = secs;
            crate::shared::config::with_test_config(cfg, || {
                let mut app = app();
                app.rec.real = Some(Real::default());
                app.rec.region = Some((0, 0, 640, 360));
                let _ = app.record_start_on(false, Target::Area, true);
                assert_eq!(app.rec.bar.muted, !mic_on, "muted at start");
                assert_eq!(app.rec.bar.countdown, secs);
                let _ = app.on_record_bar(B::Record);
                assert_eq!(app.rec.state, State::Countdown(secs), "counts from {secs}");
            });
        }
    }

    /// R04-52 (Q4, hermetic: a temp folder, no real data folder): an unsaved recording goes to
    /// Recent when it is on, is deleted when it is off, is KEPT when the move fails (never deleted
    /// because something else went wrong), and an offered leftover is never deleted at all.
    #[test]
    fn r04_52_an_unsaved_recording_is_moved_deleted_or_kept_but_never_lost() {
        let dir = crate::shared::paths::test_dir("rec-q4");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| {
            let f = dir.join(n);
            std::fs::write(&f, b"x").unwrap();
            f
        };
        let recent = dir.join("recent").join("recordings");
        let a = file("rec-1.mp4");
        assert_eq!(
            settle_unsaved(&a, Some(&recent), true, false, 20),
            Settled::Moved
        );
        assert!(!a.exists() && recent.join("rec-1.mp4").exists());
        // an OLD file moved in is the newest there (its time is now): the prune keeps it
        let old = file("rec-old.mp4");
        let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400 * 30);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
        settle_unsaved(&old, Some(&recent), true, false, 1);
        assert!(recent.join("rec-old.mp4").exists(), "not pruned unseen");
        assert!(
            !recent.join("rec-1.mp4").exists(),
            "the older one made room"
        );
        let b = file("rec-2.mp4");
        assert_eq!(
            settle_unsaved(&b, Some(&recent), false, false, 20),
            Settled::Deleted
        );
        assert!(!b.exists(), "Recent is off: deleted");
        assert!(!recent.join("rec-2.mp4").exists());
        // the move fails (the target folder is a file): kept, not deleted
        let blocked = dir.join("blocked");
        std::fs::write(&blocked, b"i am a file").unwrap();
        let c = file("rec-3.mp4");
        assert_eq!(
            settle_unsaved(&c, Some(&blocked.join("r")), true, false, 20),
            Settled::Kept
        );
        assert!(c.exists(), "a failed move keeps the temp file");
        assert_eq!(settle_unsaved(&c, None, true, false, 20), Settled::Kept);
        // Recent off: NOTHING is moved into it; an offered leftover stays where it is
        let d = file("rec-4.mp4");
        assert_eq!(
            settle_unsaved(&d, Some(&recent), false, true, 20),
            Settled::Kept
        );
        assert!(
            d.exists() && !recent.join("rec-4.mp4").exists(),
            "never into Recent while it is off"
        );
        // the folder is pruned like the pictures: the newest `limit` stay
        for n in 10..16 {
            let f = file(&format!("rec-{n}.mp4"));
            settle_unsaved(&f, Some(&recent), true, false, 3);
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let left = std::fs::read_dir(&recent).unwrap().count();
        assert_eq!(left, 3, "no unbounded growth");
        assert!(recent.join("rec-15.mp4").exists(), "the newest stays");
    }

    /// R04-53: a Save that fails keeps the card up and the file where it is (never routed to the
    /// delete); one that works moves it and the card goes; an Edit that waits for the Studio
    /// pins nothing.
    #[test]
    fn r04_53_a_failed_save_keeps_the_file_and_the_card() {
        let dir = crate::shared::paths::test_dir("rec-save-fail");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = app();
        let _ = app.record_start_on(false, Target::Area, true);
        let _ = app.on_record_bar(B::Record);
        let _ = app.on_record_bar(B::Stop);
        let file = dir.join("rec-9.mp4");
        std::fs::write(&file, b"film").unwrap();
        app.rec.file = Some(file.clone());
        let blocked = dir.join("not-a-folder");
        std::fs::write(&blocked, b"x").unwrap();
        for folder in [None, Some(blocked.join("sub"))] {
            let _ = app.record_save(folder);
            assert_eq!(
                app.rec.state,
                State::Result { audio_only: false },
                "the card stays"
            );
            assert_eq!(app.rec.file.as_deref(), Some(file.as_path()));
            assert_eq!(
                std::fs::read(&file).unwrap(),
                b"film",
                "the file is untouched"
            );
            assert!(
                app.windows
                    .toasts()
                    .iter()
                    .any(|(t, ok)| !ok && t.contains("could not"))
            );
        }
        let out = dir.join("Videos");
        let _ = app.record_save(Some(out.clone()));
        assert!(!file.exists() && std::fs::read_dir(&out).unwrap().count() == 1);
        assert_eq!(app.rec.state, State::Idle);
        let _ = app.on_record_result(thumb::Msg::Close);
        assert!(!app.rec.in_use, "Edit is a stub: it pins nothing");
    }

    /// R04-54: a recording started from the Result card first settles the one before (Recent
    /// is off here: it is deleted; without the settle it would stay behind forever).
    #[test]
    fn r04_54_a_new_recording_settles_the_old_one_first() {
        let dir = crate::shared::paths::test_dir("rec-new");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = app();
        let _ = app.record_start_on(false, Target::Area, true);
        let _ = app.on_record_bar(B::Record);
        let _ = app.on_record_bar(B::Stop);
        assert_eq!(app.rec.state, State::Result { audio_only: false });
        let old = dir.join("rec-1.mp4");
        std::fs::write(&old, b"x").unwrap();
        app.rec.file = Some(old.clone());
        let mut config = crate::shared::config::Config::default();
        config.snip.history = false;
        crate::shared::config::with_test_config(config, || {
            // (video: the pick comes first, no device opens)
            let _ = app.record_begin(false, Target::Area, Some((0, 0, 640, 360)));
        });
        // (Recent off: never deleted without an Undo: it stays for the next start's offer)
        assert!(old.exists(), "the old one is kept, not deleted unasked");
        assert_eq!(app.rec.file, None);
        // ... and the next start offers it once
        let mut next = App::idle(iced::window::Id::unique());
        let _ = next.record_offer_leftovers_in(&dir, None, false);
        assert_eq!(next.rec.state, State::Result { audio_only: false });
    }

    /// R04-58: Quit / Restart-to-update NEVER deletes: the file stays in the temp folder (the next
    /// start offers it) whatever Recent says; nothing running is quiet.
    #[test]
    fn r04_58_quitting_never_deletes_a_recording() {
        let dir = crate::shared::paths::test_dir("rec-quit");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = app();
        let file = dir.join("rec-1.mp4");
        std::fs::write(&file, b"film").unwrap();
        app.rec.file = Some(file.clone());
        let mut config = crate::shared::config::Config::default();
        config.snip.history = false; // Recent off: Q4 would delete it
        crate::shared::config::with_test_config(config, || app.record_shutdown());
        assert_eq!(
            std::fs::read(&file).unwrap(),
            b"film",
            "kept for the next start's offer"
        );
        // ... and it is offered there (Recent off too)
        let mut next = App::idle(iced::window::Id::unique());
        let _ = next.record_offer_leftovers_in(&dir, None, false);
        assert_eq!(next.rec.state, State::Result { audio_only: false });
    }

    /// R04-59: after a failed Save the thumbnail's slide-away and Dismiss cannot delete the file
    /// (Recent off would): it is pinned and stays.
    #[test]
    fn r04_59_a_failed_save_survives_the_slide_away() {
        let dir = crate::shared::paths::test_dir("rec-slide");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = app();
        let _ = app.record_start_on(false, Target::Area, true);
        let _ = app.on_record_bar(B::Record);
        let _ = app.on_record_bar(B::Stop);
        let file = dir.join("rec-2.mp4");
        std::fs::write(&file, b"film").unwrap();
        app.rec.file = Some(file.clone());
        let mut config = crate::shared::config::Config::default();
        config.snip.history = false;
        crate::shared::config::with_test_config(config, || {
            let _ = app.record_save(None); // no folder: the save fails
            let t0 = Instant::now();
            app.rec.last_beat = t0;
            let _ = app.on_record_tick(t0 + thumb::SLIDE * 4); // the card slides away
        });
        assert_eq!(app.rec.state, State::Idle, "it did slide away");
        assert!(
            file.exists(),
            "the slide-away did not delete the unsaved file"
        );
    }

    /// R04-55: the end of a recording whose file could not be written says so (the card), keeps
    /// the file (the card's Keep saves it, a dismissed card leaves it to be offered once), and
    /// never reports a quiet success; a clean end opens the thumbnail.
    #[test]
    fn r04_55_a_failed_end_shows_the_card_and_keeps_the_file() {
        let mut app = app();
        let _ = app.record_start_on(false, Target::Area, true);
        let _ = app.on_record_bar(B::Record);
        let _ = app.record_event(Event::Stop, Instant::now());
        // the fake answered Flushed at once: replay the real end by hand
        let mut app = App::idle(iced::window::Id::unique());
        let _ = app.record_start_on(false, Target::Area, true);
        let _ = app.on_record_bar(B::Record);
        app.rec.state = State::Stopping { audio_only: false };
        let done = Flushed {
            poster: None,
            wave: Vec::new(),
            file: Some(PathBuf::from("/nowhere/rec-1.mp4")),
            error: Some("disk".into()),
            nothing: false,
        };
        let _ = app.record_flushed(done, Instant::now());
        assert_eq!(app.rec.state, State::Error(Fault::WriteFailed));
        assert!(
            app.rec.in_use && app.rec.file.is_some(),
            "kept: reachable from the card, offered once if it is closed (H2)"
        );
        let mut ok = App::idle(iced::window::Id::unique());
        let _ = ok.record_start_on(false, Target::Area, true);
        let _ = ok.on_record_bar(B::Record);
        ok.rec.state = State::Stopping { audio_only: false };
        let _ = ok.record_flushed(
            Flushed {
                poster: None,
                wave: Vec::new(),
                file: None,
                error: None,
                nothing: false,
            },
            Instant::now(),
        );
        assert_eq!(ok.rec.state, State::Result { audio_only: false });
    }

    /// U-B: Save on Stop with nowhere to save (no folder, or one that cannot be made) never
    /// drops the recording: it stays, pinned, and the thumbnail offers "Not saved . Save"; a
    /// folder that does not exist yet is made.
    #[test]
    fn u_b_save_on_stop_never_discards_silently() {
        let dir = crate::shared::paths::test_dir("rec-u-b");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let temp = dir.join("rec-1.mp4");
        std::fs::write(&temp, b"film").unwrap();
        let save_on_stop = |to: Option<&Path>| {
            save_on_stop_target(&temp, to).and_then(|to| files::save_as(&temp, &to))
        };
        assert!(save_on_stop(None).is_err(), "no folder at all");
        // made on demand
        let made = save_on_stop(Some(&dir.join("Videos").join("OpenCircle"))).unwrap();
        assert!(made.exists() && !temp.exists());
        // a folder that cannot be made (its parent is a file): the app keeps the recording
        let blocker = dir.join("blocker");
        std::fs::write(&blocker, b"x").unwrap();
        std::fs::write(&temp, b"film").unwrap();
        // five older leftovers beside it: the keep-5 cap will want the oldest of the six gone
        // (aged from one moment: a slow machine's pause between two of them must not turn them round)
        let now = std::time::SystemTime::now();
        for n in 0..5 {
            let old = dir.join(format!("rec-old{n}.mp4"));
            std::fs::write(&old, b"x").unwrap();
            let f = std::fs::OpenOptions::new().write(true).open(&old).unwrap();
            f.set_modified(now - Duration::from_secs(3600 + n)).unwrap();
        }
        let mut app = app();
        let _ = app.record_start_on(false, Target::Area, true);
        let _ = app.on_record_bar(B::Record);
        app.rec.state = State::Stopping { audio_only: false };
        let mut config = crate::shared::config::Config::default();
        config.snip.history = false; // Recent off: an unsaved one would be deleted
        config.snip.recording.save_on_stop = true;
        config.snip.recording.video_folder = blocker.join("sub").display().to_string();
        crate::shared::config::with_test_config(config, || {
            let done = Flushed {
                poster: None,
                wave: Vec::new(),
                file: Some(temp.clone()),
                error: None,
                nothing: false,
            };
            let _ = app.record_flushed(done, Instant::now());
            assert_eq!(app.rec.state, State::Result { audio_only: false });
            assert!(app.rec.saved_label.is_none(), "says Not saved");
            assert!(app.rec.in_use, "pinned");
            assert!(
                (app.windows.toasts().iter()).any(|(t, _)| t == t!(rec_save_failed)),
                "the same error pill as a failed Save: {:?}",
                app.windows.toasts()
            );
            let t0 = Instant::now();
            app.rec.last_beat = t0;
            let _ = app.on_record_tick(t0 + thumb::SLIDE * 4);
        });
        assert!(temp.exists(), "the slide-away did not delete it");
        // Recent off: the next start's keep-5 cap takes the oldest, never this newest one
        files::cap_leftovers(&dir, LEFTOVERS_KEPT);
        assert!(temp.exists(), "the cap kept it");
        assert!(
            !dir.join("rec-old4.mp4").exists(),
            "the cap took the oldest instead"
        );
    }

    /// U-A: Esc through the app's own update reaches the error card and clears it (it was
    /// routed only while counting or recording, so the card could not be left by key).
    #[test]
    fn u_a_esc_through_update_clears_the_error_card() {
        let mut a = app();
        recording(&mut a);
        let _ = a.record_fault(Fault::NoFrames);
        assert_eq!(a.rec.state, State::Error(Fault::Refused));
        let _ = a.update(Message::Escape);
        assert_eq!(a.rec.state, State::Idle);
        assert!(a.windows.record_bar().is_none());
    }

    /// B-07: a crash's unplayable MP4 is repaired before it is offered, not offered as it is.
    #[test]
    fn b07_a_broken_leftover_is_offered_after_its_repair() {
        let temp = crate::shared::paths::test_dir("rec-b07");
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        let f = temp.join("rec-1.mp4");
        std::fs::write(&f, repair::tests::leftover(2)).unwrap();
        files::mark_live(&f);
        let mut app = app();
        let _ = app.record_repair_then_offer(temp.clone(), None, false);
        assert_eq!(app.rec.state, State::Idle, "repaired first");
        assert!(!files::was_offered(&f));
        let _ = app.update(Message::RecRepaired(temp, None, false));
        assert_eq!(app.rec.file.as_deref(), Some(f.as_path()), "then offered");
    }

    /// B-07: a file whose repair was begun once (it may have taken the app down) is offered as
    /// it is, never tried again.
    #[test]
    fn b07_a_leftover_tried_before_is_offered_as_it_is() {
        let temp = crate::shared::paths::test_dir("rec-b07-tried");
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        let f = temp.join("rec-1.mp4");
        std::fs::write(&f, repair::tests::leftover(2)).unwrap();
        files::mark_live(&f);
        files::mark_tried(&f).unwrap();
        files::mark_tried(&f).unwrap();
        let mut app = app();
        let _ = app.record_repair_then_offer(temp, None, false);
        assert_eq!(app.rec.file.as_deref(), Some(f.as_path()), "at once");
    }

    /// U-9: killed before the first index was written: nothing can open it, so it is kept
    /// and not offered.
    #[test]
    fn u9_a_leftover_with_no_index_is_not_offered() {
        let temp = crate::shared::paths::test_dir("rec-u9");
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        let f = temp.join("rec-1.mp4");
        std::fs::write(&f, b"\0\0\0\x0cftypisom\0\0\0\0mdatframes").unwrap();
        files::mark_live(&f);
        let mut app = app();
        let _ = app.record_repair_then_offer(temp, None, false);
        assert_eq!(app.rec.file, None);
        assert!(f.exists(), "kept");
    }

    /// B-07: a file the repair refused is offered as it is, and says it may play only a little.
    #[test]
    fn b07_a_refused_file_says_it_may_play_only_its_first_seconds() {
        let temp = crate::shared::paths::test_dir("rec-b07-refused");
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        let f = temp.join("rec-1.mp4");
        // a hole over the last fragment's header
        let mut bytes = repair::tests::leftover(2);
        let at = bytes.windows(4).rposition(|w| w == b"moof").unwrap();
        bytes[at - 4..at + 4].fill(0);
        std::fs::write(&f, &bytes).unwrap();
        files::mark_live(&f);
        assert!(repair::run(&f).is_err());
        let mut app = app();
        let _ = app.record_repair_then_offer(temp.clone(), None, false);
        let _ = app.update(Message::RecRepaired(temp, None, false));
        assert_eq!(
            app.rec.file.as_deref(),
            Some(f.as_path()),
            "offered as it is"
        );
        let toasts = app.windows.toasts();
        assert!(
            toasts.iter().any(|(w, _)| w == t!(rec_partial)),
            "{toasts:?}"
        );
    }

    /// R04-56: boot offers the NEWEST leftover on the thumbnail (older ones go to Recent, a
    /// discarded one is swept); nothing is deleted.
    #[test]
    fn r04_56_a_leftover_is_offered_and_never_deleted() {
        let dir = crate::shared::paths::test_dir("rec-left2");
        let _ = std::fs::remove_dir_all(&dir);
        let (temp, recent) = (dir.join("tmp"), dir.join("recent").join("recordings"));
        std::fs::create_dir_all(&temp).unwrap();
        for (n, body) in [
            ("rec-1.ogg", "old"),
            ("rec-2.mp4", "new"),
            ("rec-0.mp4", "gone"),
        ] {
            std::fs::write(temp.join(n), body).unwrap();
            files::mark_live(&temp.join(n)); // a killed session's files
        }
        files::mark_discarded(&temp.join("rec-0.mp4")); // a killed worker's discard
        let mut app = app();
        let _ = app.record_offer_leftovers_in(&temp, Some(&recent), true);
        assert_eq!(app.rec.state, State::Result { audio_only: false });
        let shown = app.rec.file.clone().unwrap();
        assert_eq!(
            std::fs::read(&shown).unwrap(),
            b"new",
            "the newest is on the card"
        );
        assert!(app.windows.record_thumb().is_some());
        assert_eq!(
            std::fs::read(recent.join("rec-1.ogg")).unwrap(),
            b"old",
            "older: in Recent"
        );
        assert!(
            !temp.join("rec-0.mp4").exists(),
            "the discarded one is swept, not offered"
        );
        assert!(files::was_offered(&shown), "marked as shown");
        // Recent OFF: nothing goes into it; the older one stays in temp (asked about later)
        let off = dir.join("off");
        let (temp2, recent2) = (off.join("tmp"), off.join("recent").join("recordings"));
        std::fs::create_dir_all(&temp2).unwrap();
        for n in ["rec-1.ogg", "rec-2.mp4"] {
            std::fs::write(temp2.join(n), b"x").unwrap();
            files::mark_live(&temp2.join(n));
        }
        let mut again = App::idle(iced::window::Id::unique());
        let _ = again.record_offer_leftovers_in(&temp2, Some(&recent2), false);
        assert_eq!(again.rec.state, State::Result { audio_only: false });
        assert!(
            temp2.join("rec-1.ogg").exists() && !recent2.exists(),
            "nothing moved into Recent"
        );
    }

    /// A leftover offered at start opens on a real screen, not the default 1920x1080 one: its
    /// result widget landed mid-screen on a 2556 px wide monitor (VM run, 2026-11-29).
    #[test]
    fn an_offered_leftover_opens_on_a_real_screen() {
        let temp = crate::shared::paths::test_dir("rec-offer-place");
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        std::fs::write(temp.join("rec-1.m4a"), b"x").unwrap();
        files::mark_live(&temp.join("rec-1.m4a"));
        let wide = platform::monitor::Place {
            origin: (0, 0),
            px: (2556, 1195),
            scale: 1.0,
        };
        let mut app = App::idle(iced::window::Id::unique());
        app.rec.start_on = Some(wide);
        let _ = app.record_offer_leftovers_in(&temp, None, false);
        assert_eq!(app.rec.place, wide);
    }

    /// P-03: an offered leftover's chip shows the file's real length (read from the file), not
    /// 0:00; an unreadable file keeps today's 0:00.
    #[test]
    fn p03_an_offered_leftover_gets_its_length_from_the_file() {
        let temp = crate::shared::paths::test_dir("rec-offer-length");
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        let real = crate::features::snip::record::length::tests::mp4_with(0);
        std::fs::write(temp.join("rec-1.mp4"), real).unwrap();
        files::mark_live(&temp.join("rec-1.mp4"));
        let mut app = App::idle(iced::window::Id::unique());
        let _ = app.record_offer_leftovers_in(&temp, None, false);
        assert_eq!(
            app.rec.recorded(Duration::ZERO),
            Duration::from_millis(5500)
        );
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        std::fs::write(temp.join("rec-2.mp4"), b"x").unwrap();
        files::mark_live(&temp.join("rec-2.mp4"));
        let mut bad = App::idle(iced::window::Id::unique());
        let _ = bad.record_offer_leftovers_in(&temp, None, false);
        assert_eq!(bad.rec.recorded(Duration::ZERO), Duration::ZERO);
    }

    /// P-08 C: a 0-byte leftover younger than the grace stays on disk (a recording may still be
    /// waiting at the screen-share dialog) but is never offered as a "0:00" chip.
    #[test]
    fn p08_c_a_young_empty_leftover_is_kept_and_not_offered() {
        let temp = crate::shared::paths::test_dir("rec-offer-young-empty");
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        std::fs::write(temp.join("rec-1.mp4"), b"").unwrap();
        let mut app = App::idle(iced::window::Id::unique());
        let _ = app.record_offer_leftovers_in(&temp, None, false);
        assert!(app.rec.file.is_none(), "nothing offered");
        assert!(!app.rec.offered);
        assert!(temp.join("rec-1.mp4").exists(), "kept");
        let _ = std::fs::remove_dir_all(&temp);
    }

    /// P-08: a stop that ends with no file and no error (before the source ever answered) is a
    /// quiet end: no result, no card.
    #[test]
    fn p08_a_stop_with_nothing_recorded_ends_quietly() {
        let mut app = App::idle(iced::window::Id::unique());
        app.rec.state = State::Stopping { audio_only: false };
        let done = Flushed {
            file: None,
            poster: None,
            wave: Vec::new(),
            error: None,
            nothing: true,
        };
        let _ = app.record_flushed(done, Instant::now());
        assert_eq!(app.rec.state, State::Idle);
        assert!(app.rec.file.is_none());
    }

    /// P-04: an offered audio leftover is audio for Play and Save too (it opened the VIDEO trim
    /// player: "no pictures", 1922x848), not only for its card.
    #[test]
    fn p04_an_offered_audio_leftover_is_audio_only_everywhere() {
        let temp = crate::shared::paths::test_dir("rec-offer-audio");
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        std::fs::write(temp.join("rec-1.m4a"), b"x").unwrap();
        files::mark_live(&temp.join("rec-1.m4a"));
        let mut app = App::idle(iced::window::Id::unique());
        let _ = app.record_offer_leftovers_in(&temp, None, false);
        assert!(app.rec.bar.audio_only);
        let _ = std::fs::remove_dir_all(&temp);
    }

    /// R04-63: `offered` never outlives its card: a new recording and a good Save clear it (it
    /// would send the next unsaved file to Recent against the setting).
    #[test]
    fn r04_63_offered_is_reset_by_a_new_recording_and_a_good_save() {
        let mut app = app();
        app.rec.offered = true;
        let _ = app.record_begin(false, Target::Area, Some((0, 0, 640, 360)));
        assert!(!app.rec.offered, "a new recording clears it");
        let dir = crate::shared::paths::test_dir("rec-offered");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut saved = App::idle(iced::window::Id::unique());
        let _ = saved.record_start_on(false, Target::Area, true);
        let _ = saved.on_record_bar(B::Record);
        let _ = saved.on_record_bar(B::Stop);
        let f = dir.join("rec-1.mp4");
        std::fs::write(&f, b"x").unwrap();
        (saved.rec.file, saved.rec.offered) = (Some(f), true);
        let _ = saved.record_save(Some(dir.join("out")));
        assert!(!saved.rec.offered, "a good Save clears it");
    }

    /// R04-61: a leftover seen once (offered, or played / copied) is never offered again: at the
    /// next boot Recent on takes it without asking; Recent off (or a Recent that cannot take it)
    /// leaves it in temp quietly; no marker is left without its file. (Owner, v0.6.0: after the
    /// update restart the last recording popped up again.)
    #[test]
    fn r04_61_a_seen_leftover_is_settled_never_asked_again() {
        let dir = crate::shared::paths::test_dir("rec-left3");
        let _ = std::fs::remove_dir_all(&dir);
        let (temp, recent) = (dir.join("tmp"), dir.join("recent").join("recordings"));
        std::fs::create_dir_all(&temp).unwrap();
        let file = temp.join("rec-7.mp4");
        std::fs::write(&file, b"film").unwrap();
        files::mark_live(&file); // a crash left it
        let mut first = app();
        let _ = first.record_offer_leftovers_in(&temp, Some(&recent), false);
        assert_eq!(first.rec.state, State::Result { audio_only: false });
        // Recent off: the next start shows nothing and keeps the file
        let mut second = App::idle(iced::window::Id::unique());
        let _ = second.record_offer_leftovers_in(&temp, Some(&recent), false);
        assert_eq!(second.rec.state, State::Idle, "Recent off: not asked again");
        assert!(file.exists() && files::was_offered(&file));
        // Recent on: settled without asking
        let mut third = App::idle(iced::window::Id::unique());
        let _ = third.record_offer_leftovers_in(&temp, Some(&recent), true);
        assert_eq!(third.rec.state, State::Idle, "not asked");
        assert_eq!(
            std::fs::read(recent.join("rec-7.mp4")).unwrap(),
            b"film",
            "in Recent"
        );
        assert!(
            !file.exists() && !files::was_offered(&file),
            "no marker without its file"
        );
        // Recent on but unable to take it: it stays, quietly
        let other = temp.join("rec-8.mp4");
        std::fs::write(&other, b"x").unwrap();
        files::mark_offered(&other);
        let blocked = dir.join("blocked");
        std::fs::write(&blocked, b"i am a file").unwrap();
        let mut fourth = App::idle(iced::window::Id::unique());
        let _ = fourth.record_offer_leftovers_in(&temp, Some(&blocked.join("r")), true);
        assert_eq!(fourth.rec.state, State::Idle);
        assert!(other.exists());
    }

    /// A recording the user played / copied / opened stays in temp (in use), and the next start
    /// does NOT open it; a crash's unseen recording still is offered. A saved file never gets a
    /// marker beside it.
    #[test]
    fn a_used_recording_is_not_offered_at_the_next_start() {
        let temp = crate::shared::paths::test_dir("rec-used");
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        let used = temp.join("rec-1.mp4");
        std::fs::write(&used, b"x").unwrap();
        let mut used_app = app();
        let _ = used_app.record_start_on(false, Target::Area, true);
        let _ = used_app.on_record_bar(B::Record);
        let _ = used_app.on_record_bar(B::Stop);
        used_app.rec.file = Some(used.clone());
        let _ = used_app.record_action(Act::ShowInFolder);
        assert!(files::was_offered(&used), "marked seen");
        let mut next = App::idle(iced::window::Id::unique());
        let _ = next.record_offer_leftovers_in(&temp, None, false);
        assert_eq!(next.rec.state, State::Idle, "not opened at the next start");
        assert!(used.exists(), "kept");
        // an unseen one (a crash mid-recording) is still offered
        std::fs::write(temp.join("rec-2.mp4"), b"x").unwrap();
        files::mark_live(&temp.join("rec-2.mp4"));
        let mut crash = App::idle(iced::window::Id::unique());
        let _ = crash.record_offer_leftovers_in(&temp, None, false);
        assert_eq!(crash.rec.state, State::Result { audio_only: false });
        // seen, then a Save that fails: offered again at the next start (never lost)
        let failed = temp.join("rec-3.mp4");
        std::fs::write(&failed, b"x").unwrap();
        let mut f = app();
        let _ = f.record_start_on(false, Target::Area, true);
        let _ = f.on_record_bar(B::Record);
        let _ = f.on_record_bar(B::Stop);
        f.rec.file = Some(failed.clone());
        let _ = f.record_action(Act::ShowInFolder);
        let _ = f.record_save(None); // no folder: the save fails
        assert!(!files::was_offered(&failed), "a failed Save un-marks it");
        // a saved file (not `rec-*`) gets no marker
        let saved = temp.join("OpenCircle-2026-12-01.mp4");
        std::fs::write(&saved, b"x").unwrap();
        files::mark_seen(&saved);
        assert!(!files::was_offered(&saved));
    }

    /// R04-62: the automatic (locked-screen) install never starts while anything of a recording
    /// is up, and a Quit-time shutdown leaves a state the bar can show (the kept file on the
    /// card), so a failed Restart does not leave a timer counting.
    #[test]
    fn r04_62_a_recording_blocks_the_automatic_install_and_a_shutdown_leaves_a_clean_state() {
        let mut app = app();
        assert!(app.is_idle(), "nothing is up");
        let _ = app.record_start_on(false, Target::Area, true);
        assert!(!app.is_idle(), "the pick / ready bar blocks it");
        let _ = app.on_record_bar(B::Record);
        assert!(matches!(app.rec.state, State::Recording { .. }));
        assert!(!app.is_idle(), "recording blocks it");
        app.rec.file = Some(PathBuf::from("/nowhere/rec-1.mp4"));
        app.record_shutdown(); // (the restart's first step)
        let _ = app.record_after_shutdown(); // (its failure path)
        assert_eq!(
            app.rec.state,
            State::Result { audio_only: false },
            "the kept file's card"
        );
        assert!(app.rec.in_use);
        assert!(app.windows.record_bar().is_none() && app.windows.record_thumb().is_some());
        let mut empty = App::idle(iced::window::Id::unique());
        let _ = empty.record_start_on(true, Target::WholeScreen, true);
        empty.record_shutdown();
        let _ = empty.record_after_shutdown();
        assert_eq!(empty.rec.state, State::Idle, "nothing kept: nothing shown");
    }

    /// R04-80: the pick flag of the record-video key never outlives its capture: the next capture
    /// (Alt+A, a timer) starts with it cleared.
    #[test]
    fn r04_80_the_record_pick_flag_never_leaks_into_alt_a() {
        let mut app = app();
        app.record_next = true;
        let _ = app.capture(
            Instant::now(),
            Some(crate::features::snip::screens::pick::Kind::Region),
        );
        assert!(
            !app.record_next,
            "a capture clears it (the record key sets it after)"
        );
    }

    /// R04B-1: an unsaved recording whose thumbnail slid away with Recent off stays on disk behind
    /// the "Recording discarded . Undo" pill: Undo brings it back, the pill's end deletes it
    /// (an older pill's end changes nothing), and Quit meanwhile deletes nothing: the next
    /// start offers it.
    #[test]
    fn r04b_1_a_discard_waits_for_its_undo_pill() {
        let dir = crate::shared::paths::test_dir("rec-discard");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fresh = |name: &str| {
            let f = dir.join(name);
            std::fs::write(&f, b"film").unwrap();
            f
        };
        let pill = |app: &App| {
            app.windows
                .toasts()
                .iter()
                .any(|(t, _)| t == "Recording discarded")
        };
        // Undo: the file and its card are back, the pill goes
        let (mut app, undo) = (app(), fresh("rec-1.mp4"));
        let _ = app.record_discard_later(undo.clone(), false);
        assert!(undo.exists() && pill(&app), "kept, with the pill");
        let _ = app.update(Message::Windows(crate::app::windows::Msg::ToastAction));
        assert_eq!(app.rec.file.as_ref(), Some(&undo));
        assert_eq!(app.rec.state, State::Result { audio_only: false });
        assert!(undo.exists() && !pill(&app) && app.rec.discard.is_none());
        // the pill's end deletes; another pill's end does not
        let timed = fresh("rec-2.mp4");
        let _ = app.record_discard_later(timed.clone(), true);
        let n = app.rec.discard.as_ref().unwrap().0;
        let _ = app.update(Message::RecDiscardGone(n + 1));
        assert!(timed.exists(), "an older pill's end changes nothing");
        let _ = app.update(Message::RecDiscardGone(n));
        assert!(
            !timed.exists() && app.rec.discard.is_none(),
            "deleted at the end"
        );
        let _ = app.update(Message::Windows(crate::app::windows::Msg::ToastAction));
        assert!(
            app.rec.file.as_ref() == Some(&undo),
            "no Undo after the end"
        );
        // Quit during the window: nothing is deleted (the next start does not offer it: P-12)
        let kept = fresh("rec-3.mp4");
        let mut quitting = App::idle(iced::window::Id::unique());
        let _ = quitting.record_discard_later(kept.clone(), false);
        quitting.record_shutdown();
        assert!(kept.exists(), "Quit keeps the file");
        let mut next = App::idle(iced::window::Id::unique());
        let _ = next.record_offer_leftovers_in(&dir, None, false);
        assert!(
            next.rec.file.is_none(),
            "a clean quit offers nothing (P-12)"
        );
        assert!(kept.exists(), "and it stays quietly in temp");
    }

    /// P-12: a running session taken through the restart's shutdown loses its `.live` note
    /// (nothing else ends it here), and the next start offers nothing.
    #[test]
    fn p12_an_update_restart_ends_the_session_note() {
        let mut app = App::idle(iced::window::Id::unique());
        app.rec.real = Some(Real::with_fault(Fault::Cancelled, ""));
        let path = app
            .rec
            .real
            .as_ref()
            .unwrap()
            .session_path()
            .unwrap()
            .to_path_buf();
        files::mark_live(&path);
        assert!(files::awaiting_offer(&path));
        app.record_shutdown(); // (the Restart's first step)
        assert!(!files::awaiting_offer(&path), "the note is gone");
        let dir = path.parent().unwrap().join("oc-p12-restart");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("rec-1.mp4"), b"film").unwrap();
        let mut next = App::idle(iced::window::Id::unique());
        let _ = next.record_offer_leftovers_in(&dir, None, false);
        assert!(next.rec.file.is_none(), "nothing offered");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P-12: a clean file (and a trim's copy) is never offered: Recent on moves it into Recent,
    /// Recent off keeps it quietly in temp.
    #[test]
    fn p12_clean_files_go_to_recent_or_stay_quiet() {
        let dir = crate::shared::paths::test_dir("rec-p12-recent");
        let _ = std::fs::remove_dir_all(&dir);
        let (temp, recent) = (dir.join("tmp"), dir.join("recent").join("recordings"));
        std::fs::create_dir_all(&temp).unwrap();
        let names = ["rec-1.mp4", "rec-2.ogg", "rec-1-trimmed.mp4"];
        for n in names {
            std::fs::write(temp.join(n), b"x").unwrap();
        }
        let mut off = App::idle(iced::window::Id::unique());
        let _ = off.record_offer_leftovers_in(&temp, Some(&recent), false);
        assert!(off.rec.file.is_none(), "Recent off: nothing offered");
        assert!(names.iter().all(|n| temp.join(n).exists()), "kept in temp");
        assert!(!recent.exists(), "nothing moved");
        let mut on = App::idle(iced::window::Id::unique());
        let _ = on.record_offer_leftovers_in(&temp, Some(&recent), true);
        assert!(on.rec.file.is_none(), "Recent on: nothing offered");
        assert!(
            names.iter().all(|n| recent.join(n).exists()),
            "moved to Recent"
        );
        assert!(names.iter().all(|n| !temp.join(n).exists()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P-12 (root cause: Quit / Restart-to-update kept the file "for the next start's offer", and
    /// every unseen temp file was offered). Only a session that never ended is offered now.
    #[test]
    fn p12_only_a_crashed_session_is_offered_once() {
        let dir = crate::shared::paths::test_dir("rec-p12");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let w = |n: &str| {
            std::fs::write(dir.join(n), b"film").unwrap();
            dir.join(n)
        };
        // cleanly ended video + audio, an old unmarked file: never offered
        for n in ["rec-1.mp4", "rec-2.ogg", "rec-3.mp4"] {
            let f = w(n);
            files::mark_live(&f); // started ...
            files::end_live(&f); // ... and ended cleanly
        }
        let _ = w("rec-4.m4a"); // from before the note existed
        let mut app = App::idle(iced::window::Id::unique());
        let _ = app.record_offer_leftovers_in(&dir, None, false);
        assert!(app.rec.file.is_none(), "nothing offered");
        let mut next = App::idle(iced::window::Id::unique());
        let _ = next.record_offer_leftovers_in(&dir, None, false);
        assert!(next.rec.file.is_none(), "an update restart offers nothing");
        // a killed session (the note stays): offered once
        let killed = w("rec-6.mp4");
        files::mark_live(&killed);
        let mut start = App::idle(iced::window::Id::unique());
        let _ = start.record_offer_leftovers_in(&dir, None, false);
        assert_eq!(start.rec.file, Some(killed.clone()), "the crash leftover");
        let mut again = App::idle(iced::window::Id::unique());
        let _ = again.record_offer_leftovers_in(&dir, None, false);
        assert!(again.rec.file.is_none(), "offered once only");
        assert!(
            killed.exists(),
            "the offered file is never deleted (the cap-5 cleanup is old)"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// R04B-5: a new recording starting closes a pending discard's pill (its Undo restores
    /// nothing, no stray state), and never deletes the restored / open recording without an
    /// Undo: with Recent off it stays for the next start's offer.
    #[test]
    fn r04b_5_a_new_recording_ends_the_pill_and_keeps_the_open_card_file() {
        let dir = crate::shared::paths::test_dir("rec-discard2");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (pending, open) = (dir.join("rec-1.mp4"), dir.join("rec-2.mp4"));
        for f in [&pending, &open] {
            std::fs::write(f, b"film").unwrap();
        }
        let pill = |app: &App| !app.windows.toasts().is_empty();
        let mut app = app();
        let _ = app.record_discard_later(pending.clone(), false);
        assert!(pill(&app));
        // the card of the last one is up (Recent off) when the next recording begins
        app.rec.file = Some(open.clone());
        let _ = app.record_begin(false, Target::Area, None);
        assert!(!pending.exists(), "the pending discard is final");
        assert!(!pill(&app), "its pill is closed");
        assert!(open.exists(), "never deleted without an Undo");
        assert!(app.rec.discard.is_none() && app.rec.file.is_none());
        let state = app.rec.state;
        let _ = app.update(Message::Windows(crate::app::windows::Msg::ToastAction));
        assert_eq!(app.rec.state, state, "Undo restores nothing");
        assert!(app.rec.file.is_none() && !pill(&app));
        // ... and it stays in temp: the next start offers it once (owner 2026-12-13, H-03)
        let mut next = App::idle(iced::window::Id::unique());
        let _ = next.record_offer_leftovers_in(&dir, None, false);
        assert_eq!(next.rec.file, Some(open));
    }

    /// R04B-10: the discard pill's end, a replacement and the Snip pill hand back the task that
    /// closes the old pill's WINDOW (not only the state), and a stale end closes nothing.
    #[test]
    fn r04b_10_ending_a_discard_returns_the_task_that_closes_its_window() {
        let f = crate::shared::paths::test_dir("rec-discard4").join("rec-1.mp4");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, b"x").unwrap();
        let mut app = app();
        assert_eq!(app.record_discard_now().units(), 0, "nothing pending");
        let _ = app.record_discard_later(f.clone(), false);
        let n = app.rec.discard.as_ref().unwrap().0;
        assert_eq!(app.record_discard_gone(n + 1).units(), 0, "a stale end");
        assert!(!app.windows.toasts().is_empty());
        assert!(app.record_discard_gone(n).units() > 0, "the window closes");
        assert!(app.windows.toasts().is_empty() && !f.exists());
        // a second discard replaces the first one's pill (its close is in the task)
        std::fs::write(&f, b"x").unwrap();
        let _ = app.record_discard_later(f.clone(), false);
        let g = f.with_file_name("rec-2.mp4");
        std::fs::write(&g, b"x").unwrap();
        let again = app.record_discard_later(g, false);
        // (the old pill's close and the new pill's open; no wait future per pill)
        assert!(again.units() >= 2, "{} units", again.units());
        assert_eq!(app.windows.toasts().len(), 1, "one pill");
    }

    /// R04B-11: with Recent off a start keeps at most 5 leftovers (the newest); the oldest go.
    #[test]
    fn r04b_11_a_start_keeps_at_most_five_leftovers_with_recent_off() {
        let dir = crate::shared::paths::test_dir("rec-cap");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in 1..=8 {
            std::fs::write(dir.join(format!("rec-{n}.mp4")), b"x").unwrap();
        }
        let mut app = app();
        let _ = app.record_offer_leftovers_in(&dir, None, false);
        let left = files::leftovers(&dir);
        assert_eq!(left.len(), 5, "{left:?}");
        assert!(!dir.join("rec-1.mp4").exists() && dir.join("rec-8.mp4").exists());
        // Recent on: nothing is deleted here
        let other = crate::shared::paths::test_dir("rec-cap2");
        let _ = std::fs::remove_dir_all(&other);
        std::fs::create_dir_all(&other).unwrap();
        for n in 1..=7 {
            std::fs::write(other.join(format!("rec-{n}.mp4")), b"x").unwrap();
        }
        files::cap_leftovers(&other, 7);
        assert_eq!(files::leftovers(&other).len(), 7);
    }

    /// R04B-6: a discard's pill replaces a pending Snip undo (one pill, one Undo).
    #[test]
    fn r04b_6_a_discard_pill_replaces_a_snip_undo() {
        let f = crate::shared::paths::test_dir("rec-discard3").join("rec-1.mp4");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, b"x").unwrap();
        let mut app = app();
        let image = crate::features::snip::annotate::Image {
            width: 2,
            height: 2,
            rgba: vec![0; 16],
        };
        app.snip_undo = Some((
            1,
            Box::new(crate::features::snip::annotate::Annotator::new(image, 1.0)),
        ));
        let _ = app.record_discard_later(f, false);
        assert!(app.snip_undo.is_none());
    }

    /// K6-10: the discard pill's time runs out on the beat (a fake clock, no thread): the file
    /// is still there at 5.9 s and gone at 6 s; the same beat serves the "Snip closed" Undo.
    #[test]
    fn k6_10_the_discard_pill_runs_out_on_the_beat() {
        let f = crate::shared::paths::test_dir("rec-k6-10").join("rec-1.mp4");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, b"x").unwrap();
        let mut app = app();
        let _ = app.record_discard_later(f.clone(), false);
        assert!(app.rec_discard_counting());
        let t0 = app.rec.discard_count.as_ref().unwrap().1.started();
        let ms = std::time::Duration::from_millis;
        let early = app.lapse(t0 + ms(5900));
        crate::app::tests::run_task(&mut app, early);
        assert!(
            app.rec.discard.is_some() && f.exists(),
            "still there at 5.9 s"
        );
        let task = app.lapse(t0 + ms(6000));
        crate::app::tests::run_task(&mut app, task);
        assert!(app.rec.discard.is_none() && !f.exists(), "gone at 6 s");
        assert!(!app.rec_discard_counting());
    }

    /// K6-11: after an automatic save the result widget is still there at 19 s and gone (its
    /// window closed) at 20 s; saved by hand it goes at 10 s.
    #[test]
    fn k6_11_the_result_widget_after_an_automatic_save_stays_twenty_seconds() {
        let dir = std::env::temp_dir().join(format!("oc-k6-11-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (auto, stays, goes) in [(true, 19, 20), (false, 9, 10)] {
            let tmp = dir.join(format!("rec-{auto}.mp4"));
            std::fs::write(&tmp, b"fake-mp4").unwrap();
            let mut cfg = crate::shared::config::Config::default();
            cfg.snip.recording.save_on_stop = auto;
            cfg.snip.recording.video_folder = dir.join("saved").to_string_lossy().into_owned();
            crate::shared::config::with_test_config(cfg, || {
                let mut app = app();
                recording(&mut app);
                let _ = app.on_record_bar(B::Stop);
                let t0 = Instant::now();
                let _ = app.record_flushed(
                    Flushed {
                        file: Some(tmp.clone()),
                        poster: None,
                        wave: Vec::new(),
                        error: None,
                        nothing: false,
                    },
                    t0,
                );
                assert_eq!(app.rec.saved_label.is_some(), auto);
                assert!(app.windows.record_thumb_shown());
                app.rec.last_beat = t0;
                let _ = app.on_record_tick(t0 + Duration::from_secs(stays));
                assert!(
                    app.windows.record_thumb_shown(),
                    "auto={auto}: there at {stays} s"
                );
                let _ = app.on_record_tick(t0 + Duration::from_secs(goes));
                assert!(
                    !app.windows.record_thumb_shown(),
                    "auto={auto}: gone at {goes} s"
                );
            });
        }
    }

    /// R04B-2: a saved recording is named like the pictures (`OpenCircle-<date>_<time>.<ext>`).
    #[test]
    fn r04b_2_a_saved_recording_is_named_like_a_picture() {
        let dir = crate::shared::paths::test_dir("rec-name");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = app();
        let f = dir.join("rec-1.mp4");
        std::fs::write(&f, b"x").unwrap();
        app.rec.file = Some(f);
        let _ = app.record_save(Some(dir.join("out")));
        let name = std::fs::read_dir(dir.join("out"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .file_name()
            .to_string_lossy()
            .into_owned();
        let stamp = name
            .strip_prefix("OpenCircle-")
            .and_then(|n| n.strip_suffix(".mp4"));
        let shape = |c: char| if c.is_ascii_digit() { '9' } else { c };
        assert_eq!(
            stamp
                .map(|s| s.chars().map(shape).collect::<String>())
                .as_deref(),
            Some("9999-99-99_99-99-99"),
            "{name}"
        );
    }

    /// R02-25: drag-out waits for the file only where it is supported and there is none.
    #[test]
    fn r02_25_drag_out_reads_the_right_way_round() {
        assert_eq!(drag_out(true, false), DragOut::WaitsForFile);
        assert_eq!(drag_out(true, true), DragOut::Go);
        assert_eq!(drag_out(false, true), DragOut::Unsupported);
        assert_eq!(drag_out(false, false), DragOut::Unsupported);
    }

    /// R06-8: the bar's Hide items start a pick for an area or for a window, and clear it again;
    /// the pick flag never outlives its capture.
    #[test]
    fn r06_8_the_hide_items_start_a_pick_and_clear_the_zones() {
        let mut app = app();
        let _ = app.record_start_on(false, Target::Area, true);
        let _ = app.on_record_bar(B::HideArea);
        assert_eq!(app.hide_next, Some(false));
        let _ = app.on_record_bar(B::HideApp);
        assert_eq!(app.hide_next, Some(true));
        let _ = app.capture(
            Instant::now(),
            Some(crate::features::snip::screens::pick::Kind::Region),
        );
        assert_eq!(app.hide_next, None, "a capture clears it");
        app.rec.zones.add(Zone::Area((10, 10, 50, 50)));
        let _ = app.record_show(Instant::now());
        assert_eq!(app.windows.record_bar().map(|b| b.zones), Some(1));
        let can = usize::from(platform::monitor::can_hide_windows());
        assert_eq!(
            app.windows.zone_outlines().len(),
            can,
            "an outline on screen"
        );
        let _ = app.on_record_bar(B::HideClear);
        assert!(app.rec.zones.list().is_empty());
        assert!(app.windows.zone_outlines().is_empty(), "and it goes");
    }

    /// R06-9: the outlines are where the zones are, in logical px of the monitor holding them.
    #[test]
    fn r06_9_zone_outlines_follow_the_monitors_scale() {
        use crate::shared::platform::monitor::Place;
        let places = [
            Place {
                origin: (0, 0),
                px: (1920, 1080),
                scale: 1.0,
            },
            Place {
                origin: (1920, 0),
                px: (3840, 2160),
                scale: 2.0,
            },
        ];
        let zones = [
            Zone::Area((100, 50, 200, 100)),
            Zone::app(1, (2000, 400, 800, 600)),
        ];
        let got = zone_areas(&zones, &places);
        let at = |origin, px, scale| Place { origin, px, scale };
        assert_eq!(got[0], at((100, 50), (200, 100), 1.0));
        // physical px at the second monitor's own scale (not the first's: G3)
        assert_eq!(got[1], at((2000, 400), (800, 600), 2.0));
        assert_eq!(got[1].logical_origin(), Point::new(1000.0, 200.0));
        assert_eq!(got[1].size(), Size::new(400.0, 300.0));
    }

    /// R06-17: what a Hide pick adds: a dragged area is an area zone; a window pick is an app
    /// zone that follows that window; an app pick that lands on no window adds nothing.
    #[test]
    fn r06_17_a_hide_pick_adds_an_area_an_app_or_nothing() {
        use crate::app::message::Purpose;
        use crate::features::snip::screens::pick::{Pick, Snip};
        let area = Rectangle::new(Point::new(100.0, 100.0), Size::new(300.0, 200.0));
        let pick_for = |hide: bool, over: Rectangle| {
            let mut app = crate::app::tests::open_app(1280, 720, 1.0);
            let window = Pick::window(
                Rectangle::new(Point::new(50.0, 50.0), Size::new(500.0, 400.0)),
                "App",
                7,
            );
            let mut snip = Snip::new(vec![window], app.place(), true, None);
            snip.hide = Some(hide);
            app.o.purpose = Purpose::Snip(Box::new(snip));
            let _ = app.record_hide_picked(over);
            app.rec.zones.list()
        };
        assert_eq!(pick_for(false, area), [Zone::Area((100, 100, 300, 200))]);
        assert_eq!(
            pick_for(true, area),
            [Zone::app(7, (100, 100, 300, 200))],
            "the window under the pick"
        );
        let nowhere = Rectangle::new(Point::new(900.0, 600.0), Size::new(100.0, 50.0));
        assert!(
            pick_for(true, nowhere).is_empty(),
            "no window there: nothing to follow"
        );
    }

    /// R06-18: outlines show while Ready or paused anywhere, and while recording only where the OS
    /// keeps our windows out of the capture.
    #[test]
    fn r06_18_no_outline_while_recording_where_it_would_be_filmed() {
        let mut app = app();
        let _ = app.record_start_on(false, Target::Area, true);
        app.rec.zones.add(Zone::Area((10, 10, 50, 50)));
        let _ = app.record_show(Instant::now());
        let can = usize::from(platform::monitor::can_hide_windows());
        assert_eq!(app.windows.zone_outlines().len(), can, "Ready");
        let _ = app.on_record_bar(B::Record);
        let _ = app.record_show(Instant::now());
        assert_eq!(
            app.windows.zone_outlines().len(),
            can * usize::from(CAN_KEEP_WINDOWS_OUT_OF_CAPTURE),
            "recording"
        );
        let _ = app.on_record_bar(B::Pause);
        let _ = app.record_show(Instant::now());
        assert_eq!(app.windows.zone_outlines().len(), can, "paused");
    }

    /// R19-7: an area recording has a ring while it records (solid), while paused (dashed) and none
    /// at Ready, after Stop or Discard; a whole screen never has one.
    #[test]
    fn r19_7_the_ring_follows_the_recording() {
        let can = 1; // (the host's own ability is `rec.border_cut`: set here, so Wayland hosts test it too)
        let ring = |app: &App| usize::from(app.windows.area_border().is_some());
        let mut app = app();
        let _ = app.record_start_on(false, Target::Area, true);
        app.rec.border_cut = true;
        app.rec.region = Some((100, 100, 300, 200));
        let _ = app.record_show(Instant::now());
        assert_eq!(ring(&app), 0, "Ready: no ring yet");
        let _ = app.on_record_bar(B::Record);
        let _ = app.record_show(Instant::now());
        assert_eq!(ring(&app), can, "recording");
        assert!(app.windows.area_border().is_some_and(|r| !r.paused));
        let _ = app.on_record_bar(B::Pause);
        let _ = app.record_show(Instant::now());
        assert_eq!(ring(&app), can, "paused");
        assert!(app.windows.area_border().is_some_and(|r| r.paused));
        let _ = app.on_record_bar(B::Stop);
        let _ = app.record_show(Instant::now());
        assert_eq!(ring(&app), 0, "stopped: removed at once");
        // a discard
        let _ = app.record_start_on(false, Target::Area, true);
        app.rec.border_cut = true;
        app.rec.region = Some((100, 100, 300, 200));
        let _ = app.on_record_bar(B::Record);
        let _ = app.record_show(Instant::now());
        let _ = app.on_record_bar(B::Discard);
        let _ = app.record_show(Instant::now());
        assert_eq!(ring(&app), 0, "discarded");
        // a whole screen
        let _ = app.record_start_on(false, Target::WholeScreen, true);
        app.rec.border_cut = true;
        let _ = app.on_record_bar(B::Record);
        let _ = app.record_show(Instant::now());
        assert_eq!(ring(&app), 0, "whole screen: no ring");
    }

    /// R06-25: outlines: Ready and paused where windows can be placed; while recording only where
    /// the OS keeps them out of the capture; never on native Wayland.
    #[test]
    fn r06_25_outlines_follow_what_the_platform_can_do() {
        let p = |ph| shows_outlines(Some(ph), false, true);
        assert!(p(Phase::Ready) && p(Phase::Paused) && !p(Phase::Recording));
        assert!(shows_outlines(Some(Phase::Recording), true, true));
        for ph in [Phase::Ready, Phase::Paused, Phase::Recording] {
            assert!(
                !shows_outlines(Some(ph), true, false),
                "native Wayland: none"
            );
        }
        assert!(!shows_outlines(None, true, true));
    }

    /// R04C live (a PC or the Windows VM; play a tone first): the app's own glue for an audio
    /// recording (the bar's defaults, then the PC-sound switch on) for 5 s; the file goes to
    /// `OC_REC_OUT`. `cargo test live_app_audio_recording -- --ignored --nocapture`
    #[test]
    #[ignore = "needs real sound devices; run on a PC or the Windows VM"]
    fn live_app_audio_recording() {
        let mut app = app();
        let _ = app.record_begin(true, Target::WholeScreen, None);
        println!(
            "bar: mic {:?} of {:?}, sound {:?} on {}, muted {}",
            app.rec.bar.mic,
            app.rec.bar.mics,
            app.rec.bar.sound,
            app.rec.bar.sound_on,
            app.rec.bar.muted
        );
        let _ = app.on_record_bar(B::Sound(true));
        std::thread::sleep(Duration::from_secs(5));
        let _ = app.on_record_bar(B::Stop);
        let done = app.rec.flushing.take().expect("flushing").recv().unwrap();
        assert_eq!(done.error, None);
        let file = done.file.expect("a file");
        if let Some(to) = std::env::var_os("OC_REC_OUT") {
            std::fs::copy(file, to).unwrap();
        }
    }

    /// U02-2: PC sound defaults OFF, toggling it updates bar + config, and options
    /// (fps, show_cursor, countdown) update the bar.
    #[test]
    fn u02_2_pc_sound_defaults_off_and_options_update_bar() {
        let mut app = app();
        let _ = app.record_start(false, Target::Area);
        assert!(!app.rec.bar.sound_on, "PC sound must default OFF");
        assert_eq!(app.rec.bar.fps, 30);
        assert!(app.rec.bar.show_cursor);
        assert_eq!(app.rec.bar.countdown, 3);
        let _ = app.on_record_bar(B::ToggleSound);
        assert!(app.rec.bar.sound_on, "ToggleSound turns PC sound on");
        let _ = app.on_record_bar(B::SetFps(60));
        let _ = app.on_record_bar(B::SetCursor(false));
        let _ = app.on_record_bar(B::SetCountdown(0));
        assert_eq!(app.rec.bar.fps, 60);
        assert!(!app.rec.bar.show_cursor);
        assert_eq!(app.rec.bar.countdown, 0);
    }

    /// U02-3: with save_on_stop ON, Stop moves the finished temp file straight into the configured
    /// folder and populates saved_label on the result widget; with save_on_stop OFF, the temp file
    /// stays untouched until Save.
    #[test]
    fn u02_3_save_on_stop_moves_file_and_switch_off_keeps_temp() {
        let dir = std::env::temp_dir().join(format!("oc-u02-3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let save_dir = dir.join("Videos").join("OpenCircle");
        let tmp = dir.join("rec-1.mp4");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&tmp, b"fake-mp4").unwrap();

        let mut cfg = crate::shared::config::Config::default();
        cfg.snip.recording.save_on_stop = true;
        cfg.snip.recording.video_folder = save_dir.to_string_lossy().into_owned();
        crate::shared::config::with_test_config(cfg, || {
            let mut app = app();
            recording(&mut app);
            let _ = app.on_record_bar(B::Stop);
            let _ = app.record_flushed(
                Flushed {
                    file: Some(tmp.clone()),
                    poster: None,
                    wave: Vec::new(),
                    error: None,
                    nothing: false,
                },
                Instant::now(),
            );
            assert!(!tmp.exists(), "temp moved into save_dir");
            let saved = app.rec.file.as_ref().expect("saved path kept");
            assert!(saved.starts_with(&save_dir) && saved.exists());
            assert_eq!(app.rec.saved_label.as_deref(), Some("Videos/OpenCircle"));
        });

        let tmp2 = dir.join("rec-2.mp4");
        std::fs::write(&tmp2, b"fake-mp4-2").unwrap();
        let mut cfg_off = crate::shared::config::Config::default();
        cfg_off.snip.recording.save_on_stop = false;
        cfg_off.snip.recording.video_folder = save_dir.to_string_lossy().into_owned();
        crate::shared::config::with_test_config(cfg_off, || {
            let mut app = app();
            recording(&mut app);
            let _ = app.on_record_bar(B::Stop);
            let _ = app.record_flushed(
                Flushed {
                    file: Some(tmp2.clone()),
                    poster: None,
                    wave: Vec::new(),
                    error: None,
                    nothing: false,
                },
                Instant::now(),
            );
            assert!(tmp2.exists(), "save_on_stop=false keeps temp file");
            assert_eq!(app.rec.saved_label, None);
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// U04-3: audio result chip uses the recording's real waveform (not Fake::wave) and Play
    /// toggles in-chip playback without launching an external app.
    #[test]
    fn u04_3_audio_chip_uses_real_waveform_and_plays_in_chip() {
        let mut app = app();
        let _ = app.record_start_on(true, Target::WholeScreen, true);
        app.rec.state = State::Stopping { audio_only: true };
        let real_wave = vec![0.12; 15]
            .into_iter()
            .chain(vec![0.95; 15])
            .collect::<Vec<_>>();
        let _ = app.record_flushed(
            Flushed {
                file: None,
                poster: None,
                wave: real_wave.clone(),
                error: None,
                nothing: false,
            },
            Instant::now(),
        );
        assert_eq!(app.rec.state, State::Result { audio_only: true });
        let thumb = app.windows.record_thumb().expect("audio chip open");
        assert_eq!(thumb.wave, real_wave, "chip must show real waveform");
        assert_ne!(
            thumb.wave,
            Fake::wave(30),
            "chip must never fall back to Fake::wave"
        );
        // Play opens the player in the chip: no other app is launched for it
        let file = PathBuf::from("/nowhere/u04-3-in-chip.m4a");
        app.rec.file = Some(file.clone());
        let _ = app.on_record_result(thumb::Msg::Play);
        assert!(app.rec.player.is_some(), "Play opens the in-process player");
        std::thread::sleep(Duration::from_millis(100));
        assert!(
            !crate::shared::platform::sys::open::launched()
                .iter()
                .any(|l| l.contains("u04-3-in-chip")),
            "Play of audio must not launch an external app"
        );
    }

    /// U04B-1: Play of audio never blocks `update`: the chip shows its loading state at once
    /// (Pause, time standing still), Play again while it opens cancels, and a player that
    /// failed to open resets the chip and shows the plain error pill.
    #[test]
    fn u04b_1_play_opens_off_the_ui_thread_and_a_failure_resets_the_chip() {
        let mut app = app();
        let _ = app.record_start_on(true, Target::WholeScreen, true);
        app.rec.state = State::Stopping { audio_only: true };
        let _ = app.record_flushed(
            Flushed {
                file: None,
                poster: None,
                wave: vec![0.5; 30],
                error: None,
                nothing: false,
            },
            Instant::now(),
        );
        app.rec.file = Some(PathBuf::from("/nowhere/u04b-1.m4a"));
        let (player, _tx) = Player::opening_for_test();
        app.rec.player = Some(player);
        app.windows.record_audio_loading();
        let t = app.windows.record_thumb().unwrap();
        assert!(t.loading && t.playing);
        // the time stands still while it opens
        let at = app.rec.last_beat + Duration::from_secs(1);
        let _ = app.on_record_tick(at);
        assert_eq!(app.windows.record_thumb().unwrap().play_pos, Duration::ZERO);
        // Play again: cancelled
        let _ = app.on_record_result(thumb::Msg::Play);
        let t = app.windows.record_thumb().unwrap();
        assert!(app.rec.player.is_none() && !t.loading && !t.playing);
        // a failure: the chip is reset and the pill is the plain error
        let (player, tx) = Player::opening_for_test();
        app.rec.player = Some(player);
        app.windows.record_audio_loading();
        tx.send(Err("no device".into())).unwrap();
        let ticked = app.on_record_tick(at + Duration::from_millis(100));
        assert!(ticked.units() > 0, "the error pill's window opens");
        let t = app.windows.record_thumb().unwrap();
        assert!(app.rec.player.is_none() && !t.loading && !t.playing);
        assert!(
            app.windows
                .toasts()
                .iter()
                .any(|(w, _)| w == t!(rec_play_failed)),
            "{:?}",
            app.windows.toasts()
        );
    }

    /// U04B-2: an audio file with no waveform (an offered one) is decoded once, off the UI
    /// thread: the chip opens with the flat baseline and gets the bars in place; a stale
    /// file's bars are ignored.
    #[test]
    fn u04b_2_waveform_of_an_offered_file_is_decoded_off_the_ui_thread_once() {
        let mut app = app();
        let file = PathBuf::from("/nowhere/u04b-2.m4a");
        app.rec.file = Some(file.clone());
        app.rec.state = State::Result { audio_only: true };
        app.rec.bar.audio_only = true;
        let _ = app.record_show(Instant::now());
        let flat = crate::shared::platform::audio::player::wave_bars(&[], WAVE_BARS);
        assert_eq!(app.windows.record_thumb().unwrap().wave, flat);
        assert_eq!(app.rec.wave_for.as_ref(), Some(&file), "asked once");
        let bars = vec![0.9; WAVE_BARS];
        let _ = app.record_wave(PathBuf::from("/nowhere/other.m4a"), vec![0.3; WAVE_BARS]);
        assert!(app.rec.wave.is_empty(), "a stale file's bars are ignored");
        let _ = app.record_wave(file, bars.clone());
        assert_eq!(app.rec.wave, bars);
        assert_eq!(app.windows.record_thumb().unwrap().wave, bars, "in place");
    }

    /// U04B-6: the "Saved to ..." pill the thumbnail leaves when it slides away has Show in
    /// folder: pressing it opens the folder with the file selected and the pill goes.
    #[test]
    fn u04b_6_the_slide_away_saved_pill_shows_the_file_in_its_folder() {
        let dir = crate::shared::paths::test_dir("rec-saved-pill");
        let _ = std::fs::remove_dir_all(&dir);
        let save_dir = dir.join("Videos").join("OpenCircle");
        std::fs::create_dir_all(&dir).unwrap();
        let tmp = dir.join("rec-pill.mp4");
        std::fs::write(&tmp, b"fake-mp4").unwrap();
        let mut cfg = crate::shared::config::Config::default();
        cfg.snip.recording.save_on_stop = true;
        cfg.snip.recording.video_folder = save_dir.to_string_lossy().into_owned();
        crate::shared::config::with_test_config(cfg, || {
            let mut app = app();
            recording(&mut app);
            let _ = app.on_record_bar(B::Stop);
            let _ = app.record_flushed(
                Flushed {
                    file: Some(tmp.clone()),
                    poster: None,
                    wave: Vec::new(),
                    error: None,
                    nothing: false,
                },
                Instant::now(),
            );
            let saved = app.rec.file.clone().expect("saved path kept");
            let _ = app.on_record_tick(app.rec.last_beat + thumb::SLIDE * 4);
            assert_eq!(app.rec.state, State::Idle, "slid away");
            let pills = app.windows.toasts();
            assert!(
                pills.iter().any(|(w, _)| w.starts_with("Saved to ")),
                "{pills:?}"
            );
            assert!(app.rec_saved_show_pending());
            let _ = app.update(Message::Windows(crate::app::windows::Msg::ToastAction));
            assert!(!app.rec_saved_show_pending());
            let want = saved.parent().unwrap().to_string_lossy().into_owned();
            let end = Instant::now() + Duration::from_secs(5);
            while Instant::now() < end
                && !crate::shared::platform::sys::open::launched().contains(&want)
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(
                crate::shared::platform::sys::open::launched().contains(&want),
                "Show in folder opens the saved file's folder"
            );
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// U04-4: Open with / Show in folder / Play of a video keep the result widget pinned so it
    /// does not slide away while the other app has focus; an unpinned slide-away still dismisses.
    #[test]
    fn u04_4_external_actions_keep_result_widget_pinned() {
        for act in [
            thumb::Msg::OpenWith,
            thumb::Msg::ShowInFolder,
            thumb::Msg::Play,
        ] {
            let mut app = app();
            recording(&mut app);
            let _ = app.on_record_bar(B::Stop);
            app.rec.file = Some(PathBuf::from("/nowhere/u04-4-test.mp4"));
            assert_eq!(app.rec.state, State::Result { audio_only: false });
            let t0 = app.rec.last_beat;
            let _ = app.on_record_result(act);
            assert_eq!(
                app.rec.state,
                State::Result { audio_only: false },
                "{act:?} must keep the result widget open"
            );
            assert!(
                app.windows.record_thumb().is_some_and(|t| t.pinned),
                "{act:?} must pin the result widget"
            );
            let _ = app.on_record_tick(t0 + thumb::SLIDE * 4);
            assert_eq!(
                app.rec.state,
                State::Result { audio_only: false },
                "{act:?}: pinned result widget must not slide away while another app has focus"
            );
        }
    }

    #[test]
    fn c03_video_play_and_audio_expand_open_trim_player() {
        // Video result widget Play opens the trim player
        let mut a1 = app();
        recording(&mut a1);
        let _ = a1.on_record_bar(B::Stop);
        a1.rec.file = Some(PathBuf::from("/nowhere/c03-video.mp4"));
        let _ = a1.on_record_result(thumb::Msg::Play);
        let tp = a1
            .windows
            .trim_player()
            .expect("video Play opens trim player");
        assert!(!tp.audio_only);
        // Esc (through the window's own message) does not close it; Cancel does
        let id = a1.windows.trim_player_window().unwrap();
        let _ = a1.update(Message::Windows(crate::app::windows::Msg::TrimKey(
            id,
            trim_player::TrimKey::Esc,
        )));
        assert!(a1.windows.trim_player().is_some(), "Esc keeps it open");
        let _ = a1.on_trim_player(trim_player::Msg::Cancel);
        assert!(a1.windows.trim_player().is_none());

        // Audio chip Expand opens the audio trim player
        let mut app2 = app();
        let _ = app2.record_start_on(true, Target::WholeScreen, true);
        app2.rec.state = State::Stopping { audio_only: true };
        let _ = app2.record_flushed(
            Flushed {
                file: None,
                poster: None,
                wave: vec![0.4; 30],
                error: None,
                nothing: false,
            },
            Instant::now(),
        );
        app2.rec.file = Some(PathBuf::from("/nowhere/c03-audio.ogg"));
        let _ = app2.on_record_result(thumb::Msg::Expand);
        let tp2 = app2
            .windows
            .trim_player()
            .expect("audio Expand opens trim player");
        assert!(tp2.audio_only);
        assert_eq!(tp2.wave.len(), trim_player::WAVE_BARS);
    }

    /// U05B-4: Save as copy leaves the trim player's playback alone; Save trimmed releases the
    /// file, and a stopped or failed save gives Play back (video and audio).
    #[test]
    fn u05b_4_a_stopped_or_failed_save_gives_play_back() {
        let dir = crate::shared::paths::test_dir("u05b-4");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("u05b4.mp4");
        std::fs::write(&file, b"not-a-real-mp4").unwrap();
        let mut cfg = crate::shared::config::Config::default();
        cfg.snip.recording.video_folder = dir.join("saved").to_string_lossy().into_owned();
        crate::shared::config::with_test_config(cfg, || {
            let mut app = app();
            recording(&mut app);
            let _ = app.on_record_bar(B::Stop);
            app.rec.file = Some(file);
            let _ = app.on_record_result(thumb::Msg::Play);
            assert!(app.rec.trim_video.is_some());
            let range = trim::TrimRange::full(Duration::from_secs(5));

            let _ = app.start_trim_save(false, range, false, Cut::Copy);
            assert!(app.rec.trim_video.is_some(), "a copy keeps the player");
            app.rec
                .trim_job
                .take()
                .unwrap()
                .cancel
                .store(true, std::sync::atomic::Ordering::Relaxed);

            let _ = app.start_trim_save(true, range, false, Cut::Copy);
            assert!(
                app.rec.trim_video.is_none(),
                "Save trimmed releases the file"
            );
            let _ = app.on_trim_player(trim_player::Msg::StopSaving);
            beat_until_job_ends(&mut app);
            assert!(app.rec.trim_video.is_some(), "Stop gives Play back");

            // a failed save (the file is no recording; a cut, as a whole range is only copied): the same
            let mut cut = range;
            cut.set_start(Duration::from_secs(1));
            let _ = app.start_trim_save(true, cut, false, Cut::Copy);
            assert!(app.rec.trim_video.is_none());
            let mut at = app.rec.last_beat;
            for _ in 0..200 {
                at += Duration::from_millis(50);
                let _ = app.on_record_tick(at);
                if app.rec.trim_job.is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            assert!(app.rec.trim_job.is_none(), "the save ended");
            assert!(
                app.rec.trim_video.is_some(),
                "a failed save gives Play back"
            );
        });
    }

    /// U05B-6 (changed by U-06 item 8): the real capture start (`App::capture`) leaves an open
    /// result widget and the trim player beside it: a Snip can pick them.
    #[test]
    fn u05b_6_the_capture_start_leaves_the_result_widget() {
        let mut app = app();
        recording(&mut app);
        let _ = app.on_record_bar(B::Stop);
        app.rec.file = Some(PathBuf::from("/nowhere/u05b-6.mp4"));
        let _ = app.on_record_result(thumb::Msg::Play);
        assert!(app.windows.record_thumb().is_some() && app.windows.trim_player().is_some());
        let _ = app.capture(Instant::now(), None);
        assert!(app.windows.record_thumb().is_some(), "the result widget");
        assert!(app.windows.trim_player().is_some(), "the trim player");
        assert_eq!(app.rec.state, State::Result { audio_only: false });
    }

    /// U05B-9: Save trimmed on a video reads the new first frame, and the widget's poster is
    /// replaced by it.
    #[test]
    fn u05b_9_save_trimmed_refreshes_the_poster() {
        let mut app = app();
        recording(&mut app);
        let _ = app.on_record_bar(B::Stop);
        app.rec.file = Some(PathBuf::from("/nowhere/u05b-9.mp4"));
        let _ = app.on_record_result(thumb::Msg::Play);
        let (ptx, prx) = std::sync::mpsc::channel();
        let (dtx, drx) = std::sync::mpsc::channel();
        app.rec.trim_job = Some(TrimJob {
            cancel: Default::default(),
            progress: prx,
            done: drx,
            replace_original: true,
            kept_duration: Duration::from_secs(2),
            export: None,
        });
        dtx.send(Ok(PathBuf::from("/nowhere/u05b-9.mp4"))).unwrap();
        drop(ptx);
        let _ = app.tick_trim_player();
        assert!(app.rec.poster_probe.is_some(), "the first frame is read");
        // the frame arrives
        app.set_poster(2, 1, vec![9; 8]);
        assert!(app.rec.poster_probe.is_none());
        // W-D: fitted to the poster box (760x428 = 2x), not the frame's own shape
        let (w, h, px) = app.rec.poster.clone().expect("the poster");
        assert_eq!((w, h, px.len()), (760, 428, 760 * 428 * 4));
        assert!(app.windows.record_thumb().unwrap().poster.is_some());
    }

    /// U05-1 (changed by U-06 item 8): a new capture leaves the result widget (it can be
    /// snipped), a new recording closes it (no result widget ever shows while one runs).
    #[test]
    fn u05_1_new_capture_keeps_and_new_recording_closes_previous_result_widget() {
        let dir = crate::shared::paths::test_dir("u05-close-result");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("u05-unsaved.m4a");
        std::fs::write(&f, b"audio").unwrap();

        // A) A new capture leaves the result widget (a Snip can pick it, U-06 item 8).
        let mut app = app();
        let _ = app.record_start(true, Target::WholeScreen);
        let _ = app.on_record_bar(B::Stop);
        assert!(app.windows.record_thumb().is_some());
        app.rec.file = Some(f.clone());
        app.rec.in_use = false;
        let _ = app.update(Message::Trigger(crate::Trigger::Capture(Instant::now())));
        assert!(
            app.windows.record_thumb().is_some(),
            "a new capture keeps the result widget up"
        );
        assert!(matches!(app.rec.state, State::Result { .. }));

        // B) Starting a new recording while a result widget is open closes it immediately.
        let _ = app.record_start(true, Target::WholeScreen);
        assert!(
            app.windows.record_thumb().is_none(),
            "no result widget ever shows while a recording runs"
        );
        assert!(matches!(
            app.rec.state,
            State::Recording { audio_only: true }
        ));
    }

    /// U05-4: Video Play opens the in-app trim player and NEVER calls the external opener.
    #[test]
    fn u05_4_video_play_opens_trim_player_and_never_external_opener() {
        let dir = crate::shared::paths::test_dir("u05-video-play");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("u05_video_play_check.mp4");
        std::fs::write(&video, b"not-a-real-mp4").unwrap();

        let mut app = app();
        let _ = app.record_start(false, Target::Area);
        let _ = app.on_record_bar(B::Record);
        let _ = app.on_record_bar(B::Stop);
        app.rec.file = Some(video.clone());
        let _ = app.on_record_result(thumb::Msg::Play);
        assert!(
            app.windows.trim_player().is_some(),
            "video Play opens the in-app trim player"
        );
        assert!(
            !crate::shared::platform::sys::open::launched()
                .iter()
                .any(|s| s.contains("u05_video_play_check.mp4")),
            "video Play must never call the external opener"
        );
    }
    /// U-06 item 1: the real flow of a drag: the bar is grabbed, its window reports its moves
    /// (the subscription, `wants_moves`), and its Options menu, resize and phase change keep the
    /// dragged spot. Before, no subscription carried the move, so the bar jumped to the top.
    #[test]
    fn u06_1_a_dragged_bar_keeps_its_spot_through_menu_resize_and_phase() {
        for audio in [false, true] {
            let mut app = app();
            let _ = match audio {
                true => app.record_start_on(true, Target::WholeScreen, true),
                false => app.record_start_on(false, Target::Area, true),
            };
            assert!(app.windows.wants_moves(), "the bar's moves are heard");
            let id = app.windows.record_bar_window().expect("bar open");
            let _ = app.on_record_bar(B::Grab);
            // (a spot well inside any screen: a bar dragged so that its widest phase (618 px with the
            // end padding) passes the work area's right edge is pulled back inside, on purpose; the
            // CI runner's 1024 px wide Windows screen did that to x = 412)
            let dragged = iced::Point::new(212.0, 233.0);
            let _ = app.update(Message::Windows(crate::app::windows::Msg::Moved(
                id, dragged,
            )));
            let at = |app: &App| app.windows.record_bar_at();
            assert_eq!(at(&app), Some(dragged));
            let _ = app.on_record_bar(B::MenuOptions);
            assert_eq!(at(&app), Some(dragged), "Options menu opened");
            let _ = app.on_record_bar(B::Menu);
            assert_eq!(at(&app), Some(dragged), "devices menu opened");
            let _ = app.on_record_bar(B::Record);
            assert_eq!(at(&app), Some(dragged), "phase changed");
        }
    }
    /// U-06 item 5: the trim player's picture follows the video while it plays: each tick puts
    /// the decoder's newest frame on the player (the pictures differ, so the handle does).
    #[test]
    fn u06_5_the_trim_players_picture_changes_while_it_plays() {
        let mut app = app();
        recording(&mut app);
        let _ = app.on_record_bar(B::Stop);
        app.rec.file = Some(PathBuf::from("/nowhere/u06-5.mp4"));
        let _ = app.on_record_result(thumb::Msg::Play);
        let frame = |v: u8| (2u32, 2u32, vec![v; 16]);
        app.rec.trim_video = Some(VideoPlayer::scripted(vec![
            frame(10),
            frame(90),
            frame(200),
        ]));
        let shown = |app: &App| app.windows.trim_player().and_then(|tp| tp.frame.clone());
        let start = shown(&app);
        let _ = app.on_trim_player(trim_player::Msg::TogglePlay);
        assert!(app.windows.trim_player().unwrap().playing);
        let mut seen = vec![start];
        let t0 = app.rec.last_beat;
        for n in 1..=3u32 {
            let _ = app.on_record_tick(t0 + Duration::from_millis(16 * n as u64));
            seen.push(shown(&app));
        }
        for pair in seen.windows(2).skip(1) {
            assert_ne!(
                pair[0].as_ref().map(|h| h.id()),
                pair[1].as_ref().map(|h| h.id())
            );
        }
    }
    /// P-04/3: the trim player's size line is the decoded stream's frame size, not the
    /// screen's (a recovered leftover opens with no region: it showed 1922x848 for 600x350).
    #[test]
    fn p04_3_the_trim_players_size_is_the_streams_frame_size() {
        let mut app = app();
        recording(&mut app);
        let _ = app.on_record_bar(B::Stop);
        app.rec.file = Some(PathBuf::from("/nowhere/p04-3.mp4"));
        app.rec.place.px = (1922, 848);
        let _ = app.on_record_result(thumb::Msg::Play);
        app.rec.trim_video = Some(VideoPlayer::scripted(vec![(6, 3, vec![0; 72])]));
        let _ = app.on_trim_player(trim_player::Msg::TogglePlay);
        let _ = app.on_record_tick(app.rec.last_beat + Duration::from_millis(16));
        assert_eq!(app.windows.trim_player().unwrap().resolution, Some((6, 3)));
    }
    /// P2 item 2: the poster is read by `first_frame` on a worker thread (never by a whole
    /// `VideoPlayer`: that decodes the sound too); a file that gives none ends the probe quietly.
    #[test]
    fn p2_2_the_poster_probe_reads_one_picture_on_a_worker() {
        let mut app = app();
        app.rec.poster_probe = Some(poster_of(PathBuf::from("/nowhere/p2-2.mp4")));
        let until = Instant::now() + Duration::from_secs(10);
        while app.rec.poster_probe.is_some() && Instant::now() < until {
            app.tick_poster_probe();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.rec.poster_probe.is_none(), "the probe ended");
        assert!(app.rec.poster.is_none(), "no picture, no poster");
    }

    /// U-06 item 6: through the real key message, Esc on a changed trim asks and keeps the
    /// player open (the trim is not lost); Discard closes it.
    #[test]
    fn u06_6_esc_in_the_open_player_asks_before_losing_the_trim() {
        let mut app = app();
        recording(&mut app);
        let _ = app.on_record_bar(B::Stop);
        app.rec.file = Some(PathBuf::from("/nowhere/u06-6.mp4"));
        let _ = app.on_record_result(thumb::Msg::Play);
        let id = app.windows.trim_player_window().unwrap();
        let esc = Message::Windows(crate::app::windows::Msg::TrimKey(
            id,
            trim_player::TrimKey::Esc,
        ));
        let _ = app.update(esc.clone());
        assert!(app.windows.trim_player().is_some_and(|t| !t.asking));
        let range = &mut app.windows.trim_player_mut().unwrap().range;
        (range.duration, range.end) = (Duration::from_secs(60), Duration::from_secs(60));
        range.set_end(Duration::from_secs(30));
        let _ = app.update(esc);
        assert!(app.windows.trim_player().is_some_and(|t| t.asking));
        let _ = app.on_trim_player(trim_player::Msg::Discard);
        assert!(app.windows.trim_player().is_none());
    }
    /// W-01 K5: Esc through the one router (`Msg::Esc`) reaches the trim player as its own
    /// question (`Esc::Ask`): it asks about a changed trim, keeps the player open.
    #[test]
    fn k5_esc_router_asks_the_trim_player_its_question() {
        let mut app = app();
        recording(&mut app);
        let _ = app.on_record_bar(B::Stop);
        app.rec.file = Some(PathBuf::from("/nowhere/k5-esc.mp4"));
        let _ = app.on_record_result(thumb::Msg::Play);
        let id = app.windows.trim_player_window().unwrap();
        let range = &mut app.windows.trim_player_mut().unwrap().range;
        (range.duration, range.end) = (Duration::from_secs(60), Duration::from_secs(60));
        range.set_end(Duration::from_secs(30));
        // Esc in some other window: nothing
        let other = crate::app::windows::Msg::Esc(iced::window::Id::unique());
        let task = app.windows.update(other).map(Message::Windows);
        crate::app::tests::run_task(&mut app, task);
        assert!(app.windows.trim_player().is_some_and(|t| !t.asking));
        // Esc in the player's own window: it asks
        let task = (app.windows)
            .update(crate::app::windows::Msg::Esc(id))
            .map(Message::Windows);
        crate::app::tests::run_task(&mut app, task);
        assert!(app.windows.trim_player().is_some_and(|t| t.asking));
    }
    /// R-16: Save trimmed with nothing trimmed does nothing: no job, the player stays as it is,
    /// the file is not touched; with a handle moved it starts a save. Save as copy of the whole
    /// recording is a plain file copy: no encoder is opened.
    #[test]
    fn r16_save_trimmed_with_nothing_trimmed_does_nothing() {
        let mut app = app();
        recording(&mut app);
        let _ = app.on_record_bar(B::Stop);
        app.rec.file = Some(PathBuf::from("/nowhere/p10.mp4"));
        let _ = app.on_record_result(thumb::Msg::Play);
        let range = &mut app.windows.trim_player_mut().unwrap().range;
        (range.duration, range.end) = (Duration::from_secs(3471), Duration::from_secs(3471));
        let _ = app.on_trim_player(trim_player::Msg::SaveTrimmed);
        let _ = app.on_trim_player(trim_player::Msg::SaveExact);
        assert!(app.rec.trim_job.is_none(), "no save job for a full range");
        let tp = app.windows.trim_player().expect("the player stays open");
        assert!(!tp.is_saving(), "no progress row");
        assert_eq!(app.rec.file, Some(PathBuf::from("/nowhere/p10.mp4")));

        let range = &mut app.windows.trim_player_mut().unwrap().range;
        (range.duration, range.end) = (Duration::from_secs(60), Duration::from_secs(60));
        range.set_end(Duration::from_secs(30));
        let _ = app.on_trim_player(trim_player::Msg::SaveTrimmed);
        assert!(app.rec.trim_job.is_some(), "a trimmed range is saved");
    }

    /// Runs the save job to its end by the UI's tick (a deadline, never a sleep).
    fn finish_save(app: &mut App) {
        let mut at = app.rec.last_beat;
        let deadline = Instant::now() + Duration::from_secs(20);
        while app.rec.trim_job.is_some() && Instant::now() < deadline {
            at += Duration::from_millis(50);
            let _ = app.on_record_tick(at);
            std::thread::yield_now();
        }
        assert!(app.rec.trim_job.is_none(), "the save ended");
    }

    /// The files in `dir`, by name.
    fn names(dir: &Path) -> Vec<String> {
        let mut all: Vec<String> = std::fs::read_dir(dir)
            .map(|d| {
                (d.flatten())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        all.sort();
        all
    }

    /// R-16 + VM W-B: "Save as copy" runs off the UI thread to its end (a plain copy of a whole
    /// recording; no encoder) and lands in the SAVE FOLDER as `<stamp>-trimmed.mp4`, never beside
    /// the temp recording; the words name the folder and the player closes.
    #[test]
    fn w_b_save_as_copy_lands_in_the_save_folder_and_names_it() {
        let dir = crate::shared::paths::test_dir("w-b-copy");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("r16.mp4");
        std::fs::write(&file, vec![7u8; 3_000_000]).unwrap();
        let save = dir.join("saved");
        let mut cfg = crate::shared::config::Config::default();
        cfg.snip.recording.video_folder = save.to_string_lossy().into_owned();
        crate::shared::config::with_test_config(cfg, || {
            let mut app = app();
            recording(&mut app);
            let _ = app.on_record_bar(B::Stop);
            app.rec.file = Some(file.clone());
            let _ = app.on_record_result(thumb::Msg::Play);
            let range = trim::TrimRange::full(Duration::from_secs(5));
            let _ = app.start_trim_save(false, range, false, Cut::Copy);
            assert!(app.rec.trim_job.is_some());
            finish_save(&mut app);
            let made = names(&save);
            assert_eq!(made.len(), 1, "{made:?}");
            assert!(made[0].ends_with("-trimmed.mp4"), "{made:?}");
            assert_eq!(std::fs::read(save.join(&made[0])).unwrap().len(), 3_000_000);
            assert_eq!(
                names(&dir),
                ["r16.mp4", "saved"],
                "nothing beside the temp file"
            );
            assert!(app.windows.trim_player().is_none(), "the player closes");
            let want = t!(rec_saved_in).replace("{}", &folder_short_label(&save));
            assert!(
                app.windows.toasts().iter().any(|(w, _)| *w == want),
                "{want}: {:?}",
                app.windows.toasts()
            );
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// VM W-C: the trim view's "Save as MP4" is an EXPORT of the range as a new MP4 in the save
    /// folder: the recording is never replaced, the view stays open, the words name the folder.
    #[test]
    fn w_c_save_as_mp4_in_the_trim_view_exports_and_never_replaces() {
        let dir = crate::shared::paths::test_dir("w-c-mp4");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("w-c.mp4");
        std::fs::write(&file, vec![7u8; 1_000_000]).unwrap();
        let save = dir.join("saved");
        let mut cfg = crate::shared::config::Config::default();
        cfg.snip.recording.video_folder = save.to_string_lossy().into_owned();
        crate::shared::config::with_test_config(cfg, || {
            let mut app = app();
            recording(&mut app);
            let _ = app.on_record_bar(B::Stop);
            app.rec.file = Some(file.clone());
            let _ = app.on_record_result(thumb::Msg::Play);
            let range = &mut app.windows.trim_player_mut().unwrap().range;
            (range.duration, range.end) = (Duration::from_secs(60), Duration::from_secs(60));
            range.set_end(Duration::from_secs(30));
            let _ = app.on_trim_player(trim_player::Msg::Export(Item::Mp4));
            let job = app.rec.trim_job.as_ref().expect("a save job");
            assert!(!job.replace_original, "never replaces the recording");
            assert!(job.export.as_ref().is_some_and(|e| !e.copy));
            finish_save(&mut app);
            // (this file is no recording, so the cut fails here: the point is where it goes)
            assert_eq!(std::fs::read(&file).unwrap().len(), 1_000_000, "untouched");
            assert_eq!(app.rec.file, Some(file.clone()));
            assert!(app.windows.trim_player().is_some(), "the view stays open");
            // a whole-range export is a plain copy: it lands, named like the other rows
            let whole = trim::TrimRange::full(Duration::from_secs(5));
            let _ = app.start_trim_save(false, whole, false, Write::Export(Item::Mp4));
            finish_save(&mut app);
            let made = names(&save);
            assert_eq!(made.len(), 1, "{made:?}");
            assert!(
                made[0].starts_with("OpenCircle-") && made[0].ends_with(".mp4"),
                "{made:?}"
            );
            assert!(!made[0].contains("trimmed"), "{made:?}");
            assert_eq!(std::fs::read(save.join(&made[0])).unwrap().len(), 1_000_000);
            assert!(app.windows.trim_player().is_some(), "the view stays open");
            let want = t!(rec_saved_in).replace("{}", &folder_short_label(&save));
            assert!(
                app.windows.toasts().iter().any(|(w, _)| *w == want),
                "{:?}",
                app.windows.toasts()
            );
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// R-18: an export from the trim view runs off the UI thread with the progress row; it ends
    /// within a deadline (here the file is not a recording: the failure is shown, nothing is left
    /// in the folder, the player is usable again); Stop ends it and its flag is raised.
    #[test]
    fn r18_an_export_runs_in_the_background_and_ends_or_stops_within_a_deadline() {
        let dir = crate::shared::paths::test_dir("r18-export");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("r18.mp4");
        std::fs::write(&file, vec![7u8; 4096]).unwrap();
        let save = dir.join("saved");
        let mut cfg = crate::shared::config::Config::default();
        cfg.snip.recording.video_folder = save.to_string_lossy().into_owned();
        crate::shared::config::with_test_config(cfg, || {
            let mut app = app();
            recording(&mut app);
            let _ = app.on_record_bar(B::Stop);
            app.rec.file = Some(file.clone());
            let _ = app.on_record_result(thumb::Msg::Play);
            for item in [Item::NoSound, Item::SoundOnly, Item::Gif] {
                let _ = app.on_trim_player(trim_player::Msg::Export(item));
                let tp = app.windows.trim_player().expect("the player stays open");
                assert!(tp.is_saving() && tp.exporting, "{item:?}: the progress row");
                assert!(app.rec.trim_job.is_some(), "{item:?}");
                let mut at = app.rec.last_beat;
                let deadline = Instant::now() + Duration::from_secs(20);
                while app.rec.trim_job.is_some() && Instant::now() < deadline {
                    at += Duration::from_millis(50);
                    let _ = app.on_record_tick(at);
                    std::thread::yield_now();
                }
                assert!(app.rec.trim_job.is_none(), "{item:?}: the save ended");
                assert!(
                    !app.windows.trim_player().unwrap().is_saving(),
                    "{item:?}: failed, the player is usable again"
                );
                assert_eq!(
                    std::fs::read(&file).unwrap().len(),
                    4096,
                    "the original stays"
                );
                let left: Vec<_> = std::fs::read_dir(&save)
                    .map(|d| d.flatten().map(|e| e.file_name()).collect())
                    .unwrap_or_default();
                assert!(left.is_empty(), "{item:?}: nothing half-written: {left:?}");
            }
            // Stop: the job's flag is raised and the progress row goes
            let _ = app.on_trim_player(trim_player::Msg::Export(Item::NoSound));
            let flag = app.rec.trim_job.as_ref().expect("a job").cancel.clone();
            let _ = app.on_trim_player(trim_player::Msg::StopSaving);
            assert!(flag.load(std::sync::atomic::Ordering::Relaxed));
            beat_until_job_ends(&mut app);
            assert!(!app.windows.trim_player().unwrap().is_saving());
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// R-18: the result widget exports straight (no player opens): its status line shows the
    /// progress with Stop; while it runs the menu's rows are off and Play says so instead of
    /// cancelling it; Stop raises its flag and the status goes back; an ended export says where
    /// it saved (or that it failed), and a trim player stays open for the next one.
    #[test]
    fn r18_the_result_widget_exports_directly_with_progress_stop_and_busy_rows() {
        let dir = crate::shared::paths::test_dir("r18-widget");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("r18w.mp4");
        std::fs::write(&file, vec![7u8; 4096]).unwrap();
        let mut cfg = crate::shared::config::Config::default();
        cfg.snip.recording.video_folder = dir.join("saved").to_string_lossy().into_owned();
        crate::shared::config::with_test_config(cfg, || {
            let mut app = app();
            recording(&mut app);
            let _ = app.on_record_bar(B::Stop);
            app.rec.file = Some(file.clone());
            let _ = app.on_record_result(thumb::Msg::OpenMenu);
            assert!(app.windows.record_thumb().is_some_and(|t| t.menu));
            let _ = app.on_record_result(thumb::Msg::Export(Item::NoSound));
            assert!(app.windows.trim_player().is_none(), "no player opens");
            let t = app.windows.record_thumb().unwrap();
            assert!(
                !t.menu && t.saving.is_some(),
                "the status line shows the save"
            );
            assert!(app.rec.trim_job.is_some());
            assert_eq!(
                app.rec.file,
                Some(file.clone()),
                "the recording is not replaced"
            );
            // busy: the rows are off, Play does not cancel the save
            let _ = app.on_record_tick(app.rec.last_beat + Duration::from_millis(1));
            // (the job may have failed already on this PC: only check while it runs)
            if app.rec.trim_job.is_some() {
                assert!(app.windows.record_thumb().unwrap().busy);
                let _ = app.on_record_result(thumb::Msg::Play);
                assert!(
                    app.windows.trim_player().is_none(),
                    "Play does not open over a save"
                );
                assert!(app.rec.trim_job.is_some(), "and does not cancel it");
                let _ = app.on_record_result(thumb::Msg::StopExport);
                beat_until_job_ends(&mut app);
            }
            assert!(app.windows.record_thumb().unwrap().saving.is_none());
            // an ended export: the failure (here: not a recording) has its own words
            let _ = app.on_record_result(thumb::Msg::Export(Item::SoundOnly));
            let mut at = app.rec.last_beat;
            let deadline = Instant::now() + Duration::from_secs(20);
            while app.rec.trim_job.is_some() && Instant::now() < deadline {
                at += Duration::from_millis(50);
                let _ = app.on_record_tick(at);
                std::thread::yield_now();
            }
            assert!(app.rec.trim_job.is_none(), "the save ended");
            let t = app.windows.record_thumb().unwrap();
            assert!(t.saving.is_none() && !t.busy);
            assert!(
                app.windows
                    .toasts()
                    .iter()
                    .any(|(w, _)| w == t!(export_failed)),
                "{:?}",
                app.windows.toasts()
            );
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// R-18: an export finished in the trim player leaves it open (a second export works) and
    /// names the folder it saved into.
    #[test]
    fn r18_a_finished_export_keeps_the_player_open_and_names_the_folder() {
        let mut app = app();
        recording(&mut app);
        let _ = app.on_record_bar(B::Stop);
        app.rec.file = Some(PathBuf::from("/nowhere/r18-open.mp4"));
        let _ = app.on_record_result(thumb::Msg::Play);
        let (ptx, prx) = std::sync::mpsc::channel();
        let (dtx, drx) = std::sync::mpsc::channel();
        app.rec.trim_job = Some(TrimJob {
            cancel: Default::default(),
            progress: prx,
            done: drx,
            replace_original: false,
            kept_duration: Duration::from_secs(2),
            export: Some(ExportInfo {
                folder: "Videos/OpenCircle".into(),
                widget: false,
                copy: false,
            }),
        });
        {
            let tp = app.windows.trim_player_mut().unwrap();
            tp.saving = Some(0.5);
            tp.exporting = true;
        }
        dtx.send(Ok(PathBuf::from("/nowhere/x-no-sound.mp4")))
            .unwrap();
        drop(ptx);
        let _ = app.on_record_tick(app.rec.last_beat + Duration::from_millis(250));
        let tp = app.windows.trim_player().expect("the player stays open");
        assert!(!tp.is_saving() && !tp.exporting);
        assert!(app.rec.trim_job.is_none());
        let want = t!(rec_saved_in).replace("{}", "Videos/OpenCircle");
        assert!(
            app.windows.toasts().iter().any(|(w, _)| *w == want),
            "{:?}",
            app.windows.toasts()
        );
    }

    /// U-06 item 12: with two monitors, a recording with no pick (audio) opens its widgets on one
    /// screen whole: where the capture widget was, else the one under the pointer.
    #[test]
    fn u06_12_an_unpicked_recording_opens_on_one_active_screen() {
        use platform::monitor::Place;
        let at = |x| Place {
            origin: (x, 0),
            px: (1920, 1080),
            scale: 1.0,
        };
        let (a, b) = (at(0), at(1920));
        assert_eq!(
            screen::active_of(&[a, b], None, Some((2500, 300))).unwrap_or_default(),
            b,
            "under the pointer"
        );
        assert_eq!(
            screen::active_of(&[a, b], None, Some((100, 300))).unwrap_or_default(),
            a
        );
        assert_eq!(
            screen::active_of(&[a, b], Some(a), Some((2500, 300))).unwrap_or_default(),
            a,
            "where it started"
        );
        assert_eq!(
            screen::active_of(&[a, b], None, None).unwrap_or_default(),
            a,
            "unknown pointer: the first"
        );
        // the capture widget's Record sets the screen the bar sits on
        let mut app = app();
        app.rec.start_on = Some(b);
        let _ = app.record_start_on(true, Target::WholeScreen, true);
        assert_eq!(app.rec.place, b);
        let bar = app.windows.record_bar_opened_at().unwrap();
        assert!(
            bar.x >= 1920.0 && bar.x + 100.0 < 3840.0,
            "the bar is on screen B: {bar:?}"
        );
        assert!(app.rec.start_on.is_none(), "used once");
    }
    /// U-06 item 16: the bar's timer is the encoder's clock (the file's length), not the
    /// machine's own: when they differ across a pause, the encoder's reading shows, and it is
    /// kept for the result once the session is over.
    #[test]
    fn u06_16_the_timer_follows_the_encoders_clock() {
        let mut app = app();
        recording(&mut app);
        let ms = Duration::from_millis;
        // the machine's own clock ran 1 s ahead of what was written (a pause seen late)
        let ui = app.rec.clock.elapsed(ms(5000));
        assert_eq!(
            app.rec.recorded(ms(5000)),
            ui,
            "no session: the machine's clock"
        );
        app.rec.kept = Some(ui - ms(900));
        assert_eq!(
            app.rec.recorded(ms(5000)),
            ui - ms(900),
            "the encoder's clock"
        );
        let _ = app.on_record_bar(B::Stop);
        assert_eq!(
            app.rec.recorded(ms(9000)),
            ui - ms(900),
            "kept for the result"
        );
    }
    /// U-06 item 17: Hide an area works WHILE recording: choosing it pauses, the pick opens, and
    /// when it ends (picked, or Esc) the recording goes on by itself.
    #[test]
    fn u06_17_hide_an_area_while_recording_pauses_picks_and_resumes() {
        use crate::app::message::Purpose;
        use crate::features::snip::screens::pick::{Pick, Snip};
        let paused = State::Paused { audio_only: false };
        let rec = State::Recording { audio_only: false };
        // Esc in the pick
        let mut app = app();
        recording(&mut app);
        assert!(
            app.windows.record_bar().unwrap().hides(),
            "the Hide group while recording"
        );
        let _ = app.on_record_bar(B::HideArea);
        assert_eq!(app.rec.state, paused, "choosing it pauses");
        crate::app::tests::reopen(&mut app, 1280, 720, 1.0); // the pick's overlay is up
        let mut pick = Snip::new(Vec::new(), app.place(), true, None);
        pick.hide = Some(false);
        app.o.purpose = Purpose::Snip(Box::new(pick));
        app.capturing = None; // (the grab was answered)
        let _ = app.on_record_tick(Instant::now());
        assert_eq!(app.rec.state, paused, "paused while picking");
        let _ = app.update(Message::Escape);
        assert!(app.o.is_none());
        let _ = app.on_record_tick(Instant::now());
        assert_eq!(app.rec.state, rec, "Esc resumes");
        // a pick
        let mut app = self::app();
        recording(&mut app);
        let _ = app.on_record_bar(B::HideArea);
        crate::app::tests::reopen(&mut app, 1280, 720, 1.0);
        app.capturing = None;
        let _ = app.on_record_tick(Instant::now());
        let window = Pick::window(
            Rectangle::new(Point::new(50.0, 50.0), Size::new(500.0, 400.0)),
            "App",
            7,
        );
        let mut snip = Snip::new(vec![window], app.place(), true, None);
        snip.hide = Some(false);
        app.o.purpose = Purpose::Snip(Box::new(snip));
        let area = Rectangle::new(Point::new(100.0, 100.0), Size::new(300.0, 200.0));
        let _ = app.record_hide_picked(area);
        let _ = app.on_record_tick(Instant::now());
        assert_eq!(app.rec.state, rec, "the pick resumes");
        assert_eq!(app.rec.zones.list().len(), 1, "the zone is added");
    }
    /// Review fix 3: at Stop the encoder's clock is read once more, so the result shows the
    /// file's length, not the last beat's reading (through `Real::elapsed`).
    #[test]
    fn u06_16_stop_reads_the_encoders_clock_once_more() {
        let mut app = app();
        recording(&mut app);
        let ms = Duration::from_millis;
        app.rec.real = Some(Real::with_clock(ms(12_700)));
        let _ = app.on_record_bar(B::Stop);
        let _ = app.on_record_tick(Instant::now());
        assert_eq!(
            app.windows.record_thumb().map(|t| t.duration),
            Some(ms(12_700))
        );
    }

    /// R-17 step 2: RecordingConfig resolution / fps / quality reach Request and VideoFmt.
    #[test]
    fn r17s_recording_config_reaches_request_and_video_fmt() {
        use crate::shared::config::{RecordingConfig, RecordingQuality, RecordingResolution};
        use crate::shared::platform::encode::{
            QualityLevel, RecordFps, RecordQuality, RecordScale,
        };

        let mut app = app();
        app.rec.bar.fps = 15;
        let mut rc = RecordingConfig {
            resolution: RecordingResolution::P720,
            fps: 15,
            quality: RecordingQuality::Small,
            ..Default::default()
        };

        let req = App::build_request(&app.rec, &rc);
        assert_eq!(
            req.quality,
            RecordQuality {
                scale: RecordScale::P720,
                fps: RecordFps::Fps15,
                level: QualityLevel::Small,
            }
        );
        let vf = req.video_fmt(3840, 2160);
        assert_eq!((vf.width, vf.height), (1280, 720));
        assert_eq!(vf.from, (3840, 2160));
        assert_eq!(vf.fps, 15);
        assert_eq!(vf.level, QualityLevel::Small);

        // 1080p / 60 / High
        app.rec.bar.fps = 60;
        rc.resolution = RecordingResolution::P1080;
        rc.fps = 60;
        rc.quality = RecordingQuality::High;
        let req2 = App::build_request(&app.rec, &rc);
        let vf2 = req2.video_fmt(3840, 2160);
        assert_eq!((vf2.width, vf2.height), (1920, 1080));
        assert_eq!(vf2.fps, 60);
        assert_eq!(vf2.level, QualityLevel::High);
    }

    /// B-09: the "Show cursor" switch reaches the recorder.
    #[test]
    fn b09_the_cursor_switch_reaches_the_request() {
        let mut app = app();
        for on in [true, false] {
            app.rec.bar.show_cursor = on;
            let req = App::build_request(&app.rec, &Default::default());
            assert_eq!(req.show_cursor, on);
        }
    }
}

/// hunt064 (stability pass, 0.6.4): regression proofs for H-03.
#[cfg(test)]
mod hunt064 {
    use super::*;
    use crate::features::snip::screens::record_bar::Msg as B;

    /// H-03: Recent off, a finished recording on its thumbnail, a NEW recording starts: the old
    /// file is "kept for the next start's offer" (`record_begin`'s comment, r04_54's words) and
    /// IS offered there (it once had no `.live` note, so the offer took it for a clean end and
    /// left it hidden in the temp folder).
    #[test]
    fn a_recording_kept_for_the_next_start_is_offered_there() {
        let dir = crate::shared::paths::test_dir("hunt064-h03");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = App::idle(iced::window::Id::unique());
        let _ = app.record_start_on(false, Target::Area, true);
        let _ = app.on_record_bar(B::Record);
        let _ = app.on_record_bar(B::Stop);
        let old = dir.join("rec-1-0.mp4");
        std::fs::write(&old, b"film").unwrap();
        app.rec.file = Some(old.clone());
        let mut config = crate::shared::config::Config::default();
        config.snip.history = false;
        crate::shared::config::with_test_config(config, || {
            let _ = app.record_begin(false, Target::Area, Some((0, 0, 640, 360)));
        });
        assert!(old.exists());
        let mut next = App::idle(iced::window::Id::unique());
        let _ = next.record_offer_leftovers_in(&dir, None, false);
        assert_eq!(
            next.rec.state,
            State::Result { audio_only: false },
            "the kept recording is offered at the next start"
        );
    }

    /// H-03b: the cap (Recent off) never deletes a set-aside file nobody has been shown (they
    /// once went without a word once more than `LEFTOVERS_KEPT` piled up).
    #[test]
    fn the_leftover_cap_never_deletes_a_recording_that_was_never_offered() {
        let dir = crate::shared::paths::test_dir("hunt064-h03b");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        let kept: Vec<PathBuf> = (0..6)
            .map(|i| {
                let f = dir.join(format!("rec-{i}-0.mp4"));
                std::fs::write(&f, b"film").unwrap();
                files::mark_live(&f); // (as `record_unsaved` sets a recording aside)
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(&f)
                    .unwrap()
                    .set_modified(old + Duration::from_secs(i))
                    .unwrap();
                f
            })
            .collect();
        let mut next = App::idle(iced::window::Id::unique());
        let _ = next.record_offer_leftovers_in(&dir, None, false);
        assert!(
            kept[0].exists(),
            "deleted at start without ever being shown"
        );
    }

    /// H-03c: every set-aside recording waiting at a start is offered once, one after another
    /// (the next when the card before is answered); a second start offers none, and the cap then
    /// keeps `LEFTOVERS_KEPT`: the pile cannot grow without bound.
    #[test]
    fn every_waiting_recording_is_offered_once_in_turn() {
        let dir = crate::shared::paths::test_dir("hunt064-h03c");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        for i in 0..7 {
            let f = dir.join(format!("rec-{i}-0.mp4"));
            std::fs::write(&f, b"film").unwrap();
            files::mark_live(&f);
            std::fs::OpenOptions::new()
                .write(true)
                .open(&f)
                .unwrap()
                .set_modified(old + Duration::from_secs(i))
                .unwrap();
        }
        let mut config = crate::shared::config::Config::default();
        config.snip.history = false;
        crate::shared::config::with_test_config(config, || {
            let mut app = App::idle(iced::window::Id::unique());
            let _ = app.record_offer_leftovers_in(&dir, None, false);
            let mut shown: Vec<PathBuf> = Vec::new();
            while let Some(f) = app.rec.file.clone() {
                assert!(!shown.contains(&f), "offered twice: {f:?}");
                assert!(files::was_offered(&f), "marked as shown");
                shown.push(f);
                // nothing moves on while the card is up, and a beat changes nothing
                let _ = app.on_record_tick(Instant::now());
                assert_eq!(app.rec.file, shown.last().cloned());
                // answered the way the card does: its close button
                let _ = app.update(Message::Windows(crate::app::windows::Msg::RecordResult(
                    thumb::Msg::Close,
                )));
                assert!(shown.len() <= 7);
            }
            assert_eq!(shown.len(), 7, "all of them, one after another");
            let mut next = App::idle(iced::window::Id::unique());
            let _ = next.record_offer_leftovers_in(&dir, None, false);
            assert!(next.rec.file.is_none(), "a second start offers none");
            assert_eq!(files::leftovers(&dir).len(), LEFTOVERS_KEPT);
        });
    }

    /// Settings > History's Clear (the message the window sends through `App::update`) moves the
    /// unsaved recordings aside behind an Undo pill: Undo brings them back, the pill's end
    /// deletes them, and no temp folder is left either way.
    #[test]
    fn history_clear_keeps_the_recordings_until_its_undo_pill_is_over() {
        use crate::app::windows::Msg;
        use crate::shared::history::{Counts, Kind, tidy_in};
        // `recent` sits in its own test folder, so its `recent-cleared` sibling is this test's alone
        let make = |tag: &str, names: [&str; 2]| {
            let dir = crate::shared::paths::test_dir(tag).join("recent");
            let rec = dir.join("recordings");
            std::fs::create_dir_all(&rec).unwrap();
            for n in names {
                std::fs::write(rec.join(n), b"film").unwrap();
            }
            dir
        };
        let count = |p: &Path| std::fs::read_dir(p).map_or(0, |d| d.count());
        let clear = |app: &mut App, dir: &Path| {
            let (_, aside) = tidy_in(Some(dir), None, &[Kind::Captures]);
            let _ = app.update(Message::Windows(Msg::HistoryTidied(
                Counts::default(),
                aside,
            )));
        };
        let base = |dir: &Path| dir.with_file_name("recent-cleared");
        let mut app = App::idle(iced::window::Id::unique());
        // Clear, then Undo: they are back
        let dir = make("hunt064-hist-undo", ["rec-0.mp4", "rec-1.mp4"]);
        clear(&mut app, &dir);
        assert_eq!(count(&dir.join("recordings")), 0, "set aside, not here");
        assert_eq!(count(&base(&dir)), 1);
        assert!(app.rec_discard_pending() && app.rec_discard_counting());
        let _ = app.update(Message::Windows(Msg::ToastAction));
        assert_eq!(count(&dir.join("recordings")), 2, "Undo puts them back");
        assert!(!base(&dir).exists(), "no temp folder is left");
        assert!(!app.rec_discard_pending());
        // Clear, then the pill's time runs out: gone
        let dir = make("hunt064-hist-gone", ["rec-0.mp4", "rec-1.mp4"]);
        clear(&mut app, &dir);
        let n = app.rec.cleared.as_ref().unwrap().0;
        let _ = app.update(Message::RecDiscardGone(n));
        assert!(!dir.join("recordings").exists(), "the recordings are gone");
        assert!(!base(&dir).exists(), "no temp folder is left");
        assert!(!app.rec_discard_pending());
        // Clear, Clear again, then Undo: the second batch is back; the first went with its pill
        let dir = make("hunt064-hist-twice", ["rec-a.mp4", "rec-b.mp4"]);
        clear(&mut app, &dir);
        let first = std::fs::read_dir(base(&dir))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        std::fs::create_dir_all(dir.join("recordings")).unwrap();
        for n in ["rec-c.mp4", "rec-d.mp4"] {
            std::fs::write(dir.join("recordings").join(n), b"film").unwrap();
        }
        clear(&mut app, &dir);
        assert!(!first.exists(), "the first batch ended with its own pill");
        assert_eq!(count(&base(&dir)), 1, "the second batch waits");
        let _ = app.update(Message::Windows(Msg::ToastAction));
        let back: Vec<_> = std::fs::read_dir(dir.join("recordings"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(back.len(), 2);
        assert!(
            back.iter().all(|n| n == "rec-c.mp4" || n == "rec-d.mp4"),
            "{back:?}"
        );
        assert!(!base(&dir).exists());
    }
}
