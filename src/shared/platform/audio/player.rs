//! In-process audio file playback and real waveform extraction (U-04 item 3).
//!
//! One player, zero new dependencies:
//! - Linux: GStreamer (`platform::gst::Play` / `decode_mono_f32`) via `libgstreamer-1.0.so.0`.
//! - Windows: Media Foundation (`IMFSourceReader` -> `f32` PCM) + `cpal` WASAPI output stream.
//!
//! Nothing here blocks the caller's thread: `Player::open` hands the work to a worker thread
//! (COM, Media Foundation and the output stream live only there) and `poll_open` reports when
//! it is ready; `waveform` is a plain function the caller runs on a worker thread.
use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

/// B, G, R, an unused byte (Media Foundation's RGB32, a screen's BGRx) as opaque RGBA, in place:
/// the red and blue bytes trade places (so it turns RGBA back into B, G, R, x as well). The
/// unused byte is often 0: left as it is the picture would draw see-through. The one swap loop
/// every capture and encode path uses.
pub(crate) fn bgrx_to_rgba(pixels: &mut [u8]) {
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        px[3] = 255;
    }
}

/// The pitch of a contiguous sample whose buffer has no 2-D view (Media Foundation's H.264 decoder
/// hands out plain memory, and its media types carry no padded size: measured on Windows 10, the
/// current and native types both say 322x360 for a 336x368 surface, no aperture, stride 1288 or 0).
/// The decoder pads the picture to whole 16-px macroblocks, so a sample of exactly
/// `align16(h)` rows of `align16(w)` px has that pitch, whatever the width (deterministic, tested
/// over every size). Else a sample that is whole rows of the media type's `stride`. Else, for
/// other codecs, the best guess: the first pitch (that stride, or the width rounded to 16 / 32 /
/// 64 px) that cuts the sample into whole rows at most 64 above `h`, one of exactly `align16(h)`
/// rows first. Sign kept; `stride` when nothing fits.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn resolve_stride(stride: i32, len: usize, w: usize, h: usize) -> i32 {
    let sign = if stride < 0 { -1 } else { 1 };
    let macroblocks = w.next_multiple_of(16) * 4;
    if len == macroblocks * h.next_multiple_of(16) {
        return macroblocks as i32 * sign;
    }
    let bare = stride.unsigned_abs() as usize;
    if bare > 0 && len == bare * h {
        return stride;
    }
    let fits = |pitch: usize| {
        pitch >= w * 4 && len.is_multiple_of(pitch) && (h..=h + 64).contains(&(len / pitch))
    };
    let guesses: Vec<usize> = std::iter::once(bare)
        .chain([16, 32, 64].map(|a| w.next_multiple_of(a) * 4))
        .filter(|&p| p > 0 && fits(p))
        .collect();
    guesses
        .iter()
        .find(|&&p| len / p == h.next_multiple_of(16))
        .or(guesses.first())
        .map_or(stride, |&p| p as i32 * sign)
}

/// Where the rows of a `Lock2D` view lie, for `rgba_rows`: (offset of the first byte from the
/// pointer `Lock2D` gave, byte length). That pointer is the TOP row; a negative `pitch` (bottom-up
/// memory) puts the other rows BEFORE it. `None`: no pitch, or a size that overflows.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn span_2d(pitch: i32, h: usize) -> Option<(isize, usize)> {
    let row = pitch.unsigned_abs() as usize;
    let len = row.checked_mul(h).filter(|l| row > 0 && *l > 0)?;
    let back = isize::try_from(row.checked_mul(h - 1)?).ok()?;
    Some((if pitch < 0 { -back } else { 0 }, len))
}

/// One decoded RGB32 sample of `w` x `h` px as top-down RGBA: through the buffer's own 2-D view
/// when it has one (its real pitch), else from the contiguous bytes (`resolve_stride`).
#[cfg(windows)]
pub(crate) fn sample_rgba(
    samp: &windows::Win32::Media::MediaFoundation::IMFSample,
    w: usize,
    h: usize,
    stride: i32,
) -> Option<Vec<u8>> {
    sample_rows(samp, w, h, stride, true)
}

/// `sample_rgba` without the red / blue swap: top-down B, G, R, x rows (what an RGB32 encoder
/// takes, so a trim does not swap twice).
#[cfg(windows)]
pub(crate) fn sample_bgrx(
    samp: &windows::Win32::Media::MediaFoundation::IMFSample,
    w: usize,
    h: usize,
    stride: i32,
) -> Option<Vec<u8>> {
    sample_rows(samp, w, h, stride, false)
}

#[cfg(windows)]
fn sample_rows(
    samp: &windows::Win32::Media::MediaFoundation::IMFSample,
    w: usize,
    h: usize,
    stride: i32,
    swap: bool,
) -> Option<Vec<u8>> {
    use windows::Win32::Media::MediaFoundation::IMF2DBuffer;
    use windows::core::Interface;
    let buf = unsafe { samp.ConvertToContiguousBuffer() }.ok()?;
    if let Ok(b2) = buf.cast::<IMF2DBuffer>() {
        let (mut p, mut pitch) = (std::ptr::null_mut::<u8>(), 0i32);
        if unsafe { b2.Lock2D(&mut p, &mut pitch) }.is_ok() {
            let total = unsafe { b2.GetContiguousLength() }.unwrap_or(0) as usize;
            let rgba = span_2d(pitch, h)
                .filter(|(_, len)| !p.is_null() && *len <= total)
                .and_then(|(off, len)| {
                    // SAFETY: Lock2D holds `total` bytes around `p` until Unlock2D, and
                    // `off..off + len` lies inside them (checked against `total`).
                    let rows = unsafe { std::slice::from_raw_parts(p.offset(off), len) };
                    pixel_rows(rows, pitch, w, h, swap)
                });
            let _ = unsafe { b2.Unlock2D() };
            if rgba.is_some() {
                return rgba;
            }
        }
    }
    let (mut ptr, mut len) = (std::ptr::null_mut::<u8>(), 0u32);
    unsafe { buf.Lock(&mut ptr, None, Some(&mut len)) }.ok()?;
    let rgba = (!ptr.is_null())
        .then(|| {
            // SAFETY: the locked buffer holds `len` bytes until `Unlock`.
            pixel_rows(
                unsafe { std::slice::from_raw_parts(ptr, len as usize) },
                resolve_stride(stride, len as usize, w, h),
                w,
                h,
                swap,
            )
        })
        .flatten();
    let _ = unsafe { buf.Unlock() };
    rgba
}

/// One RGB32 sample as top-down RGBA rows of `w` x `h` px, opaque, cut from the reader's
/// `stride`-wide rows (a negative `stride` = a bottom-up picture, as the video processor gives
/// by default; 0 = tightly packed). `None`: the sample is too short.
#[cfg(test)]
pub(crate) fn rgba_rows(src: &[u8], stride: i32, w: usize, h: usize) -> Option<Vec<u8>> {
    pixel_rows(src, stride, w, h, true)
}

/// `rgba_rows`; `swap` false leaves the rows B, G, R, x.
#[cfg_attr(not(windows), allow(dead_code))]
fn pixel_rows(src: &[u8], stride: i32, w: usize, h: usize, swap: bool) -> Option<Vec<u8>> {
    if h == 0 {
        return None;
    }
    // no stride given: the rows fill the sample
    let row = match stride.unsigned_abs() as usize {
        0 => src.len() / h,
        n => n,
    };
    if row < w * 4 || row == 0 {
        return None;
    }
    // the rows the sample really holds (a padded surface holds more than `h`: bottom-up, the
    // picture's top row is the LAST one stored)
    let rows = src.len() / row;
    if rows < h {
        return None;
    }
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let at = if stride < 0 { rows - 1 - y } else { y };
        out.extend_from_slice(&src[at * row..at * row + w * 4]);
    }
    if swap {
        bgrx_to_rgba(&mut out);
    }
    Some(out)
}

/// Number of vertical bars shown in the audio result chip's waveform.
pub const WAVE_BARS: usize = 30;
/// Minimum normalized bar height so silence still shows a quiet baseline.
const FLOOR: f32 = 0.08;

/// Computes `bars` normalized waveform heights (`FLOOR..=1.0`) from a sequence of per-chunk RMS or
/// peak levels (e.g. captured live during recording). Empty or all-silent input returns a flat
/// baseline at `FLOOR`.
pub fn wave_bars(levels: &[f32], bars: usize) -> Vec<f32> {
    if bars == 0 {
        return Vec::new();
    }
    if levels.is_empty() {
        return vec![FLOOR; bars];
    }
    let mut buckets = Vec::with_capacity(bars);
    let len = levels.len();
    for i in 0..bars {
        let lo = i * len / bars;
        let hi = ((i + 1) * len / bars).max(lo + 1).min(len);
        let mut peak = 0.0f32;
        for &v in &levels[lo..hi] {
            if v.is_finite() {
                peak = peak.max(v.abs());
            }
        }
        buckets.push(peak);
    }
    let max = buckets.iter().copied().fold(0.0f32, f32::max);
    if max <= 1e-5 {
        return vec![FLOOR; bars];
    }
    buckets
        .into_iter()
        .map(|v| (FLOOR + (v / max).sqrt() * (1.0 - FLOOR)).clamp(FLOOR, 1.0))
        .collect()
}

