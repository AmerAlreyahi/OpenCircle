//! One recording's threads (R-04): the capture thread (a frame every 1/fps, the last one again
//! while the screen is still: constant rate) -> a bounded queue -> the sink thread (mixes the
//! sound, writes the file). Pure of the OS: frames come from a `FrameSource`, sound from
//! `AudioIn`s and the file goes to a `Sink`, so tests use fakes.
//!
//! - The queue holds `Config::queue` frames; a full one drops the new frame and counts it
//!   (memory stays flat). Stop writes every queued frame first.
//! - Every `Config::disk_every` the free space at the file is read; below `Config::disk_min` a
//!   `Fault::DiskLow` is raised once: the App stops and keeps the file.
//! - A source that errors raises `Fault::StreamEnded` (a window closed, the screen went off);
//!   before its first frame it raises `Fault::NoFrames` (`Cancelled` for the portal's Cancel).
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::clock::Clock;
use super::mix::Mixer;
use super::state::Fault;
use super::zones::{Hook, Under};
use crate::shared::platform::capture::CAST_CANCELLED;
use crate::shared::platform::capture::cursor::Painter;
use crate::shared::platform::capture::window_rect::WinRect;
use crate::shared::platform::encode::Sink;

/// Frames of the screen, RGBA, as the screen shows them.
pub trait FrameSource {
    /// The newest frame within `wait`; none when nothing new was shown. An error ends the recording.
    fn next(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String>;
    /// `next` into `into` (a buffer to reuse): `Some(true)` when the frame is B, G, R, A (what
    /// the screen has: nothing is swapped on the way to the file), `Some(false)` when it is
    /// R, G, B, A. A source that can (`fast`) is told with `read` false that no frame is
    /// wanted yet: it waits, and the next call with `read` true gets the newest, so the frames
    /// the recording drops are never copied.
    fn next_into(
        &mut self,
        wait: Duration,
        _read: bool,
        into: &mut Vec<u8>,
    ) -> Result<Option<bool>, String> {
        Ok(self.next(wait)?.map(|frame| {
            *into = frame;
            false
        }))
    }
    /// Frames come by themselves (`next` waits for them); else `next` grabs at once.
    fn fast(&self) -> bool;
}

/// Opens the frame source on the capture thread (a source may not be `Send`).
pub type OpenSource = Box<dyn FnOnce() -> Box<dyn FrameSource> + Send>;

/// Which sound a packet is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chan {
    Mic,
    Sound,
}

/// A sound input: interleaved stereo 48 kHz packets with the time they were taken.
pub trait AudioIn: Send {
    fn read(&mut self, wait: Duration) -> Result<Option<(Vec<f32>, Instant)>, String>;
}

pub struct Config {
    pub fps: u32,
    /// Frames the queue holds between capture and the file.
    pub queue: usize,
    /// Free bytes at the file below which the recording stops.
    pub disk_min: u64,
    pub disk_every: Duration,
    /// The free bytes where the file is (none: unknown, never "low").
    pub free: Box<dyn Fn() -> Option<u64> + Send>,
    /// Bytes of every frame a source gives (width x height x 4): another size is a fault
    /// (a stream that changed size under us), never fed to the encoder.
    pub frame_bytes: Option<usize>,
    /// Source video dimensions (w, h) used to downscale the first frame for the result poster.
    pub frame_size: Option<(u32, u32)>,
    /// The mute state the recording STARTS in (a muted source never lets one sample in).
    pub mic_muted: bool,
    pub sound_muted: bool,
    /// Blur zones (R-06): hidden in every frame BEFORE it is queued for the encoder.
    pub zones: Option<Hook>,
    /// Draws the mouse pointer over every frame queued, where the source's frames lack it.
    pub pointer: Option<Painter>,
    /// Continuous all-zero frames from an unmuted microphone before raising the silent-mic notice
    /// (default: 3 s at 48 kHz; `0` disables).
    pub mic_silent_frames: u64,
}

impl Config {
    pub fn new(fps: u32, free: Box<dyn Fn() -> Option<u64> + Send>) -> Config {
        Config {
            fps: fps.max(1),
            queue: 6,
            disk_min: 500 * 1024 * 1024,
            disk_every: Duration::from_secs(10),
            free,
            frame_bytes: None,
            frame_size: None,
            mic_muted: false,
            sound_muted: false,
            zones: None,
            pointer: None,
            mic_silent_frames: 3 * u64::from(crate::shared::platform::audio::RATE),
        }
    }
}

/// What a finished recording says about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stats {
    pub frames: u32,
    pub dropped: u32,
    pub elapsed: Duration,
}

#[derive(Default)]
struct Shared {
    /// Shared: the capture thread's open watches it too (`abandon_on`).
    stop: Arc<AtomicBool>,
    paused: AtomicBool,
    mic_muted: AtomicBool,
    sound_muted: AtomicBool,
    frames: AtomicU32,
    dropped: AtomicU32,
    /// The mixed sound's level (`f32` bits), for the bar's waveform.
    level: AtomicU32,
    mic_level: AtomicU32,
    sound_level: AtomicU32,
    /// Frames of sound written (the time of the next sample).
    audio_frames: AtomicU64,
    /// True when an unmuted microphone has delivered continuous all-zero packets for `mic_silent_frames`.
    mic_silent: AtomicBool,
    /// First video frame downscaled to a small RGBA poster (w, h, rgba) for the result widget.
    poster: Mutex<Option<(u32, u32, Vec<u8>)>>,
    /// Per-chunk RMS levels of the written mixed audio, downsampled on stop for the real waveform.
    wave_chunks: Mutex<Vec<f32>>,
    /// Why the source failed before its first frame (`Fault::NoFrames`), for the error card.
    why: Mutex<String>,
    /// The recording runs: the source gave its first frame (always true without a video
    /// source). Before it the clock stands at 0 and no sound is written: a desktop's dialog can
    /// hold the source for minutes, and a sound written ahead of the first picture fills the
    /// muxer's audio pad, which waits for the picture, until the writer blocks in its push and
    /// never reaches the first frame (a 0-byte file).
    live: AtomicBool,
    /// The capture thread returned on its own (the stream ended, a fault): no more pictures
    /// come, so no sound is pushed any more (the muxer would wait for a picture and block the
    /// writer, which then never reads Stop).
    ended: AtomicBool,
}

enum Msg {
    Audio(Chan, Vec<f32>, Instant),
    MicSwitched,
    Pause(bool),
    Stop,
}

/// A frame, when it was taken and whether it is B, G, R, A (else R, G, B, A).
struct Frame(Arc<Vec<u8>>, Duration, bool);

pub struct Session {
    shared: Arc<Shared>,
    origin: Instant,
    clock: Arc<Mutex<Clock>>,
    control: Sender<Msg>,
    fault_tx: Sender<Fault>,
    faults: Receiver<Fault>,
    mic_stop: Mutex<Arc<AtomicBool>>,
    mic_thread: Mutex<Option<JoinHandle<()>>>,
    threads: Vec<JoinHandle<()>>,
    /// The capture thread: may sit in the source's open (a desktop's dialog, up to minutes).
    capture: Option<JoinHandle<()>>,
    sink: JoinHandle<Result<(), String>>,
}

impl Session {
    /// Starts at once: `video` none = audio only. `inputs` are the sound sources in use.
    pub fn start(
        mut cfg: Config,
        video: Option<OpenSource>,
        inputs: Vec<(Chan, Box<dyn AudioIn>)>,
        sink: Box<dyn Sink>,
    ) -> Session {
        let shared = Arc::new(Shared::default());
        shared.mic_muted.store(cfg.mic_muted, Ordering::SeqCst);
        shared.sound_muted.store(cfg.sound_muted, Ordering::SeqCst);
        let origin = Instant::now();
        // (a video recording's clock starts with its first frame: `capture`)
        let clock = Arc::new(Mutex::new(match video.is_some() {
            true => Clock::default(),
            false => Clock::start(Duration::ZERO),
        }));
        shared.live.store(video.is_none(), Ordering::SeqCst);
        let (control, control_rx) = mpsc::channel();
        let (fault_tx, faults) = mpsc::channel();
        let (frames_tx, frames_rx) = mpsc::sync_channel::<Frame>(cfg.queue.max(1));
        let mut threads = Vec::new();
        let mut capture_thread = None;
        if let Some(open) = video {
            let (sh, cl, ft) = (shared.clone(), clock.clone(), fault_tx.clone());
            let (fps, bytes) = (cfg.fps, cfg.frame_bytes);
            let hook = cfg.zones.take();
            let pointer = cfg.pointer.take();
            // (opened on its own thread: a desktop's permission dialog must not stall the UI)
            capture_thread = Some(thread::spawn(move || {
                // a Stop while the desktop still asks closes its dialog (F-02)
                #[cfg(target_os = "linux")]
                crate::shared::platform::capture::portal::abandon_on(sh.stop.clone());
                capture(
                    open(),
                    (fps, bytes),
                    (hook, pointer),
                    origin,
                    &sh,
                    &cl,
                    frames_tx,
                    &ft,
                );
                // (ended on its own: Stop ending it is the normal end, the sound goes on to the last)
                let on_its_own = !sh.stop.load(Ordering::SeqCst);
                sh.ended.store(on_its_own, Ordering::SeqCst);
            }));
        }
        let (has_mic, has_sound) = (
            inputs.iter().any(|(c, _)| *c == Chan::Mic),
            inputs.iter().any(|(c, _)| *c == Chan::Sound),
        );
        let mic_stop = Arc::new(AtomicBool::new(false));
        let mut mic_thread = None;
        for (chan, input) in inputs {
            let (sh, tx, ft) = (shared.clone(), control.clone(), fault_tx.clone());
            if chan == Chan::Mic {
                let stop = mic_stop.clone();
                mic_thread = Some(thread::spawn(move || {
                    listen(chan, input, &sh, Some(stop), tx, &ft)
                }));
            } else {
                threads.push(thread::spawn(move || {
                    listen(chan, input, &sh, None, tx, &ft)
                }));
            }
        }
        let (sh, clock_w) = (shared.clone(), clock.clone());
        let writer_faults = fault_tx.clone();
        let sink = thread::spawn(move || {
            write(
                cfg,
                sink,
                origin,
                &clock_w,
                &sh,
                (has_mic, has_sound),
                frames_rx,
                control_rx,
                writer_faults,
            )
        });
        Session {
            shared,
            origin,
            clock,
            control,
            fault_tx,
            faults,
            mic_stop: Mutex::new(mic_stop),
            mic_thread: Mutex::new(mic_thread),
            threads,
            capture: capture_thread,
            sink,
        }
    }

    pub fn pause(&self) {
        // (under the clock's lock: `go` reads the flag under it)
        let mut clock = self.clock.lock().unwrap();
        clock.pause(self.origin.elapsed());
        self.shared.paused.store(true, Ordering::SeqCst);
        drop(clock);
        let _ = self.control.send(Msg::Pause(true));
    }

