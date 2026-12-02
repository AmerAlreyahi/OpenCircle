//! The Linux encoder: GStreamer `appsrc` -> convert -> encoder -> muxer -> `filesink`.
//! The sources are live and stamp each buffer as it arrives, and a paused pipeline's clock
//! stands still, so a pause leaves no gap. L3 / L4 (docs/internal/reports-060): `x264enc` needs
//! no `h264parse` for `mp4mux`; `mp4mux` fragments only with `first-moov-then-finalise` on
//! 1.20 (a crash leaves a playable file); `vp8enc` wants an explicit bitrate and threads.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::{FileSink, Plan, RatePlan, VideoFmt, keyframe_interval};
use crate::shared::platform::gst::{Decode, Feed, Gst, Sample, quote_location};

/// How long closing the file may take.
const CLOSE: Duration = Duration::from_secs(20);
/// Deadline for the first encoded video buffer to reach `mux` (or post a caps/encoder error).
const MUX_PROBE_WAIT: Duration = Duration::from_millis(500);
/// Deadline for the pipeline to reach `STATE_PLAYING` once muxer inputs are fed.
const PLAYING_WAIT: Duration = Duration::from_secs(2);
/// Upper bound on early video frames retained while waiting for the first buffer to reach `mux`.
const MAX_PENDING_VIDEO: usize = 16;

pub(super) struct Imp {
    path: PathBuf,
    feed: Option<Feed>,
    video: Option<VideoFmt>,
    audio: bool,
    /// Remaining `(label, pipeline_line)` candidates kept until the first video buffer reaches
    /// `mux` and the pipeline reaches `STATE_PLAYING` with no bus error.
    fallbacks: Vec<(String, String)>,
    /// Early video frames kept while `!confirmed && !fallbacks.is_empty()` so a fallback pipeline
    /// can replay them without dropping frames.
    pending_video: Vec<(Vec<u8>, Duration)>,
    /// Early audio buffers (raw F32LE bytes + pts) kept while `!confirmed && !fallbacks.is_empty()`
    /// so a fallback restart never loses audio written before video is confirmed.
    pending_audio: Vec<(Vec<u8>, Duration)>,
    /// True once `pending_audio` has been pushed to the active `feed`'s `asrc`.
    audio_pushed_to_current: bool,
    /// True once the first video buffer reached `mux` and the pipeline reached `STATE_PLAYING`.
    confirmed: bool,
}

/// H.264 encoders in preference order: hardware first, `x264enc` software fallback (R-17).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum H264Enc {
    Nv,
    Va,
    Vaapi,
    Qsv,
    X264,
}

impl H264Enc {
    fn element(self) -> &'static str {
        match self {
            H264Enc::Nv => "nvh264enc",
            H264Enc::Va => "vah264enc",
            H264Enc::Vaapi => "vaapih264enc",
            H264Enc::Qsv => "qsvh264enc",
            H264Enc::X264 => "x264enc",
        }
    }

    fn is_hardware(self) -> bool {
        !matches!(self, H264Enc::X264)
    }
}

/// Available H.264 encoders in preference order (hardware first when `h264parse` is also present,
/// followed by software `x264enc`).
fn h264_candidates(has: impl Fn(&str) -> bool) -> Vec<H264Enc> {
    let mut out = Vec::new();
    if has("h264parse") {
        for enc in [H264Enc::Nv, H264Enc::Va, H264Enc::Vaapi, H264Enc::Qsv] {
            if has(enc.element()) {
                out.push(enc);
            }
        }
    }
    if has("x264enc") {
        out.push(H264Enc::X264);
    }
    out
}

/// What the installed plugins can write, or which are missing (named: the words are shown).
fn plan_with(has: impl Fn(&str) -> bool, video: bool) -> Result<Plan, String> {
    let all = |names: &[&str]| names.iter().all(|n| has(n));
    let has_h264 = !h264_candidates(&has).is_empty();
    match video {
        false if all(&["opusenc", "oggmux"]) => {
            return Ok(Plan {
                ext: "ogg",
                h264: false,
            });
        }
        true if has_h264 && all(&["mp4mux", "opusenc"]) => {
            return Ok(Plan {
                ext: "mp4",
                h264: true,
            });
        }
        true if all(&["vp8enc", "webmmux", "opusenc"]) => {
            return Ok(Plan {
                ext: "webm",
                h264: false,
            });
        }
        _ => {}
    }
    // which ones: the picture's encoder and container (the one nearest to working), the sound's
    let wanted: &[&str] = match (video, has_h264 || !has("vp8enc")) {
        (false, _) => &["opusenc", "oggmux"],
        (true, true) => &["x264enc", "mp4mux", "opusenc"],
        (true, false) => &["vp8enc", "webmmux", "opusenc"],
    };
    let missing: Vec<&str> = wanted.iter().copied().filter(|n| !has(n)).collect();
    Err(format!(
        "Recording needs GStreamer plugins: {}",
        missing.join(", ")
    ))
}

pub(super) fn thread_init() {}

pub(super) fn plan(video: bool) -> Result<Plan, String> {
    let gst = Gst::get().ok_or("Recording needs GStreamer plugins: libgstreamer")?;
    plan_with(|e| gst.has(e), video)
}

/// One stream of a trim's decode: the buffer held back, whether the stream ended (`done`) and
/// whether it is past the range's end (`past`: still drained, so the demuxer never stalls on it).
struct Lane {
    held: Option<(Sample, Duration)>,
    done: bool,
    past: bool,
}

impl Lane {
    /// Takes the next timed buffer when none is held; notes the end of the stream, or fails with
    /// the pipeline's own words.
    fn fill(&mut self, dec: &Decode, audio: bool) -> Result<(), String> {
        if self.held.is_some() || self.done {
            return Ok(());
        }
        match dec.pull(audio, Duration::from_millis(50)) {
            Some(s) => self.held = s.pts().map(|t| (s, t)),
            None if dec.ended(audio) => self.done = true,
            None => {
                if let Some(why) = dec.error() {
                    return Err(why);
                }
            }
        }
        Ok(())
    }
}