/// Computes `bars` normalized waveform heights (`FLOOR..=1.0`) directly from `f32` PCM samples.
#[cfg(any(target_os = "linux", test))]
pub fn wave_bars_pcm(samples: &[f32], bars: usize) -> Vec<f32> {
    if bars == 0 {
        return Vec::new();
    }
    if samples.is_empty() {
        return vec![FLOOR; bars];
    }
    let len = samples.len();
    let rms: Vec<f32> = (0..bars)
        .map(|i| {
            let lo = i * len / bars;
            let hi = ((i + 1) * len / bars).max(lo + 1).min(len);
            super::rms_level(&samples[lo..hi])
        })
        .collect();
    wave_bars(&rms, bars)
}

/// Samples per level window of a streamed waveform (16 ms at the decoder's 8 kHz).
#[cfg(any(target_os = "linux", test))]
const LEVEL_WINDOW: u32 = 128;

/// A track this short (10 s at 8 kHz) is kept as samples and cut into bars exactly as
/// `wave_bars_pcm` does; a longer one is folded into windows (its length is not known while
/// it streams, and a window is too coarse a cut for a short clip).
#[cfg(any(target_os = "linux", test))]
const SHORT_TRACK: usize = 80_000;

/// The RMS of a track fed sample by sample: a short track as it is, a long one as one
/// (sum of squares, count) per window of `LEVEL_WINDOW` samples, 1 KB a second of track (the
/// decoded samples are 32 KB a second: 57 MB for 30 min) held for good.
#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
struct Levels {
    short: Vec<f32>,
    long: bool,
    done: Vec<(f64, u32)>,
    now: (f64, u32),
}

#[cfg(any(target_os = "linux", test))]
impl Levels {
    /// (a sample is clamped as `rms_level` does: NaN and infinities are 0, the rest within +-1)
    fn push(&mut self, v: f32) {
        let v = super::clamp_sample(v);
        if !self.long {
            self.short.push(v);
            if self.short.len() <= SHORT_TRACK {
                return;
            }
            self.long = true;
            for v in std::mem::take(&mut self.short) {
                self.window(v);
            }
            return;
        }
        self.window(v);
    }

    fn window(&mut self, v: f32) {
        self.now.0 += f64::from(v) * f64::from(v);
        self.now.1 += 1;
        if self.now.1 == LEVEL_WINDOW {
            self.done.push(std::mem::take(&mut self.now));
        }
    }

    /// `bars` heights: a short track as `wave_bars_pcm`; a long one each bar's RMS over its
    /// share of the windows (to a window's edge).
    fn bars(mut self, bars: usize) -> Vec<f32> {
        if !self.long {
            return wave_bars_pcm(&self.short, bars);
        }
        if self.now.1 > 0 {
            self.done.push(self.now);
        }
        let len = self.done.len();
        if bars == 0 || len == 0 {
            return vec![FLOOR; bars];
        }
        let rms: Vec<f32> = (0..bars)
            .map(|i| {
                let lo = i * len / bars;
                let hi = ((i + 1) * len / bars).max(lo + 1).min(len);
                let (sum, n) = self.done[lo..hi]
                    .iter()
                    .fold((0.0, 0u64), |a, w| (a.0 + w.0, a.1 + u64::from(w.1)));
                ((sum / n.max(1) as f64).sqrt() as f32).clamp(0.0, 1.0)
            })
            .collect();
        wave_bars(&rms, bars)
    }
}

/// Extracts a real `bars`-bar waveform from an audio file on disk (falling back to a flat quiet
/// baseline if the file cannot be decoded). It decodes the whole file (streamed, a level per
/// window, never the samples): call it on a worker
/// thread, never on the UI thread.
pub fn waveform(path: &Path, bars: usize) -> Vec<f32> {
    #[cfg(target_os = "linux")]
    {
        // each sample goes into a running level, never into a list of the whole track
        let mut levels = Levels::default();
        match crate::shared::platform::gst::Gst::get()
            .is_some_and(|gst| gst.decode_mono_f32_each(path, |v| levels.push(v)))
        {
            true => levels.bars(bars),
            false => vec![FLOOR; bars],
        }
    }
    #[cfg(windows)]
    {
        // one RMS level per decoded buffer, never the whole file's samples
        let mut levels = Vec::new();
        match win::decode(path, |_, _, pcm| levels.push(super::rms_level(pcm))) {
            Ok(()) => wave_bars(&levels, bars),
            Err(_) => vec![FLOOR; bars],
        }
    }
}

#[cfg(target_os = "linux")]
type Backend = crate::shared::platform::gst::Play;
#[cfg(windows)]
type Backend = win::WinPlay;

/// Where `Player::open` is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Open {
    /// The worker is still decoding / opening the output.
    Loading,
    /// Playing (or paused / finished), ready for the controls.
    Ready,
    /// It could not be opened (the reason is for the log).
    Failed(String),
}

/// An in-process audio player for the audio result chip.
pub struct Player {
    imp: Option<Backend>,
    opening: Option<Receiver<Result<Backend, String>>>,
}

impl Player {
    /// Starts opening `path` on a worker thread and returns at once; it begins playing when
    /// `poll_open` says `Ready`.
    pub fn open(path: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        let path = path.to_path_buf();
        if let Err(e) = std::thread::Builder::new()
            .name("audio-open".into())
            .spawn(move || open_worker(&path, &tx))
        {
            crate::log!("[opencircle] cannot start the audio thread: {e}");
        }
        Self::from_channel(rx)
    }

    fn from_channel(rx: Receiver<Result<Backend, String>>) -> Self {
        Self {
            imp: None,
            opening: Some(rx),
        }
    }

    /// A player still opening, for tests: send the outcome on the returned sender.
    #[cfg(test)]
    pub(crate) fn opening_for_test() -> (Self, mpsc::Sender<Result<Backend, String>>) {
        let (tx, rx) = mpsc::channel();
        (Self::from_channel(rx), tx)
    }

    /// Whether the worker has not finished opening yet.
    pub fn is_opening(&self) -> bool {
        self.opening.is_some()
    }

    /// Polls the worker; once `Ready` or `Failed` it keeps saying so.
    pub fn poll_open(&mut self) -> Open {
        let Some(rx) = &self.opening else {
            return match self.imp {
                Some(_) => Open::Ready,
                None => Open::Failed("not open".into()),
            };
        };
        let done = match rx.try_recv() {
            Ok(done) => done,
            Err(TryRecvError::Empty) => return Open::Loading,
            Err(TryRecvError::Disconnected) => Err("the audio thread stopped".into()),
        };
        self.opening = None;
        match done {
            Ok(imp) => {
                self.imp = Some(imp);
                Open::Ready
            }
            Err(e) => Open::Failed(e),
        }
    }

    pub fn pause(&mut self) {
        if let Some(imp) = &mut self.imp {
            imp.pause();
        }
    }

    pub fn resume(&mut self) {
        if let Some(imp) = &mut self.imp {
            imp.resume();
        }
    }

    pub fn restart(&mut self) {
        if let Some(imp) = &mut self.imp {
            imp.restart();
        }
    }

    pub fn seek(&mut self, to: Duration) {
        if let Some(imp) = &mut self.imp {
            imp.seek(to);
        }
    }

    pub fn is_playing(&self) -> bool {
        self.imp.as_ref().is_some_and(Backend::is_playing)
    }

    pub fn position(&self) -> Duration {
        self.imp.as_ref().map_or(Duration::ZERO, Backend::position)
    }

    /// Polls whether playback has reached the end of the file.
    pub fn poll_finished(&mut self) -> bool {
        self.imp.as_mut().is_some_and(Backend::poll_finished)
    }
}

#[cfg(target_os = "linux")]
fn open_worker(path: &Path, tx: &mpsc::Sender<Result<Backend, String>>) {
    let opened = crate::shared::platform::gst::Gst::get()
        .ok_or_else(|| "GStreamer is not available".to_string())
        .and_then(|gst| gst.play_file(path));
    let _ = tx.send(opened);
}

#[cfg(windows)]
fn open_worker(path: &Path, tx: &mpsc::Sender<Result<Backend, String>>) {
    win::run(path, tx);
}

/// What one output channel `i` of a `channels`-wide frame plays for the stereo pair `(l, r)`:
/// mono gets the mix, the first two their side, further channels silence.
#[cfg(any(windows, test))]
fn channel_sample(channels: usize, i: usize, l: f32, r: f32) -> f32 {
    match (channels, i) {
        (1, _) => (l + r) * 0.5,
        (_, 0) => l,
        (_, 1) => r,
        _ => 0.0,
    }
}

/// What the Windows video worker is asked to do.
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VideoCmd {
    Play,
    Pause,
    Seek(Duration),
    Stop,
}