    pub fn resume(&self) {
        let mut clock = self.clock.lock().unwrap();
        clock.resume(self.origin.elapsed());
        self.shared.paused.store(false, Ordering::SeqCst);
        drop(clock);
        let _ = self.control.send(Msg::Pause(false));
    }

    pub fn mute_mic(&self, muted: bool) {
        self.shared.mic_muted.store(muted, Ordering::SeqCst);
        if muted {
            self.shared.mic_silent.store(false, Ordering::Relaxed);
        }
    }

    /// Replaces the live microphone input mid-recording: stops the previous mic listener thread
    /// cleanly and starts reading from `input` without interrupting video or system sound.
    pub fn replace_mic(&self, input: Box<dyn AudioIn>) {
        let next_stop = Arc::new(AtomicBool::new(false));
        {
            let mut guard = self.mic_stop.lock().unwrap();
            guard.store(true, Ordering::SeqCst);
            *guard = next_stop.clone();
        }
        let prev = self.mic_thread.lock().unwrap().take();
        if let Some(t) = prev {
            let _ = t.join();
        }
        self.shared.mic_silent.store(false, Ordering::Relaxed);
        let _ = self.control.send(Msg::MicSwitched);
        let (sh, tx, ft) = (
            self.shared.clone(),
            self.control.clone(),
            self.fault_tx.clone(),
        );
        let handle = thread::spawn(move || {
            listen(Chan::Mic, input, &sh, Some(next_stop), tx, &ft);
        });
        *self.mic_thread.lock().unwrap() = Some(handle);
    }

    /// True when the unmuted microphone has delivered continuous all-zero packets.
    pub fn mic_silent(&self) -> bool {
        self.shared.mic_silent.load(Ordering::Relaxed)
    }

    /// Downscaled first video frame (w, h, rgba) if a video frame was captured.
    pub fn poster(&self) -> Option<(u32, u32, Vec<u8>)> {
        self.shared.poster.lock().unwrap().clone()
    }

    /// Real waveform bars (`bars` values in `0.08..=1.0`) derived from the written audio levels.
    pub fn wave(&self, bars: usize) -> Vec<f32> {
        let chunks = self.shared.wave_chunks.lock().unwrap();
        crate::shared::platform::audio::player::wave_bars(&chunks, bars)
    }

    pub fn mute_sound(&self, muted: bool) {
        self.shared.sound_muted.store(muted, Ordering::SeqCst);
    }

    /// The time recorded so far (pauses not counted).
    pub fn elapsed(&self) -> Duration {
        self.clock.lock().unwrap().elapsed(self.origin.elapsed())
    }

    /// The mixed sound's level, 0..1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.shared.level.load(Ordering::Relaxed))
    }

    /// The microphone's RMS level, 0..1 (0 while muted).
    pub fn mic_level(&self) -> f32 {
        f32::from_bits(self.shared.mic_level.load(Ordering::Relaxed))
    }

    /// The PC/system sound's RMS level, 0..1 (0 while muted).
    pub fn sound_level(&self) -> f32 {
        f32::from_bits(self.shared.sound_level.load(Ordering::Relaxed))
    }

    /// Tests: a fault as the capture thread would raise it.
    #[cfg(test)]
    pub fn raise(&self, fault: Fault, why: &str) {
        *self.shared.why.lock().unwrap() = why.into();
        let _ = self.fault_tx.send(fault);
    }

    /// Whether the recording runs (the source gave its first frame; always for sound alone).
    pub fn is_live(&self) -> bool {
        self.shared.live.load(Ordering::SeqCst)
    }

    /// Why the source failed before its first frame (after `Fault::NoFrames`).
    pub fn why(&self) -> String {
        self.shared.why.lock().unwrap().clone()
    }

    /// The first problem that ended the recording's input, if one came (disk low, stream ended).
    pub fn fault(&self) -> Option<Fault> {
        self.faults.try_recv().ok()
    }

    /// Stops the inputs, writes every queued frame and the file's end. Returns what was recorded.
    pub fn stop(self) -> Result<Stats, String> {
        let elapsed = self.elapsed();
        self.shared.stop.store(true, Ordering::SeqCst);
        self.mic_stop.lock().unwrap().store(true, Ordering::SeqCst);
        if let Some(t) = self.mic_thread.lock().unwrap().take() {
            let _ = t.join();
        }
        for t in self.threads {
            let _ = t.join();
        }
        // a source still in its open (the desktop's dialog is up) is not waited for: the thread
        // ends by itself when the answer comes (the cast is closed unused); nothing was recorded
        if let Some(t) = self.capture
            && (self.shared.live.load(Ordering::SeqCst) || t.is_finished())
        {
            let _ = t.join();
        }
        let _ = self.control.send(Msg::Stop);
        let done = self
            .sink
            .join()
            .map_err(|_| "the writer stopped".to_string())?;
        done?;
        Ok(Stats {
            frames: self.shared.frames.load(Ordering::Relaxed),
            dropped: self.shared.dropped.load(Ordering::Relaxed),
            elapsed,
        })
    }
}

/// Frame memory that comes back: a frame the writer is done with is the next one's buffer, so
/// the 20 MB of a 2880x1800 frame are allocated a few times, not once per frame.
#[derive(Default)]
struct Pool {
    free: Vec<Vec<u8>>,
    /// Frames still queued or being written; their buffers return when the last holder lets go.
    out: Vec<Arc<Vec<u8>>>,
}

impl Pool {
    fn get(&mut self) -> Vec<u8> {
        let mut i = 0;
        while i < self.out.len() {
            match Arc::strong_count(&self.out[i]) {
                1 => {
                    if let Ok(v) = Arc::try_unwrap(self.out.swap_remove(i)) {
                        self.free.push(v);
                    }
                }
                _ => i += 1,
            }
        }
        self.free.pop().unwrap_or_default()
    }

    fn give(&mut self, frame: Arc<Vec<u8>>) {
        if self.out.len() < 8 {
            self.out.push(frame);
        }
    }
}

/// The source ended: before it ever answered the start failed (`NoFrames` with its reason, or
/// `Cancelled` for the desktop dialog's Cancel); after, it is the stream ending (the file is kept).
fn ended(shared: &Shared, faults: &Sender<Fault>, answered: bool, why: String) {
    let fault = match (answered, why.contains(CAST_CANCELLED)) {
        (true, _) => Fault::StreamEnded,
        (false, true) => Fault::Cancelled,
        (false, false) => {
            *shared.why.lock().unwrap() = why;
            Fault::NoFrames
        }
    };
    let _ = faults.send(fault);
}

/// The first frame came: the clock starts (at 0, whatever the source took to answer) and the
/// writer may write sound.
fn go(shared: &Shared, clock: &Mutex<Clock>, origin: Instant) {
    let now = origin.elapsed();
    let mut c = clock.lock().unwrap();
    c.start_if_idle(now);
    if shared.paused.load(Ordering::SeqCst) {
        c.pause(now);
    }
    shared.live.store(true, Ordering::SeqCst);
}

/// The capture thread: a frame every 1/fps, the newest one again while nothing new came. With
/// zones the frame kept is the raw one and every frame queued is its hidden copy (made again
/// only when the picture or a zone moved), so a zone added in a pause hides the very next frame.
/// The pointer is painted over that and lifted off again before the buffer is changed.
#[allow(clippy::too_many_arguments)]
fn capture(
    mut src: Box<dyn FrameSource>,
    (fps, frame_bytes): (u32, Option<usize>),
    (mut hook, mut pointer): (Option<Hook>, Option<Painter>),
    origin: Instant,
    shared: &Shared,
    clock: &Mutex<Clock>,
    queue: SyncSender<Frame>,
    faults: &Sender<Fault>,
) {
    let period = Duration::from_secs(1) / fps;
    let mut next = Instant::now();
    let mut last: Option<Arc<Vec<u8>>> = None;
    let mut pool = Pool::default();
    // `last` is B, G, R, A (else R, G, B, A)
    let mut bgra = false;
    // the source answered at least once (a frame, or "nothing new"): an end after that is the
    // stream ending, before it the start failing
    let mut answered = false;
    // the zones `last` is hidden for (none: it is the raw frame) and what lay under them
    let mut veil: Option<Vec<WinRect>> = None;
    let mut under = Under::default();
    while !shared.stop.load(Ordering::SeqCst) {
        let now = Instant::now();
        let wait = next.saturating_duration_since(now);
        // a frame is read back only when one is due; the ones before it are only noted
        let due = now >= next;
        let mut buf = pool.get();
        let got = match src.fast() {
            true => src.next_into(wait.max(Duration::from_millis(1)), due, &mut buf),
            false => {
                thread::sleep(wait);
                src.next_into(Duration::ZERO, true, &mut buf)
            }
        };
        match got {
            Ok(Some(_)) if frame_bytes.is_some_and(|n| buf.len() != n) => {
                crate::log!(
                    "[opencircle] recording: a frame of {} bytes, {} expected",
                    buf.len(),
                    frame_bytes.unwrap_or(0)
                );
                ended(
                    shared,
                    faults,
                    answered,
                    format!("a frame of {} bytes", buf.len()),
                );
                return;
            }
            Ok(Some(order)) => {
                if last.is_none() {
                    go(shared, clock, origin);
                    // (the time the first frame took, a grab of the whole area, is not a recording
                    // that fell behind: its first frame is due now)
                    next = Instant::now();
                }
                // the frame before it is given back
                if let Some(old) = last.take() {
                    pool.give(old);
                }
                (last, veil, bgra, answered) = (Some(Arc::new(buf)), None, order, true);
                if let Some(p) = &mut pointer {
                    p.reset();
                }
            }
            Ok(None) => {
                answered = true;
                pool.free.push(buf);
            }
            Err(e) => {
                crate::log!("[opencircle] recording: the screen frames ended ({e})");
                ended(shared, faults, answered, e);
                return;
            }
        }
        let now = Instant::now();
        if now < next || (src.fast() && !due) {
            // (not due, or due while it waited: the frame is read first, on the next turn)
            continue;
        }
        next += period;
        if next < now {
            // fell behind (a slow capture or a big zone): no burst to catch up, and the frames
            // that were due are counted as lost
            let lost = now.duration_since(next).as_nanos() / period.as_nanos().max(1) + 1;
            shared.dropped.fetch_add(lost as u32, Ordering::Relaxed);
            next = now + period;
        }
        if shared.paused.load(Ordering::SeqCst) {
            continue;
        }
        let Some(mut cur) = last.take() else { continue };
        let rects = hook.as_mut().map(Hook::rects).unwrap_or_default();
        let rehide = veil.as_ref().map_or(!rects.is_empty(), |v| *v != rects);
        let moved = pointer.as_mut().is_some_and(Painter::moved);
        if rehide || moved {
            // the picture, a zone or the pointer moved: the frame is changed in its own memory
            // when nothing else holds it (a new frame always is), else in a copy that has the
            // pieces painted over given back first
            let mut copy = match Arc::get_mut(&mut cur) {
                Some(_) => None,
                None => {
                    let mut v = pool.get();
                    v.clear();
                    v.extend_from_slice(&cur);
                    Some(v)
                }
            };
            let frame = match &mut copy {
                Some(v) => v,
                None => Arc::get_mut(&mut cur).expect("held by nothing else"),
            };
            if let Some(p) = &mut pointer {
                p.lift(frame);
            }
            if rehide && let Some(h) = &mut hook {
                if veil.is_some() {
                    under.give_back(frame);
                }
                if !rects.is_empty() {
                    h.hide_in_place(frame, &rects, &mut under);
                }
                veil = (!rects.is_empty()).then_some(rects);
            }
            if let Some(p) = &mut pointer {
                p.paint(frame, bgra);
            }
            if let Some(v) = copy {
                pool.give(std::mem::replace(&mut cur, Arc::new(v)));
            }
        }
        let frame = cur.clone();
        last = Some(cur);
        let pts = clock.lock().unwrap().elapsed(now.duration_since(origin));
        match queue.try_send(Frame(frame, pts, bgra)) {
            Ok(()) => {
                shared.frames.fetch_add(1, Ordering::Relaxed);
            }
            Err(TrySendError::Full(_)) => {
                shared.dropped.fetch_add(1, Ordering::Relaxed);
            }
            Err(TrySendError::Disconnected(_)) => return,
        }
    }
}

