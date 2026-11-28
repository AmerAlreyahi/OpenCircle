//! In-process audio file playback and real waveform extraction (U-04 item 3).
//!
//! One player, zero new dependencies:
//! - Linux: GStreamer (`platform::gst::Play` / `decode_mono_f32`) via `libgstreamer-1.0.so.0`.
//! - Windows: Media Foundation (`IMFSourceReader` -> `f32` PCM) + `cpal` WASAPI output stream.
use std::path::Path;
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
pub fn wave_bars_pcm(samples: &[f32], bars: usize) -> Vec<f32> {
    if bars == 0 {
        return Vec::new();
    }
    if samples.is_empty() {
        return vec![FLOOR; bars];
    }
    let mut rms = Vec::with_capacity(bars);
    let len = samples.len();
    for i in 0..bars {
        let lo = i * len / bars;
        let hi = ((i + 1) * len / bars).max(lo + 1).min(len);
        let slice = &samples[lo..hi];
        let sum_sq: f64 = slice
            .iter()
            .filter(|v| v.is_finite())
            .map(|&v| f64::from(v) * f64::from(v))
            .sum();
        rms.push((sum_sq / slice.len().max(1) as f64).sqrt() as f32);
    }
    wave_bars(&rms, bars)
}

/// Extracts a real `bars`-bar waveform from an audio file on disk (falling back to a flat quiet
/// baseline if the file cannot be decoded).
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
        match win::decode_pcm(path) {
            Ok((samples, _, _)) => wave_bars_pcm(&samples, bars),
            Err(_) => vec![FLOOR; bars],
        }
    }
}

/// An in-process audio player for the audio result chip.
pub struct Player {
    #[cfg(target_os = "linux")]
    imp: crate::shared::platform::gst::Play,
    #[cfg(windows)]
    imp: win::WinPlay,
}

impl Player {
    /// Opens `path` and begins playing immediately.
    pub fn open(path: &Path) -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        {
            let gst = crate::shared::platform::gst::Gst::get()
                .ok_or_else(|| "GStreamer is not available".to_string())?;
            Ok(Self {
                imp: gst.play_file(path)?,
            })
        }
        #[cfg(windows)]
        {
            Ok(Self {
                imp: win::WinPlay::open(path)?,
            })
        }
    }

    pub fn pause(&mut self) {
        self.imp.pause();
    }

    pub fn resume(&mut self) {
        self.imp.resume();
    }

    pub fn restart(&mut self) {
        self.imp.restart();
    }

    pub fn is_playing(&self) -> bool {
        self.imp.is_playing()
    }

    pub fn position(&self) -> Duration {
        self.imp.position()
    }

    /// Polls whether playback has reached the end of the file.
    pub fn poll_finished(&mut self) -> bool {
        self.imp.poll_finished()
    }
}

#[cfg(windows)]
mod win {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::core::HSTRING;