/// `first` and the commands queued behind it, with only the newest `Seek` kept (a drag queues
/// many; each would decode to its target): the rest stay in order.
#[cfg(any(windows, test))]
fn coalesce_seeks(first: VideoCmd, queued: impl Iterator<Item = VideoCmd>) -> Vec<VideoCmd> {
    let all: Vec<VideoCmd> = std::iter::once(first).chain(queued).collect();
    let newest = all.iter().rposition(|c| matches!(c, VideoCmd::Seek(_)));
    (all.iter().copied().enumerate())
        .filter(|(i, c)| !matches!(c, VideoCmd::Seek(_)) || Some(*i) == newest)
        .map(|(_, c)| c)
        .collect()
}

/// The trim preview's widest picture (px): a longer recording is decoded already scaled to this.
pub const PREVIEW_W: u32 = 1440;

/// `w` x `h` scaled down to at most `max_w` wide, both sides even (video processors want that);
/// as it is when it fits.
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
fn fit_even(w: u32, h: u32, max_w: u32) -> (u32, u32) {
    if w <= max_w || w == 0 {
        return (w, h);
    }
    let nw = max_w & !1;
    let nh = ((u64::from(h) * u64::from(nw) / u64::from(w)) as u32 & !1).max(2);
    (nw, nh)
}

/// The first picture of a video file, at most `max_w` px wide, as RGBA: only the picture is
/// read (no sound is decoded, no output device opened). A worker thread.
pub fn first_frame(path: &Path, max_w: u32) -> Result<(u32, u32, Vec<u8>), String> {
    #[cfg(target_os = "linux")]
    {
        crate::shared::platform::gst::Gst::get()
            .ok_or_else(|| "GStreamer is not available".to_string())
            .and_then(|gst| gst.first_frame(path, max_w))
    }
    #[cfg(windows)]
    {
        win::first_frame(path, max_w)
    }
}

/// The sound queued for the speakers: interleaved stereo frames at the device rate. `epoch`
/// counts the seeks: what the decoder read before the latest one is refused (`push`).
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Default)]
struct Ring {
    q: std::collections::VecDeque<f32>,
    /// The decoder has queued the end of the file.
    eof: bool,
    epoch: u64,
}

#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
impl Ring {
    fn frames(&self) -> usize {
        self.q.len() / 2
    }

    /// Queues `pcm` when it was read for the current `epoch`.
    fn push(&mut self, epoch: u64, pcm: &[f32]) -> bool {
        if epoch != self.epoch {
            return false;
        }
        self.q.extend(pcm);
        true
    }

    fn pop(&mut self) -> Option<(f32, f32)> {
        let l = self.q.pop_front()?;
        Some((l, self.q.pop_front().unwrap_or(l)))
    }

    /// A seek: what is queued goes; the new epoch is what the decoder must read for.
    fn seek(&mut self) -> u64 {
        self.q.clear();
        self.eof = false;
        self.epoch += 1;
        self.epoch
    }

    /// Everything played and nothing more is coming.
    fn ended(&self) -> bool {
        self.eof && self.q.is_empty()
    }
}

/// Queues `item` last; when `cap` wait already the oldest go (the newest picture always lands).
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
fn keep_newest<T>(q: &mut std::collections::VecDeque<T>, cap: usize, item: T) {
    while q.len() >= cap {
        q.pop_front();
    }
    q.push_back(item);
}

#[cfg(windows)]
mod win {
    use std::collections::VecDeque;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::mpsc::{self, RecvTimeoutError, Sender};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    use windows::core::{HSTRING, Interface};

    use super::{Ring, VideoCmd, coalesce_seeks, fit_even};
    use crate::shared::platform::audio::resample::Resampler;

    /// COM for the worker thread that decodes (never the UI thread: OLE drag-out needs that one
    /// single-threaded).
    struct Com(bool);

    impl Com {
        fn init() -> Self {
            Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    /// Media Foundation up for this scope (declare it BEFORE the readers it serves: they drop first).
    struct MfDown;

    impl MfDown {
        fn start() -> Result<Self, String> {
            unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }
                .map_err(|e| format!("MFStartup: {e}"))?;
            Ok(Self)
        }
    }

    impl Drop for MfDown {
        fn drop(&mut self) {
            let _ = unsafe { MFShutdown() };
        }
    }

    /// An audio file read buffer by buffer as `f32` PCM (Media Foundation's `IMFSourceReader`).
    struct AudioReader {
        reader: IMFSourceReader,
        idx: u32,
        rate: u32,
        channels: u16,
        /// The file's length (zero when the reader does not say).
        length: Duration,
    }