/// One sound input's thread: packets to the writer (none while paused).
fn listen(
    chan: Chan,
    mut input: Box<dyn AudioIn>,
    shared: &Shared,
    local_stop: Option<Arc<AtomicBool>>,
    tx: Sender<Msg>,
    faults: &Sender<Fault>,
) {
    while !shared.stop.load(Ordering::SeqCst)
        && !local_stop
            .as_ref()
            .is_some_and(|s| s.load(Ordering::SeqCst))
    {
        match input.read(Duration::from_millis(50)) {
            Ok(Some((samples, at))) if !shared.paused.load(Ordering::SeqCst) => {
                if tx.send(Msg::Audio(chan, samples, at)).is_err() {
                    return;
                }
            }
            Ok(_) => {}
            Err(e) => {
                crate::log!("[opencircle] recording: {chan:?} stopped ({e})");
                if chan == Chan::Mic {
                    let _ = faults.send(Fault::Mic);
                }
                return;
            }
        }
    }
}

/// The sink thread: frames and the mixed sound into the file, the disk watch, the end.
#[allow(clippy::too_many_arguments)]
fn write(
    cfg: Config,
    mut sink: Box<dyn Sink>,
    origin: Instant,
    clock: &Mutex<Clock>,
    shared: &Shared,
    (has_mic, has_sound): (bool, bool),
    frames: Receiver<Frame>,
    control: Receiver<Msg>,
    faults: Sender<Fault>,
) -> Result<(), String> {
    crate::shared::platform::encode::thread_init();
    let new_mixer = || {
        let mut m = Mixer::stereo_48k(has_mic, has_sound);
        m.start(Instant::now());
        m
    };
    // the shared mute flags go into the mixer BEFORE any sample is pushed: off means off
    let sync = |mixer: &mut Mixer| {
        mixer.set_mic_muted(shared.mic_muted.load(Ordering::SeqCst));
        mixer.set_system_muted(shared.sound_muted.load(Ordering::SeqCst));
    };
    let mut mixer = new_mixer();
    sync(&mut mixer);
    let mut mixed = Vec::new();
    let mut last_check = Instant::now();
    let mut raised = false;
    let mut failed: Option<String> = None;
    let audio = |sink: &mut Box<dyn Sink>, mixed: &mut Vec<f32>, mixer: &mut Mixer, dead: bool| {
        sync(mixer);
        mixed.clear();
        let n = mixer.drain_up_to(Instant::now(), mixed);
        shared
            .level
            .store(mixer.level().to_bits(), Ordering::Relaxed);
        shared
            .mic_level
            .store(mixer.mic_level().to_bits(), Ordering::Relaxed);
        shared
            .sound_level
            .store(mixer.system_level().to_bits(), Ordering::Relaxed);
        if n == 0 || dead {
            return Ok(());
        }
        let rms = crate::shared::platform::audio::rms_level(mixed);
        {
            let mut w = shared.wave_chunks.lock().unwrap();
            w.push(rms);
            if w.len() > 4096 {
                let compacted: Vec<f32> = w
                    .chunks(2)
                    .map(|c| c.iter().copied().fold(0.0f32, f32::max))
                    .collect();
                *w = compacted;
            }
        }
        put_audio(shared, sink, mixed)
    };
    let mut stopping = false;
    // the sound starts with the recording (`Shared::live`), from a mixer started then
    let mut live = false;
    let mut has_mic_now = has_mic;
    let mut mic_silent_frames: u64 = 0;
    let mut mic_pkts: u64 = 0;
    let mut mic_peak: f32 = 0.0;
    let mut sound_pkts: u64 = 0;
    let mut sound_peak: f32 = 0.0;
    // a write that failed: said once at once (the bar stops and keeps the file), nothing more is
    // written (the file is as valid as it got)
    let fail = |failed: &mut Option<String>, e: String| {
        crate::log!("[opencircle] recording: the file could not be written ({e})");
        if failed.is_none() {
            let _ = faults.send(Fault::WriteFailed);
        }
        failed.get_or_insert(e);
    };
    while !stopping {
        let mut idle = true;
        if !live && shared.live.load(Ordering::SeqCst) {
            live = true;
            // (the microphone as it is now: it may have been switched on while the source waited)
            mixer = Mixer::stereo_48k(has_mic_now, has_sound);
            mixer.start(Instant::now());
            sync(&mut mixer);
        }
        // one frame, then the sound: neither starves the other
        if let Ok(Frame(px, pts, bgra)) = frames.try_recv() {
            idle = false;
            if let Some((fw, fh)) = cfg.frame_size
                && shared.poster.lock().unwrap().is_none()
                && px.len() == (fw as usize) * (fh as usize) * 4
            {
                let mut poster = downscale_poster(&px, fw, fh);
                if bgra {
                    // (the poster is small: only it is swapped, never the frame)
                    poster
                        .2
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .for_each(|p| *p = [p[2], p[1], p[0], 255]);
                }
                *shared.poster.lock().unwrap() = Some(poster);
            }
            if failed.is_none()
                && let Err(e) = put(&mut *sink, &px, pts, bgra)
            {
                fail(&mut failed, e);
            }
        }
        while let Ok(msg) = control.try_recv() {
            idle = false;
            match msg {
                // (before the first frame no sound is kept)
                Msg::Audio(..) if !live || shared.ended.load(Ordering::SeqCst) => {}
                Msg::Audio(Chan::Mic, s, at) => {
                    mic_pkts += 1;
                    let pkt_peak = s
                        .iter()
                        .filter(|v| v.is_finite())
                        .map(|v| v.abs())
                        .fold(0.0f32, f32::max);
                    mic_peak = mic_peak.max(pkt_peak);
                    if !shared.mic_muted.load(Ordering::SeqCst)
                        && !shared.paused.load(Ordering::SeqCst)
                    {
                        if pkt_peak > 1e-6 {
                            mic_silent_frames = 0;
                            shared.mic_silent.store(false, Ordering::Relaxed);
                        } else {
                            mic_silent_frames += (s.len() / 2) as u64;
                            if cfg.mic_silent_frames > 0
                                && mic_silent_frames >= cfg.mic_silent_frames
                            {
                                shared.mic_silent.store(true, Ordering::Relaxed);
                            }
                        }
                    } else {
                        mic_silent_frames = 0;
                        shared.mic_silent.store(false, Ordering::Relaxed);
                    }
                    sync(&mut mixer);
                    mixer.push_mic(&s, at)
                }
                Msg::Audio(Chan::Sound, s, at) => {
                    sound_pkts += 1;
                    let pkt_peak = s
                        .iter()
                        .filter(|v| v.is_finite())
                        .map(|v| v.abs())
                        .fold(0.0f32, f32::max);
                    sound_peak = sound_peak.max(pkt_peak);
                    sync(&mut mixer);
                    mixer.push_system(&s, at)
                }
                Msg::MicSwitched => {
                    has_mic_now = true;
                    mixer.enable_mic();
                    mic_silent_frames = 0;
                    shared.mic_silent.store(false, Ordering::Relaxed);
                }
                Msg::Pause(true) => {
                    mic_silent_frames = 0;
                    shared.mic_silent.store(false, Ordering::Relaxed);
                    // the sound up to this instant is written NOW: the mixer is swapped on resume
                    // and whatever it still held would be lost (the sound would run short of the
                    // picture by that much, per pause)
                    mixed.clear();
                    if live && failed.is_none() && (has_mic_now || has_sound) {
                        mixer.flush_up_to(Instant::now(), &mut mixed);
                        let flushed = match mixed.is_empty() {
                            true => Ok(()),
                            false => put_audio(shared, &mut sink, &mixed),
                        };
                        // ... and the sound is brought to the picture's clock: what the packets
                        // dropped at the pause took away is silence, so the drift cannot add up
                        let want = clock.lock().unwrap().elapsed(origin.elapsed());
                        if let Err(e) = flushed.and_then(|()| put_silence(shared, &mut sink, want))
                        {
                            fail(&mut failed, e);
                        }
                    }
                    sink.pause(true);
                }
                Msg::Pause(false) => {
                    // the pause is not in the sound: a mixer that starts again from now
                    mic_silent_frames = 0;
                    shared.mic_silent.store(false, Ordering::Relaxed);
                    mixer = Mixer::stereo_48k(has_mic_now, has_sound);
                    mixer.start(Instant::now());
                    sync(&mut mixer);
                    sink.pause(false);
                }
                Msg::Stop => stopping = true,
            }
        }
        if live
            && !shared.ended.load(Ordering::SeqCst)
            && !shared.paused.load(Ordering::SeqCst)
            && let Err(e) = audio(&mut sink, &mut mixed, &mut mixer, failed.is_some())
        {
            fail(&mut failed, e);
        }
        if last_check.elapsed() >= cfg.disk_every {
            last_check = Instant::now();
            if !raised && (cfg.free)().is_some_and(|free| free < cfg.disk_min) {
                raised = true;
                let _ = faults.send(Fault::DiskLow);
            }
        }
        if idle && !stopping {
            thread::sleep(Duration::from_millis(5));
        }
    }
    // Stop: every queued frame, then the last of the sound
    while let Ok(Frame(px, pts, bgra)) = frames.try_recv() {
        if failed.is_none()
            && let Err(e) = put(&mut *sink, &px, pts, bgra)
        {
            fail(&mut failed, e);
        }
    }
    mixed.clear();
    if live
        && mixer.flush(&mut mixed) > 0
        && failed.is_none()
        && let Err(e) = put_audio(shared, &mut sink, &mixed)
    {
        fail(&mut failed, e);
    }
    if has_mic_now || has_sound {
        crate::log!(
            "[opencircle] recording audio: mic {mic_pkts} pkts (peak {mic_peak:.4}), sound {sound_pkts} pkts (peak {sound_peak:.4})"
        );
    }
    // nothing was ever recorded (Stop while the source still waited at a desktop's dialog): the
    // file is given up, not closed (an empty muxer would wait for its end for long)
    let closed = match live {
        true => sink.finish(),
        false => {
            sink.abandon();
            Ok(())
        }
    };
    match (failed, closed) {
        (_, Err(e)) => Err(e),
        (Some(e), _) => Err(e),
        _ => Ok(()),
    }
}

