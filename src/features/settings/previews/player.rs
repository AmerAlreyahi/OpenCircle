//! A feature preview on the stage: its bundled still
//! (`assets/previews/stills/<clip>.webp`, `build.rs`), then, once the page's
//! clips are on disk (`online`, owner 2026-11-04), all of them one after
//! another in a loop for as long as the page is open. A thread does the work
//! (the still, each clip checked against its pin, AV1 decoded by `av1`) at the
//! stage's size in px (`Width`), at most two frames ahead of the screen;
//! dropping the player ends it, so nothing is decoded once the page or
//! Settings closes. Reduced motion: the still only.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::widget::image::Handle;

use super::{av1, online};
use crate::features::text_reading::models::ModelFile;

mod bundled {
    include!(concat!(env!("OUT_DIR"), "/previews.rs"));
}

/// The bundled still of the clip `name` (`None`: no such clip yet).
pub fn still(name: &str) -> Option<&'static [u8]> {
    (bundled::STILLS.iter())
        .find(|(n, _)| *n == name)
        .map(|(_, b)| *b)
}

/// The clip `name`'s still as a picture, decoded once (UI thread).
pub fn picture(name: &'static str) -> Option<Handle> {
    thread_local!(static SEEN: std::cell::RefCell<Vec<(&'static str, Handle)>> = const { std::cell::RefCell::new(Vec::new()) });
    if let Some(h) =
        SEEN.with_borrow(|s| s.iter().find(|(n, _)| *n == name).map(|(_, h)| h.clone()))
    {
        return Some(h);
    }
    let picture = still_at(still(name)?, STILL_W)?;
    SEEN.with_borrow_mut(|s| s.push((name, picture.clone())));
    Some(picture)
}

/// Wide enough for Help's stage on a scaled screen.
const STILL_W: u32 = 900;

/// The stage's width in px, as last laid out (0: not yet, full size).
pub type Width = Arc<AtomicU32>;

/// The clips' bytes once the thread has loaded and checked them: a seek's thread reuses them
/// instead of reading and hashing every file again.
type Loaded = Arc<Mutex<Option<Arc<Vec<Vec<u8>>>>>>;

/// rav1d's threads for one preview: smooth at 1080p, light on the rest.
const THREADS: i32 = 2;

/// A clip to play.
#[derive(Clone)]
pub enum Clip {
    /// Downloaded: used only when it is exactly the pinned file.
    Disk(PathBuf, &'static ModelFile),
    #[cfg(test)]
    Bytes(&'static [u8]),
}

struct Frame {
    image: Handle,
    /// How long it shows (0: the still, until the first clip frame).
    length: Duration,
    /// Which clip it is of.
    clip: usize,
    /// The whole clip's real length (0: the still, not known yet).
    total: Duration,
    /// How far into the clip this frame's end is (a seek begins part way in).
    pos: Duration,
    /// The clip's own picture size (0: the still).
    source: (u32, u32),
}

pub struct Player {
    names: Vec<&'static str>,
    shown: Option<Handle>,
    /// From the thread; `None` once it is done (a still that was all, or a
    /// clip that failed).
    frames: Option<Receiver<Frame>>,
    /// When the frame shown ends, from the start.
    until: Duration,
    /// Elapsed time within the current clip (reset when the clip changes).
    elapsed: Duration,
    /// The current clip's real length (from its file; 0 until it is known).
    total: Duration,
    /// The clips are on disk (else the stage offers "Play preview").
    on_disk: bool,
    files: Vec<Clip>,
    /// The clip being shown (an index of `names`).
    clip: usize,
    moving: bool,
    width: Width,
    /// How long each frame of the clip shows (0: not known yet).
    frame_len: Duration,
    /// The clip's own picture size, from its frames (`None`: only the still so far).
    source: Option<(u32, u32)>,
    /// Set when the player is dropped: its thread stops decoding.
    stop: Arc<AtomicBool>,
    loaded: Loaded,
    /// A seek's first frame has not come yet (the picture and times are the seek's).
    awaiting: bool,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Player {
    /// The still of `names`' first clip, then, with `play` and every clip on
    /// disk, the clips in a loop (`None`: no still for it).
    pub fn new(
        names: Vec<&'static str>,
        files: Vec<Clip>,
        play: bool,
        width: Width,
    ) -> Option<Self> {
        Self::new_at(names, files, play, width, 0)
    }

    /// The same, beginning at clip `start` (the loop goes on from there).
    pub fn new_at(
        names: Vec<&'static str>,
        files: Vec<Clip>,
        play: bool,
        width: Width,
        start: usize,
    ) -> Option<Self> {
        Self::spawn(names, files, play, width, start, None, Loaded::default())
    }

    /// `new_at`; with `seek` the first clip's first `seek` frames are decoded but not shown (no
    /// still comes first); `loaded`: clips already loaded by an earlier player.
    fn spawn(
        names: Vec<&'static str>,
        files: Vec<Clip>,
        play: bool,
        width: Width,
        start: usize,
        seek: Option<usize>,
        loaded: Loaded,
    ) -> Option<Self> {
        let start = start % names.len().max(1);
        let still = still(names.get(start)?)?;
        let on_disk = files.iter().all(Clip::present);
        let clips = (play && on_disk).then(|| files.clone());
        let (tx, rx) = mpsc::sync_channel(1);
        let w = width.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let l = loaded.clone();
        std::thread::Builder::new()
            .name("preview".into())
            .spawn(move || run(still, clips, &w, &tx, (start, seek), (&s, &l)))
            .ok()?;
        Some(Player {
            names,
            shown: None,
            frames: Some(rx),
            until: Duration::ZERO,
            elapsed: Duration::ZERO,
            total: Duration::ZERO,
            on_disk,
            files,
            clip: start,
            moving: play,
            width,
            frame_len: Duration::ZERO,
            source: None,
            stop,
            loaded,
            awaiting: false,
        })
    }

    /// How many clips, and which one shows.
    pub fn position(&self) -> (usize, usize) {
        (self.clip, self.names.len())
    }

    /// A player that begins at clip `to` (wrapping), its first frame due at
    /// `at` on the page's clock.
    pub fn jump(&self, to: usize, at: Duration) -> Option<Player> {
        let mut p = Self::spawn(
            self.names.clone(),
            self.files.clone(),
            self.moving,
            self.width.clone(),
            to % self.names.len().max(1),
            None,
            self.loaded.clone(),
        )?;
        p.until = at;
        Some(p)
    }

    /// A player of this clip from `per_mille` thousandths of its length (the bar's press), its
    /// first frame due at `at` on the page's clock; until it comes the frame and the times stay
    /// where the seek put them. `None`: nothing to seek (a still, or the length not known yet).
    pub fn seek(&self, per_mille: u16, at: Duration) -> Option<Player> {
        if !self.moving || !self.on_disk || self.frame_len.is_zero() || self.total.is_zero() {
            return None;
        }
        let frames = (self.total.as_secs_f64() / self.frame_len.as_secs_f64()).round() as usize;
        let skip = (usize::from(per_mille.min(1000)) * frames / 1000).min(frames.saturating_sub(1));
        let mut p = Self::spawn(
            self.names.clone(),
            self.files.clone(),
            true,
            self.width.clone(),
            self.clip,
            Some(skip),
            self.loaded.clone(),
        )?;
        p.awaiting = true;
        p.until = at;
        p.shown.clone_from(&self.shown);
        (p.total, p.frame_len, p.source) = (self.total, self.frame_len, self.source);
        p.elapsed = self.frame_len * skip as u32;
        Some(p)
    }

    /// The clip's own width over its height (`None` until a clip frame says).
    pub fn aspect(&self) -> Option<f32> {
        (self.source)
            .filter(|(w, h)| *w > 0 && *h > 0)
            .map(|(w, h)| w as f32 / h as f32)
    }

    /// A seek's first frame is still to come.
    pub fn awaiting(&self) -> bool {
        self.awaiting
    }

    /// Is this the list it was made from?
    pub fn plays(&self, names: &[&'static str]) -> bool {
        self.names == names
    }

    /// `at` since it began: the frames due by then, in turn (only the last
    /// kept); true while the thread is still at work.
    pub fn advance(&mut self, at: Duration) -> bool {
        while let Some(frames) = &self.frames {
            if self.shown.is_some() && at < self.until {
                break;
            }
            match frames.try_recv() {
                Ok(f) => self.show(f, Some(at)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.done(),
            }
        }
        self.playing()
    }

    /// `f` from now on; `at` (the clock): a clip frame that came late (a slow
    /// PC) goes on from then, rather than racing through the ones behind.
    fn show(&mut self, f: Frame, at: Option<Duration>) {
        if let Some(at) =
            at.filter(|at| f.length > Duration::ZERO && *at > self.until + 2 * f.length)
        {
            self.until = at;
        }
        if f.length > Duration::ZERO {
            // the frame knows how far in the clip it is (a loop and a seek both set it)
            (self.total, self.frame_len, self.elapsed) = (f.total, f.length, f.pos);
            self.source = Some(f.source);
            self.awaiting = false;
        }
        self.until += f.length;
        self.clip = f.clip;
        self.shown = Some(f.image);
    }

    fn done(&mut self) {
        self.frames = None;
        self.awaiting = false;
        self.on_disk = self.files.iter().all(Clip::present);
    }

    /// Waits for the thread's next frame (tests: the still, then each clip
    /// frame in order); false when it is done.
    #[cfg(test)]
    pub fn next_frame(&mut self) -> bool {
        let Some(f) = self.frames.as_ref().and_then(|r| r.recv().ok()) else {
            self.done();
            return false;
        };
        self.clip = f.clip;
        self.shown = Some(f.image);
        true
    }

    /// `advance`, waiting for each frame due by `at` (tests).
    #[cfg(test)]
    pub fn catch_up(&mut self, at: Duration) {
        while let Some(frames) = &self.frames {
            if self.shown.is_some() && at < self.until {
                break;
            }
            match frames.recv() {
                Ok(f) => self.show(f, None),
                Err(_) => self.done(),
            }
        }
    }

    pub fn playing(&self) -> bool {
        self.frames.is_some()
    }

    pub fn on_disk(&self) -> bool {
        self.on_disk
    }

    /// Seconds played in the current clip, rounded like the length so that the time and the
    /// bar (both from `elapsed`) agree.
    pub fn elapsed_secs(&self) -> u32 {
        self.elapsed.as_secs_f32().round() as u32
    }

    /// The current clip's real length in whole seconds (0: not known yet).
    pub fn total_secs(&self) -> u32 {
        self.total.as_secs_f32().round() as u32
    }

    /// How far into the clip it is, 0..1.
    pub fn share(&self) -> f32 {
        match self.total.is_zero() {
            true => 0.0,
            false => (self.elapsed.as_secs_f32() / self.total.as_secs_f32()).clamp(0.0, 1.0),
        }
    }

    /// The frame to show (`None`: the still isn't decoded yet).
    pub fn frame(&self) -> Option<&Handle> {
        self.shown.as_ref()
    }
}

/// Which test clips were loaded (by address), once per load.
#[cfg(test)]
static LOADED: Mutex<Vec<usize>> = Mutex::new(Vec::new());

impl Clip {
    fn present(&self) -> bool {
        match self {
            Clip::Disk(path, f) => online::ready(&[(path.clone(), *f)]),
            #[cfg(test)]
            Clip::Bytes(_) => true,
        }
    }

    fn load(&self) -> Option<Vec<u8>> {
        match self {
            Clip::Disk(path, f) => online::load(path, f),
            #[cfg(test)]
            Clip::Bytes(b) => {
                LOADED.lock().unwrap().push(b.as_ptr() as usize);
                Some(b.to_vec())
            }
        }
    }
}

/// The thread: the still, then the clips over and over until the player is
/// dropped (a send fails) or a clip doesn't decode.
fn run(
    still: &[u8],
    clips: Option<Vec<Clip>>,
    width: &Width,
    tx: &SyncSender<Frame>,
    (start, seek): (usize, Option<usize>),
    (stop, loaded): (&AtomicBool, &Loaded),
) -> Option<()> {
    // the page is laid out right after it opens: its first preview waits for
    // the stage's width (at most 100 ms, then full size; tests: never)
    let tries = if cfg!(test) { 0 } else { 20 };
    for _ in 0..tries {
        if width.load(Ordering::Relaxed) != 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    // a seek goes on from the frame the screen shows: no still
    if seek.is_none() {
        tx.send(Frame {
            image: still_at(still, target(width))?,
            length: Duration::ZERO,
            clip: start,
            total: Duration::ZERO,
            pos: Duration::ZERO,
            source: (0, 0),
        })
        .ok()?;
    }
    let clips = clips?;
    let held = loaded.lock().ok()?.clone();
    let clips = match held {
        Some(c) => c,
        None => {
            let mut all = Vec::new();
            for c in &clips {
                if stop.load(Ordering::Relaxed) {
                    return None;
                }
                all.push(c.load()?);
            }
            let all = Arc::new(all);
            *loaded.lock().ok()? = Some(all.clone());
            all
        }
    };
    let mut skip = seek.unwrap_or(0);
    for i in (0..clips.len()).cycle().skip(start) {
        play(&clips[i], i, width, tx, std::mem::take(&mut skip), stop)?;
    }
    None
}

/// One clip's frames to `tx`, each at the stage's width then.
fn play(
    clip: &[u8],
    index: usize,
    width: &Width,
    tx: &SyncSender<Frame>,
    skip: usize,
    stop: &AtomicBool,
) -> Option<()> {
    let ivf = av1::ivf(clip)?;
    let length = ivf.frame;
    let total = length * ivf.clone().count() as u32;
    let mut decoder = av1::Decoder::new(THREADS)?;
    for (n, packet) in ivf.enumerate() {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let mut out = None;
        decoder
            .decode(packet, |pic| {
                if n < skip {
                    return; // decoded (the next frames need it), not shown
                }
                let (sw, sh) = pic.size();
                let w = target(width).min(sw as u32).max(1) as usize;
                let h = ((w * sh + sw / 2) / sw).max(1);
                out = pic.rgba(w, h).map(|rgba| Frame {
                    image: Handle::from_rgba(w as u32, h as u32, rgba),
                    length,
                    clip: index,
                    total,
                    pos: length * (n as u32 + 1),
                    source: (sw as u32, sh as u32),
                });
            })
            .ok()?;
        if let Some(frame) = out {
            tx.send(frame).ok()?;
        }
    }
    Some(())
}

/// The px width to decode at.
fn target(width: &Width) -> u32 {
    match width.load(Ordering::Relaxed) {
        0 => u32::MAX,
        w => w,
    }
}

/// The still, at most `w` px wide (smaller: area-averaged, so it stays sharp).
fn still_at(bytes: &[u8], w: u32) -> Option<Handle> {
    use image::imageops::{self, FilterType};
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::WebP).ok()?;
    let mut img = img.into_rgba8();
    if w < img.width() {
        let (ih, iw) = (u64::from(img.height()), u64::from(img.width()));
        let h = ((ih * u64::from(w) + iw / 2) / iw).max(1) as u32;
        img = imageops::resize(&img, w, h, FilterType::Triangle);
    }
    Some(Handle::from_rgba(img.width(), img.height(), img.into_raw()))
}

/// `tests/fixtures/previews/tiny-a.ivf` (red, green, blue) and `tiny-b.ivf`
/// (white, black): 128x72, 100 ms a frame (`scripts/make-preview-fixture.py`).
#[cfg(test)]
pub const TINY_A: &[u8] = include_bytes!("../../../../tests/fixtures/previews/tiny-a.ivf");
#[cfg(test)]
pub const TINY_B: &[u8] = include_bytes!("../../../../tests/fixtures/previews/tiny-b.ivf");

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn colour(h: &Handle) -> [u8; 3] {
        match h {
            Handle::Rgba { pixels, .. } => [pixels[0], pixels[1], pixels[2]],
            other => panic!("{other:?}"),
        }
    }

    fn player(clips: &[&'static [u8]], play: bool, width: u32) -> Player {
        let clips = clips.iter().map(|b| Clip::Bytes(b)).collect();
        let width = Arc::new(AtomicU32::new(width));
        Player::new(vec!["circle-1"], clips, play, width).expect("circle-1 has a still")
    }

    /// The still first, then a's frames, b's, a's again: in turn, for ever.
    #[test]
    fn the_clips_play_in_turn_and_loop() {
        let mut p = player(&[TINY_A, TINY_B], true, 0);
        assert!(p.next_frame(), "the still");
        let mut seen = Vec::new();
        for _ in 0..12 {
            assert!(p.next_frame());
            let [r, g, b] = colour(p.frame().unwrap());
            seen.push(match (r > 128, g > 128, b > 128) {
                (true, false, false) => 'r',
                (false, true, false) => 'g',
                (false, false, true) => 'b',
                (true, true, true) => 'w',
                (false, false, false) => 'k',
                _ => '?',
            });
        }
        assert_eq!(seen.iter().collect::<String>(), "rgbwkrgbwkrg");
    }

    /// The clock shows each frame for its 100 ms; a late tick catches up.
    #[test]
    fn frames_follow_the_clock() {
        let ms = Duration::from_millis;
        let mut p = player(&[TINY_A], true, 64);
        // the thread is at most two frames ahead: wait for them to be there
        let wait = |p: &mut Player, at| {
            for _ in 0..10_000 {
                p.advance(at);
                if p.until > at {
                    return;
                }
                std::thread::sleep(ms(2));
            }
        };
        wait(&mut p, ms(0));
        let first = colour(p.frame().unwrap());
        assert_eq!(p.until, ms(100), "the still gives way to frame 1 at once");
        wait(&mut p, ms(99));
        assert_eq!(colour(p.frame().unwrap()), first);
        wait(&mut p, ms(100));
        assert_ne!(colour(p.frame().unwrap()), first, "frame 2 from 100 ms");
        assert!(p.playing(), "a clip loops: never done");
    }

    /// Decoded at the stage's width (16:9 kept), never above the clip's own.
    #[test]
    fn frames_are_decoded_at_the_stage_width() {
        let size = |h: &Handle| match h {
            Handle::Rgba { width, height, .. } => (*width, *height),
            other => panic!("{other:?}"),
        };
        let mut p = player(&[TINY_A], true, 64);
        assert!(p.next_frame());
        // the still (1640x922) at 64 px
        assert_eq!(size(p.frame().unwrap()), (64, 36));
        assert!(p.next_frame());
        assert_eq!(size(p.frame().unwrap()), (64, 36));
        let mut big = player(&[TINY_A], true, 4000);
        assert!(big.next_frame() && big.next_frame());
        assert_eq!(size(big.frame().unwrap()), (128, 72), "never upscaled");
    }

    /// The clip's real length (its frames x their time, from the file), and how far in it is;
    /// a loop starts the count again.
    #[test]
    fn the_real_length_and_progress_come_from_the_clip() {
        let ms = Duration::from_millis;
        let mut p = player(&[TINY_A], true, 0);
        assert_eq!(
            (p.total_secs(), p.share()),
            (0, 0.0),
            "not known before it plays"
        );
        p.catch_up(ms(0));
        assert_eq!(p.total, ms(300), "3 frames of 100 ms");
        assert!((p.share() - 1.0 / 3.0).abs() < 0.01, "{}", p.share());
        p.catch_up(ms(250));
        assert!((p.share() - 1.0).abs() < 0.01, "{}", p.share());
        p.catch_up(ms(300));
        assert!(
            (p.share() - 1.0 / 3.0).abs() < 0.01,
            "looped: {}",
            p.share()
        );
    }

    /// Without the clips on disk, or with reduced motion: the still, then done.
    #[test]
    fn a_still_is_all_without_the_clips_or_with_reduced_motion() {
        let mut p = player(&[TINY_A], false, 0);
        assert!(p.next_frame() && !p.next_frame());
        assert!(!p.playing() && p.frame().is_some());
        let missing = std::env::temp_dir().join("oc-no-such-preview.ivf");
        let clips = vec![Clip::Disk(missing, &online::CLIPS[0])];
        let mut p = Player::new(vec!["circle-1"], clips, true, Width::default()).unwrap();
        assert!(!p.on_disk(), "offer Play preview");
        assert!(p.next_frame() && !p.next_frame(), "the still only");
    }

    /// A clip that isn't AV1 ends the thread (the still stays).
    #[test]
    fn a_broken_clip_stops_at_the_still() {
        let mut p = player(&[b"DKIF nope"], true, 0);
        assert!(p.next_frame() && !p.next_frame());
        assert!(p.frame().is_some());
    }

    /// U-07 B5: the time and the bar read the same `elapsed`: 0.9 s into a 6 s clip the bar has
    /// moved (15%) and the time says 0:01, not 0:00.
    #[test]
    fn u07_the_time_and_the_bar_read_the_same_clock() {
        let mut p = player(&[TINY_A], true, 0);
        p.total = Duration::from_secs(6);
        p.elapsed = Duration::from_millis(900);
        assert!((p.share() - 0.15).abs() < 0.001);
        assert_eq!((p.elapsed_secs(), p.total_secs()), (1, 6));
    }

    /// U-07 B2: a seek goes on from that part of the clip (frames decoded, not shown, up to
    /// there), keeps the picture meanwhile, and sets the time at once.
    #[test]
    fn u07_a_seek_goes_on_from_that_part_of_the_clip() {
        let ms = Duration::from_millis;
        let mut p = player(&[TINY_A], true, 0);
        assert!(
            p.seek(500, ms(0)).is_none(),
            "nothing to seek before the clip's length is known"
        );
        p.catch_up(ms(0));
        let first = colour(p.frame().unwrap());
        let mut q = p.seek(500, ms(0)).expect("a playing clip seeks");
        assert_eq!(
            colour(q.frame().unwrap()),
            first,
            "the picture stays until the new frame"
        );
        assert_eq!(q.elapsed, ms(100), "the time is there at once");
        q.catch_up(ms(0));
        // red, green, blue: half way is the second frame
        assert!(colour(q.frame().unwrap())[1] > 128, "green");
        assert_eq!(q.elapsed, ms(200));
        let mut end = p.seek(1000, ms(0)).unwrap();
        end.catch_up(ms(0));
        assert!(
            colour(end.frame().unwrap())[2] > 128,
            "the last frame is blue"
        );
    }

    /// U-07 B3: the clip's aspect is its source's, whatever width the frames were decoded at.
    #[test]
    fn u07_the_aspect_is_the_clips_not_the_decoded_frames() {
        let mut p = player(&[TINY_A], true, 40);
        assert_eq!(p.aspect(), None, "the still says nothing of the clip");
        assert!(p.next_frame() && p.next_frame());
        p.catch_up(Duration::ZERO);
        assert_eq!(p.aspect(), Some(128.0 / 72.0));
    }

    /// U-07 fix 1: a seek's thread reuses the clips the first one loaded (and checked); it does
    /// not read them again.
    #[test]
    fn u07_a_seek_does_not_load_the_clips_again() {
        let mine: &'static [u8] = Box::leak(TINY_A.to_vec().into_boxed_slice());
        let loads = || {
            let at = mine.as_ptr() as usize;
            LOADED.lock().unwrap().iter().filter(|p| **p == at).count()
        };
        let mut p = player(&[mine], true, 0);
        p.catch_up(Duration::ZERO);
        assert_eq!(loads(), 1);
        for to in [100, 500, 900] {
            let mut q = p.seek(to, Duration::ZERO).unwrap();
            q.catch_up(Duration::ZERO);
        }
        assert_eq!(loads(), 1, "the seeks loaded the clip again");
    }

    /// U-07 fix 5: a seek to the very start shows no poster still on the way (its first frame is
    /// a clip frame, at the clip's size).
    #[test]
    fn u07_a_seek_to_the_start_flashes_no_still() {
        let mut p = player(&[TINY_A], true, 0);
        p.catch_up(Duration::ZERO);
        let mut q = p.seek(0, Duration::ZERO).unwrap();
        assert!(q.next_frame());
        let Handle::Rgba { width, .. } = q.frame().unwrap() else {
            panic!("rgba")
        };
        assert_eq!(*width, 128, "the still is 1640 px wide, the clip 128");
    }

    /// U-07 fix 3: the time is the frame's position in the clip: right after a seek and when
    /// the clip loops (adding frame lengths gave 0:00 past the end and wrong times after).
    #[test]
    fn u07_the_time_is_the_frames_position_after_a_seek_and_a_loop() {
        let ms = Duration::from_millis;
        let mut p = player(&[TINY_A], true, 0);
        p.catch_up(ms(0));
        let mut q = p.seek(1000, ms(0)).unwrap();
        assert!(q.awaiting());
        q.catch_up(ms(0));
        assert!(!q.awaiting());
        assert_eq!(q.elapsed, ms(300), "the last frame");
        q.catch_up(ms(100));
        assert_eq!(q.elapsed, ms(100), "the loop starts the count again");
    }

    /// U-07 fix 6: a source of no height has no aspect (it would be infinite).
    #[test]
    fn u07_a_source_without_height_has_no_aspect() {
        let mut p = player(&[TINY_A], true, 0);
        p.source = Some((128, 0));
        assert_eq!(p.aspect(), None);
    }
}