    impl AudioReader {
        fn open(path: &Path) -> Result<Self, String> {
            let url = HSTRING::from(path.as_os_str());
            let reader: IMFSourceReader = unsafe { MFCreateSourceReaderFromURL(&url, None) }
                .map_err(|e| format!("MFCreateSourceReaderFromURL: {e}"))?;
            let idx = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
            unsafe { reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) }
                .map_err(|e| format!("deselect streams: {e}"))?;
            unsafe { reader.SetStreamSelection(idx, true) }
                .map_err(|e| format!("select audio stream: {e}"))?;
            let out_type: IMFMediaType =
                unsafe { MFCreateMediaType() }.map_err(|e| format!("MFCreateMediaType: {e}"))?;
            unsafe {
                out_type
                    .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                    .map_err(|e| format!("major type: {e}"))?;
                out_type
                    .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)
                    .map_err(|e| format!("subtype float: {e}"))?;
                reader
                    .SetCurrentMediaType(idx, None, &out_type)
                    .map_err(|e| format!("SetCurrentMediaType: {e}"))?;
            }
            let actual = unsafe { reader.GetCurrentMediaType(idx) }
                .map_err(|e| format!("GetCurrentMediaType: {e}"))?;
            let rate = unsafe { actual.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND) }
                .unwrap_or(48_000)
                .max(1);
            let channels =
                (unsafe { actual.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS) }.unwrap_or(2) as u16).max(1);
            let length = unsafe {
                reader.GetPresentationAttribute(
                    MF_SOURCE_READER_MEDIASOURCE.0 as u32,
                    &MF_PD_DURATION,
                )
            }
            .ok()
            .and_then(|v| u64::try_from(&v).ok())
            .map_or(Duration::ZERO, |hns| {
                Duration::from_nanos(hns.saturating_mul(100))
            });
            Ok(Self {
                reader,
                idx,
                rate,
                channels,
                length,
            })
        }

        /// The next buffer of interleaved PCM into `pcm` (replacing what it held); `false`: the
        /// stream has ended.
        fn read(&self, pcm: &mut Vec<f32>) -> Result<bool, String> {
            loop {
                let mut flags: u32 = 0;
                let mut sample: Option<IMFSample> = None;
                unsafe {
                    self.reader
                        .ReadSample(self.idx, 0, None, Some(&mut flags), None, Some(&mut sample))
                        .map_err(|e| format!("ReadSample: {e}"))?;
                }
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    return Ok(false);
                }
                let Some(sample) = sample else {
                    continue;
                };
                let buf = unsafe { sample.ConvertToContiguousBuffer() }
                    .map_err(|e| format!("ConvertToContiguousBuffer: {e}"))?;
                let mut ptr: *mut u8 = std::ptr::null_mut();
                let mut cur_len: u32 = 0;
                pcm.clear();
                unsafe {
                    buf.Lock(&mut ptr, None, Some(&mut cur_len))
                        .map_err(|e| format!("Lock: {e}"))?;
                    if !ptr.is_null() && cur_len >= 4 {
                        let bytes = std::slice::from_raw_parts(ptr, cur_len as usize);
                        pcm.extend(
                            bytes
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .map(|b| f32::from_le_bytes(*b)),
                        );
                    }
                    let _ = buf.Unlock();
                }
                return Ok(true);
            }
        }

        /// The next `read` starts at `to` (or just before it).
        fn seek(&self, to: Duration) {
            let hns = (to.as_nanos() / 100).min(i64::MAX as u128) as i64;
            let prop = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::from(hns);
            let _ = unsafe {
                self.reader
                    .SetCurrentPosition(&windows::core::GUID::zeroed(), &prop)
            };
        }
    }

    /// Decodes an audio file (`m4a`, `mp4`, `wav`, `mp3`, ...) with Windows Media Foundation,
    /// handing `chunk(rate, channels, interleaved f32 PCM)` each buffer as it comes: the file is
    /// never held whole here. Worker threads only (COM + Media Foundation).
    pub(super) fn decode(
        path: &Path,
        mut chunk: impl FnMut(u32, u16, &[f32]),
    ) -> Result<(), String> {
        let _com = Com::init();
        let _mf = MfDown::start()?;
        let reader = AudioReader::open(path)?;
        let mut pcm = Vec::new();
        while reader.read(&mut pcm)? {
            chunk(reader.rate, reader.channels, &pcm);
        }
        Ok(())
    }

    /// How much decoded sound waits ahead of the speakers (seconds): the player's whole memory
    /// for a file, however long it is.
    const AHEAD_SECS: u32 = 2;

    struct State {
        ring: Mutex<Ring>,
        /// The output device's sample rate and channel count.
        rate: u32,
        channels: usize,
        /// The file's length in device frames (0: unknown, a seek is not clamped).
        total: u64,
        /// Frames played (a seek sets it to its target).
        pos: AtomicU64,
        playing: AtomicBool,
        finished: AtomicBool,
    }

    impl State {
        fn ring(&self) -> std::sync::MutexGuard<'_, Ring> {
            self.ring.lock().unwrap_or_else(|e| e.into_inner())
        }
    }

    /// The handle the UI thread keeps. The output stream (not `Send`) and the decoder live on the
    /// worker thread, which ends (dropping the stream) when this is dropped.
    pub(crate) struct WinPlay {
        state: Arc<State>,
        /// Where to start reading again, and the ring's epoch that makes it current.
        seeks: Sender<(Duration, u64)>,
    }

    /// Reads, resamples to the device rate and queues the file's sound, a little ahead of play.
    struct Decoder {
        reader: AudioReader,
        resampler: Option<Resampler>,
        epoch: u64,
        done: bool,
        pcm: Vec<f32>,
        out: Vec<f32>,
    }

    impl Decoder {
        fn hungry(&self, st: &State) -> bool {
            !self.done && st.ring().frames() < (st.rate * AHEAD_SECS) as usize
        }

        /// One more buffer into the ring (or the end of the file).
        fn step(&mut self, st: &State) {
            self.out.clear();
            let more = self.reader.read(&mut self.pcm).unwrap_or_else(|e| {
                crate::log!("[opencircle] audio decode stopped: {e}");
                false
            });
            if more {
                let (rate, channels, dst) = (self.reader.rate, self.reader.channels, st.rate);
                self.resampler
                    .get_or_insert_with(|| Resampler::new(rate, channels, dst))
                    .push(self.pcm.iter().copied(), &mut self.out);
                st.ring().push(self.epoch, &self.out);
            } else {
                if let Some(r) = &mut self.resampler {
                    r.flush(&mut self.out);
                }
                let mut ring = st.ring();
                if ring.push(self.epoch, &self.out) {
                    ring.eof = true;
                }
                self.done = true;
            }
        }

        fn seek(&mut self, to: Duration, epoch: u64) {
            self.reader.seek(to);
            self.resampler = None;
            self.epoch = epoch;
            self.done = false;
        }
    }

    /// The worker: opens the file and the output, queues the first quarter second, hands the UI
    /// thread its handle, then keeps the sound coming (and seeks) until the handle is dropped.
    pub(super) fn run(path: &Path, tx: &Sender<Result<WinPlay, String>>) {
        let _com = Com::init();
        let _mf = match MfDown::start() {
            Ok(m) => m,
            Err(e) => {
                let _ = tx.send(Err(e));
                return;
            }
        };
        let (stream, state, mut dec) = match build(path) {
            Ok(b) => b,
            Err(e) => {
                let _ = tx.send(Err(e));
                return;
            }
        };
        while !dec.done && state.ring().frames() < (state.rate / 4) as usize {
            dec.step(&state);
        }
        let (seeks, seek_rx) = mpsc::channel::<(Duration, u64)>();
        state.playing.store(true, Ordering::SeqCst);
        let _ = tx.send(Ok(WinPlay {
            state: state.clone(),
            seeks,
        }));
        loop {
            let hungry = dec.hungry(&state);
            let wait = if hungry {
                Duration::ZERO
            } else {
                Duration::from_millis(15)
            };
            match seek_rx.recv_timeout(wait) {
                Ok(first) => {
                    let (to, epoch) = seek_rx.try_iter().last().unwrap_or(first);
                    dec.seek(to, epoch);
                }
                Err(RecvTimeoutError::Disconnected) => break, // the handle is gone
                Err(RecvTimeoutError::Timeout) if hungry => dec.step(&state),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        drop(stream);
    }

    fn build(path: &Path) -> Result<(cpal::Stream, Arc<State>, Decoder), String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "no audio output device".to_string())?;
        let cfg = device
            .default_output_config()
            .map_err(|e| format!("output config: {e}"))?;
        let dst_rate = cfg.sample_rate();
        let dst_ch = (cfg.channels() as usize).max(1);
        let reader = AudioReader::open(path)?;
        let state = Arc::new(State {
            ring: Mutex::new(Ring::default()),
            rate: dst_rate.max(1),
            channels: dst_ch,
            total: (reader.length.as_secs_f64() * f64::from(dst_rate.max(1))) as u64,
            pos: AtomicU64::new(0),
            // (silent while the first quarter second is queued: `run` starts it)
            playing: AtomicBool::new(false),
            finished: AtomicBool::new(false),
        });
        let st = state.clone();
        let err_fn = |e| {
            crate::log!("[opencircle] audio playback stream error: {e}");
        };
        let stream_cfg: cpal::StreamConfig = cfg.into();
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => device.build_output_stream(
                stream_cfg,
                move |data: &mut [f32], _| fill(&st, data, |s| s),
                err_fn,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_output_stream(
                stream_cfg,
                move |data: &mut [i16], _| {
                    fill(&st, data, |s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
                },
                err_fn,
                None,
            ),
            cpal::SampleFormat::U16 => device.build_output_stream(
                stream_cfg,
                move |data: &mut [u16], _| {
                    fill(&st, data, |s| {
                        ((s.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16
                    })
                },
                err_fn,
                None,
            ),
            other => return Err(format!("unsupported output format: {other:?}")),
        }
        .map_err(|e| format!("build_output_stream: {e}"))?;
        stream.play().map_err(|e| format!("stream.play: {e}"))?;
        let dec = Decoder {
            reader,
            resampler: None,
            epoch: 0,
            done: false,
            pcm: Vec::new(),
            out: Vec::new(),
        };
        Ok((stream, state, dec))
    }

    impl WinPlay {
        pub(crate) fn pause(&mut self) {
            self.state.playing.store(false, Ordering::SeqCst);
        }

        pub(crate) fn resume(&mut self) {
            if !self.state.finished.load(Ordering::SeqCst) {
                self.state.playing.store(true, Ordering::SeqCst);
            }
        }

        pub(crate) fn restart(&mut self) {
            self.seek(Duration::ZERO);
            self.state.playing.store(true, Ordering::SeqCst);
        }

        pub(crate) fn seek(&mut self, to: Duration) {
            let epoch = self.state.ring().seek();
            let mut frame = (to.as_secs_f64() * f64::from(self.state.rate)).round() as u64;
            if self.state.total > 0 {
                frame = frame.min(self.state.total);
            }
            let to = Duration::from_secs_f64(frame as f64 / f64::from(self.state.rate));
            self.state.pos.store(frame, Ordering::SeqCst);
            self.state.finished.store(false, Ordering::SeqCst);
            let _ = self.seeks.send((to, epoch));
        }

        pub(crate) fn is_playing(&self) -> bool {
            self.state.playing.load(Ordering::SeqCst) && !self.state.finished.load(Ordering::SeqCst)
        }

        pub(crate) fn position(&self) -> Duration {
            let frames = self.state.pos.load(Ordering::Relaxed);
            Duration::from_secs_f64(frames as f64 / f64::from(self.state.rate))
        }

        pub(crate) fn poll_finished(&mut self) -> bool {
            self.state.finished.load(Ordering::SeqCst)
        }
    }

    /// The output callback: the queued sound for each frame, silence (and no progress) while the
    /// decoder is behind or paused. Never waits for the decoder.
    fn fill<T: Copy>(st: &State, out: &mut [T], conv: impl Fn(f32) -> T) {
        let zero = conv(0.0);
        if !st.playing.load(Ordering::Relaxed) || st.finished.load(Ordering::Relaxed) {
            out.fill(zero);
            return;
        }
        let Ok(mut ring) = st.ring.try_lock() else {
            out.fill(zero);
            return;
        };
        let mut played = 0u64;
        for frame in out.chunks_mut(st.channels) {
            match ring.pop() {
                Some((l, r)) => {
                    for (i, slot) in frame.iter_mut().enumerate() {
                        *slot = conv(super::channel_sample(st.channels, i, l, r));
                    }
                    played += 1;
                }
                None => frame.fill(zero),
            }
        }
        st.pos.fetch_add(played, Ordering::Relaxed);
        if ring.ended() {
            st.playing.store(false, Ordering::SeqCst);
            st.finished.store(true, Ordering::SeqCst);
        }
    }

    // ---- video ----

    /// A picture sent to the UI: width, height, RGBA.
    type Picture = (u32, u32, Vec<u8>);

    /// The few pictures waiting for the UI (the newest last).
    type Slots = Arc<Mutex<VecDeque<Picture>>>;

    /// How many pictures wait for the UI at most.
    const SLOTS: usize = 3;

    /// What a video file is opened as: the reader (asked for RGB32 at `out` px) and what it gave.
    struct VideoReader {
        reader: IMFSourceReader,
        idx: u32,
        /// The file's own picture size.
        source: (u32, u32),
        /// The size of the pictures it hands out and their stride (bytes, negative = bottom-up).
        out: (u32, u32),
        stride: i32,
        /// Which path opened: "GPU decoder" / "software decoder", "scaled by the reader" / "full size".
        how: String,
    }

    /// The GPU's decoders for the reader: a Direct3D 11 device it can decode on (none: software).
    fn d3d_manager() -> Option<IMFDXGIDeviceManager> {
        use windows::Win32::Foundation::HMODULE;
        use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
            D3D11CreateDevice, ID3D11Device, ID3D11Multithread,
        };
        let mut device: Option<ID3D11Device> = None;
        // SAFETY: an out pointer to a local; no adapter (the driver type picks).
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
        }
        .ok()?;
        let device = device?;
        if let Ok(mt) = device.cast::<ID3D11Multithread>() {
            let _ = unsafe { mt.SetMultithreadProtected(true) };
        }
        let (mut token, mut manager) = (0u32, None);
        unsafe { MFCreateDXGIDeviceManager(&mut token, &mut manager) }.ok()?;
        let manager = manager?;
        unsafe { manager.ResetDevice(&device, token) }.ok()?;
        Some(manager)
    }

    impl VideoReader {
        /// Opens `path`'s first video stream as RGB32, scaled by the reader's own video processor
        /// to at most `max_w` px wide (a smaller picture is never made bigger). `hardware`: the
        /// GPU's decoder through a Direct3D 11 device when there is one.
        fn open(path: &Path, max_w: u32, hardware: bool) -> Result<Self, String> {
            let url = HSTRING::from(path.as_os_str());
            // RGB32 out of an H.264 / HEVC file needs the reader's own colour conversion: without
            // it SetCurrentMediaType fails and the worker used to end here silently, leaving the
            // trim player on its first picture while the sound played (U-06 item 5).
            // The plain ENABLE_VIDEO_PROCESSING does colour conversion and deinterlacing only;
            // resizing (and a Direct3D device) needs the ADVANCED video processing.
            let mut attrs = None;
            unsafe { MFCreateAttributes(&mut attrs, 4) }.map_err(|e| format!("attributes: {e}"))?;
            let attrs = attrs.ok_or("attributes")?;
            unsafe { attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1) }
                .map_err(|e| format!("advanced video processing: {e}"))?;
            let mut gpu = false;
            if hardware {
                match d3d_manager() {
                    Some(manager) => {
                        gpu = unsafe { attrs.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager) }
                            .is_ok();
                        let _ =
                            unsafe { attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1) };
                    }
                    None => crate::log!("[opencircle] video reader: no Direct3D 11 device"),
                }
            }
            let reader = unsafe { MFCreateSourceReaderFromURL(&url, Some(&attrs)) }
                .map_err(|e| format!("cannot open the file: {e}"))?;
            let idx = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            let _ =
                unsafe { reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) };
            unsafe { reader.SetStreamSelection(idx, true) }
                .map_err(|e| format!("no video stream: {e}"))?;
            let size_of = |t: &IMFMediaType| {
                let packed = unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE) }.unwrap_or(0);
                ((packed >> 32) as u32, (packed & 0xFFFF_FFFF) as u32)
            };
            let native = unsafe { reader.GetNativeMediaType(idx, 0) }
                .map_err(|e| format!("no picture size: {e}"))?;
            let source = size_of(&native);
            if source.0 == 0 || source.1 == 0 {
                return Err("no picture size".into());
            }
            let want = fit_even(source.0, source.1, max_w);
            let ask = |size: Option<(u32, u32)>| -> Result<(), String> {
                let vtype = unsafe { MFCreateMediaType() }.map_err(|e| e.to_string())?;
                unsafe {
                    let _ = vtype.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
                    let _ = vtype.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32);
                    if let Some((w, h)) = size {
                        let _ =
                            vtype.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(w) << 32) | u64::from(h));
                    }
                    reader
                        .SetCurrentMediaType(idx, None, &vtype)
                        .map_err(|e| e.to_string())
                }
            };
            // the reader's own scaler first; the full size when this file's reader will not scale
            let mut scaled = want != source;
            if want == source {
                ask(None).map_err(|e| format!("no RGB32 pictures from this file: {e}"))?;
            } else if let Err(e) = ask(Some(want)) {
                crate::log!(
                    "[opencircle] video reader: will not scale to {}x{}: {e}",
                    want.0,
                    want.1
                );
                scaled = false;
                ask(None).map_err(|e| format!("no RGB32 pictures from this file: {e}"))?;
            }
            let actual = unsafe { reader.GetCurrentMediaType(idx) }
                .map_err(|e| format!("no picture type: {e}"))?;
            let out = size_of(&actual);
            let stride = unsafe { actual.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.unwrap_or(0) as i32;
            if out.0 == 0 || out.1 == 0 {
                return Err("no picture size".into());
            }
            let how = format!(
                "{}, {}",
                if gpu {
                    "GPU decoder"
                } else {
                    "software decoder"
                },
                if scaled {
                    "scaled by the reader"
                } else {
                    "full size"
                }
            );
            crate::log!(
                "[opencircle] video reader: {}x{} decoded as {}x{} ({how})",
                source.0,
                source.1,
                out.0,
                out.1
            );
            Ok(Self {
                reader,
                idx,
                source,
                out,
                stride,
                how,
            })
        }

        /// The next picture at or after `min_hns` (100 ns units): its time and RGBA pixels;
        /// `None` at the end of the file (`ended` says so) or on an error.
        fn read(&self, min_hns: Option<i64>, ended: &mut bool) -> Option<(i64, Vec<u8>)> {
            let need = (self.out.0 as usize) * (self.out.1 as usize) * 4;
            loop {
                let mut flags: u32 = 0;
                let mut ts: i64 = 0;
                let mut samp: Option<IMFSample> = None;
                unsafe {
                    self.reader.ReadSample(
                        self.idx,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut samp),
                    )
                }
                .ok()?;
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    *ended = true;
                    return None;
                }
                let Some(samp) = samp else {
                    continue;
                };
                if let Some(target) = min_hns
                    && ts < target
                {
                    continue;
                }
                let rgba = super::sample_rgba(
                    &samp,
                    self.out.0 as usize,
                    self.out.1 as usize,
                    self.stride,
                )
                .unwrap_or_default();
                if rgba.len() == need {
                    return Some((ts, rgba));
                }
                // (a picture that does not convert: the caller reopens in software)
                return None;
            }
        }
    }

    /// The first picture of `path` at most `max_w` px wide, no sound touched: what the result
    /// widget's poster needs.
    pub(super) fn first_frame(path: &Path, max_w: u32) -> Result<Picture, String> {
        let _com = Com::init();
        let _mf = MfDown::start()?;
        // one picture does not pay for a GPU device: software, one open
        let v = VideoReader::open(path, max_w, false)?;
        let mut ended = false;
        let (_, rgba) = v.read(None, &mut ended).ok_or("no picture")?;
        Ok((v.out.0, v.out.1, rgba))
    }

    pub(crate) struct WinVideoPlay {
        audio: Option<WinPlay>,
        frames: Slots,
        cmd: Sender<VideoCmd>,
        playing: Arc<AtomicBool>,
        pos_ms: Arc<AtomicU64>,
        finished: Arc<AtomicBool>,
        /// The file's own picture size, packed (width << 32 | height); 0 until the worker has it.
        source: Arc<AtomicU64>,
    }

    pub(super) fn open_video(path: &Path) -> Result<WinVideoPlay, String> {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        // a few pictures at most: the player shows the newest, the oldest is dropped, never queued
        let frame_tx: Slots = Arc::new(Mutex::new(VecDeque::new()));
        let frame_rx = frame_tx.clone();
        let playing = Arc::new(AtomicBool::new(false));
        let pos_ms = Arc::new(AtomicU64::new(0));
        let finished = Arc::new(AtomicBool::new(false));
        let source = Arc::new(AtomicU64::new(0));

        let flags = (
            playing.clone(),
            pos_ms.clone(),
            finished.clone(),
            source.clone(),
        );
        let path_buf = path.to_path_buf();

        // Try opening accompanying audio (silent recordings just have None).
        let (atx, arx) = mpsc::channel();
        let apath = path.to_path_buf();
        let _ = std::thread::Builder::new()
            .name("trim-video-audio".into())
            .spawn(move || run(&apath, &atx));
        let mut audio = arx.recv().ok().and_then(Result::ok);
        if let Some(a) = &mut audio {
            a.pause();
        }

        std::thread::Builder::new()
            .name("trim-video-decode".into())
            .spawn(move || video_worker(&path_buf, cmd_rx, frame_tx, flags))
            .map_err(|e| format!("video worker: {e}"))?;

        Ok(WinVideoPlay {
            audio,
            frames: frame_rx,
            cmd: cmd_tx,
            playing,
            pos_ms,
            finished,
            source,
        })
    }

    /// Hands a picture to the UI; when `SLOTS` wait already the oldest goes. `false`: the UI is
    /// gone (its handle dropped).
    fn deliver(tx: &Slots, pic: Picture) -> bool {
        if Arc::strong_count(tx) < 2 {
            return false;
        }
        let mut q = tx.lock().unwrap_or_else(|e| e.into_inner());
        super::keep_newest(&mut q, SLOTS, pic);
        true
    }

    fn video_worker(
        path: &Path,
        cmd_rx: mpsc::Receiver<VideoCmd>,
        frame_tx: Slots,
        (playing, pos_ms, finished, source): (
            Arc<AtomicBool>,
            Arc<AtomicU64>,
            Arc<AtomicBool>,
            Arc<AtomicU64>,
        ),
    ) {
        let _com = Com::init();
        let Ok(_mf) = MfDown::start() else {
            return;
        };
        // the GPU's decoder first, the software one when it will not give a picture
        let mut first = None;
        let mut video = None;
        for hardware in [true, false] {
            match VideoReader::open(path, super::PREVIEW_W, hardware) {
                Ok(v) => {
                    let mut ended = false;
                    if let Some(f) = v.read(None, &mut ended) {
                        crate::log!(
                            "[opencircle] trim video: {}x{} decoded as {}x{} ({})",
                            v.source.0,
                            v.source.1,
                            v.out.0,
                            v.out.1,
                            v.how
                        );
                        first = Some(f);
                        video = Some(v);
                        break;
                    }
                    crate::log!(
                        "[opencircle] trim video: no picture from the reader ({})",
                        v.how
                    );
                }
                Err(e) => crate::log!("[opencircle] trim video: {e}"),
            }
        }
        let (Some(video), Some((ts, rgba))) = (video, first) else {
            return;
        };
        source.store(
            (u64::from(video.source.0) << 32) | u64::from(video.source.1),
            Ordering::SeqCst,
        );
        let (w, h) = video.out;
        let read_next = |min_hns: Option<i64>| -> Option<(i64, Vec<u8>)> {
            let mut ended = false;
            let got = video.read(min_hns, &mut ended);
            if ended {
                finished.store(true, Ordering::SeqCst);
                playing.store(false, Ordering::SeqCst);
            }
            got
        };

        // Emit first frame immediately
        pos_ms.store((ts.max(0) / 10_000) as u64, Ordering::SeqCst);
        if !deliver(&frame_tx, (w, h, rgba)) {
            return;
        }

        let mut is_play = false;
        let mut base_wall = std::time::Instant::now();
        let mut base_hns: i64 = 0;
        loop {
            let cmd = if is_play {
                match cmd_rx.try_recv() {
                    Ok(c) => Some(c),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => break,
                }
            } else {
                match cmd_rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => break,
                }
            };
            for c in cmd
                .into_iter()
                .flat_map(|c| coalesce_seeks(c, cmd_rx.try_iter()))
            {
                match c {
                    VideoCmd::Stop => return,
                    VideoCmd::Play => {
                        is_play = true;
                        finished.store(false, Ordering::SeqCst);
                        playing.store(true, Ordering::SeqCst);
                        base_wall = std::time::Instant::now();
                        base_hns = (pos_ms.load(Ordering::SeqCst) as i64) * 10_000;
                    }
                    VideoCmd::Pause => {
                        is_play = false;
                        playing.store(false, Ordering::SeqCst);
                    }
                    VideoCmd::Seek(to) => {
                        // straight to the target (the reader lands on the keyframe before it,
                        // the frames up to it are dropped): never a rewind to the start
                        let target_hns = (to.as_nanos() / 100) as i64;
                        let prop =
                            windows::Win32::System::Com::StructuredStorage::PROPVARIANT::from(
                                target_hns,
                            );
                        let _ = unsafe {
                            video
                                .reader
                                .SetCurrentPosition(&windows::core::GUID::zeroed(), &prop)
                        };
                        finished.store(false, Ordering::SeqCst);
                        if let Some((ts, rgba)) = read_next(Some(target_hns)) {
                            pos_ms.store((ts.max(0) / 10_000) as u64, Ordering::SeqCst);
                            base_wall = std::time::Instant::now();
                            base_hns = ts;
                            if !deliver(&frame_tx, (w, h, rgba)) {
                                return;
                            }
                        }
                    }
                }
            }
            if is_play {
                if let Some((ts, rgba)) = read_next(None) {
                    let target_elapsed =
                        Duration::from_nanos(((ts - base_hns).max(0) as u64) * 100);
                    let now_elapsed = base_wall.elapsed();
                    if target_elapsed > now_elapsed {
                        std::thread::sleep(
                            (target_elapsed - now_elapsed).min(Duration::from_millis(50)),
                        );
                    }
                    pos_ms.store((ts.max(0) / 10_000) as u64, Ordering::SeqCst);
                    if !deliver(&frame_tx, (w, h, rgba)) {
                        return;
                    }
                } else {
                    is_play = false;
                }
            }
        }
    }

    impl WinVideoPlay {
        pub(crate) fn play(&mut self) {
            self.finished.store(false, Ordering::SeqCst);
            self.playing.store(true, Ordering::SeqCst);
            if let Some(a) = &mut self.audio {
                a.resume();
            }
            let _ = self.cmd.send(VideoCmd::Play);
        }

        pub(crate) fn pause(&mut self) {
            self.playing.store(false, Ordering::SeqCst);
            if let Some(a) = &mut self.audio {
                a.pause();
            }
            let _ = self.cmd.send(VideoCmd::Pause);
        }

        pub(crate) fn seek(&mut self, to: Duration) {
            self.finished.store(false, Ordering::SeqCst);
            self.pos_ms.store(to.as_millis() as u64, Ordering::SeqCst);
            if let Some(a) = &mut self.audio {
                a.seek(to);
            }
            let _ = self.cmd.send(VideoCmd::Seek(to));
        }

        pub(crate) fn is_playing(&self) -> bool {
            self.playing.load(Ordering::SeqCst) && !self.finished.load(Ordering::SeqCst)
        }

        pub(crate) fn position(&self) -> Duration {
            Duration::from_millis(self.pos_ms.load(Ordering::SeqCst))
        }

        /// The file's own picture size (the pictures themselves come at most `PREVIEW_W` wide).
        pub(crate) fn source_size(&self) -> Option<(u32, u32)> {
            let v = self.source.load(Ordering::SeqCst);
            (v != 0).then_some(((v >> 32) as u32, (v & 0xFFFF_FFFF) as u32))
        }

        pub(crate) fn poll_frame(&mut self) -> Option<Picture> {
            self.frames
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .drain(..)
                .next_back()
        }

        pub(crate) fn poll_finished(&mut self) -> bool {
            self.finished.load(Ordering::SeqCst)
        }
    }

    impl Drop for WinVideoPlay {
        fn drop(&mut self) {
            let _ = self.cmd.send(VideoCmd::Stop);
        }
    }
}