    /// Decodes an audio file (`m4a`, `mp4`, `wav`, `mp3`, ...) to interleaved `f32` PCM using
    /// Windows Media Foundation (`IMFSourceReader`).
    pub(super) fn decode_pcm(path: &Path) -> Result<(Vec<f32>, u32, u16), String> {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }
            .map_err(|e| format!("MFStartup: {e}"))?;
        let res = decode_pcm_inner(path);
        let _ = unsafe { MFShutdown() };
        res
    }

    fn decode_pcm_inner(path: &Path) -> Result<(Vec<f32>, u32, u16), String> {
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
        let rate = unsafe { actual.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND) }.unwrap_or(48_000);
        let channels = unsafe { actual.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS) }.unwrap_or(2) as u16;

        let mut pcm = Vec::new();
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
            unsafe {
                buf.Lock(&mut ptr, None, Some(&mut cur_len))
                    .map_err(|e| format!("Lock: {e}"))?;
                if !ptr.is_null() && cur_len >= 4 {
                    let bytes = std::slice::from_raw_parts(ptr, cur_len as usize);
                    for &chunk in bytes.as_chunks::<4>().0 {
                        pcm.push(f32::from_le_bytes(chunk));
                    }
                }
                let _ = buf.Unlock();
            }
        }
        Ok((pcm, rate.max(1), channels.max(1)))
    }

    struct State {
        /// Interleaved `f32` PCM resampled to the output device's sample rate & channel count.
        samples: Vec<f32>,
        rate: u32,
        channels: usize,
        cursor: AtomicUsize,
        playing: AtomicBool,
        finished: AtomicBool,
    }

    pub(super) struct WinPlay {
        _stream: cpal::Stream,
        state: Arc<State>,
    }

    /// Resamples interleaved `src` (`src_rate`, `src_ch`) to `(dst_rate, dst_ch)`.
    fn adapt(src: &[f32], src_rate: u32, src_ch: usize, dst_rate: u32, dst_ch: usize) -> Vec<f32> {
        let src_frames = src.len() / src_ch.max(1);
        if src_frames == 0 {
            return Vec::new();
        }
        let dst_frames = ((src_frames as f64) * f64::from(dst_rate) / f64::from(src_rate.max(1)))
            .round() as usize;
        let mut out = Vec::with_capacity(dst_frames * dst_ch);
        let step = f64::from(src_rate) / f64::from(dst_rate.max(1));
        for i in 0..dst_frames {
            let pos = i as f64 * step;
            let idx = (pos as usize).min(src_frames - 1);
            let next = (idx + 1).min(src_frames - 1);
            let frac = (pos - idx as f64) as f32;
            for ch in 0..dst_ch {
                let sc = ch.min(src_ch - 1);
                let a = src[idx * src_ch + sc];
                let b = src[next * src_ch + sc];
                out.push(a + (b - a) * frac);
            }
        }
        out
    }

    impl WinPlay {
        pub(super) fn open(path: &Path) -> Result<Self, String> {
            let (raw, src_rate, src_ch) = decode_pcm(path)?;
            let host = cpal::default_host();
            let device = host
                .default_output_device()
                .ok_or_else(|| "no audio output device".to_string())?;
            let cfg = device
                .default_output_config()
                .map_err(|e| format!("output config: {e}"))?;
            let dst_rate = cfg.sample_rate();
            let dst_ch = cfg.channels() as usize;
            let samples = adapt(&raw, src_rate, src_ch as usize, dst_rate, dst_ch);
            let state = Arc::new(State {
                samples,
                rate: dst_rate.max(1),
                channels: dst_ch.max(1),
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
            Ok(Self {
                _stream: stream,
                state,
            })
        }

        pub(super) fn pause(&mut self) {
            self.state.playing.store(false, Ordering::SeqCst);
        }

        pub(super) fn resume(&mut self) {
            if !self.state.finished.load(Ordering::SeqCst) {
                self.state.playing.store(true, Ordering::SeqCst);
            }
        }

        pub(super) fn restart(&mut self) {
            self.state.cursor.store(0, Ordering::SeqCst);
            self.state.finished.store(false, Ordering::SeqCst);
            self.state.playing.store(true, Ordering::SeqCst);
        }

        pub(super) fn is_playing(&self) -> bool {
            self.state.playing.load(Ordering::SeqCst) && !self.state.finished.load(Ordering::SeqCst)
        }

        pub(super) fn position(&self) -> Duration {
            let cur = self.state.cursor.load(Ordering::Relaxed);
            let frames = cur / self.state.channels;
            Duration::from_secs_f64(frames as f64 / f64::from(self.state.rate))
        }

        pub(super) fn poll_finished(&mut self) -> bool {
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
        let len = st.samples.len();
        for slot in out.iter_mut() {
            if cur < len {
                *slot = conv(st.samples[cur]);
                cur += 1;
            } else {
                *slot = zero;
            }
        }
        st.cursor.store(cur, Ordering::Relaxed);
        if cur >= len {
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
}
