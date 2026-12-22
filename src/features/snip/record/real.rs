//! The real recorder (R-04): what the state machine's `Effect`s do for a live recording. It owns
//! the capture session (`session`) and the temp file (`files`), and answers as the fake did
//! (`Event::StartFailed` when the start fails, `Event::Flushed` when the file is closed).
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use super::files;
use super::session::{AudioIn, Chan, Config, FrameSource, OpenSource, Session};
use super::state::Fault;
use super::zones::{Hook, Zones};
use crate::shared::platform::audio::{self, Kind};
use crate::shared::platform::capture::cursor::{self, Painter};
use crate::shared::platform::capture::frames::Frames;
use crate::shared::platform::capture::window_rect::Follow;
use crate::shared::platform::encode::{self, FileSink, RecordQuality, VideoFmt};

/// Free space a recording needs to begin (R-01: >= 2 GB).
pub const START_FREE: u64 = 2 * 1024 * 1024 * 1024;

/// What to record.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Request {
    pub audio_only: bool,
    /// The area in physical desktop px (video).
    pub region: Option<(i32, i32, u32, u32)>,
    /// The microphone: none = off, `Some(None)` = the OS default, `Some(Some(id))` = that one.
    pub mic: Option<Option<String>>,
    /// The PC's sound is on (the input is open either way, muted when off).
    pub sound: bool,
    /// The microphone starts muted.
    pub mic_muted: bool,
    /// The mouse pointer is in the video.
    pub show_cursor: bool,
    pub fps: u32,
    /// Encoder quality preset (scale, fps, level); `Default` = Original / 30 fps / Standard.
    pub quality: RecordQuality,
    /// Areas and followed windows hidden in every frame (the list is shared: the bar edits it
    /// while the recording is paused).
    pub zones: Zones,
}

impl Request {
    /// Effective frame rate: explicit `fps` if set, else `quality.fps`.
    pub fn effective_fps(&self) -> u32 {
        match self.fps {
            0 => self.quality.fps.as_u32(),
            fps => fps,
        }
    }

    /// Output `VideoFmt` for a captured `w` x `h` area: scales down keeping aspect ratio per
    /// `self.quality`, never crops.
    pub fn video_fmt(&self, w: u32, h: u32) -> VideoFmt {
        VideoFmt::with_quality(w, h, self.quality).with_fps(self.effective_fps())
    }
}

/// Why a start failed: what the card says, and the words for the log and the Encoder card.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub fault: Fault,
    pub note: String,
}

/// How a recording ended: its file when there is one worth keeping, and what went wrong.
#[derive(Debug, Clone, PartialEq)]
pub struct Flushed {
    pub file: Option<PathBuf>,
    pub poster: Option<(u32, u32, Vec<u8>)>,
    pub wave: Vec<f32>,
    pub error: Option<String>,
    /// Stopped before the source ever answered (a desktop's dialog was still up): nothing was
    /// recorded and no file stays; the end is quiet.
    pub nothing: bool,
}

/// A frame source over the platform's screen frames.
struct Screen(Frames);

/// The screen source of a recording of `region`, with the pointer drawn or embedded when
/// `pointer` is asked for. The OS calls are passed in (the tests give their own).
fn screen<T: 'static>(
    cfg: &mut Config,
    pointer: bool,
    region: (i32, i32, u32, u32),
    from: (u32, u32),
    open: impl FnOnce((i32, i32, u32, u32), bool) -> T + Send + 'static,
    source: fn(T) -> Box<dyn FrameSource>,
    painter: impl FnOnce((i32, i32), (u32, u32)) -> Option<Painter>,
) -> OpenSource {
    if pointer {
        cfg.pointer = painter((region.0, region.1), from);
    }
    Box::new(move || source(open(region, pointer)))
}

impl FrameSource for Screen {
    fn next(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
        self.0.next(wait).map_err(|e| e.to_string())
    }
    fn next_into(
        &mut self,
        wait: Duration,
        read: bool,
        into: &mut Vec<u8>,
    ) -> Result<Option<bool>, String> {
        self.0
            .next_into(wait, read, into)
            .map_err(|e| e.to_string())
    }
    fn fast(&self) -> bool {
        self.0.fast()
    }
}