/// Mixed stereo `pcm` into the file, stamped at the sound written so far.
fn put_audio(shared: &Shared, sink: &mut Box<dyn Sink>, pcm: &[f32]) -> Result<(), String> {
    let at = shared
        .audio_frames
        .fetch_add((pcm.len() / 2) as u64, Ordering::SeqCst);
    sink.audio(pcm, Duration::from_secs_f64(at as f64 / 48_000.0))
}

/// Silence in blocks of `SILENCE_BLOCK` frames until the sound written reaches `want` (the
/// picture's time): never one buffer the length of the recording. Nothing when the sound is
/// already there.
fn put_silence(shared: &Shared, sink: &mut Box<dyn Sink>, want: Duration) -> Result<(), String> {
    const SILENCE_BLOCK: u64 = 48_000; // 1 s
    let want = (want.as_secs_f64() * 48_000.0) as u64;
    let block = vec![0.0f32; SILENCE_BLOCK as usize * 2];
    loop {
        let short = want.saturating_sub(shared.audio_frames.load(Ordering::SeqCst));
        if short == 0 {
            return Ok(());
        }
        put_audio(
            shared,
            sink,
            &block[..short.min(SILENCE_BLOCK) as usize * 2],
        )?;
    }
}

/// A frame into the file, in the order it is in.
fn put(sink: &mut dyn Sink, px: &[u8], pts: Duration, bgra: bool) -> Result<(), String> {
    match bgra {
        true => sink.video_bgrx(px, pts),
        false => sink.video(px, pts),
    }
}

/// The result widget's poster box in logical px; the poster is made at twice this.
pub const POSTER_W: f32 = 380.0;
pub const POSTER_H: f32 = 214.0;