/// The decode pipeline for the file at `loc` (quoted): appsink `vsink` (RGBA picture) and
/// `asink` (F32 stereo 48 kHz sound), as far as the file has them.
fn decode_line(loc: &str, audio_only: bool, audio: bool) -> String {
    let v_branch =
        "videoconvert ! video/x-raw,format=RGBA ! appsink name=vsink sync=false max-buffers=4";
    let a_branch = "audioconvert ! audioresample ! \
         audio/x-raw,format=F32LE,layout=interleaved,rate=48000,channels=2 ! \
         appsink name=asink sync=false max-buffers=64";
    match (audio_only, audio) {
        (true, _) => format!("filesrc location={loc} ! decodebin ! {a_branch}"),
        (false, true) => format!(
            "filesrc location={loc} ! decodebin name=d \
             d. ! queue ! {v_branch} d. ! queue ! {a_branch}"
        ),
        (false, false) => format!("filesrc location={loc} ! decodebin ! queue ! {v_branch}"),
    }
}

/// A decode that gives no sample for this long is given up (the original stays).
const STALL: Duration = Duration::from_secs(10);

/// Decodes `src` to an appsink for the picture and one for the sound, keeps what lies in
/// `[start, end]` by its time stamps and writes it with the recorder's own `FileSink` (as the
/// Windows side does): no seek reaches the muxer, and the size, bitrate and container are the
/// recorder's.
pub(super) fn trim_file(
    src: &Path,
    dst: &Path,
    start: Duration,
    end: Duration,
    audio_only: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    const RATE: u128 = 48_000;
    let gst = Gst::get().ok_or("Recording needs GStreamer plugins: libgstreamer")?;
    let audio = audio_only || gst.has_audio(src);
    let line = decode_line(&quote_location(src), audio_only, audio);
    let dec = gst.decode(&line)?;
    let check = || match cancel.load(Ordering::Relaxed) {
        true => Err("cancelled".to_string()),
        false => Ok(()),
    };
    let mut video = Lane {
        held: None,
        done: audio_only,
        past: false,
    };
    let mut sound = Lane {
        held: None,
        done: !audio,
        past: false,
    };

    // the first picture fixes the size and rate the file is written at
    let mut fmt = None;
    if !audio_only {
        let since = std::time::Instant::now();
        while video.held.is_none() && !video.done {
            check()?;
            video.fill(&dec, false)?;
            if video.held.is_none() && since.elapsed() > STALL {
                return Err(gst.no_picture_text(src, "the recording gave no picture"));
            }
        }
        let (first, _) = video.held.as_ref().ok_or("the recording has no picture")?;
        let (w, h, fps) = first.video_caps();
        if w < 2 || h < 2 {
            return Err("the recording's picture has no size".into());
        }
        fmt = Some(VideoFmt::of(w & !1, h & !1, fps));
    }
    let mut sink = FileSink::open(dst, fmt, audio)?;

    let span = end.saturating_sub(start).as_secs_f64().max(0.001);
    let mut sound_out: u128 = 0;
    let mut waited = 0;
    let mut last_data = std::time::Instant::now();
    loop {
        if let Err(stopped) = check() {
            sink.abandon();
            return Err(stopped);
        }
        video.fill(&dec, false)?;
        sound.fill(&dec, true)?;
        if video.held.is_some() || sound.held.is_some() {
            last_data = std::time::Instant::now();
        }
        if (video.done || video.past) && (sound.done || sound.past) {
            break;
        }
        // the earlier of the two goes first (the muxer wants them interleaved); one alone is
        // written once the other has ended, or has been silent for ~200 ms (a stuck decode
        // must not hang the save)
        let take_video = match (&video.held, &sound.held) {
            (Some((_, tv)), Some((_, ta))) => tv <= ta,
            (Some(_), None) if sound.done || waited >= 4 => true,
            (None, Some(_)) if video.done || waited >= 4 => false,
            _ => {
                if last_data.elapsed() > STALL {
                    return Err("the recording stopped giving data".into());
                }
                waited += 1;
                continue;
            }
        };
        waited = 0;
        let lane = if take_video { &mut video } else { &mut sound };
        let (sample, t) = lane.held.take().expect("chosen because held");
        if t >= end {
            lane.past = true;
            continue;
        }
        if take_video {
            let want = fmt.expect("a picture").frame_bytes();
            if t >= start {
                let at = t - start;
                sample
                    .bytes(|b| (b.len() >= want).then(|| sink.video(&b[..want], at)))
                    .flatten()
                    .transpose()?;
                progress((at.as_secs_f64() / span).clamp(0.0, 0.99) as f32);
            }
        } else {
            // 8 bytes a stereo frame; cut the buffer to the range by whole frames
            let frames = sample.bytes(|b| b.len() / 8).unwrap_or(0) as u128;
            let ns = |f: u128| f * 1_000_000_000 / RATE;
            let (t0, t1) = (t.as_nanos(), t.as_nanos() + ns(frames));
            let skip = start.as_nanos().saturating_sub(t0) * RATE / 1_000_000_000;
            let take = (end.as_nanos().min(t1) - t0) * RATE / 1_000_000_000;
            if t1 > start.as_nanos() && take > skip {
                let pcm = sample
                    .bytes(|b| {
                        b.as_chunks::<4>().0[skip as usize * 2..take as usize * 2]
                            .iter()
                            .map(|c| f32::from_le_bytes(*c))
                            .collect::<Vec<f32>>()
                    })
                    .ok_or("a sound buffer could not be read")?;
                sink.audio(&pcm, Duration::from_nanos(ns(sound_out) as u64))?;
                sound_out += take - skip;
                if audio_only {
                    progress(
                        (t.saturating_sub(start).as_secs_f64() / span).clamp(0.0, 0.99) as f32,
                    );
                }
            }
        }
    }
    sink.finish()?;
    progress(1.0);
    Ok(())
}