/// A sound input of the platform.
struct Sound(audio::Input);

impl AudioIn for Sound {
    fn read(&mut self, wait: Duration) -> Result<Option<(Vec<f32>, std::time::Instant)>, String> {
        match self.0.read(wait) {
            Ok(p) => Ok(p.map(|p| (p.samples, p.at))),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Where a started recording is.
struct Live {
    session: Session,
    path: PathBuf,
}

#[derive(Default)]
pub struct Real {
    live: Option<Live>,
    /// The temp file of the session that began last (kept after `flush_async` took `live`), so
    /// a shutdown can end its `.live` note whatever the worker is doing.
    session: Option<PathBuf>,
    /// The file of the last recording (kept after `flush`, until saved or deleted).
    pub file: Option<PathBuf>,
    /// Tests: the time the session would report.
    #[cfg(test)]
    pub clock: Option<std::time::Duration>,
}

impl Real {
    /// Tests: a session-less `Real` that reports `clock` as its time.
    #[cfg(test)]
    pub fn with_clock(clock: std::time::Duration) -> Real {
        Real {
            clock: Some(clock),
            ..Real::default()
        }
    }

    /// Tests: a session whose screen source never answers (the desktop's dialog is left open).
    #[cfg(test)]
    pub fn with_silent_source() -> Real {
        struct Null;
        impl encode::Sink for Null {
            fn video(&mut self, _: &[u8], _: Duration) -> Result<(), String> {
                Ok(())
            }
            fn audio(&mut self, _: &[f32], _: Duration) -> Result<(), String> {
                Ok(())
            }
            fn finish(self: Box<Self>) -> Result<(), String> {
                Ok(())
            }
            fn abandon(self: Box<Self>) {}
        }
        struct Never;
        impl FrameSource for Never {
            fn next(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
                Ok(None)
            }
            fn fast(&self) -> bool {
                false
            }
        }
        let open: OpenSource = Box::new(|| {
            std::thread::sleep(Duration::from_secs(3));
            Box::new(Never)
        });
        let session = Session::start(
            Config::new(30, Box::new(|| None)),
            Some(open),
            Vec::new(),
            Box::new(Null),
        );
        let path = std::env::temp_dir().join(format!("oc-u-a-{}.mp4", std::process::id()));
        Real {
            live: Some(Live {
                session,
                path: path.clone(),
            }),
            session: Some(path),
            ..Real::default()
        }
    }

    /// Tests: a live session (no source, no sound) that has already raised `fault`.
    #[cfg(test)]
    pub fn with_fault(fault: Fault, why: &str) -> Real {
        let path = std::env::temp_dir().join(format!("oc-p06-{}.mp4", std::process::id()));
        Real::with_fault_at(fault, why, path)
    }

    /// Tests: `with_fault`, writing to `path` (a test that moves or reads the file needs its own).
    #[cfg(test)]
    pub fn with_fault_at(fault: Fault, why: &str, path: PathBuf) -> Real {
        struct Null;
        impl encode::Sink for Null {
            fn video(&mut self, _: &[u8], _: Duration) -> Result<(), String> {
                Ok(())
            }
            fn audio(&mut self, _: &[f32], _: Duration) -> Result<(), String> {
                Ok(())
            }
            fn finish(self: Box<Self>) -> Result<(), String> {
                Ok(())
            }
        }
        let session = Session::start(
            Config::new(30, Box::new(|| None)),
            None,
            Vec::new(),
            Box::new(Null),
        );
        session.raise(fault, why);
        Real {
            live: Some(Live {
                session,
                path: path.clone(),
            }),
            session: Some(path),
            ..Real::default()
        }
    }

    /// Opens the encoder, the screen and the sound and starts at once.
    pub fn begin(&mut self, req: &Request) -> Result<(), Failure> {
        // (the raw reason goes to the log; the card says it in plain words, and where a missing
        // plugin is the cause (Linux) how to fix it)
        let plan = encode::plan(!req.audio_only).map_err(|why| {
            let hint = match cfg!(target_os = "linux") {
                true => crate::t!(rec_err_gst).to_string(),
                false => String::new(),
            };
            fail(Fault::Encoder, &why, hint)
        })?;
        no_pipewire(req, crate::shared::platform::capture::pipewire_missing())?;
        let dir = files::temp_dir();
        make_room(&dir, crate::shared::platform::sys::disk::free_bytes)?;
        let path = files::new_temp(&dir, plan.ext);
        // (the file can be made: else the folder's card, not the encoder's)
        std::fs::File::create(&path)
            .map_err(|e| fail(Fault::TempFolder, &e.to_string(), place_of(&dir)))?;
        let inputs = open_inputs(req, &|kind| {
            audio::Input::open(kind).map(|i| Box::new(Sound(i)) as Box<dyn AudioIn>)
        })?;
        let fps = req.effective_fps();
        let (video, region) = match (req.audio_only, req.region) {
            // (even sides: the picture the capture is asked for is what is pushed;
            //  lower quality targets scale the whole area down in the encoder, never crop)
            (false, Some((x, y, w, h))) => {
                let (w, h) = (w & !1, h & !1);
                (Some(req.video_fmt(w, h)), Some((x, y, w, h)))
            }
            (false, None) => return Err(fail(Fault::Refused, "no area to record", String::new())),
            (true, _) => (None, None),
        };
        // (the encoder that would not open: the Encoder card; its reason is in the log only)
        let sink = FileSink::open(&path, video, !inputs.is_empty())
            .map_err(|why| fail(Fault::Encoder, &why, String::new()))?;
        let probe = path.clone();
        let mut cfg = Config::new(
            fps,
            Box::new(move || crate::shared::platform::sys::disk::free_bytes(&probe)),
        );
        cfg.frame_bytes = video.map(|v| v.frame_bytes());
        cfg.frame_size = video.map(|v| v.from);
        let source = video.zip(region).map(|(v, region)| {
            screen(
                &mut cfg,
                req.show_cursor,
                region,
                v.from,
                Frames::open_recording,
                |f| Box::new(Screen(f)),
                cursor::painter,
            )
        });
        if let (Some(v), Some((x, y, _, _))) = (video, req.region) {
            let mut follow = Follow::default();
            cfg.zones = Some(Hook {
                zones: req.zones.clone(),
                origin: (x, y),
                size: v.from,
                seed: crate::features::snip::annotate::blur::seed(),
                lookup: Box::new(move |handle| follow.rect(handle)),
                cache: Default::default(),
            });
        }
        // (the start state: nothing of a muted source is ever heard, not even the first packets)
        (cfg.mic_muted, cfg.sound_muted) = (req.mic_muted, !req.sound);
        let session = Session::start(cfg, source, inputs, sink);
        files::mark_live(&path); // removed when the session ends (`finish`)
        self.session = Some(path.clone());
        self.live = Some(Live { session, path });
        self.file = None;
        Ok(())
    }

    /// The temp file of the session that began last (the one its `.live` note sits beside).
    pub fn session_path(&self) -> Option<&Path> {
        self.session.as_deref()
    }

    pub fn pause(&self) {
        if let Some(l) = &self.live {
            l.session.pause();
        }
    }

    pub fn resume(&self) {
        if let Some(l) = &self.live {
            l.session.resume();
        }
    }

    pub fn mute_mic(&self, muted: bool) {
        if let Some(l) = &self.live {
            l.session.mute_mic(muted);
        }
    }

    pub fn mute_sound(&self, muted: bool) {
        if let Some(l) = &self.live {
            l.session.mute_sound(muted);
        }
    }

    /// Switches the live microphone input to `id` (`None` = OS default).
    pub fn switch_mic(&self, id: Option<String>) -> Result<(), String> {
        let Some(l) = &self.live else {
            return Ok(());
        };
        let input = audio::Input::open(Kind::Mic(id)).map_err(|e| e.to_string())?;
        l.session.replace_mic(Box::new(Sound(input)));
        Ok(())
    }

    /// True when an unmuted microphone has been delivering continuous all-zero packets.
    pub fn mic_silent(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.session.mic_silent())
    }

    pub fn level(&self) -> f32 {
        self.live.as_ref().map_or(0.0, |l| l.session.level())
    }

    /// The time the encoder has been given (pauses not counted): the SAME clock that stamps the
    /// frames, so it is the file's length. `None` once the session is over.
    pub fn elapsed(&self) -> Option<std::time::Duration> {
        #[cfg(test)]
        if self.clock.is_some() {
            return self.clock;
        }
        self.live.as_ref().map(|l| l.session.elapsed())
    }

    pub fn mic_level(&self) -> f32 {
        self.live.as_ref().map_or(0.0, |l| l.session.mic_level())
    }

    pub fn sound_level(&self) -> f32 {
        self.live.as_ref().map_or(0.0, |l| l.session.sound_level())
    }

    /// Why the input ended, if it did (disk low, stream ended, microphone gone, write failed).
    pub fn fault(&self) -> Option<Fault> {
        self.live.as_ref().and_then(|l| l.session.fault())
    }

    /// The session runs but its screen source has not answered yet (the desktop's share dialog
    /// is still up): nothing is recorded, so Esc may end the attempt.
    pub fn waiting(&self) -> bool {
        self.live.as_ref().is_some_and(|l| !l.session.is_live())
    }

    /// Why the source failed before its first frame (after `Fault::NoFrames`).
    pub fn why(&self) -> String {
        self.live
            .as_ref()
            .map(|l| l.session.why())
            .unwrap_or_default()
    }

    /// Stops, writes the rest and closes the file ON A WORKER (the UI never waits for the
    /// encoder, a desktop's dialog or a slow disk): the answer comes on the receiver.
    pub fn flush_async(&mut self) -> Option<Receiver<Flushed>> {
        let live = self.live.take()?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(finish(live));
        });
        Some(rx)
    }

