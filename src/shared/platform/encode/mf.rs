//! The Windows encoder: Media Foundation's Sink Writer. H.264 on the GPU's encoder where the
//! writer finds one (`MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS`; Microsoft's software encoder
//! otherwise), AAC 128 kbps, fragmented MP4 (a crash leaves a playable file), audio only too
//! (an `.m4a` that is a fragmented MP4: P-04). The writer adds the colour converter itself (RGB32 in).
use std::path::Path;
use std::time::Duration;

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{GUID, HSTRING, Result as Hr};

use super::{Plan, VideoFmt, bitrate};

/// Media Foundation's time unit: 100 ns.
const HNS: i64 = 10_000_000;

pub(super) struct Imp {
    /// Released BEFORE Media Foundation is shut down (`Drop`).
    writer: Option<IMFSinkWriter>,
    video: Option<(u32, VideoFmt)>,
    audio: Option<u32>,
    /// `finish` ran: the writer is closed (else `Drop` still shuts Media Foundation down).
    finished: bool,
}

impl Drop for Imp {
    fn drop(&mut self) {
        if !self.finished {
            crate::log!("[opencircle] recording: the writer was dropped before it was finished");
        }
        // the writer first (its COM object needs Media Foundation to release), then the shutdown
        drop(self.writer.take());
        // SAFETY: pairs the MFStartup of `open`, once.
        let _ = unsafe { MFShutdown() };
    }
}

// SAFETY: the Sink Writer is free-threaded; the session uses it from one thread at a time.
unsafe impl Send for Imp {}