/// The pipeline for `path` using `h264_enc` when writing MP4 (its extension picks the muxer).
fn pipeline_with(
    path: &Path,
    video: Option<VideoFmt>,
    audio: bool,
    threads: u32,
    h264_enc: H264Enc,
) -> String {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let file = path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    // 2 s fragment duration aligns with the 2 s keyframe interval so every fragment starts on IDR.
    let mux = match ext {
        "mp4" => "mp4mux name=mux fragment-duration=2000 fragment-mode=first-moov-then-finalise",
        "webm" => "webmmux name=mux",
        _ => "oggmux name=mux",
    };
    let mut line = format!("{mux} ! filesink location=\"{file}\"");
    if let Some(v) = video {
        let rate = RatePlan::for_video(v);
        let gop = keyframe_interval(v.fps);
        let mean_kbps = (rate.mean_bps / 1000).max(100);
        let peak_kbps = (rate.peak_bps / 1000).max(mean_kbps);
        let buf_kbps = peak_kbps.saturating_mul(2);
        // over the encoders' limit or chosen scale: scaled (not cut) to what is written
        let scale = match v.from == (v.width, v.height) {
            true => String::new(),
            false => format!(
                "videoscale ! video/x-raw,width={},height={} ! ",
                v.width, v.height
            ),
        };
        let enc = match ext {
            "mp4" => match h264_enc {
                H264Enc::X264 => format!(
                    "x264enc name=venc speed-preset=superfast tune=zerolatency pass=qual quantizer={} bitrate={peak_kbps} bframes=0 key-int-max={gop} option-string=\"vbv-maxrate={peak_kbps}:vbv-bufsize={buf_kbps}:scenecut=40\"",
                    rate.x264_crf
                ),
                H264Enc::Nv => format!(
                    "nvh264enc rc-mode=vbr bitrate={mean_kbps} max-bitrate={peak_kbps} gop-size={gop} bframes=0 zerolatency=true ! h264parse name=venc"
                ),
                H264Enc::Va => format!(
                    "vah264enc rate-control=vbr bitrate={peak_kbps} target-percentage=40 key-int-max={gop} b-frames=0 ! h264parse name=venc"
                ),
                H264Enc::Vaapi => format!(
                    "vaapih264enc rate-control=vbr bitrate={mean_kbps} keyframe-period={gop} max-bframes=0 ! h264parse name=venc"
                ),
                H264Enc::Qsv => format!(
                    "qsvh264enc rate-control=vbr bitrate={mean_kbps} max-bitrate={peak_kbps} gop-size={gop} b-frames=0 ! h264parse name=venc"
                ),
            },
            _ => format!(
                "vp8enc name=venc deadline=1 cpu-used=8 threads={threads} end-usage=vbr target-bitrate={} cq-level={} keyframe-max-dist={gop}",
                rate.mean_bps, rate.vp8_cq
            ),
        };
        line += &format!(
            " appsrc name=vsrc is-live=false do-timestamp=false format=time block=true \
             caps=video/x-raw,format=RGBA,width={},height={},framerate={}/1 ! queue ! videoconvert ! \
             {scale}video/x-raw,format=I420 ! queue ! {enc} ! mux.",
            v.from.0, v.from.1, v.fps
        );
    }
    if audio {
        line += " appsrc name=asrc is-live=false do-timestamp=false format=time block=true \
             caps=audio/x-raw,format=F32LE,layout=interleaved,rate=48000,channels=2 ! queue ! \
             audioconvert ! audioresample ! opusenc bitrate=128000 ! mux.";
    }
    line
}

#[cfg(test)]
fn pipeline(path: &Path, video: Option<VideoFmt>, audio: bool, threads: u32) -> String {
    pipeline_with(path, video, audio, threads, H264Enc::X264)
}

fn source_names(video: bool, audio: bool) -> &'static [&'static str] {
    match (video, audio) {
        (true, true) => &["vsrc", "asrc"],
        (true, false) => &["vsrc"],
        _ => &["asrc"],
    }
}