/// Cross-platform in-process video player for the trim player (opens off the UI thread).
#[cfg(target_os = "linux")]
type VideoBackend = crate::shared::platform::gst::VideoPlay;
#[cfg(windows)]
type VideoBackend = win::WinVideoPlay;

/// A decoded picture: width, height, RGBA pixels.
#[cfg(test)]
type Frame = (u32, u32, Vec<u8>);

pub struct VideoPlayer {
    imp: Option<VideoBackend>,
    opening: Option<Receiver<Result<VideoBackend, String>>>,
    /// Tests: a player that plays these pictures, one per poll while playing.
    #[cfg(test)]
    script: Option<(std::collections::VecDeque<Frame>, bool)>,
}

impl VideoPlayer {
    pub fn open(path: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        let path = path.to_path_buf();
        if let Err(e) = std::thread::Builder::new()
            .name("video-open".into())
            .spawn(move || {
                #[cfg(target_os = "linux")]
                let res = crate::shared::platform::gst::Gst::get()
                    .ok_or_else(|| "GStreamer is not available".to_string())
                    .and_then(|gst| gst.open_video(&path));
                #[cfg(windows)]
                let res = win::WinVideoPlay::open(&path);
                let _ = tx.send(res);
            })
        {
            crate::log!("[opencircle] cannot start the video thread: {e}");
        }
        Self {
            imp: None,
            opening: Some(rx),
            #[cfg(test)]
            script: None,
        }
    }