/// Nearest-neighbour "cover" crop of an RGBA frame to the poster box (2x), so the widget draws
/// it at exactly its size and nothing can spill over the rim.
pub fn downscale_poster(rgba: &[u8], w: u32, h: u32) -> (u32, u32, Vec<u8>) {
    let (ow, oh) = ((POSTER_W * 2.0) as u32, (POSTER_H * 2.0) as u32);
    if w == 0 || h == 0 {
        return (0, 0, Vec::new());
    }
    let scale = (ow as f32 / w as f32).max(oh as f32 / h as f32);
    let (sw, sh) = (ow as f32 / scale, oh as f32 / scale);
    let (x0, y0) = ((w as f32 - sw) / 2.0, (h as f32 - sh) / 2.0);
    let mut out = vec![0u8; (ow * oh * 4) as usize];
    for y in 0..oh {
        let sy = ((y0 + (y as f32 + 0.5) / scale) as usize).min(h as usize - 1);
        for x in 0..ow {
            let sx = ((x0 + (x as f32 + 0.5) / scale) as usize).min(w as usize - 1);
            let src = (sy * w as usize + sx) * 4;
            let dst = ((y * ow + x) * 4) as usize;
            out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
        }
    }
    (ow, oh, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U03-3: the poster is a cover crop at exactly the poster box (2x), whatever the frame.
    #[test]
    fn u03_3_poster_is_cropped_to_the_box() {
        let (w, h, px) = downscale_poster(&vec![200u8; 1920 * 1080 * 4], 1920, 1080);
        assert_eq!((w, h), (760, 428));
        assert_eq!(px.len(), 760 * 428 * 4);
        assert!(px.iter().all(|b| *b == 200));
    }

    use std::sync::atomic::AtomicUsize;

    /// A source of numbered frames, one new every `every` calls.
    struct Fake {
        n: u8,
        calls: u32,
        every: u32,
        fail_after: Option<u32>,
        why: &'static str,
    }

    impl FrameSource for Fake {
        fn next(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
            thread::sleep(wait.min(Duration::from_millis(2)));
            self.calls += 1;
            if self.fail_after.is_some_and(|f| self.calls > f) {
                return Err(self.why.into());
            }
            if self.calls % self.every == 1 % self.every {
                self.n = self.n.wrapping_add(1);
                return Ok(Some(vec![self.n; 16]));
            }
            Ok(None)
        }
        fn fast(&self) -> bool {
            true
        }
    }

    /// A still screen (one frame, then nothing new) under a moving pointer: every frame queued
    /// shows the pointer where it is now and nowhere else, also while the writer still holds the
    /// frame before it.
    #[test]
    fn b09_a_moving_pointer_over_a_still_screen_leaves_no_trail() {
        use crate::shared::platform::capture::cursor::{Look, Pointer};
        struct Still(bool);
        impl FrameSource for Still {
            fn next(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
                Ok((!std::mem::replace(&mut self.0, true)).then(|| vec![0; 8 * 4]))
            }
            fn fast(&self) -> bool {
                false
            }
        }
        struct Walk(i32);
        impl Pointer for Walk {
            fn look(&mut self) -> Result<Option<Look>, String> {
                self.0 += 1;
                Ok(Some(Look {
                    at: ((self.0 - 1) % 8, 0),
                    size: (1, 1),
                    image: 0,
                }))
            }
            fn draw(&mut self, patch: &mut [u8], _: [u32; 4]) -> Result<(), String> {
                patch.fill(9);
                Ok(())
            }
        }
        struct Keep(Arc<Mutex<Vec<Vec<u8>>>>);
        impl Sink for Keep {
            fn video(&mut self, px: &[u8], _: Duration) -> Result<(), String> {
                // (slow: the capture thread has to work on a copy)
                thread::sleep(Duration::from_millis(15));
                self.0.lock().unwrap().push(px.to_vec());
                Ok(())
            }
            fn audio(&mut self, _: &[f32], _: Duration) -> Result<(), String> {
                Ok(())
            }
            fn finish(self: Box<Self>) -> Result<(), String> {
                Ok(())
            }
        }
        for fps in [50, 200] {
            let got = Arc::new(Mutex::new(Vec::new()));
            let mut cfg = Config::new(fps, Box::new(|| None));
            cfg.pointer = Some(Painter::new(Box::new(Walk(0)), (0, 0), (8, 1)));
            let open: OpenSource = Box::new(|| Box::new(Still(false)));
            let session = Session::start(cfg, Some(open), Vec::new(), Box::new(Keep(got.clone())));
            thread::sleep(Duration::from_millis(250));
            session.stop().unwrap();
            let frames = got.lock().unwrap();
            assert!(frames.len() > 4, "{} frames", frames.len());
            let at: Vec<usize> = frames
                .iter()
                .map(|f| {
                    let drawn: Vec<usize> = (0..8).filter(|&x| f[x * 4] == 9).collect();
                    assert_eq!(drawn.len(), 1, "one pointer, no trail: {f:?}");
                    drawn[0]
                })
                .collect();
            assert!(at.windows(2).any(|w| w[0] != w[1]), "it moves: {at:?}");
        }
    }

    #[derive(Default)]
    struct Log {
        frames: Mutex<Vec<(u8, Duration)>>,
        audio_frames: AtomicUsize,
        /// The loudest sample the sink was given (`f32` bits).
        peak: AtomicU32,
        /// Sum of squares and count of every sample the sink was given (the energy, whatever
        /// the phase of the sources).
        energy: Mutex<(f64, u64)>,
        pauses: Mutex<Vec<bool>>,
        finished: AtomicBool,
        /// The pictures the sink was given (R-06).
        pictures: Mutex<Vec<Vec<u8>>>,
        /// The first pixel of each frame that came as B, G, R, x (`video_bgrx`).
        bgrx: Mutex<Vec<[u8; 4]>>,
    }

    /// v063 P3-5: the screen's own B, G, R, x (what X11 shared memory and the screen cast now
    /// hand over unswapped) reach a writer that only takes RGBA as R, G, B; an RGBA frame is
    /// passed on as it is.
    #[test]
    fn p3_5_a_screens_byte_order_survives_put() {
        struct Only(Vec<[u8; 4]>);
        impl Sink for Only {
            fn video(&mut self, rgba: &[u8], _: Duration) -> Result<(), String> {
                self.0.push(rgba[..4].try_into().unwrap());
                Ok(())
            }
            fn audio(&mut self, _: &[f32], _: Duration) -> Result<(), String> {
                Ok(())
            }
            fn finish(self: Box<Self>) -> Result<(), String> {
                Ok(())
            }
        }
        let mut sink = Only(Vec::new());
        // a red pixel as an X server has it: blue 0, green 0, red 200, unused 0
        put(&mut sink, &[0, 0, 200, 0], Duration::ZERO, true).unwrap();
        // the same pixel from a source that already swapped
        put(&mut sink, &[200, 0, 0, 255], Duration::ZERO, false).unwrap();
        assert_eq!(sink.0[0][..3], [200, 0, 0]);
        assert_eq!(sink.0[1], [200, 0, 0, 255]);
    }

    struct FakeSink {
        log: Arc<Log>,
        slow: Duration,
    }

    impl Sink for FakeSink {
        fn video(&mut self, rgba: &[u8], pts: Duration) -> Result<(), String> {
            thread::sleep(self.slow);
            self.log.frames.lock().unwrap().push((rgba[0], pts));
            if rgba.len() > 16 {
                self.log.pictures.lock().unwrap().push(rgba.to_vec());
            }
            Ok(())
        }
        fn video_bgrx(&mut self, bgrx: &[u8], pts: Duration) -> Result<(), String> {
            self.log
                .bgrx
                .lock()
                .unwrap()
                .push(bgrx[..4].try_into().unwrap());
            self.log.frames.lock().unwrap().push((bgrx[0], pts));
            Ok(())
        }
        fn audio(&mut self, pcm: &[f32], _pts: Duration) -> Result<(), String> {
            self.log
                .audio_frames
                .fetch_add(pcm.len() / 2, Ordering::SeqCst);
            let loud = pcm.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            {
                let mut e = self.log.energy.lock().unwrap();
                e.0 += pcm.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>();
                e.1 += pcm.len() as u64;
            }
            let seen = f32::from_bits(self.log.peak.load(Ordering::SeqCst));
            self.log
                .peak
                .store(seen.max(loud).to_bits(), Ordering::SeqCst);
            Ok(())
        }
        fn pause(&mut self, paused: bool) {
            self.log.pauses.lock().unwrap().push(paused);
        }
        fn finish(self: Box<Self>) -> Result<(), String> {
            self.log.finished.store(true, Ordering::SeqCst);
            Ok(())
        }
    }

    struct Tone;
    impl AudioIn for Tone {
        fn read(&mut self, wait: Duration) -> Result<Option<(Vec<f32>, Instant)>, String> {
            thread::sleep(wait.min(Duration::from_millis(10)));
            Ok(Some((vec![0.1; 960], Instant::now())))
        }
    }

    /// The session's next fault, waited for (up to 3 s) instead of a fixed sleep: a busy CI
    /// runner (Windows) can be slow to get there.
    fn wait_fault(s: &Session) -> Option<Fault> {
        let since = std::time::Instant::now();
        loop {
            let f = s.fault();
            if f.is_some() || since.elapsed() > Duration::from_secs(3) {
                return f;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn cfg(free: u64) -> Config {
        let mut c = Config::new(50, Box::new(move || Some(free)));
        c.disk_every = Duration::from_millis(20);
        c
    }

    fn run(
        cfg: Config,
        src: Fake,
        slow: Duration,
        inputs: Vec<(Chan, Box<dyn AudioIn>)>,
    ) -> (Session, Arc<Log>) {
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow,
        });
        (
            Session::start(cfg, Some(Box::new(move || Box::new(src))), inputs, sink),
            log,
        )
    }

    fn fake(every: u32) -> Fake {
        Fake {
            n: 0,
            calls: 0,
            every,
            fail_after: None,
            why: "window closed",
        }
    }

    /// R04-20: a frame every 1/fps, the last one again while the screen is still.
    #[test]
    fn r04_20_a_still_screen_repeats_the_last_frame_at_a_constant_rate() {
        let (s, log) = run(cfg(u64::MAX), fake(1_000_000), Duration::ZERO, vec![]);
        thread::sleep(Duration::from_millis(400));
        let stats = s.stop().unwrap();
        let frames = log.frames.lock().unwrap();
        // every 20 ms tick is either a frame or a counted loss (a busy CI runner can miss many ticks:
        // Windows once gave 11 frames in 400 ms), so the sum follows the actual elapsed time, and
        // nothing is invented: never more ticks than the time allows.
        let ticks = stats.elapsed.as_millis() as u32 / 20;
        let seen = stats.frames + stats.dropped;
        // a still screen keeps repeating: most of the time it is frames, not losses
        assert!(
            frames.len() as u32 >= (ticks / 4).max(3),
            "{} frames in {ticks} ticks",
            frames.len()
        );
        assert!(
            seen >= ticks / 2 && seen <= ticks + 3,
            "{seen} ticks ({} frames + {} dropped) in {ticks} due: {stats:?}",
            stats.frames,
            stats.dropped
        );
        assert!(
            frames.iter().all(|(n, _)| *n == 1),
            "the one frame, repeated"
        );
        assert!(frames.windows(2).all(|w| w[1].1 > w[0].1), "times rise");
        assert!(log.finished.load(Ordering::SeqCst));
    }

    /// R04-21: the queue is bounded: a slow file drops (and counts) frames, and Stop
    /// still writes every frame that was queued.
    #[test]
    fn r04_21_a_slow_sink_drops_counted_frames_and_stop_flushes_the_queue() {
        let (s, log) = run(cfg(u64::MAX), fake(1), Duration::from_millis(60), vec![]);
        thread::sleep(Duration::from_millis(500));
        let queued = s.shared.frames.load(Ordering::Relaxed);
        let stats = s.stop().unwrap();
        assert!(stats.dropped > 5, "{stats:?}");
        let written = log.frames.lock().unwrap().len() as u32;
        assert!(
            written >= queued,
            "stop flushed: {written} written of {queued} queued"
        );
        assert_eq!(written, stats.frames, "every counted frame was written");
    }

    /// R04-22: low disk raises DiskLow once; the file is still closed (what we have is kept).
    #[test]
    fn r04_22_a_low_disk_raises_one_fault_and_the_file_is_still_closed() {
        let (s, log) = run(cfg(1024), fake(1), Duration::ZERO, vec![]);
        assert_eq!(wait_fault(&s), Some(Fault::DiskLow));
        thread::sleep(Duration::from_millis(100));
        assert_eq!(s.fault(), None, "once");
        s.stop().unwrap();
        assert!(log.finished.load(Ordering::SeqCst));
    }

    /// R04-23: a source that errors raises StreamEnded; stopping afterwards keeps the file.
    #[test]
    fn r04_23_a_stream_that_ends_is_a_fault_and_the_file_is_kept() {
        let src = Fake {
            fail_after: Some(10),
            ..fake(1)
        };
        let (s, log) = run(cfg(u64::MAX), src, Duration::ZERO, vec![]);
        assert_eq!(wait_fault(&s), Some(Fault::StreamEnded));
        s.stop().unwrap();
        assert!(log.finished.load(Ordering::SeqCst));
    }

    /// F-02: a Stop while the source is still in its open (the desktop's dialog) is seen by
    /// that open, which then gives the dialog up.
    #[cfg(target_os = "linux")]
    #[test]
    fn f02_stop_reaches_a_source_still_in_its_open() {
        use crate::shared::platform::capture::portal::abandoned;
        let (seen, told) = mpsc::channel();
        let open: OpenSource = Box::new(move || {
            let since = Instant::now();
            while !abandoned() && since.elapsed() < Duration::from_secs(5) {
                thread::sleep(Duration::from_millis(5));
            }
            let _ = seen.send(abandoned());
            Box::new(fake(0))
        });
        let session = Session::start(
            cfg(u64::MAX),
            Some(open),
            Vec::new(),
            Box::new(FakeSink {
                log: Arc::default(),
                slow: Duration::ZERO,
            }),
        );
        session.stop().unwrap();
        assert_eq!(told.recv_timeout(Duration::from_secs(10)), Ok(true));
    }

    /// P-06: a source that fails before its first frame raises NoFrames (with its reason), the
    /// portal's Cancel raises Cancelled; one that fails after frames is still StreamEnded.
    #[test]
    fn p06_an_early_source_error_is_no_frames_or_a_cancel() {
        let early = |why: &'static str| {
            let dead = Fake {
                fail_after: Some(0),
                why,
                ..fake(1)
            };
            let (s, _) = run(cfg(u64::MAX), dead, Duration::ZERO, vec![]);
            let f = wait_fault(&s);
            let w = s.why();
            s.stop().ok();
            (f, w)
        };
        let (f, why) = early("the area is off the shared screens");
        assert_eq!(f, Some(Fault::NoFrames));
        assert_eq!(why, "the area is off the shared screens");
        let (f, _) = early(CAST_CANCELLED);
        assert_eq!(f, Some(Fault::Cancelled));
        // the source answered ("nothing new": a still screen) and the stream ended later: the
        // file (the sound written meanwhile) is kept
        let still = Fake {
            calls: 1,
            fail_after: Some(4),
            ..fake(1000)
        };
        let (s, _) = run(cfg(u64::MAX), still, Duration::ZERO, vec![]);
        assert_eq!(wait_fault(&s), Some(Fault::StreamEnded));
        s.stop().unwrap();
        let late = Fake {
            fail_after: Some(10),
            ..fake(1)
        };
        let (s, _) = run(cfg(u64::MAX), late, Duration::ZERO, vec![]);
        assert_eq!(wait_fault(&s), Some(Fault::StreamEnded));
        s.stop().unwrap();
    }

    /// P-08: a source that answers late (a desktop's screen-share dialog held it): until its
    /// first frame the clock stands at 0 and no sound is written (it would fill the muxer's
    /// audio pad, which waits for the picture, and block the writer before the first frame);
    /// then the first picture is at 0 and the sound follows.
    #[test]
    fn p08_a_late_source_starts_the_clock_and_the_sound_with_its_first_frame() {
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow: Duration::ZERO,
        });
        let late: OpenSource = Box::new(|| {
            thread::sleep(Duration::from_millis(500));
            Box::new(fake(1))
        });
        let inputs: Vec<(Chan, Box<dyn AudioIn>)> = vec![(Chan::Mic, Box::new(Tone))];
        let s = Session::start(cfg(u64::MAX), Some(late), inputs, sink);
        thread::sleep(Duration::from_millis(300));
        assert_eq!(
            s.elapsed(),
            Duration::ZERO,
            "the timer waits for the source"
        );
        assert_eq!(log.audio_frames.load(Ordering::SeqCst), 0, "no sound yet");
        thread::sleep(Duration::from_millis(600));
        assert!(s.elapsed() > Duration::ZERO && s.elapsed() < Duration::from_millis(500));
        s.stop().unwrap();
        let first = log.frames.lock().unwrap()[0].1;
        assert!(
            first < Duration::from_millis(100),
            "first picture at {first:?}"
        );
        assert!(
            log.audio_frames.load(Ordering::SeqCst) > 0,
            "the sound followed"
        );
    }

    /// P-08: a microphone switched on while the source still waits is in the recording (the
    /// writer's mixer at its start takes the mic as it is then, not as the session began).
    #[test]
    fn p08_a_mic_switched_on_while_the_source_waits_is_recorded() {
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow: Duration::ZERO,
        });
        let late: OpenSource = Box::new(|| {
            thread::sleep(Duration::from_millis(500));
            Box::new(fake(1))
        });
        let s = Session::start(cfg(u64::MAX), Some(late), vec![], sink);
        thread::sleep(Duration::from_millis(100));
        s.replace_mic(Box::new(Tone));
        thread::sleep(Duration::from_millis(900));
        s.stop().unwrap();
        assert!(
            log.audio_frames.load(Ordering::SeqCst) > 0,
            "the mic is heard"
        );
    }

    /// P-08: Stop while the source still waits (the desktop's dialog is up) ends at once, with
    /// nothing recorded and the file given up; the late answer only closes the unused source.
    #[test]
    fn p08_stop_before_the_source_answers_does_not_wait_for_it() {
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow: Duration::ZERO,
        });
        let late: OpenSource = Box::new(|| {
            thread::sleep(Duration::from_secs(3));
            Box::new(fake(1))
        });
        let s = Session::start(cfg(u64::MAX), Some(late), vec![], sink);
        thread::sleep(Duration::from_millis(100));
        assert!(!s.is_live());
        let began = Instant::now();
        s.stop().unwrap();
        assert!(
            began.elapsed() < Duration::from_secs(1),
            "{:?}",
            began.elapsed()
        );
        assert!(log.frames.lock().unwrap().is_empty());
        assert!(!log.finished.load(Ordering::SeqCst), "given up, not closed");
    }

    /// P-08: once the pictures ended on their own (stream ended) no more sound is pushed: the
    /// muxer would wait for a picture, block the writer and Stop would never be read.
    #[test]
    fn p08_no_sound_is_pushed_after_the_pictures_ended() {
        let src = Fake {
            fail_after: Some(10),
            ..fake(1)
        };
        let inputs: Vec<(Chan, Box<dyn AudioIn>)> = vec![(Chan::Mic, Box::new(Tone))];
        let (s, log) = run(cfg(u64::MAX), src, Duration::ZERO, inputs);
        assert_eq!(wait_fault(&s), Some(Fault::StreamEnded));
        let then = log.audio_frames.load(Ordering::SeqCst);
        thread::sleep(Duration::from_millis(400));
        assert_eq!(
            log.audio_frames.load(Ordering::SeqCst),
            then,
            "still pushing"
        );
        s.stop().unwrap();
    }

    /// R04-24: while paused no frame is written and the time stands still; resume goes on.
    #[test]
    fn r04_24_pause_writes_nothing_and_the_clock_stands_still() {
        let (s, log) = run(cfg(u64::MAX), fake(1), Duration::ZERO, vec![]);
        thread::sleep(Duration::from_millis(150));
        s.pause();
        thread::sleep(Duration::from_millis(60));
        let (n, at) = (log.frames.lock().unwrap().len(), s.elapsed());
        thread::sleep(Duration::from_millis(200));
        assert_eq!(log.frames.lock().unwrap().len(), n, "nothing while paused");
        assert_eq!(s.elapsed(), at);
        s.resume();
        thread::sleep(Duration::from_millis(150));
        assert!(log.frames.lock().unwrap().len() > n);
        let frames = log.frames.lock().unwrap().clone();
        let last = frames.last().unwrap().1;
        assert!(
            last < Duration::from_millis(600),
            "the pause is not in the times: {last:?}"
        );
        // the time the bar shows (`elapsed`) is the one that stamps the frames
        let shown = s.elapsed();
        assert!(
            shown >= last && shown - last < Duration::from_millis(120),
            "{shown:?} vs {last:?}"
        );
        s.stop().unwrap();
        assert_eq!(*log.pauses.lock().unwrap(), [true, false]);
    }

    /// R04-25: sound reaches the sink, a muted microphone writes zeros (the mixer), audio
    /// only works with no video at all.
    #[test]
    fn r04_25_audio_only_writes_the_mixed_sound() {
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow: Duration::ZERO,
        });
        let s = Session::start(cfg(u64::MAX), None, vec![(Chan::Mic, Box::new(Tone))], sink);
        thread::sleep(Duration::from_millis(300));
        s.stop().unwrap();
        let n = log.audio_frames.load(Ordering::SeqCst);
        assert!(n > 48_000 / 10, "{n} frames of sound");
        assert!(log.frames.lock().unwrap().is_empty());
    }

    /// A real-time 440 Hz tone in 20 ms packets, as the capture delivers them (`stamp_start`:
    /// stamped with the packet's start, as `AudioSender` does; else with its end).
    struct Sine {
        n: u64,
        hz: f32,
        amp: f32,
        stamp_start: bool,
    }
    impl AudioIn for Sine {
        fn read(&mut self, _wait: Duration) -> Result<Option<(Vec<f32>, Instant)>, String> {
            thread::sleep(Duration::from_millis(20));
            let now = Instant::now();
            let mut pcm = Vec::with_capacity(1920);
            for _ in 0..960 {
                let v =
                    (self.n as f32 * self.hz * std::f32::consts::TAU / 48_000.0).sin() * self.amp;
                pcm.extend([v, v]);
                self.n += 1;
            }
            let at = match self.stamp_start {
                true => now - Duration::from_millis(20),
                false => now,
            };
            Ok(Some((pcm, at)))
        }
    }

    fn peak_of(inputs: Vec<(Chan, Box<dyn AudioIn>)>, mute: impl Fn(&Session)) -> f32 {
        levels_of(inputs, mute).0
    }

    /// (peak, RMS) of what the sink was given.
    fn levels_of(inputs: Vec<(Chan, Box<dyn AudioIn>)>, mute: impl Fn(&Session)) -> (f32, f32) {
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow: Duration::ZERO,
        });
        let s = Session::start(cfg(u64::MAX), None, inputs, sink);
        mute(&s);
        thread::sleep(Duration::from_millis(600));
        s.stop().unwrap();
        let (sq, n) = *log.energy.lock().unwrap();
        (
            f32::from_bits(log.peak.load(Ordering::SeqCst)),
            (sq / n.max(1) as f64).sqrt() as f32,
        )
    }

    /// R04B-4: a tone from the microphone and/or the system sound reaches the sink as a tone,
    /// not as silence (the Windows test file read exactly -91 dB): through the whole capture ->
    /// mix -> sink path, with packets stamped at their start or at their end, one source or both,
    /// and only a muted source is zeros.
    #[test]
    fn r04b_4_a_tone_through_the_capture_mix_sink_path_is_not_silent() {
        let mic = |start| -> (Chan, Box<dyn AudioIn>) {
            (
                Chan::Mic,
                Box::new(Sine {
                    n: 0,
                    hz: 440.0,
                    amp: 0.5,
                    stamp_start: start,
                }),
            )
        };
        let sys = |start| -> (Chan, Box<dyn AudioIn>) {
            (
                Chan::Sound,
                Box::new(Sine {
                    n: 0,
                    hz: 660.0, // (another pitch: the energies add whatever the phase)
                    amp: 0.25,
                    stamp_start: start,
                }),
            )
        };
        for start in [true, false] {
            let m = peak_of(vec![mic(start)], |_| {});
            assert!(m > 0.4, "mic only (stamp at start: {start}): peak {m}");
            let s = peak_of(vec![sys(start)], |_| {});
            assert!(s > 0.2, "system only (stamp at start: {start}): peak {s}");
            // (RMS, not peak: two real-time threads drift a part of a period under load, so
            // the peaks of two tones do not always meet. Mic alone is 0.354, both 0.395: a
            // silent source leaves the mic's own level (x1.00); a busy runner delivers part of the
            // second tone late, so the bar is x1.025: Windows CI once measured x1.055)
            let (_, mic_rms) = levels_of(vec![mic(start)], |_| {});
            let (_, both) = levels_of(vec![mic(start), sys(start)], |_| {});
            assert!(
                both > mic_rms * 1.025,
                "both add up (stamp at start: {start}): rms {both} vs the mic's {mic_rms}"
            );
        }
        assert_eq!(peak_of(vec![mic(true)], |s| s.mute_mic(true)), 0.0, "muted");
        let only_mic = peak_of(vec![mic(true), sys(true)], |s| s.mute_sound(true));
        assert!(only_mic > 0.4 && only_mic < 0.6, "system muted: {only_mic}");
    }

    /// R04B-7: the system sound is open from the start and muted: turning it on mid-recording
    /// gives real (non-silent) samples from then on, and nothing before.
    #[test]
    fn r04b_7_system_sound_switched_on_mid_recording_is_not_silent() {
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow: Duration::ZERO,
        });
        let sys: Box<dyn AudioIn> = Box::new(Sine {
            n: 0,
            hz: 440.0,
            amp: 0.5,
            stamp_start: true,
        });
        let s = Session::start(cfg(u64::MAX), None, vec![(Chan::Sound, sys)], sink);
        s.mute_sound(true); // the switch is off at the start
        thread::sleep(Duration::from_millis(400));
        let before = f32::from_bits(log.peak.load(Ordering::SeqCst));
        s.mute_sound(false); // turned on mid-recording
        thread::sleep(Duration::from_millis(500));
        let after = f32::from_bits(log.peak.load(Ordering::SeqCst));
        s.stop().unwrap();
        assert!(before < 0.01, "silent while off: {before}");
        assert!(after > 0.3, "the sound is there once on: {after}");
    }

    /// Packets already waiting when the recording starts.
    struct Waiting(Vec<(Vec<f32>, Instant)>);
    impl AudioIn for Waiting {
        fn read(&mut self, wait: Duration) -> Result<Option<(Vec<f32>, Instant)>, String> {
            match self.0.pop() {
                Some(p) => Ok(Some(p)),
                None => {
                    thread::sleep(wait.min(Duration::from_millis(5)));
                    Ok(None)
                }
            }
        }
    }

    /// R04B-9: off means off. A source that STARTS muted lets not one sample into the file, even
    /// when packets were already waiting at the start (50 starts, peak exactly 0); and the same
    /// packets are heard when it starts unmuted.
    #[test]
    fn r04b_9_a_source_that_starts_muted_never_leaks_a_sample() {
        let run = |chan: Chan, muted: bool| {
            let log = Arc::new(Log::default());
            let sink = Box::new(FakeSink {
                log: log.clone(),
                slow: Duration::ZERO,
            });
            let now = Instant::now();
            let packets = (0..20).map(|_| (vec![0.5; 1920], now)).collect();
            let mut c = cfg(u64::MAX);
            (c.mic_muted, c.sound_muted) =
                (muted && chan == Chan::Mic, muted && chan == Chan::Sound);
            let s = Session::start(c, None, vec![(chan, Box::new(Waiting(packets)))], sink);
            thread::sleep(Duration::from_millis(40));
            s.stop().unwrap();
            f32::from_bits(log.peak.load(Ordering::SeqCst))
        };
        for chan in [Chan::Sound, Chan::Mic] {
            for _ in 0..50 {
                assert_eq!(run(chan, true), 0.0, "{chan:?} muted at the start");
            }
            assert!(run(chan, false) > 0.4, "{chan:?} heard when not muted");
        }
    }

    /// A sink that fails after `ok` frames.
    struct Breaking {
        ok: usize,
        seen: usize,
        log: Arc<Log>,
    }

    impl Sink for Breaking {
        fn video(&mut self, rgba: &[u8], pts: Duration) -> Result<(), String> {
            self.seen += 1;
            match self.seen > self.ok {
                true => Err("disk full".into()),
                false => {
                    self.log.frames.lock().unwrap().push((rgba[0], pts));
                    Ok(())
                }
            }
        }
        fn audio(&mut self, _: &[f32], _: Duration) -> Result<(), String> {
            Ok(())
        }
        fn finish(self: Box<Self>) -> Result<(), String> {
            self.log.finished.store(true, Ordering::SeqCst);
            Ok(())
        }
    }

    /// R04-26: a write error raises WriteFailed AT ONCE (once), nothing more is written, the
    /// file is still closed, and stopping says it did not end cleanly.
    #[test]
    fn r04_26_a_write_error_raises_a_fault_and_stop_reports_it() {
        let log = Arc::new(Log::default());
        let sink = Box::new(Breaking {
            ok: 3,
            seen: 0,
            log: log.clone(),
        });
        let s = Session::start(
            cfg(u64::MAX),
            Some(Box::new(move || Box::new(fake(1)))),
            vec![],
            sink,
        );
        assert_eq!(wait_fault(&s), Some(Fault::WriteFailed));
        thread::sleep(Duration::from_millis(100));
        assert_eq!(s.fault(), None, "said once");
        assert_eq!(
            log.frames.lock().unwrap().len(),
            3,
            "nothing written after the error"
        );
        assert!(s.stop().is_err(), "the end says it failed");
        assert!(
            log.finished.load(Ordering::SeqCst),
            "the file is closed all the same"
        );
    }

    /// R04-27: a frame of another size than the encoder was opened for is a fault, never fed to it.
    #[test]
    fn r04_27_a_frame_of_the_wrong_size_ends_the_capture() {
        let mut c = cfg(u64::MAX);
        c.frame_bytes = Some(32); // the fake's frames are 16 bytes
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow: Duration::ZERO,
        });
        let s = Session::start(c, Some(Box::new(move || Box::new(fake(1)))), vec![], sink);
        assert_eq!(
            wait_fault(&s),
            Some(Fault::NoFrames),
            "the first frame is wrong: no start"
        );
        assert!(log.frames.lock().unwrap().is_empty());
        s.stop().unwrap();
    }

    /// R04-28: Stop while paused returns at once (nothing waits for a resume).
    #[test]
    fn r04_28_stop_while_paused_does_not_wait() {
        let (s, log) = run(cfg(u64::MAX), fake(1), Duration::ZERO, vec![]);
        thread::sleep(Duration::from_millis(100));
        s.pause();
        thread::sleep(Duration::from_millis(50));
        let t = Instant::now();
        s.stop().unwrap();
        assert!(t.elapsed() < Duration::from_secs(2));
        assert!(log.finished.load(Ordering::SeqCst));
    }

    /// A source of one still picture, `w` x `h`.
    struct Still(Vec<u8>);
    impl FrameSource for Still {
        fn next(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
            thread::sleep(wait.min(Duration::from_millis(2)));
            Ok(Some(self.0.clone()))
        }
        fn fast(&self) -> bool {
            true
        }
    }

    fn zoned(
        zones: &super::super::zones::Zones,
        window: Arc<Mutex<WinRect>>,
    ) -> (Session, Arc<Log>, Vec<u8>) {
        let (w, h) = (200u32, 120u32);
        let picture = super::super::zones::tests::busy(w, h);
        let mut c = cfg(u64::MAX);
        c.zones = Some(Hook {
            zones: zones.clone(),
            origin: (0, 0),
            size: (w, h),
            seed: 3,
            lookup: Box::new(move |_| Some(*window.lock().unwrap())),
            cache: Default::default(),
        });
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow: Duration::ZERO,
        });
        let src = Still(picture.clone());
        let s = Session::start(c, Some(Box::new(move || Box::new(src))), vec![], sink);
        (s, log, picture)
    }

    fn differs(a: &[u8], b: &[u8], w: u32, (x0, y0, x1, y1): (u32, u32, u32, u32)) -> usize {
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * w + x) * 4) as usize;
                n += usize::from(a[i..i + 3] != b[i..i + 3]);
            }
        }
        n
    }

    /// R06-5: the encoder is given hidden frames: inside the zone replaced, outside identical;
    /// a zone added while paused hides every frame written after the resume (the marker: the
    /// pictures written before the pause were all queued before it).
    #[test]
    fn r06_5_the_sink_gets_blurred_frames_and_a_zone_added_in_a_pause_applies_at_once() {
        use super::super::zones::Zone;
        let zones = super::super::zones::Zones::default();
        zones.add(Zone::Area((20, 20, 60, 40)));
        let (s, log, raw) = zoned(&zones, Arc::new(Mutex::new((0, 0, 0, 0))));
        thread::sleep(Duration::from_millis(150));
        s.pause();
        thread::sleep(Duration::from_millis(80));
        let marker = log.pictures.lock().unwrap().len();
        assert!(marker > 3, "frames came before the pause");
        zones.add(Zone::Area((120, 70, 50, 30)));
        s.resume();
        thread::sleep(Duration::from_millis(150));
        s.stop().unwrap();
        let pics = log.pictures.lock().unwrap();
        assert!(pics.len() > marker + 3, "frames came after the resume");
        let two = |p: &Vec<u8>| differs(p, &raw, 200, (120, 70, 170, 100));
        for p in pics.iter() {
            assert!(
                differs(p, &raw, 200, (20, 20, 80, 60)) > 2000,
                "zone 1 hidden"
            );
            assert_eq!(
                differs(p, &raw, 200, (0, 112, 200, 120)),
                0,
                "outside identical"
            );
        }
        assert!(
            pics[marker..].iter().all(|p| two(p) > 1000),
            "zone 2 hides every frame written after the resume"
        );
    }

    /// R06-6: a followed window's zone moves with it, frame by frame (the old place is whole again).
    #[test]
    fn r06_6_a_followed_window_zone_moves_with_the_window() {
        use super::super::zones::Zone;
        let zones = super::super::zones::Zones::default();
        zones.add(Zone::app(1, (10, 10, 50, 40)));
        let window = Arc::new(Mutex::new((10, 10, 50, 40)));
        let (s, log, raw) = zoned(&zones, window.clone());
        thread::sleep(Duration::from_millis(120));
        *window.lock().unwrap() = (110, 60, 50, 40);
        thread::sleep(Duration::from_millis(150));
        s.stop().unwrap();
        let pics = log.pictures.lock().unwrap();
        let last = pics.last().unwrap();
        assert!(
            differs(last, &raw, 200, (110, 60, 160, 100)) > 1000,
            "hidden at the new place"
        );
        assert_eq!(
            differs(last, &raw, 200, (0, 0, 80, 60)),
            0,
            "whole at the old place"
        );
        assert!(
            differs(&pics[0], &raw, 200, (10, 10, 60, 50)) > 1000,
            "hidden at the old place first"
        );
    }

    /// R06-19: a capture that cannot keep up (a big zone) loses frames, and they are counted in
    /// `dropped` (not only the ones a full queue turns away).
    #[test]
    fn r06_19_frames_lost_to_falling_behind_are_counted() {
        struct Slow;
        impl FrameSource for Slow {
            fn next(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
                thread::sleep(Duration::from_millis(90));
                Ok(Some(vec![1; 16]))
            }
            fn fast(&self) -> bool {
                true
            }
        }
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow: Duration::ZERO,
        });
        // 50 fps asks for a frame every 20 ms: each 90 ms grab loses about four
        let s = Session::start(
            cfg(u64::MAX),
            Some(Box::new(|| Box::new(Slow))),
            vec![],
            sink,
        );
        thread::sleep(Duration::from_millis(500));
        let stats = s.stop().unwrap();
        assert!(stats.dropped >= 10, "{stats:?}");
        assert!(stats.frames >= 3);
    }

    /// R04C-1: replacing the live microphone switches the samples written to the sink from the old
    /// device to the new one without stopping the recording.
    #[test]
    fn r04c_1_replace_mic_switches_live_audio_input() {
        struct ConstIn(f32);
        impl AudioIn for ConstIn {
            fn read(&mut self, _: Duration) -> Result<Option<(Vec<f32>, Instant)>, String> {
                thread::sleep(Duration::from_millis(20));
                Ok(Some((vec![self.0; 960 * 2], Instant::now())))
            }
        }
        struct PcmSink(Arc<Mutex<Vec<f32>>>);
        impl Sink for PcmSink {
            fn video(&mut self, _: &[u8], _: Duration) -> Result<(), String> {
                Ok(())
            }
            fn audio(&mut self, pcm: &[f32], _: Duration) -> Result<(), String> {
                self.0.lock().unwrap().extend_from_slice(pcm);
                Ok(())
            }
            fn pause(&mut self, _: bool) {}
            fn finish(self: Box<Self>) -> Result<(), String> {
                Ok(())
            }
        }
        let samples = Arc::new(Mutex::new(Vec::new()));
        let sink = Box::new(PcmSink(samples.clone()));
        let s = Session::start(
            cfg(u64::MAX),
            None,
            vec![(Chan::Mic, Box::new(ConstIn(0.15)))],
            sink,
        );
        thread::sleep(Duration::from_millis(180));
        s.replace_mic(Box::new(ConstIn(0.75)));
        thread::sleep(Duration::from_millis(220));
        s.stop().unwrap();
        let pcm = samples.lock().unwrap();
        let has_old = pcm.iter().any(|&v| (v - 0.15).abs() < 0.02);
        let has_new = pcm.iter().any(|&v| (v - 0.75).abs() < 0.02);
        assert!(has_old, "expected initial mic samples (~0.15)");
        assert!(has_new, "expected switched mic samples (~0.75)");
    }

    /// R04C-2: continuous all-zero packets from an unmuted microphone trigger `mic_silent()`,
    /// muted microphones never trigger it, and switching to a live mic clears it.
    #[test]
    fn r04c_2_silent_mic_is_detected_and_clears_when_sound_arrives() {
        struct ConstIn(f32);
        impl AudioIn for ConstIn {
            fn read(&mut self, _: Duration) -> Result<Option<(Vec<f32>, Instant)>, String> {
                thread::sleep(Duration::from_millis(20));
                Ok(Some((vec![self.0; 960 * 2], Instant::now())))
            }
        }
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow: Duration::ZERO,
        });
        let mut c = cfg(u64::MAX);
        c.mic_silent_frames = 4800; // 100 ms
        c.mic_muted = true;
        let s = Session::start(c, None, vec![(Chan::Mic, Box::new(ConstIn(0.0)))], sink);
        thread::sleep(Duration::from_millis(160));
        assert!(!s.mic_silent(), "muted mic must not raise silent notice");
        s.mute_mic(false);
        let deadline = Instant::now() + Duration::from_secs(2);
        while !s.mic_silent() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(
            s.mic_silent(),
            "unmuted all-zero mic must raise silent notice"
        );
        s.replace_mic(Box::new(ConstIn(0.4)));
        thread::sleep(Duration::from_millis(120));
        assert!(!s.mic_silent(), "live audio clears silent notice");
        s.stop().unwrap();
    }

    /// P1-1: the memory of a frame the writer is done with is the next frame's buffer: a 2880x1800
    /// frame is 20 MB, and one fresh buffer per frame was an allocation and a page-fault storm.
    #[test]
    fn p1_1_a_frame_the_writer_let_go_of_comes_back_as_the_next_buffer() {
        let mut pool = Pool::default();
        let mut first = pool.get();
        first.resize(4096, 7);
        let at = first.as_ptr();
        let frame = Arc::new(first);
        let queued = frame.clone();
        pool.give(frame);
        let other = pool.get();
        assert_ne!(other.as_ptr(), at, "still queued: not handed out");
        drop(queued);
        let again = pool.get();
        assert_eq!(again.as_ptr(), at, "the same memory again");
        assert!(again.capacity() >= 4096);
    }

    /// A screen that gives B, G, R, A frames, as Windows' duplication does.
    struct Bgra;
    impl FrameSource for Bgra {
        fn next(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
            Ok(None)
        }
        fn next_into(
            &mut self,
            wait: Duration,
            _: bool,
            into: &mut Vec<u8>,
        ) -> Result<Option<bool>, String> {
            thread::sleep(wait.min(Duration::from_millis(2)));
            into.clear();
            into.extend([10u8, 20, 30, 255].repeat(4));
            Ok(Some(true))
        }
        fn fast(&self) -> bool {
            true
        }
    }

    /// P1-1: a frame that is B, G, R, A already goes to the file as it is (`video_bgrx`): no swap
    /// to R, G, B, A on the way in and another one back on the way out.
    #[test]
    fn p1_1_bgra_frames_reach_the_sink_unswapped() {
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow: Duration::ZERO,
        });
        let s = Session::start(
            cfg(u64::MAX),
            Some(Box::new(|| Box::new(Bgra))),
            vec![],
            sink,
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while log.bgrx.lock().unwrap().len() < 3 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        let stats = s.stop().unwrap();
        let bgrx = log.bgrx.lock().unwrap().clone();
        assert!(bgrx.len() >= 3, "{stats:?}");
        assert_eq!(
            bgrx.len(),
            log.frames.lock().unwrap().len(),
            "every frame came as B, G, R, A"
        );
        // (distinct blue and red: a swap on the way would show)
        assert!(bgrx.iter().all(|px| *px == [10, 20, 30, 255]), "{bgrx:?}");
    }

    /// A screen that shows a frame every ms and counts the ones it was asked to hand over.
    struct Busy {
        handed: Arc<AtomicUsize>,
        waited: Arc<AtomicUsize>,
    }
    impl FrameSource for Busy {
        fn next(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
            Ok(None)
        }
        fn next_into(
            &mut self,
            wait: Duration,
            read: bool,
            into: &mut Vec<u8>,
        ) -> Result<Option<bool>, String> {
            thread::sleep(wait.min(Duration::from_millis(3)));
            if !read {
                self.waited.fetch_add(1, Ordering::SeqCst);
                return Ok(None);
            }
            self.handed.fetch_add(1, Ordering::SeqCst);
            into.clear();
            into.extend([1u8; 16]);
            Ok(Some(false))
        }
        fn fast(&self) -> bool {
            true
        }
    }

    /// P1-2: a screen that shows far more frames than the recording keeps is asked for a frame
    /// only when one is due (a read-back and a copy each); the others are waited out.
    #[test]
    fn p1_2_a_frame_is_only_handed_over_when_one_is_due() {
        let (handed, waited) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let src = Busy {
            handed: handed.clone(),
            waited: waited.clone(),
        };
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow: Duration::ZERO,
        });
        // 50 fps: a frame every 20 ms, a screen frame every 3 ms
        let s = Session::start(
            cfg(u64::MAX),
            Some(Box::new(move || Box::new(src))),
            vec![],
            sink,
        );
        thread::sleep(Duration::from_millis(600));
        let stats = s.stop().unwrap();
        let (handed, waited) = (handed.load(Ordering::SeqCst), waited.load(Ordering::SeqCst));
        assert!(stats.frames >= 10, "{stats:?}");
        assert!(
            handed <= stats.frames as usize + 4,
            "{handed} read for {stats:?}"
        );
        assert!(waited >= handed, "{waited} waited, {handed} read");
    }

    /// P1-4: the first frame is a slow grab of the whole area; the time it took is not a recording
    /// that fell behind (before, every 20 ms of it was counted as a lost frame).
    #[test]
    fn p1_4_a_slow_first_frame_is_not_counted_as_dropped() {
        struct SlowStart(bool);
        impl FrameSource for SlowStart {
            fn next(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
                let wait = if self.0 { 2 } else { 600 };
                thread::sleep(Duration::from_millis(wait));
                self.0 = true;
                Ok(Some(vec![1; 16]))
            }
            fn fast(&self) -> bool {
                true
            }
        }
        let log = Arc::new(Log::default());
        let sink = Box::new(FakeSink {
            log: log.clone(),
            slow: Duration::ZERO,
        });
        // 50 fps: the 600 ms start would be 30 lost frames
        let s = Session::start(
            cfg(u64::MAX),
            Some(Box::new(|| Box::new(SlowStart(false)))),
            vec![],
            sink,
        );
        // wait (up to 10 s) for the frames, not a fixed run: a busy runner is slow to get there
        let since = Instant::now();
        while s.shared.frames.load(Ordering::Relaxed) < 5
            && since.elapsed() < Duration::from_secs(10)
        {
            thread::sleep(Duration::from_millis(10));
        }
        let stats = s.stop().unwrap();
        assert!(stats.frames >= 5, "{stats:?}");
        // a busy runner loses some ticks of its own (7 seen on Windows CI), far from the 30 of the start
        assert!(stats.dropped < 15, "{stats:?}");
    }
}