impl Imp {
    pub(super) fn open(path: &Path, video: Option<VideoFmt>, audio: bool) -> Result<Imp, String> {
        let gst = Gst::get().ok_or("Recording needs GStreamer (your system's video plugins)")?;
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(4)) as u32;
        let is_mp4 = video.is_some() && path.extension().and_then(|e| e.to_str()) == Some("mp4");
        let candidates = match is_mp4 {
            true => {
                let mut c = h264_candidates(|e| gst.has(e));
                if c.is_empty() {
                    c.push(H264Enc::X264);
                }
                c
            }
            false => vec![H264Enc::X264],
        };
        let pipelines: Vec<(String, String)> = candidates
            .into_iter()
            .map(|enc| {
                let label = format!("{} (hardware={})", enc.element(), enc.is_hardware());
                let line = pipeline_with(path, video, audio, threads, enc);
                (label, line)
            })
            .collect();
        Self::open_pipelines(gst, path, video, audio, pipelines)
    }

    fn open_pipelines(
        gst: &'static Gst,
        path: &Path,
        video: Option<VideoFmt>,
        audio: bool,
        pipelines: Vec<(String, String)>,
    ) -> Result<Imp, String> {
        let names = source_names(video.is_some(), audio);
        let mut last_err = String::new();
        let mut iter = pipelines.into_iter();
        while let Some((label, line)) = iter.next() {
            match gst.feed(&line, names) {
                Ok(feed) => {
                    if video.is_some() {
                        crate::log!("[opencircle] recording: GStreamer encoder = {label}");
                    }
                    let fallbacks: Vec<(String, String)> = iter.collect();
                    let confirmed = video.is_none() || fallbacks.is_empty();
                    return Ok(Imp {
                        path: path.to_path_buf(),
                        feed: Some(feed),
                        video,
                        audio,
                        fallbacks,
                        pending_video: Vec::new(),
                        pending_audio: Vec::new(),
                        audio_pushed_to_current: false,
                        confirmed,
                    });
                }
                Err(why) => {
                    crate::log!(
                        "[opencircle] recording: GStreamer encoder {label} unavailable ({why}), falling back"
                    );
                    let _ = std::fs::remove_file(path);
                    last_err = why;
                }
            }
        }
        Err(last_err)
    }

    fn mark_confirmed(&mut self) {
        self.confirmed = true;
        self.fallbacks.clear();
        self.pending_video.clear();
        self.pending_audio.clear();
    }

    /// Checks whether the first encoded video buffer has reached `mux`, flushes any buffered early
    /// audio once video is at `mux`, and waits for `STATE_PLAYING` before marking the encoder good.
    /// Returns `Err` if the pipeline posts a bus error (such as `not-negotiated`) or fails.
    fn check_and_confirm_current(&mut self) -> Result<(), String> {
        let video_at_mux = {
            let feed = self.feed.as_ref().ok_or("the writer is closed")?;
            if feed.video_reached_mux() {
                true
            } else {
                feed.wait_for_video_at_mux(MUX_PROBE_WAIT)?
            }
        };
        if !video_at_mux {
            return Ok(());
        }
        if self.audio {
            if !self.audio_pushed_to_current && !self.pending_audio.is_empty() {
                let feed = self.feed.as_ref().ok_or("the writer is closed")?;
                for (bytes, pts) in &self.pending_audio {
                    feed.push("asrc", bytes, *pts)?;
                }
                self.audio_pushed_to_current = true;
            }
            if self.audio_pushed_to_current {
                let playing = self
                    .feed
                    .as_ref()
                    .ok_or("the writer is closed")?
                    .wait_for_playing(PLAYING_WAIT)?;
                if playing {
                    self.mark_confirmed();
                }
            }
        } else {
            let playing = self
                .feed
                .as_ref()
                .ok_or("the writer is closed")?
                .wait_for_playing(PLAYING_WAIT)?;
            if playing {
                self.mark_confirmed();
            }
        }
        Ok(())
    }

    /// Switches to the next fallback pipeline, replaying all buffered early video frames (and early
    /// audio once video reaches `mux`) until one pipeline confirms or all fallbacks fail.
    fn try_fallbacks(&mut self, mut last_err: String) -> Result<(), String> {
        let gst = Gst::get().ok_or("Recording needs GStreamer (your system's video plugins)")?;
        let names = source_names(self.video.is_some(), self.audio);
        while !self.fallbacks.is_empty() {
            let (label, line) = self.fallbacks.remove(0);
            crate::log!(
                "[opencircle] recording: GStreamer encoder failed before confirmation ({last_err}), trying {label}"
            );
            drop(self.feed.take());
            let _ = std::fs::remove_file(&self.path);
            self.audio_pushed_to_current = false;
            match gst.feed(&line, names) {
                Ok(feed) => {
                    self.feed = Some(feed);
                    let mut push_err = None;
                    for (frame, pts) in &self.pending_video {
                        if let Err(why) = self
                            .feed
                            .as_ref()
                            .ok_or("the writer is closed")?
                            .push("vsrc", frame, *pts)
                        {
                            push_err = Some(why);
                            break;
                        }
                    }
                    if let Some(why) = push_err {
                        last_err = why;
                        continue;
                    }
                    match self.check_and_confirm_current() {
                        Ok(()) => {
                            crate::log!(
                                "[opencircle] recording: GStreamer fallback encoder = {label}"
                            );
                            return Ok(());
                        }
                        Err(why) => {
                            last_err = why;
                        }
                    }
                }
                Err(why) => {
                    last_err = why;
                }
            }
        }
        Err(last_err)
    }

    pub(super) fn video(&mut self, rgba: &[u8], pts: Duration) -> Result<(), String> {
        if self.video.is_none() {
            return Ok(());
        }
        if self.confirmed || self.fallbacks.is_empty() {
            let feed = self.feed.as_ref().ok_or("the writer is closed")?;
            feed.push("vsrc", rgba, pts)?;
            if let Some(err) = feed.error() {
                return Err(err);
            }
            return Ok(());
        }
        if self.pending_video.len() < MAX_PENDING_VIDEO {
            self.pending_video.push((rgba.to_vec(), pts));
        }
        let step = self
            .feed
            .as_ref()
            .ok_or("the writer is closed")?
            .push("vsrc", rgba, pts)
            .and_then(|()| self.check_and_confirm_current());
        if let Err(err) = step {
            return self.try_fallbacks(err);
        }
        Ok(())
    }

    pub(super) fn audio(&mut self, pcm: &[f32], pts: Duration) -> Result<(), String> {
        if !self.audio {
            return Ok(());
        }
        // SAFETY: f32 has no padding; the same bytes, read as bytes.
        let bytes = unsafe {
            std::slice::from_raw_parts(pcm.as_ptr() as *const u8, std::mem::size_of_val(pcm))
        };
        if self.video.is_some() && !self.confirmed && !self.fallbacks.is_empty() {
            self.pending_audio.push((bytes.to_vec(), pts));
            let video_at_mux = self
                .feed
                .as_ref()
                .ok_or("the writer is closed")?
                .video_reached_mux();
            if !video_at_mux {
                // Keep early audio buffered until video reaches `mux` so a fallback restart never
                // loses audio written before the first video frame.
                return Ok(());
            }
            let step = (|| -> Result<(), String> {
                let feed = self.feed.as_ref().ok_or("the writer is closed")?;
                if !self.audio_pushed_to_current {
                    for (buf, t) in &self.pending_audio {
                        feed.push("asrc", buf, *t)?;
                    }
                    self.audio_pushed_to_current = true;
                } else {
                    feed.push("asrc", bytes, pts)?;
                }
                if feed.wait_for_playing(PLAYING_WAIT)? {
                    self.mark_confirmed();
                }
                Ok(())
            })();
            if let Err(err) = step {
                return self.try_fallbacks(err);
            }
            return Ok(());
        }
        let feed = self.feed.as_ref().ok_or("the writer is closed")?;
        feed.push("asrc", bytes, pts)?;
        if let Some(err) = feed.error() {
            return Err(err);
        }
        Ok(())
    }

    /// Timestamps come from the session (pauses already left out): nothing to stop here.
    pub(super) fn pause(&mut self, _paused: bool) {}

    /// Nothing to tell: dropping the feed stops the pipeline.
    pub(super) fn abandon(self) {}

    pub(super) fn finish(mut self) -> Result<(), String> {
        if self.audio && !self.audio_pushed_to_current && !self.pending_audio.is_empty() {
            let pending = std::mem::take(&mut self.pending_audio);
            if let Some(feed) = self.feed.as_ref() {
                for (bytes, pts) in pending {
                    feed.push("asrc", &bytes, pts)?;
                }
            }
        }
        match self.feed.take() {
            Some(feed) => feed.finish(CLOSE),
            None => Err("the writer is closed".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hd() -> VideoFmt {
        VideoFmt::of(1280, 720, 30)
    }

    #[test]
    fn x264_and_mp4_when_installed_else_vp8_and_webm_else_a_plain_message() {
        let all = |_: &str| true;
        assert_eq!(
            plan_with(all, true),
            Ok(Plan {
                ext: "mp4",
                h264: true
            })
        );
        let no_h264 = |e: &str| {
            !matches!(
                e,
                "x264enc" | "nvh264enc" | "vah264enc" | "vaapih264enc" | "qsvh264enc"
            )
        };
        assert_eq!(
            plan_with(no_h264, true),
            Ok(Plan {
                ext: "webm",
                h264: false
            })
        );
        assert_eq!(
            plan_with(no_h264, false),
            Ok(Plan {
                ext: "ogg",
                h264: false
            })
        );
        let nothing = |_: &str| false;
        // R04-71: the missing plugins are NAMED, in plain words
        assert_eq!(
            plan_with(nothing, true).unwrap_err(),
            "Recording needs GStreamer plugins: x264enc, mp4mux, opusenc"
        );
        let only_vp8_no_mux = |e: &str| matches!(e, "vp8enc" | "opusenc");
        assert_eq!(
            plan_with(only_vp8_no_mux, true).unwrap_err(),
            "Recording needs GStreamer plugins: webmmux"
        );
        assert!(plan_with(nothing, false).is_err());
        let no_opus = |e: &str| e != "opusenc";
        assert!(
            plan_with(no_opus, true).is_err(),
            "no sound codec, no recording"
        );
    }

    #[test]
    fn the_mp4_pipeline_is_fragmented_and_needs_no_h264parse() {
        let p = pipeline(Path::new("/t/rec.mp4"), Some(hd()), true, 4);
        assert!(p.contains("fragment-mode=first-moov-then-finalise"), "{p}");
        assert!(p.contains("x264enc") && !p.contains("h264parse"), "{p}");
        assert!(
            p.contains("opusenc") && p.contains("location=\"/t/rec.mp4\""),
            "{p}"
        );
        assert!(p.contains("width=1280,height=720,framerate=30/1"), "{p}");
    }

    /// R04-72: a picture over the limit is scaled in the pipeline (videoscale), not cut.
    #[test]
    fn a_big_picture_is_scaled_in_the_pipeline() {
        let big = VideoFmt::of(7680, 4320, 30);
        let p = pipeline(Path::new("/t/r.mp4"), Some(big), false, 4);
        assert!(p.contains("width=7680,height=4320"), "{p}");
        assert!(
            p.contains("videoscale ! video/x-raw,width=3840,height=2160"),
            "{p}"
        );
        let plain = pipeline(Path::new("/t/r.mp4"), Some(hd()), false, 4);
        assert!(!plain.contains("videoscale"), "{plain}");
        assert!(
            plain.contains("do-timestamp=false"),
            "the session's own times"
        );
    }

    #[test]
    fn the_webm_pipeline_has_an_explicit_bitrate_and_threads() {
        let p = pipeline(Path::new("/t/rec.webm"), Some(hd()), true, 3);
        let rate = RatePlan::for_video(hd());
        assert!(p.contains("webmmux") && p.contains("threads=3"), "{p}");
        assert!(p.contains("end-usage=vbr"), "{p}");
        assert!(
            p.contains(&format!("target-bitrate={}", rate.mean_bps)),
            "{p}"
        );
        assert!(p.contains(&format!("cq-level={}", rate.vp8_cq)), "{p}");
        assert!(p.contains("keyframe-max-dist=60"), "{p}");
    }

    /// R-17: x264 uses CRF (`pass=qual quantizer=`) with a VBV peak cap and 2 s GOP.
    #[test]
    fn r17_x264_uses_crf_with_vbv_cap_and_two_second_gop() {
        let f30 = VideoFmt::of(1920, 1080, 30);
        let r30 = RatePlan::for_video(f30);
        let p = pipeline(Path::new("/t/rec.mp4"), Some(f30), true, 4);
        assert!(p.contains("fragment-duration=2000"), "{p}");
        assert!(p.contains("pass=qual"), "{p}");
        assert!(p.contains(&format!("quantizer={}", r30.x264_crf)), "{p}");
        assert!(p.contains("key-int-max=60"), "{p}");
        assert!(
            p.contains(&format!("vbv-maxrate={}", r30.peak_bps / 1000)),
            "{p}"
        );
        // 60 fps -> 120-frame (2 s) GOP
        let f60 = VideoFmt::of(1920, 1080, 60);
        let p60 = pipeline(Path::new("/t/rec.mp4"), Some(f60), false, 4);
        assert!(p60.contains("key-int-max=120"), "{p60}");
    }

    /// R-17: hardware H.264 encoders are preferred in order with x264 software fallback.
    #[test]
    fn r17_hardware_h264_encoders_are_preferred_with_x264_fallback() {
        let all = |_: &str| true;
        assert_eq!(
            h264_candidates(all),
            vec![
                H264Enc::Nv,
                H264Enc::Va,
                H264Enc::Vaapi,
                H264Enc::Qsv,
                H264Enc::X264
            ]
        );
        // Without h264parse, hardware encoders are skipped and x264enc is used.
        let no_parse = |e: &str| e != "h264parse";
        assert_eq!(h264_candidates(no_parse), vec![H264Enc::X264]);
        // Only vah264enc + h264parse + mp4mux + opusenc still plans MP4.
        let va_only = |e: &str| matches!(e, "vah264enc" | "h264parse" | "mp4mux" | "opusenc");
        assert_eq!(
            plan_with(va_only, true),
            Ok(Plan {
                ext: "mp4",
                h264: true
            })
        );
        let p_nv = pipeline_with(Path::new("/t/r.mp4"), Some(hd()), false, 4, H264Enc::Nv);
        assert!(
            p_nv.contains("nvh264enc") && p_nv.contains("gop-size=60"),
            "{p_nv}"
        );
        let p_va = pipeline_with(Path::new("/t/r.mp4"), Some(hd()), false, 4, H264Enc::Va);
        assert!(
            p_va.contains("vah264enc") && p_va.contains("key-int-max=60"),
            "{p_va}"
        );
        let p_qsv = pipeline_with(Path::new("/t/r.mp4"), Some(hd()), false, 4, H264Enc::Qsv);
        assert!(
            p_qsv.contains("qsvh264enc") && p_qsv.contains("gop-size=60"),
            "{p_qsv}"
        );
    }

    /// R-17: a lower RecordScale inserts videoscale keeping full captured input (never crops).
    #[test]
    fn r17_lower_record_scale_inserts_videoscale_for_whole_area() {
        let q = super::super::RecordQuality {
            scale: super::super::RecordScale::P720,
            fps: super::super::RecordFps::Fps30,
            level: super::super::QualityLevel::Standard,
        };
        let vf = VideoFmt::with_quality(1920, 1080, q);
        let p = pipeline(Path::new("/t/r.mp4"), Some(vf), false, 4);
        assert!(p.contains("width=1920,height=1080"), "{p}");
        assert!(
            p.contains("videoscale ! video/x-raw,width=1280,height=720"),
            "{p}"
        );
    }

    #[test]
    fn audio_only_is_opus_in_ogg_and_a_quote_in_the_path_cannot_break_out() {
        let p = pipeline(Path::new("/t/a\"b.ogg"), None, true, 1);
        assert!(p.starts_with("oggmux") && !p.contains("vsrc"), "{p}");
        assert!(p.contains("location=\"/t/a\\\"b.ogg\""), "{p}");
    }

    /// 3 s of a moving pattern and a tone, in real time, then the file is read back with
    /// GStreamer's own discoverer (`--ignored`: needs GStreamer's plugins; run on the VMs).
    #[test]
    #[ignore = "needs GStreamer's encoders; run with --ignored"]
    fn a_real_recording_of_three_seconds_has_its_frames_and_sound() {
        // every container this PC has the plugins for: MP4 (x264), WebM (VP8), Ogg (audio only)
        let gst = Gst::get().expect("GStreamer");
        assert!(
            plan(true).is_ok() && plan(false).is_ok(),
            "this PC can record"
        );
        let cases = [
            (true, "mp4", gst.has("x264enc") && gst.has("mp4mux")),
            (true, "webm", gst.has("vp8enc") && gst.has("webmmux")),
            (false, "ogg", gst.has("oggmux")),
        ];
        for (video, ext, there) in cases {
            eprintln!("{ext}: elements present: {there}");
            if !there {
                continue;
            }
            let dir = std::env::temp_dir().join(format!("oc-enc-{}-{ext}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(format!("rec.{ext}"));
            // 3 s, stamped by the clip's own clock (no waiting)
            super::super::tests::write_clip(&path, video, 90).unwrap();
            let out = std::process::Command::new("gst-discoverer-1.0")
                .arg(&path)
                .output();
            let text =
                String::from_utf8_lossy(&out.expect("gst-discoverer-1.0").stdout).into_owned();
            eprintln!("{text}");
            assert!(text.contains("audio"), "{text}");
            if video {
                // 4:2:0 (players refuse 4:4:4 H.264) and one frame for every 1/30 s
                assert!(!text.contains("4:4:4"), "{text}");
                let probe = std::process::Command::new("ffprobe")
                    .args(["-v", "error", "-count_packets", "-select_streams", "v:0"])
                    .args(["-show_entries", "stream=nb_read_packets", "-of", "csv=p=0"])
                    .arg(&path)
                    .output()
                    .expect("ffprobe");
                let frames: u32 = String::from_utf8_lossy(&probe.stdout)
                    .trim()
                    .parse()
                    .unwrap();
                assert!(
                    (80..=95).contains(&frames),
                    "{frames} frames in 3 s at 30 fps"
                );
            }
            assert!(
                text.contains("Duration: 0:00:03") || text.contains("Duration: 0:00:02.9"),
                "{text}"
            );
            assert_eq!(text.contains("video"), video, "{text}");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// The decoded pictures of a file by this backend's own decoder: how many, whether any is not
    /// one flat colour, and whether the first is upright and unsheared (red over blue). `None`:
    /// no video stream.
    fn picture_of(path: &Path) -> Option<(u32, bool, bool)> {
        let gst = Gst::get()?;
        let dec = gst
            .decode(&decode_line(
                &quote_location(path),
                false,
                gst.has_audio(path),
            ))
            .ok()?;
        let (mut frames, mut varied, mut upright) = (0u32, false, false);
        let mut idle = std::time::Instant::now();
        while !dec.ended(false) && idle.elapsed() < STALL {
            let Some(s) = dec.pull(false, Duration::from_millis(20)) else {
                continue;
            };
            idle = std::time::Instant::now();
            frames += 1;
            let (w, h, _) = s.video_caps();
            varied |= s
                .bytes(|b| b.chunks(4).any(|p| p[..3] != b[..3]))
                .unwrap_or(false);
            if frames == 1 {
                upright = s
                    .bytes(|b| super::super::tests::red_over_blue(b, w as usize, h as usize))
                    .unwrap_or(false);
            }
        }
        (frames > 0).then_some((frames, varied, upright))
    }

    /// A file's length by decoding it with this backend's own decoder: from the first buffer's
    /// start to the last one's end.
    fn length_of(path: &Path) -> Option<Duration> {
        let gst = Gst::get()?;
        let audio = gst.has_audio(path);
        let dec = gst
            .decode(&decode_line(&quote_location(path), false, audio))
            .ok()?;
        let (mut first, mut last) = (None::<Duration>, Duration::ZERO);
        let mut idle = std::time::Instant::now();
        // both lanes together: a full queue on one must not stop the other
        while !(dec.ended(false) && (!audio || dec.ended(true))) && idle.elapsed() < STALL {
            for is_audio in [false, true] {
                let Some(s) = dec.pull(is_audio, Duration::from_millis(20)) else {
                    continue;
                };
                idle = std::time::Instant::now();
                let Some(t) = s.pts() else { continue };
                let len = match is_audio {
                    true => {
                        let frames = s.bytes(|b| b.len() / 8).unwrap_or(0) as u64;
                        Duration::from_nanos(frames * 1_000_000_000 / 48_000)
                    }
                    false => Duration::from_nanos(1_000_000_000 / u64::from(s.video_caps().2)),
                };
                first = Some(first.map_or(t, |f| f.min(t)));
                last = last.max(t + len);
            }
        }
        first.map(|f| last - f)
    }

    /// U05B-2: the real trim on this backend, for every container this PC can write and read.
    #[test]
    fn a_real_trim_keeps_the_range_and_leaves_the_original() {
        let Some(gst) = Gst::get().filter(|g| g.has("decodebin")) else {
            return eprintln!("no GStreamer decoders: the real trim was not run");
        };
        let cases = [
            (true, "mp4", gst.has("x264enc") && gst.has("mp4mux")),
            (true, "webm", gst.has("vp8enc") && gst.has("webmmux")),
            (false, "ogg", gst.has("oggmux") && gst.has("opusenc")),
        ];
        for (video, ext, there) in cases {
            match there && gst.has("opusenc") {
                true => super::super::tests::trim_a_real_clip(ext, video, length_of, picture_of),
                false => eprintln!("{ext}: plugins missing, the real trim was not run"),
            }
        }
    }

    /// R-17 fix round: x264enc pass=qual sets bitrate={peak_kbps} explicitly (not default 2048),
    /// every H.264 encoder disables B-frames, and launch strings contain no double-space runs.
    #[test]
    fn r17_gst_launch_string_sets_peak_bitrate_zero_bframes_and_clean_spacing() {
        let fhd = VideoFmt::of(1920, 1080, 30);
        let rate = RatePlan::for_video(fhd);
        let peak_kbps = rate.peak_bps / 1000;
        assert!(
            peak_kbps > 2048,
            "1080p30 peak must exceed x264enc's 2048 default"
        );

        let p_x264 = pipeline_with(Path::new("/t/r.mp4"), Some(fhd), true, 4, H264Enc::X264);
        assert!(p_x264.contains(&format!("bitrate={peak_kbps}")), "{p_x264}");
        assert!(p_x264.contains("bframes=0"), "{p_x264}");
        assert!(!p_x264.contains("  "), "no double spaces: {p_x264}");

        let p_nv = pipeline_with(Path::new("/t/r.mp4"), Some(fhd), false, 4, H264Enc::Nv);
        assert!(p_nv.contains("bframes=0"), "{p_nv}");
        assert!(!p_nv.contains("  "), "no double spaces: {p_nv}");

        let p_va = pipeline_with(Path::new("/t/r.mp4"), Some(fhd), false, 4, H264Enc::Va);
        assert!(p_va.contains("b-frames=0"), "{p_va}");
        assert!(!p_va.contains("  "), "no double spaces: {p_va}");

        let p_vaapi = pipeline_with(Path::new("/t/r.mp4"), Some(fhd), false, 4, H264Enc::Vaapi);
        assert!(p_vaapi.contains("max-bframes=0"), "{p_vaapi}");
        assert!(!p_vaapi.contains("  "), "no double spaces: {p_vaapi}");

        let p_qsv = pipeline_with(Path::new("/t/r.mp4"), Some(fhd), false, 4, H264Enc::Qsv);
        assert!(p_qsv.contains("b-frames=0"), "{p_qsv}");
        assert!(!p_qsv.contains("  "), "no double spaces: {p_qsv}");

        let p_webm = pipeline_with(Path::new("/t/r.webm"), Some(fhd), false, 4, H264Enc::X264);
        assert!(!p_webm.contains("  "), "no double spaces: {p_webm}");
    }

    /// R-17 fix round 2 (coreelements only): verifies `Feed`'s `venc:src` pad probe,
    /// `wait_for_video_at_mux`, `wait_for_playing`, and async `not-negotiated` bus error detection
    /// against real GStreamer without requiring external encoder plugins.
    #[test]
    fn r17_gst_core_probe_and_async_not_negotiated_bus_polling() {
        let Some(gst) = Gst::get().filter(|g| {
            g.has("fakesrc")
                && g.has("queue")
                && g.has("capsfilter")
                && g.has("identity")
                && g.has("fakesink")
        }) else {
            return eprintln!("GStreamer coreelements missing, not run");
        };

        // 1. Working pipeline: first buffer hits `venc:src` pad probe and pipeline reaches PLAYING.
        let ok_feed = gst
            .feed("fakesrc num-buffers=5 ! identity name=venc ! fakesink", &[])
            .expect("open working core pipeline");
        assert_eq!(
            ok_feed.wait_for_video_at_mux(Duration::from_secs(2)),
            Ok(true),
            "venc:src pad probe must observe the first buffer"
        );
        assert!(ok_feed.video_reached_mux());
        assert_eq!(
            ok_feed.wait_for_playing(Duration::from_secs(2)),
            Ok(true),
            "working pipeline must reach STATE_PLAYING"
        );
        drop(ok_feed);

        // 2. Broken caps pipeline: incompatible caps across a queue cause async not-negotiated
        // on the bus, which `wait_for_video_at_mux` / `wait_for_playing` must catch as `Err`.
        let bad_line = "fakesrc num-buffers=5 ! capsfilter caps=video/x-raw,format=RGBA ! queue ! capsfilter caps=video/x-raw,format=I420 ! identity name=venc ! fakesink";
        match gst.feed(bad_line, &[]) {
            Err(_) => {
                // Caught immediately during start.
            }
            Ok(bad_feed) => {
                let res = bad_feed.wait_for_video_at_mux(Duration::from_secs(2));
                assert!(
                    res.is_err(),
                    "async caps mismatch must surface as Err on bus polling, got {res:?}"
                );
                assert!(
                    !bad_feed.video_reached_mux(),
                    "broken pipeline must not fire venc:src probe"
                );
            }
        }
    }

    /// R-17 fix round 2: an async caps-negotiation failure (`not-negotiated` posted on the bus
    /// after `appsrc push` returned OK) triggers fallback to the next candidate; fallbacks stay
    /// alive until the first buffer reaches `mux` and the pipeline reaches `PLAYING`; and early
    /// audio pushed before the first video frame is preserved across the restart.
    #[test]
    fn r17_gst_caps_negotiation_fallback_preserves_early_audio_and_reaches_playing() {
        let Some(gst) =
            Gst::get().filter(|g| g.has("x264enc") && g.has("mp4mux") && g.has("opusenc"))
        else {
            return eprintln!("GStreamer x264enc/mp4mux/opusenc missing, not run");
        };
        let dir = std::env::temp_dir().join(format!("oc-r17-gst-fb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("rec.mp4");
        let fmt = VideoFmt::of(64, 64, 30);
        let good = pipeline_with(&out, Some(fmt), true, 2, H264Enc::X264);
        // Deliberately broken caps between queue and x264enc: parse_launch succeeds,
        // set_state(PLAYING) returns ASYNC, appsrc push returns OK while queued, and then
        // `not-negotiated` arrives asynchronously on the bus.
        let bad = good.replace(
            "video/x-raw,format=I420 ! queue ! x264enc",
            "video/x-raw,format=GRAY16_LE ! queue ! x264enc",
        );
        assert_ne!(bad, good);

        let mut imp = Imp::open_pipelines(
            gst,
            &out,
            Some(fmt),
            true,
            vec![("broken".into(), bad), ("x264enc".into(), good)],
        )
        .expect("open broken pipeline (async)");
        assert!(
            !imp.confirmed,
            "must not be confirmed before first buffer reaches mux + PLAYING"
        );
        assert_eq!(
            imp.fallbacks.len(),
            1,
            "fallback must remain queued before confirmation"
        );

        // Push early audio BEFORE any video frame arrives: must be buffered, not lost on restart.
        let pcm = vec![0.1f32; 960 * 2];
        imp.audio(&pcm, Duration::ZERO).expect("buffer early audio");
        assert!(!imp.confirmed);
        assert_eq!(imp.pending_audio.len(), 1);
        assert_eq!(imp.fallbacks.len(), 1);

        // Push first video frame: triggers async not-negotiated on broken pipeline, falls back to
        // x264enc, replays video + early audio, confirms mux probe + PLAYING, and clears fallbacks.
        let mut frame = vec![0u8; 64 * 64 * 4];
        for px in frame.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[200, 40, 40, 255]);
        }
        imp.video(&frame, Duration::ZERO)
            .expect("fallback to x264enc succeeds");
        assert!(
            imp.confirmed,
            "confirmed once first buffer reached mux and pipeline is PLAYING"
        );
        assert!(
            imp.fallbacks.is_empty(),
            "fallbacks cleared only after confirmation"
        );
        assert!(imp.pending_video.is_empty());
        assert!(imp.pending_audio.is_empty());

        // Write a few more frames + audio and finish cleanly.
        for i in 1..5u64 {
            let pts = Duration::from_millis(i * 33);
            imp.video(&frame, pts).expect("video frame");
            imp.audio(&pcm, pts).expect("audio chunk");
        }
        imp.finish().expect("finish mp4");

        let meta = std::fs::metadata(&out).expect("output mp4 exists");
        assert!(meta.len() > 0, "output mp4 must be non-empty");
        if gst.has("decodebin") {
            let line = decode_line(&quote_location(&out), false, true);
            let dec = gst.decode(&line).expect("decode output mp4");
            let mut got_audio = false;
            let mut got_video = false;
            while (!got_audio || !got_video) && (!dec.ended(true) || !dec.ended(false)) {
                if !got_audio && dec.pull(true, Duration::from_millis(200)).is_some() {
                    got_audio = true;
                }
                if !got_video && dec.pull(false, Duration::from_millis(200)).is_some() {
                    got_video = true;
                }
            }
            assert!(got_video, "fallback MP4 must contain video");
            assert!(got_audio, "fallback MP4 must preserve early audio");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