/// COM for the thread that writes (the Sink Writer is free-threaded: the multithreaded apartment).
pub(super) fn thread_init() {
    // SAFETY: plain COM init; "already initialised in another mode" is fine.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

pub(super) fn plan(video: bool) -> Result<Plan, String> {
    Ok(match video {
        true => Plan {
            ext: "mp4",
            h264: true,
        },
        false => Plan {
            ext: "m4a",
            h264: false,
        },
    })
}

fn media(video: bool) -> Hr<IMFMediaType> {
    let t = unsafe { MFCreateMediaType()? };
    let major = if video {
        MFMediaType_Video
    } else {
        MFMediaType_Audio
    };
    unsafe { t.SetGUID(&MF_MT_MAJOR_TYPE, &major)? };
    Ok(t)
}

fn pack(hi: u32, lo: u32) -> u64 {
    (u64::from(hi) << 32) | u64::from(lo)
}

fn guid(t: &IMFMediaType, key: &GUID, value: &GUID) -> Hr<()> {
    unsafe { t.SetGUID(key, value) }
}

fn u32_(t: &IMFMediaType, key: &GUID, value: u32) -> Hr<()> {
    unsafe { t.SetUINT32(key, value) }
}

fn open(path: &Path, video: Option<VideoFmt>, audio: bool) -> Hr<Imp> {
    // SAFETY: plain Media Foundation use; every object is released by its wrapper's drop.
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 3)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        // fragmented for audio only too: a crash leaves a playable file, not an unreadable mdat
        attrs.SetGUID(
            &MF_TRANSCODE_CONTAINERTYPE,
            &MFTranscodeContainerType_FMPEG4,
        )?;
        let url = HSTRING::from(path.as_os_str());
        let writer = MFCreateSinkWriterFromURL(&url, None, &attrs)?;

        let video = match video {
            Some(v) => {
                let out = media(true)?;
                guid(&out, &MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
                u32_(&out, &MF_MT_AVG_BITRATE, bitrate(v))?;
                u32_(
                    &out,
                    &MF_MT_INTERLACE_MODE,
                    MFVideoInterlace_Progressive.0 as u32,
                )?;
                out.SetUINT64(&MF_MT_FRAME_SIZE, pack(v.width, v.height))?;
                out.SetUINT64(&MF_MT_FRAME_RATE, pack(v.fps, 1))?;
                out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
                let index = writer.AddStream(&out)?;
                let input = media(true)?;
                guid(&input, &MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
                u32_(
                    &input,
                    &MF_MT_INTERLACE_MODE,
                    MFVideoInterlace_Progressive.0 as u32,
                )?;
                // the frames as they are pushed: the writer's video processor scales them to the output size
                input.SetUINT64(&MF_MT_FRAME_SIZE, pack(v.from.0, v.from.1))?;
                input.SetUINT64(&MF_MT_FRAME_RATE, pack(v.fps, 1))?;
                input.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
                // a positive stride: the rows run top to bottom
                u32_(&input, &MF_MT_DEFAULT_STRIDE, v.from.0 * 4)?;
                writer.SetInputMediaType(index, &input, None)?;
                Some((index, v))
            }
            None => None,
        };
        let audio = match audio {
            true => {
                let out = media(false)?;
                guid(&out, &MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
                u32_(&out, &MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                u32_(&out, &MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
                u32_(&out, &MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                u32_(&out, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 16_000)?;
                u32_(&out, &MF_MT_AUDIO_BLOCK_ALIGNMENT, 1)?;
                let index = writer.AddStream(&out)?;
                let input = media(false)?;
                guid(&input, &MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
                u32_(&input, &MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                u32_(&input, &MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
                u32_(&input, &MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                u32_(&input, &MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                u32_(&input, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 192_000)?;
                writer.SetInputMediaType(index, &input, None)?;
                Some(index)
            }
            false => None,
        };
        writer.BeginWriting()?;
        Ok(Imp {
            writer: Some(writer),
            video,
            audio,
            finished: false,
        })
    }
}

/// A sample of `bytes` at `at` lasting `len` (both in 100 ns).
fn sample(bytes: &[u8], at: i64, len: i64) -> Hr<IMFSample> {
    // SAFETY: the buffer's memory is locked while it is written, `bytes.len()` fits it.
    unsafe {
        let buffer = MFCreateMemoryBuffer(bytes.len() as u32)?;
        let mut data = std::ptr::null_mut();
        buffer.Lock(&mut data, None, None)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(bytes.len() as u32)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&buffer)?;
        s.SetSampleTime(at)?;
        s.SetSampleDuration(len)?;
        Ok(s)
    }
}

fn why(e: windows::core::Error) -> String {
    format!("Media Foundation: {e}")
}

impl Imp {
    pub(super) fn open(path: &Path, video: Option<VideoFmt>, audio: bool) -> Result<Imp, String> {
        open(path, video, audio).map_err(|e| {
            // started in `open`: every way out closes Media Foundation again
            // SAFETY: pairs the MFStartup of `open` (a failed one is harmless to shut down).
            let _ = unsafe { MFShutdown() };
            why(e)
        })
    }

    pub(super) fn video(&mut self, rgba: &[u8], pts: Duration) -> Result<(), String> {
        let Some((index, v)) = self.video else {
            return Ok(());
        };
        let at = (pts.as_nanos() / 100) as i64;
        let len = HNS / i64::from(v.fps);
        // RGB32 is B, G, R, x in memory: the capture's R, G, B, A with red and blue swapped
        let mut bgra = rgba.to_vec();
        for px in bgra.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        let s = sample(&bgra, at, len).map_err(why)?;
        // SAFETY: a live writer and sample.
        unsafe {
            self.writer
                .as_ref()
                .ok_or("the writer is closed")?
                .WriteSample(index, &s)
        }
        .map_err(why)
    }

    pub(super) fn audio(&mut self, pcm: &[f32], pts: Duration) -> Result<(), String> {
        let Some(index) = self.audio else {
            return Ok(());
        };
        let bytes: Vec<u8> = pcm
            .iter()
            .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
            .collect();
        let at = (pts.as_nanos() / 100) as i64;
        let len = (pcm.len() as i64 / 2) * HNS / 48_000;
        let s = sample(&bytes, at, len).map_err(why)?;
        // SAFETY: a live writer and sample.
        unsafe {
            self.writer
                .as_ref()
                .ok_or("the writer is closed")?
                .WriteSample(index, &s)
        }
        .map_err(why)
    }

    /// Timestamps come from the session (pauses already left out): nothing to stop here.
    pub(super) fn pause(&mut self, _paused: bool) {}

    /// A stopped trim: the file is given up, the writer's drop is no surprise.
    pub(super) fn abandon(mut self) {
        self.finished = true;
    }

    pub(super) fn finish(mut self) -> Result<(), String> {
        // SAFETY: a live writer; the shutdown is `Drop`'s (once, whatever way this ends).
        let done = match self.writer.as_ref() {
            Some(w) => unsafe { w.Finalize() }.map_err(why),
            None => Err("the writer is closed".to_string()),
        };
        self.finished = true;
        done
    }
}

/// A source reader for `path` that can hand out RGB32 pictures: an H.264 file only converts its
/// colours to RGB32 when the reader's own video processing is on (without it
/// `SetCurrentMediaType(RGB32)` fails, and a trim that took that failure for "no video" wrote
/// the sound alone).
fn video_reader(path: &Path) -> Hr<IMFSourceReader> {
    let url = HSTRING::from(path.as_os_str());
    let mut attrs = None;
    // SAFETY: plain Media Foundation calls on objects this function owns.
    unsafe {
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        MFCreateSourceReaderFromURL(&url, &attrs)
    }
}

pub(super) fn trim_file(
    src: &Path,
    dst: &Path,
    start: Duration,
    end: Duration,
    audio_only: bool,
    cancel: &std::sync::atomic::AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    use crate::shared::platform::audio::resample::Resampler;
    use std::sync::atomic::Ordering;

    thread_init();
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.map_err(why)?;
    struct MfGuard;
    impl Drop for MfGuard {
        fn drop(&mut self) {
            let _ = unsafe { MFShutdown() };
        }
    }
    let _guard = MfGuard;

    let url = HSTRING::from(src.as_os_str());
    let reader: IMFSourceReader = video_reader(src).map_err(why)?;

    let video_idx = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let audio_idx = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

    let mut video_fmt: Option<VideoFmt> = None;
    // the picture's own size, and whether its rows run bottom-up (`rgba_rows`)
    let mut video_px = (0usize, 0usize, 0i32);
    if !audio_only {
        let vtype = media(true).map_err(why)?;
        guid(&vtype, &MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(why)?;
        // only the subtype is asked for (more attributes on the requested type are refused by
        // some readers); the stride the reader REALLY delivers is read back below
        let set = unsafe { reader.SetCurrentMediaType(video_idx, None, &vtype) };
        let got = unsafe { reader.GetCurrentMediaType(video_idx) };
        match (&set, &got) {
            (Ok(()), Ok(actual)) => {
                let packed = unsafe { actual.GetUINT64(&MF_MT_FRAME_SIZE) }.unwrap_or(0);
                let w = (packed >> 32) as u32;
                let h = (packed & 0xFFFF_FFFF) as u32;
                let rate = unsafe { actual.GetUINT64(&MF_MT_FRAME_RATE) }.unwrap_or(0);
                let num = (rate >> 32) as u32;
                let den = (rate & 0xFFFF_FFFF) as u32;
                let fps = if den > 0 && num > 0 {
                    (num / den).clamp(1, 120)
                } else {
                    30
                };
                if w >= 2 && h >= 2 {
                    video_fmt = Some(VideoFmt::of(w & !1, h & !1, fps));
                    // the delivered stride (negative: bottom-up); missing: what Media
                    // Foundation gives for RGB32 of this width
                    let stride = match unsafe { actual.GetUINT32(&MF_MT_DEFAULT_STRIDE) } {
                        Ok(v) => v as i32,
                        Err(_) => {
                            unsafe { MFGetStrideForBitmapInfoHeader(MFVideoFormat_RGB32.data1, w) }
                                .unwrap_or(0)
                        }
                    };
                    video_px = (w as usize, h as usize, stride);
                } else {
                    return Err(format!("the recording's picture has no size ({w}x{h})"));
                }
            }
            (Err(e), _) => {
                crate::log!("[opencircle] trim: SetCurrentMediaType(RGB32) failed: {e}");
                return Err(format!(
                    "could not decode the recording's picture: SetCurrentMediaType(RGB32) {e}"
                ));
            }
            (_, Err(e)) => {
                crate::log!("[opencircle] trim: GetCurrentMediaType failed: {e}");
                return Err(format!(
                    "could not decode the recording's picture: GetCurrentMediaType {e}"
                ));
            }
        }
        // a video that gives no picture is an error, never a quiet trim of its sound
        if video_fmt.is_none() {
            return Err("could not decode the recording's picture".into());
        }
    }

    let mut audio_info: Option<(u32, u16)> = None;
    let atype = media(false).map_err(why)?;
    guid(&atype, &MF_MT_SUBTYPE, &MFAudioFormat_Float).map_err(why)?;
    if unsafe { reader.SetCurrentMediaType(audio_idx, None, &atype) }.is_ok()
        && let Ok(actual) = unsafe { reader.GetCurrentMediaType(audio_idx) }
    {
        let rate = unsafe { actual.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND) }
            .unwrap_or(48_000)
            .max(1);
        let ch =
            (unsafe { actual.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS) }.unwrap_or(2) as u16).max(1);
        audio_info = Some((rate, ch));
    }

    if video_fmt.is_none() && audio_info.is_none() {
        return Err("could not decode any audio or video stream".into());
    }

    let mut sink = super::FileSink::open(dst, video_fmt, audio_info.is_some())?;
    let start_hns = (start.as_nanos() / 100) as i64;
    let end_hns = (end.as_nanos() / 100) as i64;
    let span_hns = (end_hns - start_hns).max(1) as f64;

    let mut resampler = audio_info.map(|(r, c)| Resampler::new(r, c, 48_000));
    let mut audio_frames_out: u64 = 0;

    // The sound is read by its own reader and written INTERLEAVED with the pictures (by time):
    // the fragmented-MP4 sink throttles a stream that runs ahead of the other, so all the video
    // first stalled `WriteSample` for seconds per second of picture (P-10: a long trim sat at 0 %).
    let areader: Option<IMFSourceReader> = match audio_info {
        Some(_) => {
            let r: IMFSourceReader =
                unsafe { MFCreateSourceReaderFromURL(&url, None) }.map_err(why)?;
            let _ = unsafe { r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) };
            let _ = unsafe { r.SetStreamSelection(audio_idx, true) };
            let atype2 = media(false).map_err(why)?;
            guid(&atype2, &MF_MT_SUBTYPE, &MFAudioFormat_Float).map_err(why)?;
            unsafe { r.SetCurrentMediaType(audio_idx, None, &atype2) }.map_err(why)?;
            Some(r)
        }
        None => None,
    };
    let mut pcm_in: Vec<f32> = Vec::new();
    let mut stereo_out: Vec<f32> = Vec::new();
    let (mut a_last, mut a_done) = (i64::MIN, areader.is_none());
    // writes the sound up to `until` (100 ns; the end of the range and of the file for MAX)
    let mut pump_audio = |sink: &mut dyn super::Sink,
                          progress: &mut dyn FnMut(f32),
                          until: i64|
     -> Result<(), String> {
        let Some(areader) = &areader else {
            return Ok(());
        };
        let (rate, ch) = audio_info.unwrap_or((48_000, 2));
        while !a_done && a_last < until {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            let mut flags: u32 = 0;
            let mut ts: i64 = 0;
            let mut samp: Option<IMFSample> = None;
            unsafe {
                areader.ReadSample(
                    audio_idx,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut ts),
                    Some(&mut samp),
                )
            }
            .map_err(why)?;
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 || ts >= end_hns {
                a_done = true;
                break;
            }
            a_last = ts;
            let Some(samp) = samp else {
                continue;
            };
            let buf = unsafe { samp.ConvertToContiguousBuffer() }.map_err(why)?;
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut cur_len: u32 = 0;
            pcm_in.clear();
            unsafe { buf.Lock(&mut ptr, None, Some(&mut cur_len)) }.map_err(why)?;
            if !ptr.is_null() && cur_len >= 4 {
                let bytes = unsafe { std::slice::from_raw_parts(ptr, cur_len as usize) };
                pcm_in.extend(
                    bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| f32::from_le_bytes(*b)),
                );
            }
            let _ = unsafe { buf.Unlock() };
            let frames_in = pcm_in.len() / usize::from(ch);
            if frames_in == 0 {
                continue;
            }
            let buf_dur_hns = (frames_in as i64) * HNS / i64::from(rate);
            let buf_end_hns = ts + buf_dur_hns;
            if buf_end_hns <= start_hns {
                continue;
            }
            let skip_frames = if ts < start_hns {
                (((start_hns - ts) * i64::from(rate)) / HNS).clamp(0, frames_in as i64) as usize
            } else {
                0
            };
            let take_end = if buf_end_hns > end_hns {
                (((end_hns - ts) * i64::from(rate)) / HNS).clamp(0, frames_in as i64) as usize
            } else {
                frames_in
            };
            if take_end <= skip_frames {
                continue;
            }
            let slice = &pcm_in[skip_frames * usize::from(ch)..take_end * usize::from(ch)];
            stereo_out.clear();
            if let Some(r) = &mut resampler {
                r.push(slice.iter().copied(), &mut stereo_out);
            }
            if !stereo_out.is_empty() {
                let pts = Duration::from_nanos(audio_frames_out * 1_000_000_000 / 48_000);
                sink.audio(&stereo_out, pts)?;
                audio_frames_out += (stereo_out.len() / 2) as u64;
            }
            if video_fmt.is_none() {
                let p = ((ts - start_hns).max(0) as f64 / span_hns).clamp(0.0, 0.99) as f32;
                progress(p);
            }
        }
        if a_done && let Some(r) = &mut resampler {
            stereo_out.clear();
            r.flush(&mut stereo_out);
            if !stereo_out.is_empty() {
                let pts = Duration::from_nanos(audio_frames_out * 1_000_000_000 / 48_000);
                sink.audio(&stereo_out, pts)?;
            }
            resampler = None;
        }
        Ok(())
    };

    // Decode video stream (if video recording)
    if let Some(vf) = video_fmt {
        let _ = unsafe { reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) };
        let _ = unsafe { reader.SetStreamSelection(video_idx, true) };
        let expected_bytes = vf.frame_bytes();
        let mut written = 0u32;
        loop {
            if cancel.load(Ordering::Relaxed) {
                sink.abandon();
                return Err("cancelled".into());
            }
            let mut flags: u32 = 0;
            let mut ts: i64 = 0;
            let mut samp: Option<IMFSample> = None;
            unsafe {
                reader.ReadSample(
                    video_idx,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut ts),
                    Some(&mut samp),
                )
            }
            .map_err(why)?;
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                break;
            }
            if ts >= end_hns {
                break;
            }
            let Some(samp) = samp else {
                continue;
            };
            if ts < start_hns {
                continue;
            }
            let (pw, ph, stride) = video_px;
            // a frame that cannot be read fails the trim: never a file with frames missing
            let Some(whole) =
                crate::shared::platform::audio::player::sample_rgba(&samp, pw, ph, stride)
            else {
                sink.abandon();
                return Err("a picture of the recording could not be read".into());
            };
            // (an odd size is cut to the even one the file is written at)
            let rgba = match (pw as u32 == vf.from.0, ph as u32 == vf.from.1) {
                (true, true) => whole,
                _ => (0..vf.from.1 as usize)
                    .flat_map(|y| {
                        whole[y * pw * 4..y * pw * 4 + vf.from.0 as usize * 4]
                            .iter()
                            .copied()
                    })
                    .collect(),
            };
            if rgba.len() == expected_bytes {
                if let Err(e) = pump_audio(&mut *sink, progress, ts) {
                    sink.abandon();
                    return Err(e);
                }
                let pts = Duration::from_nanos(((ts - start_hns).max(0) as u64) * 100);
                sink.video(&rgba, pts)?;
                written += 1;
            }
            let p = ((ts - start_hns).max(0) as f64 / span_hns).clamp(0.0, 0.85) as f32;
            progress(p);
        }
        // every picture refused: an error, never a trim of the sound alone (the original stays)
        if written == 0 {
            sink.abandon();
            return Err("the recording gave no usable picture".into());
        }
    }

    // the rest of the sound (all of it for a recording without picture)
    if let Err(e) = pump_audio(&mut *sink, progress, i64::MAX) {
        sink.abandon();
        return Err(e);
    }
    sink.finish()?;
    progress(1.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use super::*;

    /// A file's length from Media Foundation's own reader.
    fn length_of(path: &Path) -> Option<Duration> {
        thread_init();
        // SAFETY: plain Media Foundation calls, shut down below.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.ok()?;
        let len = (|| {
            let url = HSTRING::from(path.as_os_str());
            let reader: IMFSourceReader =
                unsafe { MFCreateSourceReaderFromURL(&url, None) }.ok()?;
            let v = unsafe {
                reader.GetPresentationAttribute(
                    MF_SOURCE_READER_MEDIASOURCE.0 as u32,
                    &MF_PD_DURATION,
                )
            }
            .ok()?;
            let hns = u64::try_from(&v).ok()?;
            Some(Duration::from_nanos(hns * 100))
        })();
        let _ = unsafe { MFShutdown() };
        len
    }

    /// The decoded pictures of a file by Media Foundation's own reader: how many, whether any is
    /// not one flat colour, and whether the first one is upright and unsheared (the test clip's
    /// top half is red, its bottom half blue: sampled at three columns of each). `None`: no
    /// video stream.
    fn picture_of(path: &Path) -> Option<(u32, bool, bool)> {
        thread_init();
        // SAFETY: plain Media Foundation calls, shut down below.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.ok()?;
        let seen = (|| {
            let reader = video_reader(path).ok()?;
            let idx = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            let t = media(true).ok()?;
            guid(&t, &MF_MT_SUBTYPE, &MFVideoFormat_RGB32).ok()?;
            unsafe { reader.SetCurrentMediaType(idx, None, &t) }.ok()?;
            let actual = unsafe { reader.GetCurrentMediaType(idx) }.ok()?;
            let packed = unsafe { actual.GetUINT64(&MF_MT_FRAME_SIZE) }.unwrap_or(0);
            let (w, h) = ((packed >> 32) as usize, (packed & 0xFFFF_FFFF) as usize);
            let stride = unsafe { actual.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.unwrap_or(0) as i32;
            let (mut frames, mut varied, mut upright) = (0u32, false, false);
            loop {
                let (mut flags, mut ts) = (0u32, 0i64);
                let mut samp: Option<IMFSample> = None;
                unsafe {
                    reader.ReadSample(
                        idx,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut samp),
                    )
                }
                .ok()?;
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    break;
                }
                let Some(samp) = samp else { continue };
                if let Some(rgba) =
                    crate::shared::platform::audio::player::sample_rgba(&samp, w, h, stride)
                {
                    frames += 1;
                    varied |= rgba.chunks(4).any(|p| p[..3] != rgba[..3]);
                    if frames == 1 {
                        upright = super::super::tests::red_over_blue(&rgba, w, h);
                    }
                }
            }
            Some((frames, varied, upright))
        })();
        let _ = unsafe { MFShutdown() };
        seen.filter(|(frames, ..)| *frames > 0)
    }

    /// A video trim that writes no picture at all (here a range past the end of the clip) is an
    /// error, never a sound-only file (the `written == 0` guard); the original is untouched.
    #[test]
    fn a_trim_that_writes_no_picture_is_an_error_not_a_sound_only_file() {
        let dir = std::env::temp_dir().join(format!("oc-trim-none-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("rec.mp4");
        if let Err(why) = super::super::tests::write_clip(&src, true, 30) {
            let _ = std::fs::remove_dir_all(&dir);
            return eprintln!("no sink here ({why}), not run");
        }
        let before = std::fs::read(&src).unwrap();
        let out = dir.join("out.mp4");
        let stop = std::sync::atomic::AtomicBool::new(false);
        let done = super::super::trim_file(
            &src,
            &out,
            Duration::from_secs(10),
            Duration::from_secs(11),
            false,
            &stop,
            &mut |_| {},
        );
        assert!(done.is_err(), "no picture: {done:?}");
        assert_eq!(
            std::fs::read(&src).unwrap(),
            before,
            "the original is untouched"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// U05B-2: the real trim on Windows (Media Foundation): MP4 with sound, and audio only (M4A).
    /// A PC without the H.264 / AAC encoders skips with a note.
    #[test]
    fn a_real_trim_keeps_the_range_and_leaves_the_original() {
        super::super::tests::trim_a_real_clip("mp4", true, length_of, picture_of);
        super::super::tests::trim_a_real_clip("m4a", false, length_of, picture_of);
    }

    /// P-10: the whole of a 10 s clip (sound + picture) is trimmed without the sink writer
    /// stalling (video written all before the sound stalled `WriteSample` for ~15 s per second of
    /// picture: a 57 min recording sat at 0 %). The copy keeps the length. A PC without the
    /// encoders skips with a note.
    #[test]
    fn p10_a_full_range_trim_of_a_long_clip_does_not_stall() {
        let dir = std::env::temp_dir().join(format!("oc-p10-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (src, out) = (dir.join("rec.mp4"), dir.join("out.mp4"));
        if let Err(why) = super::super::tests::write_clip(&src, true, 300) {
            let _ = std::fs::remove_dir_all(&dir);
            return eprintln!("no sink here ({why}), not run");
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (s2, o2) = (src.clone(), out.clone());
        std::thread::spawn(move || {
            let stop = std::sync::atomic::AtomicBool::new(false);
            let done = super::super::trim_file(
                &s2,
                &o2,
                Duration::ZERO,
                Duration::from_secs(10),
                false,
                &stop,
                &mut |_| {},
            );
            let _ = tx.send(done);
        });
        let done = rx
            .recv_timeout(Duration::from_secs(60))
            .expect("the trim stalled (10 s of clip, 60 s allowed)");
        assert_eq!(done, Ok(()));
        let kept = length_of(&out).expect("a length").as_secs_f64();
        assert!((kept - 10.0).abs() <= 0.2, "{kept} s kept of 10 s");
        let _ = std::fs::remove_dir_all(dir);
    }
}