/// hunt064 (stability pass, 0.6.4): regression proofs for H-04.
#[cfg(test)]
mod hunt064 {
    use super::*;

    struct Still;
    impl FrameSource for Still {
        fn next(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
            thread::sleep(wait.min(Duration::from_millis(2)));
            Ok(Some(vec![1; 16]))
        }
        fn fast(&self) -> bool {
            true
        }
    }

    /// 20 ms packets of real time, stamped at their start (as the capture does).
    struct Mic;
    impl AudioIn for Mic {
        fn read(&mut self, _: Duration) -> Result<Option<(Vec<f32>, Instant)>, String> {
            thread::sleep(Duration::from_millis(20));
            Ok(Some((
                vec![0.1; 1920],
                Instant::now() - Duration::from_millis(20),
            )))
        }
    }

    #[derive(Default)]
    struct Seen {
        last_video: Mutex<Duration>,
        audio_frames: AtomicU64,
    }
    struct Sink2(Arc<Seen>);
    impl Sink for Sink2 {
        fn video(&mut self, _: &[u8], pts: Duration) -> Result<(), String> {
            *self.0.last_video.lock().unwrap() = pts;
            Ok(())
        }
        fn audio(&mut self, pcm: &[f32], _: Duration) -> Result<(), String> {
            self.0
                .audio_frames
                .fetch_add(pcm.len() as u64 / 2, Ordering::SeqCst);
            Ok(())
        }
        fn finish(self: Box<Self>) -> Result<(), String> {
            Ok(())
        }
    }