    /// Stops what runs and deletes the temp file (the bin; leaving the error card): the stop is
    /// on a worker, the UI does not wait.
    pub fn discard(&mut self) {
        // marked first (cheap): a worker killed before it deletes leaves a file the next start
        // sweeps, not one it offers
        if let Some(path) = self.file.take() {
            files::mark_discarded(&path);
            delete(&path);
            files::unmark(&path);
        }
        if let Some(live) = self.live.take() {
            files::mark_discarded(&live.path);
            files::end_live(&live.path); // discarded, not a crash: even if the delete fails
            std::thread::spawn(move || {
                let path = live.path.clone();
                let _ = live.session.stop();
                delete(&path);
                files::unmark(&path);
            });
        }
    }
}

/// A start that failed for `fault`: `why` (the raw reason) goes to the log, `note` is what the
/// card puts in its words (a drive, a folder, or a fix; "" = the card's own words).
fn fail(fault: Fault, why: &str, note: String) -> Failure {
    crate::log!("[opencircle] recording could not start: {why}");
    Failure { fault, note }
}

/// The place the cards of a full disk and an unusable folder name: the drive on Windows ("C:"),
/// else the folder itself.
fn place_of(dir: &Path) -> String {
    match dir.components().next() {
        Some(std::path::Component::Prefix(p)) => p.as_os_str().to_string_lossy().into_owned(),
        _ => dir.display().to_string(),
    }
}