    /// Tests: a player whose opening has failed with `why`.
    #[cfg(test)]
    pub fn failed_for_test(why: &str) -> Self {
        let (tx, rx) = mpsc::channel();
        tx.send(Err(why.to_string())).unwrap();
        Self {
            imp: None,
            opening: Some(rx),
            script: None,
        }
    }

    /// Tests: an open player of `frames` (the next one on each poll while it plays).
    #[cfg(test)]
    pub fn scripted(frames: Vec<Frame>) -> Self {
        Self {
            imp: None,
            opening: None,
            script: Some((frames.into(), false)),
        }
    }

    pub fn poll_open(&mut self) -> Open {
        #[cfg(test)]
        if self.script.is_some() {
            return Open::Ready;
        }
        let Some(rx) = &self.opening else {
            return match self.imp {
                Some(_) => Open::Ready,
                None => Open::Failed("not open".into()),
            };
        };
        let done = match rx.try_recv() {
            Ok(done) => done,
            Err(TryRecvError::Empty) => return Open::Loading,
            Err(TryRecvError::Disconnected) => Err("the video thread stopped".into()),
        };
        self.opening = None;
        match done {
            Ok(imp) => {
                self.imp = Some(imp);
                Open::Ready
            }
            Err(e) => Open::Failed(e),
        }
    }

    pub fn play(&mut self) {
        #[cfg(test)]
        if let Some((_, playing)) = &mut self.script {
            *playing = true;
        }
        if let Some(imp) = &mut self.imp {
            imp.play();
        }
    }

    pub fn pause(&mut self) {
        #[cfg(test)]
        if let Some((_, playing)) = &mut self.script {
            *playing = false;
        }
        if let Some(imp) = &mut self.imp {
            imp.pause();
        }
    }

