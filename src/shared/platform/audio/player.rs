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
}

#[cfg(test)]
mod tests {
    use super::*;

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
