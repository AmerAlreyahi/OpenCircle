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

/// Media Foundation's RGB32 pixels (B, G, R, an unused byte) as opaque RGBA, in place. The unused
/// byte is often 0: left as it is the picture would draw see-through.
#[cfg_attr(not(windows), allow(dead_code))]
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

/// Extracts a real `bars`-bar waveform from an audio file on disk (falling back to a flat quiet
/// baseline if the file cannot be decoded). It decodes the whole file: call it on a worker
/// thread, never on the UI thread.
pub fn waveform(path: &Path, bars: usize) -> Vec<f32> {
    #[cfg(target_os = "linux")]
    {
        if let Some(gst) = crate::shared::platform::gst::Gst::get()
            && let Some(samples) = gst.decode_mono_f32(path)
        {
            return wave_bars_pcm(&samples, bars);
        }
        vec![FLOOR; bars]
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

#[cfg(windows)]
mod win {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::time::Duration;

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    use windows::core::HSTRING;

    use super::{VideoCmd, coalesce_seeks};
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

    /// Decodes an audio file (`m4a`, `mp4`, `wav`, `mp3`, ...) with Windows Media Foundation
    /// (`IMFSourceReader`), handing `chunk(rate, channels, interleaved f32 PCM)` each buffer as it
    /// comes: the file is never held whole here. Worker threads only (COM + Media Foundation).
    pub(super) fn decode(
        path: &Path,
        mut chunk: impl FnMut(u32, u16, &[f32]),
    ) -> Result<(), String> {
        let _com = Com::init();
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }
            .map_err(|e| format!("MFStartup: {e}"))?;
        let res = decode_inner(path, &mut chunk);
        let _ = unsafe { MFShutdown() };
        res
    }

    fn decode_inner(path: &Path, chunk: &mut impl FnMut(u32, u16, &[f32])) -> Result<(), String> {
        let url = HSTRING::from(path.as_os_str());
        let reader: IMFSourceReader = unsafe { MFCreateSourceReaderFromURL(&url, None) }
            .map_err(|e| format!("MFCreateSourceReaderFromURL: {e}"))?;
        let stream_idx = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        unsafe { reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) }
            .map_err(|e| format!("deselect streams: {e}"))?;
        unsafe { reader.SetStreamSelection(stream_idx, true) }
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
                .SetCurrentMediaType(stream_idx, None, &out_type)
                .map_err(|e| format!("SetCurrentMediaType: {e}"))?;
        }
        let actual = unsafe { reader.GetCurrentMediaType(stream_idx) }
            .map_err(|e| format!("GetCurrentMediaType: {e}"))?;
        let rate = unsafe { actual.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND) }
            .unwrap_or(48_000)
            .max(1);
        let channels =
            (unsafe { actual.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS) }.unwrap_or(2) as u16).max(1);

        let mut pcm: Vec<f32> = Vec::new();
        loop {
            let mut flags: u32 = 0;
            let mut sample: Option<IMFSample> = None;
            unsafe {
                reader
                    .ReadSample(
                        stream_idx,
                        0,
                        None,
                        Some(&mut flags),
                        None,
                        Some(&mut sample),
                    )
                    .map_err(|e| format!("ReadSample: {e}"))?;
            }
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                break;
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
            chunk(rate, channels, &pcm);
        }
        Ok(())
    }

    struct State {
        /// Interleaved stereo `f32` PCM at the output device's sample rate (decoded and resampled
        /// buffer by buffer: the one copy of the file).
        samples: Vec<f32>,
        rate: u32,
        /// The output device's channel count.
        channels: usize,
        /// Frames played.
        cursor: AtomicUsize,
        playing: AtomicBool,
        finished: AtomicBool,
    }

    /// The handle the UI thread keeps. The output stream (not `Send`) lives on the worker
    /// thread, which ends (dropping the stream) when this is dropped.
    pub(crate) struct WinPlay {
        state: Arc<State>,
        _stop: Sender<()>,
    }

    /// Decodes `path` to stereo at the device rate (streaming through `Resampler`).
    // ponytail: the whole file as one stereo f32 Vec at the device rate (~1.4 GB per hour);
    // stream it into a ring buffer if long audio recordings become common.
    fn decode_stereo(path: &Path, dst_rate: u32) -> Result<Vec<f32>, String> {
        let mut out = Vec::new();
        let mut resampler: Option<Resampler> = None;
        decode(path, |rate, channels, pcm| {
            resampler
                .get_or_insert_with(|| Resampler::new(rate, channels, dst_rate))
                .push(pcm.iter().copied(), &mut out);
        })?;
        if let Some(r) = &mut resampler {
            r.flush(&mut out);
        }
        Ok(out)
    }

    /// The worker: decodes, opens the output, hands the UI thread its handle, then keeps the
    /// stream alive until the handle is dropped.
    pub(super) fn run(path: &Path, tx: &Sender<Result<WinPlay, String>>) {
        let (stop, stopped) = mpsc::channel::<()>();
        match build(path) {
            Ok((stream, state)) => {
                let _ = tx.send(Ok(WinPlay { state, _stop: stop }));
                let _ = stopped.recv(); // Err once the handle is dropped
                drop(stream);
            }
            Err(e) => {
                let _ = tx.send(Err(e));
            }
        }
    }

    fn build(path: &Path) -> Result<(cpal::Stream, Arc<State>), String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "no audio output device".to_string())?;
        let cfg = device
            .default_output_config()
            .map_err(|e| format!("output config: {e}"))?;
        let dst_rate = cfg.sample_rate();
        let dst_ch = (cfg.channels() as usize).max(1);
        let samples = decode_stereo(path, dst_rate)?;
        let state = Arc::new(State {
            samples,
            rate: dst_rate.max(1),
            channels: dst_ch,
            cursor: AtomicUsize::new(0),
            playing: AtomicBool::new(true),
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
        Ok((stream, state))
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
            self.state.cursor.store(0, Ordering::SeqCst);
            self.state.finished.store(false, Ordering::SeqCst);
            self.state.playing.store(true, Ordering::SeqCst);
        }

        pub(crate) fn seek(&mut self, to: Duration) {
            let total_frames = self.state.samples.len() / 2;
            let frame = ((to.as_secs_f64() * f64::from(self.state.rate)).round() as usize)
                .min(total_frames);
            self.state.cursor.store(frame, Ordering::SeqCst);
            self.state.finished.store(false, Ordering::SeqCst);
        }

        pub(crate) fn is_playing(&self) -> bool {
            self.state.playing.load(Ordering::SeqCst) && !self.state.finished.load(Ordering::SeqCst)
        }

        pub(crate) fn position(&self) -> Duration {
            let frames = self.state.cursor.load(Ordering::Relaxed);
            Duration::from_secs_f64(frames as f64 / f64::from(self.state.rate))
        }

        pub(crate) fn poll_finished(&mut self) -> bool {
            self.state.finished.load(Ordering::SeqCst)
        }
    }

    fn fill<T: Copy>(st: &State, out: &mut [T], conv: impl Fn(f32) -> T) {
        let zero = conv(0.0);
        if !st.playing.load(Ordering::Relaxed) || st.finished.load(Ordering::Relaxed) {
            out.fill(zero);
            return;
        }
        let mut cur = st.cursor.load(Ordering::Relaxed);
        let frames = st.samples.len() / 2;
        for frame in out.chunks_mut(st.channels) {
            if cur < frames {
                let (l, r) = (st.samples[cur * 2], st.samples[cur * 2 + 1]);
                for (i, slot) in frame.iter_mut().enumerate() {
                    *slot = conv(super::channel_sample(st.channels, i, l, r));
                }
                cur += 1;
            } else {
                frame.fill(zero);
            }
        }
        st.cursor.store(cur, Ordering::Relaxed);
        if cur >= frames {
            st.playing.store(false, Ordering::SeqCst);
            st.finished.store(true, Ordering::SeqCst);
        }
    }

    pub(crate) struct WinVideoPlay {
        audio: Option<WinPlay>,
        frames: mpsc::Receiver<(u32, u32, Vec<u8>)>,
        cmd: Sender<VideoCmd>,
        playing: Arc<AtomicBool>,
        pos_ms: Arc<std::sync::atomic::AtomicU64>,
        finished: Arc<AtomicBool>,
    }

    pub(super) fn open_video(path: &Path) -> Result<WinVideoPlay, String> {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (frame_tx, frame_rx) = mpsc::channel();
        let playing = Arc::new(AtomicBool::new(false));
        let pos_ms = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let finished = Arc::new(AtomicBool::new(false));

        let p_flag = playing.clone();
        let p_ms = pos_ms.clone();
        let p_fin = finished.clone();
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
            .spawn(move || {
                video_worker(&path_buf, cmd_rx, frame_tx, p_flag, p_ms, p_fin);
            })
            .map_err(|e| format!("video worker: {e}"))?;

        Ok(WinVideoPlay {
            audio,
            frames: frame_rx,
            cmd: cmd_tx,
            playing,
            pos_ms,
            finished,
        })
    }

    fn video_worker(
        path: &Path,
        cmd_rx: mpsc::Receiver<VideoCmd>,
        frame_tx: Sender<(u32, u32, Vec<u8>)>,
        playing: Arc<AtomicBool>,
        pos_ms: Arc<std::sync::atomic::AtomicU64>,
        finished: Arc<AtomicBool>,
    ) {
        let _com = Com::init();
        if unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }.is_err() {
            return;
        }
        struct MfDown;
        impl Drop for MfDown {
            fn drop(&mut self) {
                let _ = unsafe { MFShutdown() };
            }
        }
        let _mf = MfDown;

        let url = HSTRING::from(path.as_os_str());
        // RGB32 out of an H.264 / HEVC file needs the reader's own colour conversion: without
        // it SetCurrentMediaType fails and the worker used to end here silently, leaving the
        // trim player on its first picture while the sound played (U-06 item 5)
        let mut attrs = None;
        let on = unsafe { MFCreateAttributes(&mut attrs, 1) }.is_ok()
            && attrs.as_ref().is_some_and(|a| {
                unsafe { a.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1) }.is_ok()
            });
        let reader = unsafe { MFCreateSourceReaderFromURL(&url, attrs.as_ref().filter(|_| on)) };
        let reader: IMFSourceReader = match reader {
            Ok(r) => r,
            Err(e) => {
                crate::log!("[opencircle] trim video: cannot open the file: {e}");
                return;
            }
        };
        let vidx = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let _ = unsafe { reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) };
        let _ = unsafe { reader.SetStreamSelection(vidx, true) };
        let Ok(vtype) = (unsafe { MFCreateMediaType() }) else {
            return;
        };
        let _ = unsafe { vtype.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video) };
        let _ = unsafe { vtype.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32) };
        if let Err(e) = unsafe { reader.SetCurrentMediaType(vidx, None, &vtype) } {
            crate::log!("[opencircle] trim video: no RGB32 pictures from this file: {e}");
            return;
        }
        let Ok(actual) = (unsafe { reader.GetCurrentMediaType(vidx) }) else {
            return;
        };
        let packed = unsafe { actual.GetUINT64(&MF_MT_FRAME_SIZE) }.unwrap_or(0);
        let w = (packed >> 32) as u32;
        let h = (packed & 0xFFFF_FFFF) as u32;
        if w == 0 || h == 0 {
            crate::log!("[opencircle] trim video: no picture size");
            return;
        }
        let need = (w as usize) * (h as usize) * 4;
        let stride = unsafe { actual.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.unwrap_or(0) as i32;

        let read_next = |min_hns: Option<i64>| -> Option<(i64, Vec<u8>)> {
            loop {
                let mut flags: u32 = 0;
                let mut ts: i64 = 0;
                let mut samp: Option<IMFSample> = None;
                if unsafe {
                    reader.ReadSample(
                        vidx,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut samp),
                    )
                }
                .is_err()
                {
                    return None;
                }
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    finished.store(true, Ordering::SeqCst);
                    playing.store(false, Ordering::SeqCst);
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
                let rgba =
                    super::sample_rgba(&samp, w as usize, h as usize, stride).unwrap_or_default();
                if rgba.len() == need {
                    return Some((ts, rgba));
                }
            }
        };

        // Emit first frame immediately
        if let Some((ts, rgba)) = read_next(None) {
            pos_ms.store((ts.max(0) / 10_000) as u64, Ordering::SeqCst);
            let _ = frame_tx.send((w, h, rgba));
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
                            reader.SetCurrentPosition(&windows::core::GUID::zeroed(), &prop)
                        };
                        finished.store(false, Ordering::SeqCst);
                        if let Some((ts, rgba)) = read_next(Some(target_hns)) {
                            pos_ms.store((ts.max(0) / 10_000) as u64, Ordering::SeqCst);
                            base_wall = std::time::Instant::now();
                            base_hns = ts;
                            let _ = frame_tx.send((w, h, rgba));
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
                    let _ = frame_tx.send((w, h, rgba));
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

        pub(crate) fn poll_frame(&mut self) -> Option<(u32, u32, Vec<u8>)> {
            let mut latest = None;
            while let Ok(f) = self.frames.try_recv() {
                latest = Some(f);
            }
            latest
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

    /// U-06 item 5: a decoded RGB32 frame becomes an opaque RGBA picture (a 0 in the unused byte
    /// drew the video see-through).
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