    pub fn seek(&mut self, to: Duration) {
        if let Some(imp) = &mut self.imp {
            imp.seek(to);
        }
    }

    pub fn is_playing(&self) -> bool {
        #[cfg(test)]
        if let Some((_, playing)) = &self.script {
            return *playing;
        }
        self.imp.as_ref().is_some_and(VideoBackend::is_playing)
    }

    pub fn position(&self) -> Duration {
        self.imp
            .as_ref()
            .map_or(Duration::ZERO, VideoBackend::position)
    }

    /// The file's own picture size (`poll_frame`'s pictures come at most `PREVIEW_W` wide);
    /// none until the player knows it.
    pub fn source_size(&self) -> Option<(u32, u32)> {
        self.imp.as_ref().and_then(VideoBackend::source_size)
    }

    pub fn poll_frame(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        #[cfg(test)]
        if let Some((frames, playing)) = &mut self.script {
            return playing.then(|| frames.pop_front()).flatten();
        }
        self.imp.as_mut().and_then(|imp| imp.poll_frame())
    }

    pub fn poll_finished(&mut self) -> bool {
        self.imp.as_mut().is_some_and(VideoBackend::poll_finished)
    }
}

#[cfg(windows)]
impl win::WinVideoPlay {
    pub(super) fn open(path: &Path) -> Result<Self, String> {
        win::open_video(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v063 P3-7: the streamed waveform (a level per window, no sample list) gives the bars
    /// the whole-track RMS gives, and holds 1 KB a second where the samples are 32 KB a second.
    #[test]
    fn p3_7_the_streamed_waveform_matches_the_whole_track_and_stays_small() {
        // 5 minutes of 8 kHz: a tone swelling and fading, with a quiet gap
        let n = 8000 * 300;
        let pcm: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / n as f32;
                let env = if (0.4..0.5).contains(&t) {
                    0.01
                } else {
                    (t * 9.0).sin().abs()
                };
                env * (i as f32 * 0.3).sin()
            })
            .collect();
        let mut levels = Levels::default();
        pcm.iter().for_each(|&v| levels.push(v));
        assert!(levels.done.len() * std::mem::size_of::<(f64, u32)>() < 600_000);
        let streamed = levels.bars(WAVE_BARS);
        let whole = wave_bars_pcm(&pcm, WAVE_BARS);
        for (a, b) in streamed.iter().zip(&whole) {
            assert!((a - b).abs() < 0.01, "{streamed:?} vs {whole:?}");
        }
        assert_eq!(Levels::default().bars(4), vec![FLOOR; 4]);
    }

    /// v063 P3-7: NaN and values past 1 count as `rms_level` counts them, and a short clip is
    /// cut into bars exactly as the whole-track function cuts it.
    #[test]
    fn p3_7_the_streamed_waveform_clamps_like_rms_level_and_keeps_short_clips_exact() {
        let mut pcm: Vec<f32> = (0..8000 * 12)
            .map(|i| (i as f32 * 0.2).sin() * 0.4)
            .collect();
        pcm[100] = f32::NAN;
        pcm[5000] = f32::INFINITY;
        pcm[9000..9100].fill(7.5); // far past full scale
        pcm[20000..20100].fill(-40.0);
        for track in [pcm.clone(), pcm[..37].to_vec(), pcm[..24_000].to_vec()] {
            let mut levels = Levels::default();
            track.iter().for_each(|&v| levels.push(v));
            let streamed = levels.bars(WAVE_BARS);
            let whole = wave_bars_pcm(&track, WAVE_BARS);
            assert_eq!(streamed.len(), whole.len());
            for (a, b) in streamed.iter().zip(&whole) {
                assert!(a.is_finite() && (FLOOR..=1.0).contains(a), "{streamed:?}");
                // (a short clip is exact; a long one only to the window's edge)
                let tol = if track.len() <= SHORT_TRACK {
                    1e-6
                } else {
                    0.05
                };
                assert!(
                    (a - b).abs() <= tol,
                    "{} samples: {streamed:?} vs {whole:?}",
                    track.len()
                );
            }
        }
    }

    /// P2 item 1: a full picture queue drops the oldest picture, never the newest.
    #[test]
    fn p2_1_a_full_picture_queue_drops_the_oldest() {
        let mut q = std::collections::VecDeque::new();
        for n in 0..5 {
            keep_newest(&mut q, 3, n);
        }
        assert_eq!(q.into_iter().collect::<Vec<_>>(), [2, 3, 4]);
    }

    /// P2 item 1: the audio player queues a couple of seconds at most; a seek drops what was queued
    /// and refuses what the decoder read before it; the end is only when it is all played.
    #[test]
    fn p2_1_the_ring_refuses_stale_sound_after_a_seek_and_ends_when_drained() {
        let mut ring = Ring::default();
        assert!(ring.push(0, &[0.1, 0.2, 0.3, 0.4]));
        assert_eq!(ring.frames(), 2);
        assert_eq!(ring.pop(), Some((0.1, 0.2)));
        let epoch = ring.seek();
        assert_eq!(ring.frames(), 0, "the queue went with the seek");
        assert!(
            !ring.push(epoch - 1, &[9.0, 9.0]),
            "read before the seek: refused"
        );
        assert!(ring.push(epoch, &[0.5, 0.6]));
        ring.eof = true;
        assert!(!ring.ended(), "one frame still to play");
        assert_eq!(ring.pop(), Some((0.5, 0.6)));
        assert!(ring.ended());
        ring.seek();
        assert!(!ring.ended(), "a seek leaves the end behind");
    }

    /// P2: a wide picture is asked for at the preview width, both sides even, aspect kept; a small one as it is.
    #[test]
    fn p2_2_pictures_are_asked_for_at_the_preview_size() {
        assert_eq!(fit_even(2880, 1800, PREVIEW_W), (1440, 900));
        assert_eq!(fit_even(1920, 1080, PREVIEW_W), (1440, 810));
        assert_eq!(fit_even(1000, 700, PREVIEW_W), (1000, 700));
        let (w, h) = fit_even(3001, 1999, PREVIEW_W);
        assert!(w % 2 == 0 && h % 2 == 0 && w <= PREVIEW_W);
        assert!((h as f64 / w as f64 - 1999.0 / 3001.0).abs() < 0.005);
    }

    #[test]
    fn a_padded_sample_gets_a_pitch_that_cuts_it_into_whole_rows() {
        let sz = 608 * 352 * 4;
        // 600x348 in 608x352: the media type says 2400, the sample is 2432-wide rows
        assert_eq!(resolve_stride(2400, sz, 600, 348), 2432);
        assert_eq!(resolve_stride(-2400, sz, 600, 348), -2432);
        assert_eq!(resolve_stride(0, sz, 600, 348), 2432);
        assert_eq!(resolve_stride(2400, sz, 600, 352), 2432);
        // measured on the VM: 322x360 in 336x368 (the bare stride cuts it into 384 rows too)
        assert_eq!(resolve_stride(1288, 336 * 368 * 4, 322, 360), 1344);
        // exact rows of the media type's stride, or nothing that fits: untouched
        assert_eq!(resolve_stride(2400, 2400 * 348, 600, 348), 2400);
        assert_eq!(resolve_stride(2400, 1000, 600, 348), 2400);
        assert_eq!(resolve_stride(0, 1000, 600, 348), 0);
        // another codec's 32-px width, 16-px height padding: the guess still finds it
        assert_eq!(resolve_stride(2360, 608 * 352 * 4, 590, 348), 2432);
    }

    /// Every even size a recording can have, in the decoder's 16 x 16 macroblock surface: the
    /// pitch is always the surface's, never a bare stride that happens to divide the sample.
    #[test]
    fn a_macroblock_surface_always_gets_its_own_pitch() {
        for w in (16..=1920usize).step_by(2) {
            for h in (16..=1080usize).step_by(2) {
                let pitch = w.next_multiple_of(16) * 4;
                let len = pitch * h.next_multiple_of(16);
                assert_eq!(
                    resolve_stride(w as i32 * 4, len, w, h),
                    pitch as i32,
                    "{w}x{h}"
                );
                assert_eq!(resolve_stride(-(w as i32) * 4, len, w, h), -(pitch as i32));
            }
        }
    }

    #[test]
    fn the_2d_span_covers_the_rows_either_way_up() {
        assert_eq!(span_2d(2432, 348), Some((0, 2432 * 348)));
        // bottom-up: the pointer is the top row, the others lie before it
        assert_eq!(span_2d(-2432, 348), Some((-2432 * 347, 2432 * 348)));
        assert_eq!(span_2d(0, 348), None);
        assert_eq!(span_2d(8, 0), None);
        assert_eq!(span_2d(i32::MAX, usize::MAX), None);
    }

    /// U-06 item 5: a decoded RGB32 frame becomes an opaque RGBA picture (a 0 in the unused byte
    /// drew the video see-through).
    #[test]
    fn u06_5_decoded_frames_are_opaque_rgba() {
        let mut px = [10u8, 20, 30, 0, 1, 2, 3, 0];
        bgrx_to_rgba(&mut px);
        assert_eq!(px, [30, 20, 10, 255, 3, 2, 1, 255]);
    }