    /// What the sink was given at each pause (settled): the picture's time minus the sound's.
    fn lag_at_pause(pauses: u32) -> i64 {
        let seen = Arc::new(Seen::default());
        let mut cfg = Config::new(30, Box::new(|| None));
        cfg.frame_bytes = Some(16);
        let s = Session::start(
            cfg,
            Some(Box::new(|| Box::new(Still) as Box<dyn FrameSource>)),
            vec![(Chan::Mic, Box::new(Mic))],
            Box::new(Sink2(seen.clone())),
        );
        thread::sleep(Duration::from_millis(500));
        let mut lag = 0;
        for _ in 0..pauses {
            s.pause();
            // (the writer answers the pause: wait until the sound written stands still)
            let mut last = u64::MAX;
            let mut calm = 0;
            for _ in 0..400 {
                thread::sleep(Duration::from_millis(5));
                let now = seen.audio_frames.load(Ordering::SeqCst);
                calm = if now == last { calm + 1 } else { 0 };
                last = now;
                if calm >= 12 {
                    break;
                }
            }
            lag = s.elapsed().as_millis() as i64 - (last * 1000 / 48_000) as i64;
            s.resume();
            thread::sleep(Duration::from_millis(150));
        }
        s.stop().unwrap();
        lag
    }

    /// H-04: every pause/resume shifted the sound against the picture (the writer started a fresh
    /// mixer on resume and the packets in flight at the pause were dropped), so lip-sync drifted
    /// with the number of pauses (about 7 ms each). At a pause the sound now stands at the
    /// picture's time however many came before (measured at the pauses themselves: the end of a
    /// recording depends on how loaded the machine is).
    #[test]
    fn pauses_do_not_drift_the_sound_against_the_picture() {
        let first = lag_at_pause(1);
        let many = lag_at_pause(20);
        assert!(
            first.abs() < 60,
            "sound off the picture at the first pause: {first} ms"
        );
        assert!(
            (many - first).abs() < 50,
            "A/V offset: {first} ms at the first pause, {many} ms at the 20th"
        );
    }