/// The folder a recording is written in exists (made if need be) and has the room a start needs
/// (`free` says how many bytes it has, when it can be told): else the card of its own cause,
/// never "your desktop said no".
fn make_room(dir: &Path, free: impl FnOnce(&Path) -> Option<u64>) -> Result<(), Failure> {
    std::fs::create_dir_all(dir)
        .map_err(|e| fail(Fault::TempFolder, &e.to_string(), place_of(dir)))?;
    match free(dir) {
        Some(f) if f < START_FREE => {
            Err(fail(Fault::DiskLow, "less than 2 GB free", place_of(dir)))
        }
        _ => Ok(()),
    }
}

/// A screen recording where the desktop gives no frames (`missing` PipeWire source): the
/// Encoder card, with the fix in its words, before anything is created.
fn no_pipewire(req: &Request, missing: bool) -> Result<(), Failure> {
    if req.audio_only || !missing {
        return Ok(());
    }
    crate::log!("[opencircle] recording could not start: GStreamer's PipeWire source is missing");
    Err(Failure {
        fault: Fault::Encoder,
        note: crate::t!(rec_err_pipewire).into(),
    })
}

type Inputs = Vec<(Chan, Box<dyn AudioIn>)>;

/// The sound inputs of a recording, opened with `open`: the microphone when asked for, and the
/// system sound WHATEVER the switch says (it starts muted when the switch is off): turning it
/// on mid-recording then needs no new input.
fn open_inputs(
    req: &Request,
    open: &dyn Fn(Kind) -> Result<Box<dyn AudioIn>, audio::Error>,
) -> Result<Inputs, Failure> {
    let mut inputs = Vec::new();
    if let Some(id) = &req.mic {
        let input = open(Kind::Mic(id.clone())).map_err(|e| {
            crate::log!("[opencircle] recording: no microphone ({e})");
            Failure {
                fault: Fault::Mic,
                note: e.to_string(),
            }
        })?;
        inputs.push((Chan::Mic, input));
    }
    match open(Kind::System) {
        Ok(input) => inputs.push((Chan::Sound, input)),
        Err(e) => crate::log!("[opencircle] recording: no system sound ({e})"),
    }
    Ok(inputs)
}