    /// U-06 (trim): rows come out top-down whatever the sample's order, and padded rows are cut.
    #[test]
    fn u06_rgb32_rows_come_out_top_down_opaque() {
        // two 1-px rows, 8-byte stride: row 0 blue, row 1 red (B, G, R, x)
        let src = [255, 0, 0, 0, 9, 9, 9, 9, 0, 0, 255, 0, 9, 9, 9, 9];
        let down = rgba_rows(&src, 8, 1, 2).unwrap();
        assert_eq!(down, [0, 0, 255, 255, 255, 0, 0, 255]);
        let up = rgba_rows(&src, -8, 1, 2).unwrap();
        assert_eq!(up, [255, 0, 0, 255, 0, 0, 255, 255], "bottom-up is flipped");
        assert!(
            rgba_rows(&src, 8, 1, 3).is_none(),
            "a short sample is refused"
        );
    }

    /// U05B-5: a drag's queued seeks become the newest one; the other commands keep their order.
    #[test]
    fn u05b_5_queued_seeks_keep_only_the_newest() {
        use VideoCmd::*;
        let ms = Duration::from_millis;
        let queued = [Seek(ms(20)), Pause, Seek(ms(30)), Play].into_iter();
        assert_eq!(
            coalesce_seeks(Seek(ms(10)), queued),
            [Pause, Seek(ms(30)), Play]
        );
        assert_eq!(coalesce_seeks(Play, std::iter::empty()), [Play]);
    }

    #[test]
    fn u04_3_wave_bars_reflect_real_audio_levels_not_fake_pattern() {
        let silent = wave_bars_pcm(&vec![0.0; 1024], WAVE_BARS);
        assert_eq!(silent.len(), WAVE_BARS);
        assert!(
            silent.iter().all(|&v| (v - FLOOR).abs() < 1e-4),
            "silence must produce flat low bars: {silent:?}"
        );

        // First half quiet, second half loud: second half bars must be clearly taller.
        let mut pcm = vec![0.02f32; 3000];
        pcm.extend(vec![0.8f32; 3000]);
        let bars = wave_bars_pcm(&pcm, WAVE_BARS);
        assert_eq!(bars.len(), WAVE_BARS);
        let first_half: f32 = bars[..15].iter().sum::<f32>() / 15.0;
        let second_half: f32 = bars[15..].iter().sum::<f32>() / 15.0;
        assert!(
            second_half > first_half * 2.0,
            "loud half ({second_half}) must exceed quiet half ({first_half})"
        );
        assert!(bars.iter().all(|&v| (FLOOR..=1.0).contains(&v)));
    }

    /// U04B-1: `Player::open` returns at once whatever the file, and the outcome comes through
    /// `poll_open` (a missing file is `Failed`, never a block or a panic on the caller's thread).
    #[test]
    fn u04b_1_open_never_blocks_and_reports_failure_through_poll() {
        let t0 = std::time::Instant::now();
        let mut p = Player::open(Path::new("/nonexistent/u04b-1.m4a"));
        assert!(t0.elapsed() < Duration::from_millis(500), "open blocked");
        assert!(p.is_opening() || matches!(p.poll_open(), Open::Failed(_)));
        let end = std::time::Instant::now() + Duration::from_secs(10);
        let out = loop {
            match p.poll_open() {
                Open::Loading if std::time::Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                other => break other,
            }
        };
        assert!(matches!(out, Open::Failed(_)), "{out:?}");
        assert!(!p.is_opening() && !p.is_playing());
    }

    #[test]
    fn u04b_1_loading_player_has_no_position_and_a_dropped_worker_fails() {
        let (mut p, tx) = Player::opening_for_test();
        assert_eq!(p.poll_open(), Open::Loading);
        assert!(!p.is_playing() && p.position() == Duration::ZERO && !p.poll_finished());
        p.pause();
        p.resume();
        p.restart();
        drop(tx);
        assert!(matches!(p.poll_open(), Open::Failed(_)));
    }

    /// U04B-3: the stereo pair reaches a mono, stereo or wider output without a copy of the
    /// file (one `Resampler` pass already made the pair).
    #[test]
    fn u04b_3_channel_sample_maps_stereo_to_any_output_width() {
        assert_eq!(channel_sample(1, 0, 0.2, 0.6), 0.4);
        assert_eq!(
            (
                channel_sample(2, 0, 0.2, 0.6),
                channel_sample(2, 1, 0.2, 0.6)
            ),
            (0.2, 0.6)
        );
        assert_eq!(channel_sample(6, 2, 0.2, 0.6), 0.0);
    }

    /// U04B-7: the one RMS helper: the chunk the waveform and the session both measure.
    #[test]
    fn u04b_7_wave_bars_pcm_uses_the_shared_rms() {
        let pcm = vec![0.5f32; 600];
        let bars = wave_bars_pcm(&pcm, 3);
        assert_eq!(
            bars,
            wave_bars(&[super::super::rms_level(&pcm[..200]); 3], 3)
        );
    }
}

/// Timings on real clips (`OC_P2_CLIP=<video file>`), run by hand on each OS:
/// `opencircle p2_perf -- --ignored --nocapture` (a release test binary).
#[cfg(test)]
mod p2_perf {
    use super::*;
    use std::time::Instant;

    /// This process's peak memory in MB (Linux: VmHWM; Windows: PeakWorkingSet64 by PowerShell).
    fn peak_mb() -> u64 {
        #[cfg(target_os = "linux")]
        {
            std::fs::read_to_string("/proc/self/status")
                .ok()
                .and_then(|s| {
                    s.lines()
                        .find(|l| l.starts_with("VmHWM"))
                        .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
                })
                .map_or(0, |kb| kb / 1024)
        }
        #[cfg(windows)]
        {
            let out = std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-Command",
                    &format!("(Get-Process -Id {}).PeakWorkingSet64", std::process::id()),
                ])
                .output();
            out.ok()
                .and_then(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .trim()
                        .parse::<u64>()
                        .ok()
                })
                .map_or(0, |b| b / (1024 * 1024))
        }
    }

    fn clip() -> std::path::PathBuf {
        std::env::var_os("OC_P2_CLIP")
            .expect("OC_P2_CLIP names a video file")
            .into()
    }

    #[test]
    #[ignore = "timing run"]
    fn p2_perf_poster_first_frame() {
        let path = clip();
        for _ in 0..3 {
            let t = Instant::now();
            let (w, h, px) = first_frame(&path, 960).unwrap();
            println!(
                "PERF first_frame {w}x{h}: {:?} ({} B)",
                t.elapsed(),
                px.len()
            );
        }
        println!("PERF peak after first_frame: {} MB", peak_mb());
    }

    #[test]
    #[ignore = "timing run"]
    fn p2_perf_trim_player_open() {
        let path = clip();
        let t = Instant::now();
        let mut p = VideoPlayer::open(&path);
        let mut opened = None;
        let until = Instant::now() + Duration::from_secs(120);
        let picture = loop {
            match p.poll_open() {
                Open::Ready => {
                    opened.get_or_insert(t.elapsed());
                    if let Some(f) = p.poll_frame() {
                        break f;
                    }
                }
                Open::Failed(e) => panic!("{e}"),
                Open::Loading => {}
            }
            assert!(Instant::now() < until, "no picture in 120 s");
            std::thread::sleep(Duration::from_millis(2));
        };
        println!(
            "PERF VideoPlayer ready {:?}, first picture {:?} ({}x{}, source {:?})",
            opened.unwrap_or_default(),
            t.elapsed(),
            picture.0,
            picture.1,
            p.source_size()
        );
        println!("PERF peak after open: {} MB", peak_mb());
        // 5 s of playback: pictures per second the UI gets, and the memory it costs
        p.play();
        let (start, mut got, mut bytes) = (Instant::now(), 0u32, 0usize);
        while start.elapsed() < Duration::from_secs(5) {
            if let Some(f) = p.poll_frame() {
                got += 1;
                bytes += f.2.len();
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        println!(
            "PERF playing 5 s: {got} pictures seen, {} MB of pixels",
            bytes / (1024 * 1024)
        );
        println!("PERF peak after playing: {} MB", peak_mb());
    }

    #[test]
    #[ignore = "timing run"]
    fn p2_perf_audio_player_open() {
        let path = clip();
        let t = Instant::now();
        let mut p = Player::open(&path);
        let until = Instant::now() + Duration::from_secs(120);
        loop {
            match p.poll_open() {
                Open::Ready => break,
                Open::Failed(e) => panic!("{e}"),
                Open::Loading => {}
            }
            assert!(Instant::now() < until, "not open in 120 s");
            std::thread::sleep(Duration::from_millis(2));
        }
        println!("PERF audio Player ready: {:?}", t.elapsed());
        println!("PERF peak after audio open: {} MB", peak_mb());
        std::thread::sleep(Duration::from_secs(2));
        println!("PERF audio position after 2 s: {:?}", p.position());
        p.seek(Duration::from_secs(900));
        std::thread::sleep(Duration::from_secs(2));
        println!(
            "PERF audio position after seek to 900 s + 2 s: {:?}",
            p.position()
        );
        println!("PERF peak after audio play: {} MB", peak_mb());
    }
}