    /// H-04: a recording with no sound source writes no silence at its pause (it once allocated
    /// the whole recording's length of zeros), and a long gap is written in blocks of one second.
    #[test]
    fn silence_is_written_in_blocks_and_never_without_a_sound_source() {
        struct Blocks(Arc<Mutex<Vec<usize>>>);
        impl Sink for Blocks {
            fn video(&mut self, _: &[u8], _: Duration) -> Result<(), String> {
                Ok(())
            }
            fn audio(&mut self, pcm: &[f32], _: Duration) -> Result<(), String> {
                self.0.lock().unwrap().push(pcm.len() / 2);
                Ok(())
            }
            fn finish(self: Box<Self>) -> Result<(), String> {
                Ok(())
            }
        }
        // no sound source: a long active time before the pause, a pause, nothing written
        let seen = Arc::new(Seen::default());
        let mut cfg = Config::new(30, Box::new(|| None));
        cfg.frame_bytes = Some(16);
        let s = Session::start(
            cfg,
            Some(Box::new(|| Box::new(Still) as Box<dyn FrameSource>)),
            vec![],
            Box::new(Sink2(seen.clone())),
        );
        thread::sleep(Duration::from_millis(600));
        s.pause();
        thread::sleep(Duration::from_millis(300));
        s.resume();
        s.stop().unwrap();
        assert_eq!(seen.audio_frames.load(Ordering::SeqCst), 0, "no silence");
        // 2.5 s short of the picture: 1 s, 1 s, 0.5 s
        let shared = Shared::default();
        let blocks = Arc::new(Mutex::new(Vec::new()));
        let mut sink: Box<dyn Sink> = Box::new(Blocks(blocks.clone()));
        put_silence(&shared, &mut sink, Duration::from_millis(2500)).unwrap();
        assert_eq!(*blocks.lock().unwrap(), [48_000, 48_000, 24_000]);
        put_silence(&shared, &mut sink, Duration::from_millis(2500)).unwrap();
        assert_eq!(
            blocks.lock().unwrap().len(),
            3,
            "already there: nothing more"
        );
    }
}