/// Stops the session and says how it ended.
fn finish(live: Live) -> Flushed {
    let poster = live.session.poster();
    let wave = live.session.wave(audio::player::WAVE_BARS);
    let ran = live.session.is_live();
    let stopped = live.session.stop();
    files::end_live(&live.path); // ended (cleanly or with an error): not a crash leftover
    let error = match stopped {
        Ok(stats) => {
            crate::log!(
                "[opencircle] recording done: {} frames, {} dropped, {:?}",
                stats.frames,
                stats.dropped,
                stats.elapsed
            );
            None
        }
        Err(e) => {
            crate::log!("[opencircle] recording ended with an error: {e}");
            Some(e)
        }
    };
    // a file with anything in it is a recording and is never deleted here, whatever `ran` said
    // (P-11); only an empty one, stopped before the source ever answered, is given up
    let kept = std::fs::metadata(&live.path).is_ok_and(|m| m.len() > 0);
    let nothing = !ran && !kept;
    if nothing {
        delete(&live.path);
    }
    Flushed {
        file: kept.then_some(live.path),
        poster,
        wave,
        error,
        nothing,
    }
}

fn delete(path: &Path) {
    if let Err(e) = std::fs::remove_file(path) {
        crate::log!(
            "[opencircle] recording: could not delete {}: {e}",
            path.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoPointer;
    impl cursor::Pointer for NoPointer {
        fn look(&mut self) -> Result<Option<cursor::Look>, String> {
            Ok(None)
        }
        fn draw(&mut self, _: &mut [u8], _: [u32; 4]) -> Result<(), String> {
            Ok(())
        }
    }

    struct NoFrames;
    impl FrameSource for NoFrames {
        fn next(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
            Ok(None)
        }
        fn fast(&self) -> bool {
            false
        }
    }

    /// B-09: with the switch on the session gets a painter for the area and the screen is opened
    /// asking for the pointer; with it off, neither.
    #[test]
    fn b09_the_recording_is_set_up_with_the_pointer_the_request_asks_for() {
        for on in [true, false] {
            let mut cfg = Config::new(30, Box::new(|| None));
            let (asked, opened) = mpsc::channel();
            let mut placed = None;
            let open = screen(
                &mut cfg,
                on,
                (10, 20, 64, 48),
                (64, 48),
                move |region, pointer| asked.send((region, pointer)).unwrap(),
                |()| Box::new(NoFrames),
                |origin, size| {
                    placed = Some((origin, size));
                    Some(Painter::new(Box::new(NoPointer), origin, size))
                },
            );
            open();
            assert_eq!(opened.recv().unwrap(), ((10, 20, 64, 48), on));
            assert_eq!(cfg.pointer.is_some(), on);
            assert_eq!(placed, on.then_some(((10, 20), (64, 48))));
        }
    }

    struct Silent;
    impl AudioIn for Silent {
        fn read(&mut self, _: Duration) -> Result<Option<(Vec<f32>, std::time::Instant)>, String> {
            Ok(None)
        }
    }

    /// P-11 (criterion: a real recording is never deleted): a session that never reported its
    /// first frame (`is_live` false) but whose file has something in it is kept and offered, not
    /// given up as "nothing"; an empty file in that state still ends quietly.
    #[test]
    fn p11_a_file_with_content_is_never_deleted_by_the_quiet_end() {
        struct Never;
        impl FrameSource for Never {
            fn next(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
                Ok(None)
            }
            fn fast(&self) -> bool {
                false
            }
        }
        struct Null;
        impl encode::Sink for Null {
            fn video(&mut self, _: &[u8], _: Duration) -> Result<(), String> {
                Ok(())
            }
            fn audio(&mut self, _: &[f32], _: Duration) -> Result<(), String> {
                Ok(())
            }
            fn finish(self: Box<Self>) -> Result<(), String> {
                Ok(())
            }
        }
        let dir = crate::shared::paths::test_dir("p11-quiet-end");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, body, kept) in [("full.mp4", &b"moov"[..], true), ("empty.mp4", b"", false)] {
            let path = dir.join(name);
            std::fs::write(&path, body).unwrap();
            let open: OpenSource = Box::new(|| Box::new(Never));
            let session = Session::start(
                Config::new(30, Box::new(|| None)),
                Some(open),
                Vec::new(),
                Box::new(Null),
            );
            assert!(!session.is_live(), "no frame ever came");
            files::mark_live(&path);
            let done = finish(Live {
                session,
                path: path.clone(),
            });
            assert_eq!(done.file.is_some(), kept, "{name}");
            assert_eq!(done.nothing, !kept, "{name}");
            assert_eq!(path.exists(), kept, "{name}");
            assert!(
                !files::awaiting_offer(&path),
                "P-12: finish ends the session's note: {name}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P-12: discarding a running recording ends its `.live` note at once (the delete may fail).
    #[test]
    fn p12_discard_ends_the_live_note() {
        let mut real = Real::with_fault(Fault::Cancelled, "");
        let path = real.session_path().unwrap().to_path_buf();
        files::mark_live(&path);
        real.discard();
        assert!(!files::awaiting_offer(&path));
    }

    /// R-17: Request applies RecordQuality scaling (whole area kept in `from`) and fps.
    #[test]
    fn r17_request_applies_record_quality_without_cropping() {
        let def = Request::default();
        assert_eq!(def.quality, RecordQuality::default());
        assert_eq!(def.effective_fps(), 30);
        let vf_def = def.video_fmt(1920, 1080);
        assert_eq!((vf_def.width, vf_def.height), (1920, 1080));
        assert_eq!(vf_def.from, (1920, 1080));
        assert_eq!(vf_def.fps, 30);

        let scaled = Request {
            quality: RecordQuality {
                scale: encode::RecordScale::P720,
                fps: encode::RecordFps::Fps15,
                level: encode::QualityLevel::Small,
            },
            ..Request::default()
        };
        assert_eq!(scaled.effective_fps(), 15);
        let vf = scaled.video_fmt(1920, 1080);
        assert_eq!((vf.width, vf.height), (1280, 720));
        assert_eq!(vf.from, (1920, 1080));
        assert_eq!(vf.fps, 15);
        assert_eq!(vf.level, encode::QualityLevel::Small);
    }

    /// v0.6.1 P-04: without GStreamer's PipeWire source a screen recording does not start (the
    /// Encoder card says what to install); audio only and a present source are not touched.
    #[test]
    fn p04_a_screen_recording_without_pipewire_fails_at_the_start() {
        let video = Request::default();
        let audio = Request {
            audio_only: true,
            ..Request::default()
        };
        let f = no_pipewire(&video, true).unwrap_err();
        assert_eq!(f.fault, Fault::Encoder);
        assert!(f.note.contains("gstreamer1.0-pipewire"), "{}", f.note);
        assert!(no_pipewire(&video, false).is_ok());
        assert!(no_pipewire(&audio, true).is_ok());
    }

    /// R04B-8: the system input is opened even with the sound switch off (muted at the start),
    /// and the microphone only when asked for.
    #[test]
    fn r04b_8_the_system_input_opens_whatever_the_switch_says() {
        for (sound, mic) in [(false, None), (false, Some(None)), (true, None)] {
            let req = Request {
                sound,
                mic: mic.clone(),
                ..Request::default()
            };
            let asked = std::cell::RefCell::new(Vec::new());
            let open = |k: Kind| -> Result<Box<dyn AudioIn>, audio::Error> {
                asked.borrow_mut().push(k);
                Ok(Box::new(Silent))
            };
            let inputs = open_inputs(&req, &open).ok().unwrap();
            assert!(asked.borrow().contains(&Kind::System), "sound {sound}");
            assert_eq!(asked.borrow().contains(&Kind::Mic(None)), mic.is_some());
            assert_eq!(inputs.iter().filter(|(c, _)| *c == Chan::Sound).count(), 1);
        }
    }

    /// M6: a start that cannot make its folder, or has no room, fails with its own cause (its own
    /// card), never "your desktop said no".
    #[test]
    fn m6_a_start_failure_has_its_own_cause() {
        let dir = crate::shared::paths::test_dir("m6-room");
        std::fs::write(dir.join("file"), b"x").unwrap();
        let blocked = make_room(&dir.join("file").join("tmp"), |_| Some(u64::MAX)).unwrap_err();
        assert_eq!(blocked.fault, Fault::TempFolder);
        assert_eq!(
            blocked.note,
            place_of(&dir.join("file").join("tmp")),
            "the card names it"
        );
        let full = make_room(&dir, |_| Some(START_FREE - 1)).unwrap_err();
        assert_eq!(full.fault, Fault::DiskLow);
        assert_eq!(
            full.note,
            place_of(&dir),
            "the card names the drive (Windows) or the folder"
        );
        assert!(make_room(&dir, |_| Some(START_FREE)).is_ok());
        assert!(
            make_room(&dir, |_| None).is_ok(),
            "an unknown room never blocks a start"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// R04C live (Windows PC or VM; play a tone first): an audio-only recording of 5 s with the
    /// microphone and the PC's sound; the file's path goes to `OC_REC_OUT` (else is printed).
    /// `cargo test live_recording_keeps_the_sound -- --ignored --nocapture`
    #[test]
    #[ignore = "needs real sound devices; run on a PC or the Windows VM"]
    fn live_recording_keeps_the_sound() {
        let mut real = Real::default();
        // OC_VIDEO=1: a 640 x 360 area of the screen too (the sound goes into the MP4)
        let video = std::env::var_os("OC_VIDEO").is_some();
        let req = Request {
            audio_only: !video,
            region: video.then_some((0, 0, 640, 360)),
            // OC_MIC_INDEX: the n-th listed microphone BY ITS ID (the bar's picker), else the default
            mic: Some(std::env::var("OC_MIC_INDEX").ok().and_then(|n| {
                let list = audio::devices(Kind::Mic(None)).ok()?;
                Some(list.get(n.parse::<usize>().ok()?)?.id.clone())
            })),
            sound: true,
            fps: 30,
            ..Request::default()
        };
        real.begin(&req).map_err(|f| f.note).expect("begin");
        std::thread::sleep(Duration::from_secs(5));
        let done = real.flush_async().expect("live").recv().expect("flushed");
        assert_eq!(done.error, None);
        let file = done.file.expect("a file");
        match std::env::var_os("OC_REC_OUT") {
            Some(to) => drop(std::fs::copy(&file, to).expect("copy")),
            None => println!("recording: {}", file.display()),
        }
    }
}
