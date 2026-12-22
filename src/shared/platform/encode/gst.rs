//! The Linux encoder: GStreamer `appsrc` -> convert -> encoder -> muxer -> `filesink`.
//! The sources are live and stamp each buffer as it arrives, and a paused pipeline's clock
//! stands still, so a pause leaves no gap. L3 / L4 (docs/internal/reports-060): `x264enc` needs
//! no `h264parse` for `mp4mux`; `mp4mux` fragments only with `first-moov-then-finalise` on
//! 1.20 (a crash leaves a playable file); `vp8enc` wants an explicit bitrate and threads.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::{FileSink, FromInPoint, Plan, RatePlan, Sink, VideoFmt, keyframe_interval};
use crate::shared::platform::gst::{Decode, Feed, Gst, Sample, cut_fraction, quote_location};

/// How long the file may stand still while it closes (a slow drive keeps it changing).
const CLOSE: Duration = Duration::from_secs(20);
/// Deadline for the first encoded video buffer to reach `mux` (or post a caps/encoder error).
const MUX_PROBE_WAIT: Duration = Duration::from_millis(500);
/// Deadline for the pipeline to reach `STATE_PLAYING` once muxer inputs are fed.
const PLAYING_WAIT: Duration = Duration::from_secs(2);
/// Byte cap on early RGBA video frames retained while waiting for the first buffer to reach `mux`
/// (~64 MiB; at least 1 frame is always kept so a fallback pipeline can replay it).
/// Byte cap on early audio held for the same replay (~8 MiB, about 40 s of 48 kHz stereo f32).
const MAX_PENDING_AUDIO_BYTES: usize = 8 * 1024 * 1024;
const MAX_PENDING_VIDEO_BYTES: usize = 64 * 1024 * 1024;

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
    /// Total RGBA bytes currently held in `pending_video`.
    pending_video_bytes: usize,
    /// True once we logged that `pending_video` hit `MAX_PENDING_VIDEO_BYTES`.
    pending_video_capped_logged: bool,
    /// Total bytes currently held in `pending_audio`.
    pending_audio_bytes: usize,
    /// Early audio buffers (raw F32LE bytes + pts) kept while `!confirmed && !fallbacks.is_empty()`
    /// so a fallback restart never loses audio written before video is confirmed.
    pending_audio: Vec<(Vec<u8>, Duration)>,
    /// True once `pending_audio` has been pushed to the active `feed`'s `asrc`.
    audio_pushed_to_current: bool,
    /// True once the first video buffer reached `mux` and the pipeline reached `STATE_PLAYING`.
    confirmed: bool,
    /// The sound lane was ended (`lane_ended`): nothing more can be pushed to it.
    audio_ended: bool,
    /// When the current pipeline was first asked whether its picture reached `mux`: the
    /// `MUX_PROBE_WAIT` is spent once per pipeline from here, not once per frame.
    probe_since: Option<std::time::Instant>,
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

/// The decode pipeline for the file at `loc` (quoted): appsink `vsink` (an RGBA picture, or
/// B, G, R, x when `bgrx`: what the writer takes as it is, so a trim swaps nothing) and
/// `asink` (F32 stereo 48 kHz sound), as far as the file has them.
fn decode_line(loc: &str, audio_only: bool, audio: bool, bgrx: bool) -> String {
    let format = if bgrx { "BGRx" } else { "RGBA" };
    let v_branch = &format!(
        "videoconvert ! video/x-raw,format={format} ! appsink name=vsink sync=false max-buffers=4"
    );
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

/// The front of a picture-only decode of `src`, up to raw pictures. A recording of this app is
/// H.264 in an MP4 or VP8 in a WebM, so its own demuxer and decoder are named, on ONE thread:
/// `decodebin` loads every plugin it tries (~170 MB resident) and a decoder's frame threads hold
/// several full pictures each (~150 MB more at 1080p). `any` asks for `decodebin` anyway: a file
/// of another kind, or a PC without those decoders.
fn picture_head(gst: &Gst, src: &Path, any: bool) -> String {
    let loc = quote_location(src);
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
    let has = |names: &[&str]| names.iter().all(|n| gst.has(n));
    match ext {
        "mp4" if !any && has(&["qtdemux", "avdec_h264"]) => {
            format!("filesrc location={loc} ! qtdemux name=d d.video_0 ! avdec_h264 max-threads=1")
        }
        "webm" if !any && has(&["matroskademux", "vp8dec"]) => {
            format!("filesrc location={loc} ! matroskademux name=d d.video_0 ! vp8dec threads=1")
        }
        _ => format!("filesrc location={loc} ! decodebin"),
    }
}

/// The GIF's decode line (picture only): scaled to `to` (`gif_clip::size` of the picture's own
/// size, so never enlarged, the ratio kept) BEFORE the RGBA convert, inside the pipeline, so a
/// full-size picture never reaches the app; one picture waits at the queue and one at the sink.
fn gif_decode_line(head: &str, (w, h): (u32, u32)) -> String {
    format!(
        "{head} ! queue max-size-buffers=2 ! videoscale ! \
         video/x-raw,width={w},height={h} ! videoconvert ! video/x-raw,format=RGBA ! \
         appsink name=vsink sync=false max-buffers=1"
    )
}

/// The size of the first picture of a decode of `head` (it stops after that one picture).
fn picture_size(gst: &'static Gst, head: &str) -> Option<(u32, u32)> {
    let line =
        format!("{head} ! queue max-size-buffers=1 ! appsink name=vsink sync=false max-buffers=1");
    let dec = gst.decode(&line).ok()?;
    let since = std::time::Instant::now();
    while since.elapsed() < STALL {
        if let Some(sample) = dec.pull(false, Duration::from_millis(200)) {
            let (w, h, _) = sample.video_caps();
            return Some((w.max(1), h.max(1)));
        }
        if dec.error().is_some() {
            break;
        }
    }
    None
}

const RATE: u128 = 48_000;

/// Nanoseconds of `f` sound frames at 48 kHz.
fn frames_ns(f: u128) -> u128 {
    f * 1_000_000_000 / RATE
}

/// Of a sound buffer starting at `t` with `frames` stereo frames: the frames to skip at its front
/// and the frame it is cut at (`take`, counted from its front) so only `[start, end)` is kept;
/// none when the buffer lies outside the range.
fn audio_cut(t: Duration, frames: u128, start: Duration, end: Duration) -> Option<(u128, u128)> {
    let (t0, t1) = (t.as_nanos(), t.as_nanos() + frames_ns(frames));
    let skip = start.as_nanos().saturating_sub(t0) * RATE / 1_000_000_000;
    let take = end.as_nanos().min(t1).saturating_sub(t0) * RATE / 1_000_000_000;
    (t1 > start.as_nanos() && take > skip && take <= frames).then_some((skip, take))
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
    let gst = Gst::get().ok_or("Recording needs GStreamer plugins: libgstreamer")?;
    let audio = audio_only || gst.has_audio(src);
    let line = decode_line(&quote_location(src), audio_only, audio, true);
    let dec = gst.decode(&line)?;
    // straight to the start (never a decode from the beginning of an hour): when the pipeline
    // cannot seek, it is read from the start and skipped by time stamps as before
    if !start.is_zero() && !dec.seek(start, Duration::from_secs(10)) {
        crate::log!("[opencircle] trim: no seek, decoding from the start");
    }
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
    let mut cut = FromInPoint::new(start);
    let want = fmt.map_or(0, |f| f.frame_bytes());
    let write = |sink: &mut Box<dyn Sink>, sample: Sample, at: Duration| {
        sample
            .bytes(|b| (b.len() >= want).then(|| sink.video_bgrx(&b[..want], at)))
            .flatten()
            .transpose()
    };

    let span = end.saturating_sub(start).as_secs_f64().max(0.001);
    let mut sound_out: u128 = 0;
    let mut ended = [false; 2];
    let has_both = audio && !audio_only;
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
        let (v_over, a_over) = (video.done || video.past, sound.done || sound.past);
        if v_over && a_over {
            break;
        }
        // a stream that ended long before the other: its source is ended so the muxer does not
        // wait for it (the stream tick of the Windows side)
        for (over, audio) in [(v_over, false), (a_over, true)] {
            if over && !ended[usize::from(audio)] && !(audio_only || !has_both) {
                ended[usize::from(audio)] = true;
                let other = if audio { &video } else { &sound };
                let at = other.held.as_ref().map_or(start, |(_, t)| *t);
                sink.lane_ended(audio, at);
            }
        }
        // the earlier of the two goes first (the muxer wants them interleaved); one alone is
        // written once the other has ended, or has been silent for ~200 ms (a stuck decode
        // must not hang the save)
        let take_video = match (&video.held, &sound.held) {
            (Some((_, tv)), Some((_, ta))) => tv <= ta,
            (Some(_), None) if sound.done || sound.past || waited >= 4 => true,
            (None, Some(_)) if video.done || video.past || waited >= 4 => false,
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
            let (len, fps) = (sample.duration(), sample.video_caps().2);
            for (sample, at) in cut.push(sample, t, len, fps).into_iter().flatten() {
                write(&mut sink, sample, at)?;
                progress((at.as_secs_f64() / span).clamp(0.0, 0.99) as f32);
            }
        } else {
            // 8 bytes a stereo frame; cut the buffer to the range by whole frames
            let frames = sample.bytes(|b| b.len() / 8).unwrap_or(0) as u128;
            if let Some((skip, take)) = audio_cut(t, frames, start, end) {
                let pcm = sample
                    .bytes(|b| {
                        b.as_chunks::<4>().0[skip as usize * 2..take as usize * 2]
                            .iter()
                            .map(|c| f32::from_le_bytes(*c))
                            .collect::<Vec<f32>>()
                    })
                    .ok_or("a sound buffer could not be read")?;
                sink.audio(&pcm, Duration::from_nanos(frames_ns(sound_out) as u64))?;
                sound_out += take - skip;
                if audio_only {
                    progress(
                        (t.saturating_sub(start).as_secs_f64() / span).clamp(0.0, 0.99) as f32,
                    );
                }
            }
        }
    }
    if let Some((sample, at)) = cut.end() {
        write(&mut sink, sample, at)?;
    }
    sink.finish()?;
    progress(1.0);
    Ok(())
}

/// Every picture of `src` in `[start, end)` as RGBA (`each(rgba, width, height, time since start)`),
/// decoded in order; `each` failing or `cancel` raised ends it. (R-18: the GIF's source.)
pub(super) fn frames(
    src: &Path,
    start: Duration,
    end: Duration,
    cancel: &AtomicBool,
    each: super::gif_clip::Each,
) -> Result<(), String> {
    let gst = Gst::get().ok_or("Recording needs GStreamer plugins: libgstreamer")?;
    let own = picture_head(gst, src, false);
    let (head, (w, h)) = match picture_size(gst, &own) {
        Some(size) => (own, size),
        None => {
            let any = picture_head(gst, src, true);
            let size = picture_size(gst, &any)
                .ok_or_else(|| gst.no_picture_text(src, "the recording gave no picture"))?;
            (any, size)
        }
    };
    let dec = gst.decode(&gif_decode_line(&head, super::gif_clip::size(w, h)))?;
    if !start.is_zero() && !dec.seek(start, Duration::from_secs(10)) {
        crate::log!("[opencircle] gif: no seek, decoding from the start");
    }
    let mut video = Lane {
        held: None,
        done: false,
        past: false,
    };
    let mut any = false;
    let mut cut = FromInPoint::new(start);
    let mut give = |sample: Sample, at: Duration| -> Result<(), String> {
        let (w, h, _) = sample.video_caps();
        let want = w as usize * h as usize * 4;
        sample
            .bytes(|b| match b.len() >= want && want > 0 {
                true => each(&b[..want], w, h, at),
                false => Err("a picture of the recording could not be read".to_string()),
            })
            .ok_or("a picture of the recording could not be read")??;
        any = true;
        Ok(())
    };
    let mut last_data = std::time::Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        video.fill(&dec, false)?;
        let Some((sample, t)) = video.held.take() else {
            match video.done {
                true => break,
                false if last_data.elapsed() > STALL => {
                    return Err(gst.no_picture_text(src, "the recording gave no picture"));
                }
                false => continue,
            }
        };
        last_data = std::time::Instant::now();
        if t >= end {
            break;
        }
        let (len, fps) = (sample.duration(), sample.video_caps().2);
        for (sample, at) in cut.push(sample, t, len, fps).into_iter().flatten() {
            give(sample, at)?;
        }
    }
    if let Some((sample, at)) = cut.end() {
        give(sample, at)?;
    }
    match any {
        true => Ok(()),
        false => Err(gst.no_picture_text(src, "the recording gave no picture")),
    }
}

/// The muxer element (with its options) the extension `ext` of a file written here picks.
fn muxer(ext: &str) -> &'static str {
    match ext {
        // 2 s fragment duration aligns with the 2 s keyframe interval so every fragment starts on IDR.
        "mp4" => "mp4mux name=mux fragment-duration=2000 fragment-mode=first-moov-then-finalise",
        "webm" => "webmmux name=mux",
        _ => "oggmux name=mux",
    }
}

/// The demuxer a file written here is read with (its extension), or why it cannot be cut.
fn demuxer_of(ext: &str) -> Result<&'static str, String> {
    match ext {
        "mp4" | "m4a" | "mov" => Ok("qtdemux"),
        "webm" | "mkv" => Ok("matroskademux"),
        "ogg" => Ok("oggdemux"),
        _ => Err(format!(
            "a .{ext} recording cannot be cut without re-encoding"
        )),
    }
}

/// Why a file with extension `ext` cannot be written with a picture, or `Ok`: only the
/// containers the pipelines below have an encoder for (MP4 with H.264, WebM with VP8); any other
/// name used to get an Ogg muxer a picture could not be muxed into, which stalled the export.
fn writable_with_picture(ext: &str, video: bool) -> Result<(), String> {
    match (video, ext) {
        (true, "mp4" | "webm") | (false, _) => Ok(()),
        (true, _) => Err(format!(
            "a .{ext} file cannot hold a picture: use .mp4 or .webm"
        )),
    }
}

/// Names the plugins of `needs` that `has` does not know.
fn need(has: &impl Fn(&str) -> bool, needs: &[&str]) -> Result<(), String> {
    let missing: Vec<&str> = needs.iter().copied().filter(|n| !has(n)).collect();
    match missing.is_empty() {
        true => Ok(()),
        false => Err(format!(
            "Cutting needs GStreamer plugins: {}",
            missing.join(", ")
        )),
    }
}

/// The first half of a stream copy: the file's demuxer into one appsink per stream (`vsink`,
/// `asink`) that hands out the COMPRESSED buffers as they are. No parser, decoder, encoder or
/// converter. (The muxer is a second pipeline, `copy_mux_line`, fed from these: a seek of the
/// demuxer then never reaches the muxer, which would have written the preroll before it.)
fn copy_demux_line(
    has: impl Fn(&str) -> bool,
    src: &Path,
    ext: &str,
    audio_only: bool,
    audio: bool,
) -> Result<String, String> {
    let demux = demuxer_of(ext)?;
    need(&has, &[demux, "queue", "appsink"])?;
    let head = format!("filesrc location={} ! {demux} name=d", quote_location(src));
    // a queue of its own (no limit) in front of each sink: the demuxer pushes the streams one
    // after the other from one thread, so a sink that waits for its first buffer (preroll) would
    // block it while the other stream's sink waits for ITS first one
    let sink = |name: &str| {
        format!(
            "queue max-size-buffers=0 max-size-bytes=0 max-size-time=0 ! appsink name={name} sync=false async=false"
        )
    };
    Ok(match (audio_only, audio) {
        // the sound's own pad: a picture file's first pad is its picture (an ogg file's one pad
        // has a serial for its name)
        (true, _) if demux == "oggdemux" => format!("{head} d. ! {}", sink("asink")),
        (true, _) => format!("{head} d.audio_0 ! {}", sink("asink")),
        (false, true) => format!(
            "{head} d.video_0 ! {} d.audio_0 ! {}",
            sink("vsink"),
            sink("asink")
        ),
        (false, false) => format!("{head} d.video_0 ! {}", sink("vsink")),
    })
}

/// The length of a recording whose header does not say it (a `.webm`, an MP4 that was never
/// finalised): its demuxer's compressed buffers are read to the end (no decoder, no converter)
/// and the last time stamp is the length, a frame short at most. `None`: nothing could be read.
pub(super) fn length_of(src: &Path) -> Option<Duration> {
    let gst = Gst::get()?;
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
    let sound = matches!(ext, "ogg" | "m4a");
    let line = copy_demux_line(|e| gst.has(e), src, ext, sound, sound).ok()?;
    let dec = gst.decode(&line).ok()?;
    let (mut last, mut seen) = (None, std::time::Instant::now());
    while seen.elapsed() < STALL {
        match dec.pull(sound, Duration::from_millis(50)) {
            Some(sample) => {
                last = last.max(sample.pts());
                seen = std::time::Instant::now();
            }
            None if dec.ended(sound) || dec.error().is_some() => break,
            None => {}
        }
    }
    last.filter(|d| !d.is_zero())
}

/// The second half: one appsrc per stream, with the caps the demuxer gave, into the container's
/// muxer and the file `dst` (each stream asks the muxer for its own pad by name: an unnamed
/// request takes the first template whatever the caps).
fn copy_mux_line(
    has: impl Fn(&str) -> bool,
    dst: &Path,
    video_caps: Option<&str>,
    audio_caps: Option<&str>,
) -> Result<String, String> {
    let ext = dst.extension().and_then(|e| e.to_str()).unwrap_or("");
    demuxer_of(ext)?;
    let mux = muxer(ext);
    need(&has, &[mux.split(' ').next().unwrap_or(mux), "appsrc"])?;
    // Opus taken out of an MP4 / WebM has no stream headers, which an Ogg file starts with
    let with_headers = audio_caps
        .filter(|_| ext == "ogg")
        .and_then(opus_headers_caps);
    let audio_caps = with_headers.as_deref().or(audio_caps);
    let file = dst
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let mut line = format!("{mux} ! filesink location=\"{file}\"");
    let src = |name: &str, caps: &str, pad: &str| {
        let caps = caps.replace('\\', "\\\\").replace('"', "\\\"");
        format!(
            " appsrc name={name} is-live=false do-timestamp=false format=time block=true \
             max-bytes=0 max-buffers=0 max-time=0 caps=\"{caps}\" ! \
             queue max-size-buffers=0 max-size-bytes=0 max-size-time=0 ! mux.{pad}"
        )
    };
    if let Some(c) = video_caps {
        line += &src("vsrc", c, "video_%u");
    }
    if let Some(c) = audio_caps {
        line += &src("asrc", c, "audio_%u");
    }
    Ok(line)
}

/// The two header packets an Ogg Opus stream starts with (OpusHead, OpusTags), built from the
/// caps of an Opus stream that came without them (out of an MP4 / WebM), added to those caps as
/// `streamheader`; none when the caps are not Opus or already have them.
fn opus_headers_caps(caps: &str) -> Option<String> {
    let num = |key: &str| -> Option<u32> {
        // (" rate=" only: not the end of "bitrate=")
        let at = caps.find(&format!(" {key}=(int)"))? + key.len() + 7;
        caps[at..]
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()
    };
    if !caps.starts_with("audio/x-opus") || caps.contains("streamheader") {
        return None;
    }
    let (rate, channels) = (num("rate").unwrap_or(48_000), num("channels").unwrap_or(2));
    let mut head = b"OpusHead".to_vec();
    head.extend([1, channels as u8]);
    head.extend(312u16.to_le_bytes()); // the encoder's usual pre-skip
    head.extend(rate.to_le_bytes());
    head.extend(0i16.to_le_bytes());
    head.push(0); // mapping family 0: mono or stereo
    let vendor = b"OpenCircle";
    let mut tags = b"OpusTags".to_vec();
    tags.extend((vendor.len() as u32).to_le_bytes());
    tags.extend(vendor);
    tags.extend(0u32.to_le_bytes());
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    Some(format!(
        "{caps}, streamheader=(buffer)<{}, {}>",
        hex(&head),
        hex(&tags)
    ))
}

/// Whether a stream copy carries the sound: a sound alone always, a picture's only when the file
/// has one and the copy is not "without sound" (R-18: then the sound is never even looked for).
fn wants_audio(audio_only: bool, no_sound: bool, file_has: impl FnOnce() -> bool) -> bool {
    audio_only || (!no_sound && file_has())
}

/// The time of the last keyframe at or before `start`, found by reading the picture's
/// compressed stream from the start (no seek: for a file the demuxer cannot seek in).
/// `Err("cancelled")` when `cancel` is raised.
fn key_before(
    gst: &'static Gst,
    src: &Path,
    ext: &str,
    start: Duration,
    cancel: &AtomicBool,
) -> Result<Option<Duration>, String> {
    let line = copy_demux_line(|e| gst.has(e), src, ext, false, false)?;
    let dec = gst.decode(&line)?;
    let (mut key, mut idle) = (None, std::time::Instant::now());
    while !dec.ended(false) && idle.elapsed() < STALL {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let Some(s) = dec.pull(false, Duration::from_millis(20)) else {
            continue;
        };
        idle = std::time::Instant::now();
        let Some(t) = s.pts() else { continue };
        if t > start {
            break;
        }
        if !s.is_delta() {
            key = Some(t);
        }
    }
    Ok(key)
}

/// Whether `src` is an MP4 that was never finished: it has `moof` fragments and its last 16
/// bytes are not the `mfro` box that closes an `mfra` index. A crash leftover of the recorder is
/// the first fragment's `moov`, then `moof` fragments, no index: a seek in it lands on the second
/// fragment whatever the time. Not unfinished: a file without fragments (the recorder's own
/// finished files are ftyp, mdat, moov), one that ends with `mfro`, anything unreadable.
fn mp4_unfinished(src: &Path) -> bool {
    std::fs::File::open(src).is_ok_and(|mut f| unfinished_in(&mut f))
}

fn unfinished_in(f: &mut (impl std::io::Read + std::io::Seek)) -> bool {
    use std::io::SeekFrom;
    let mut tail = [0u8; 16];
    if f.seek(SeekFrom::End(-16)).is_ok()
        && f.read_exact(&mut tail).is_ok()
        && &tail[4..8] == b"mfro"
    {
        return false;
    }
    let mut at = 0u64;
    for _ in 0..64 {
        let mut h = [0u8; 16];
        if f.seek(SeekFrom::Start(at)).is_err() || f.read(&mut h).unwrap_or(0) < 16 {
            return false;
        }
        if &h[4..8] == b"moof" {
            return true;
        }
        let size = match u32::from_be_bytes([h[0], h[1], h[2], h[3]]) {
            1 => u64::from_be_bytes(h[8..16].try_into().expect("8 bytes")),
            n => u64::from(n),
        };
        // (size 0: the box runs to the end of the file; under 8: not a box)
        match at.checked_add(size) {
            Some(next) if size >= 8 => at = next,
            _ => return false,
        }
    }
    false
}

/// Cuts `[start, end]` by copying the compressed streams (no encoder, no decoder): the demuxer
/// is moved to the keyframe at or before `start` and stopped at `end`, its buffers are written to
/// the same container again with their times moved so the file starts at 0.
#[allow(clippy::too_many_arguments)]
pub(super) fn trim_copy(
    src: &Path,
    dst: &Path,
    start: Duration,
    end: Duration,
    audio_only: bool,
    no_sound: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    let gst = Gst::get().ok_or("Recording needs GStreamer plugins: libgstreamer")?;
    let audio = wants_audio(audio_only, no_sound, || gst.has_audio(src));
    // the demuxer is the SOURCE's (a sound taken out of an .mp4 into an .ogg is read by qtdemux)
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
    let line = copy_demux_line(|e| gst.has(e), src, ext, audio_only, audio)?;
    let check = || match cancel.load(Ordering::Relaxed) {
        true => Err("cancelled".to_string()),
        false => Ok(()),
    };
    // `floor`: the keyframe to begin on when the demuxer could not seek to the in-point (a
    // fragmented file that was never finished lands on its second fragment whatever the
    // in-point): then the file is read from its start and the pictures before it are dropped
    let mut floor: Option<Duration> = None;
    // (a file that was never finished is known beforehand; any other that did not seek well
    // is found out below, by its first picture)
    if !audio_only && start > Duration::ZERO && ext == "mp4" && mp4_unfinished(src) {
        floor = key_before(gst, src, ext, start, cancel)?;
    }
    let (dec, mut video, mut sound, v_caps, a_caps, base) = loop {
        let dec = gst.decode(&line)?;
        if floor.is_none() {
            dec.seek_cut(start, end, Duration::from_secs(10), cancel)?;
        }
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
        progress(0.0);
        // the first buffer of each stream: its caps build the muxer side, and the picture's
        // time is where the file starts (the keyframe at or before `start`)
        let mut since = std::time::Instant::now();
        let caps_of = |lane: &Lane| lane.held.as_ref().and_then(|(s, _)| s.caps_text());
        let (mut v_caps, mut a_caps) = (None, None);
        while (video.held.is_none() && !video.done) || (sound.held.is_none() && !sound.done) {
            check()?;
            video.fill(&dec, false)?;
            sound.fill(&dec, true)?;
            v_caps = v_caps.or_else(|| caps_of(&video));
            a_caps = a_caps.or_else(|| caps_of(&sound));
            // the demuxer may hand out a frame or two from before the keyframe: a copy begins
            // on the keyframe itself
            if video
                .held
                .as_ref()
                .is_some_and(|(s, t)| s.is_delta() || floor.is_some_and(|k| *t < k))
            {
                video.held = None;
                since = std::time::Instant::now();
            }
            // a sound alone has no keyframes: its copy begins at the in-point (the demuxer
            // starts on the page before it)
            if audio_only && sound.held.as_ref().is_some_and(|(_, t)| *t < start) {
                sound.held = None;
            }
            if since.elapsed() > STALL {
                return Err("the recording gave no data to copy".into());
            }
        }
        let base = match audio_only {
            true => sound.held.as_ref().map(|(_, t)| *t),
            false => video.held.as_ref().map(|(_, t)| *t),
        }
        .ok_or("the recording has nothing to copy")?;
        // a picture that begins after the in-point was not the keyframe before it
        if floor.is_none()
            && !audio_only
            && base > start
            && let Some(key) = key_before(gst, src, ext, start, cancel)?.filter(|k| *k < base)
        {
            floor = Some(key);
            continue;
        }
        break (dec, video, sound, v_caps, a_caps, base);
    };
    let mux = copy_mux_line(|e| gst.has(e), dst, v_caps.as_deref(), a_caps.as_deref())?;
    let names: &[&'static str] = match (v_caps.is_some(), a_caps.is_some()) {
        (true, true) => &["vsrc", "asrc"],
        (true, false) => &["vsrc"],
        _ => &["asrc"],
    };
    let feed = gst.feed(&mux, names)?;
    // Where the file's own time 0 lies: the first picture's presentation time, or its decode
    // time when that is earlier (pictures decoded before they are shown), so a decode time never
    // has to go below 0 and its distance from the presentation time stays.
    let shift = match audio_only {
        true => base,
        false => video
            .held
            .as_ref()
            .and_then(|(s, _)| s.dts())
            .map_or(base, |d| d.min(base)),
    };
    let (base_ns, end_ns) = (base.as_nanos() as i64, end.as_nanos() as i64);
    let mut ended = [false; 2];
    let mut waited = 0;
    let mut last_data = std::time::Instant::now();
    loop {
        check()?;
        video.fill(&dec, false)?;
        sound.fill(&dec, true)?;
        if video.held.is_some() || sound.held.is_some() {
            last_data = std::time::Instant::now();
        }
        let (v_over, a_over) = (video.done || video.past, sound.done || sound.past);
        if v_over && a_over {
            break;
        }
        // a stream that is over has its source ended: the muxer does not wait for it
        for (over, audio_lane, name) in [(v_over, false, "vsrc"), (a_over, true, "asrc")] {
            if over && !ended[usize::from(audio_lane)] && names.contains(&name) {
                ended[usize::from(audio_lane)] = true;
                feed.end(name);
            }
        }
        let take_video = match (&video.held, &sound.held) {
            (Some((_, tv)), Some((_, ta))) => tv <= ta,
            (Some(_), None) if sound.done || sound.past || waited >= 4 => true,
            (None, Some(_)) if video.done || video.past || waited >= 4 => false,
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
        // the sound before the first picture is not part of the copy
        if !take_video && !audio_only && t < base {
            continue;
        }
        feed.push_sample(if take_video { "vsrc" } else { "asrc" }, &sample, shift)?;
        progress(cut_fraction(base_ns, t.as_nanos() as i64, end_ns));
    }
    feed.finish_unless(CLOSE, cancel, dst)?;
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
    let mux = muxer(ext);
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
             caps=video/x-raw,format=BGRx,width={},height={},framerate={}/1 ! queue ! videoconvert n-threads={threads} ! \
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

/// How long `bytes` of the recorder's sound last (F32 stereo at 48 kHz: 8 bytes a frame).
fn sound_len(bytes: &[u8]) -> Duration {
    Duration::from_nanos(bytes.len() as u64 / 8 * 1_000_000_000 / 48_000)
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
        writable_with_picture(
            path.extension().and_then(|e| e.to_str()).unwrap_or(""),
            video.is_some(),
        )?;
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
                        pending_video_bytes: 0,
                        pending_video_capped_logged: false,
                        pending_audio_bytes: 0,
                        pending_audio: Vec::new(),
                        audio_pushed_to_current: false,
                        confirmed,
                        audio_ended: false,
                        probe_since: None,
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
        self.pending_video_bytes = 0;
        self.pending_audio.clear();
        self.pending_audio_bytes = 0;
    }

    /// Retains early audio for fallback replay while within `MAX_PENDING_AUDIO_BYTES` (the oldest is
    /// kept; later buffers beyond the cap are dropped, a short gap in the fallback's sound).
    fn buffer_pending_audio(&mut self, bytes: &[u8], pts: Duration) -> bool {
        if self.pending_audio_bytes.saturating_add(bytes.len()) > MAX_PENDING_AUDIO_BYTES {
            return false;
        }
        self.pending_audio_bytes += bytes.len();
        self.pending_audio.push((bytes.to_vec(), pts));
        true
    }

    /// Note: a fallback's file starts with the held frames and then jumps to the next live frame
    /// (frames dropped past the cap are not replayed), a short freeze at the start.
    ///
    /// Retains an early RGBA frame for fallback replay if within `MAX_PENDING_VIDEO_BYTES`
    /// (always keeping at least 1 frame). Drops frames beyond the cap and logs once.
    fn buffer_pending_video(&mut self, rgba: &[u8], pts: Duration) -> bool {
        let within_cap = self.pending_video.is_empty()
            || self.pending_video_bytes.saturating_add(rgba.len()) <= MAX_PENDING_VIDEO_BYTES;
        if within_cap {
            self.pending_video_bytes = self.pending_video_bytes.saturating_add(rgba.len());
            self.pending_video.push((rgba.to_vec(), pts));
            true
        } else {
            if !self.pending_video_capped_logged {
                self.pending_video_capped_logged = true;
                crate::log!(
                    "[opencircle] recording: pre-confirmation video buffer hit {} MB cap ({} frames held); dropping further held frames until encoder confirms",
                    MAX_PENDING_VIDEO_BYTES / (1024 * 1024),
                    self.pending_video.len(),
                );
            }
            false
        }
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
                // the wait is spent once: later frames only look (an encoder with frames of
                // latency would otherwise hold the capture for half a second a frame)
                let since = *self.probe_since.get_or_insert_with(std::time::Instant::now);
                feed.wait_for_video_at_mux(MUX_PROBE_WAIT.saturating_sub(since.elapsed()))?
            }
        };
        if !video_at_mux {
            return Ok(());
        }
        if self.audio {
            if !self.audio_pushed_to_current && !self.pending_audio.is_empty() {
                self.push_pending_audio()?;
                self.audio_pushed_to_current = true;
                if self.audio_ended {
                    self.lane_ended(true, Duration::ZERO);
                }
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

    /// How long one picture lasts (the muxer closes the last one with it).
    fn frame_len(&self) -> Duration {
        self.video.map_or(Duration::ZERO, |v| {
            Duration::from_nanos(1_000_000_000 / u64::from(v.fps.max(1)))
        })
    }

    /// Pushes the held sound to the current pipeline.
    fn push_pending_audio(&self) -> Result<(), String> {
        let feed = self.feed.as_ref().ok_or("the writer is closed")?;
        for (bytes, pts) in &self.pending_audio {
            feed.push("asrc", bytes, *pts, sound_len(bytes))?;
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
            self.probe_since = None;
            match gst.feed(&line, names) {
                Ok(feed) => {
                    self.feed = Some(feed);
                    let mut push_err = None;
                    for (frame, pts) in &self.pending_video {
                        if let Err(why) = self.feed.as_ref().ok_or("the writer is closed")?.push(
                            "vsrc",
                            frame,
                            *pts,
                            self.frame_len(),
                        ) {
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

    /// A picture as R, G, B, A: swapped to the B, G, R, x the writer takes (the screen's own
    /// frames come as `video_bgrx`, never through here).
    pub(super) fn video(&mut self, rgba: &[u8], pts: Duration) -> Result<(), String> {
        if self.video.is_none() {
            return Ok(());
        }
        let mut bgrx = rgba.to_vec();
        crate::shared::platform::audio::player::bgrx_to_rgba(&mut bgrx);
        self.video_bgrx(&bgrx, pts)
    }

    /// A picture as B, G, R, x, straight to the encoder's converter: no swap on the way.
    pub(super) fn video_bgrx(&mut self, bgrx: &[u8], pts: Duration) -> Result<(), String> {
        if self.video.is_none() {
            return Ok(());
        }
        if self.confirmed || self.fallbacks.is_empty() {
            let feed = self.feed.as_ref().ok_or("the writer is closed")?;
            feed.push("vsrc", bgrx, pts, self.frame_len())?;
            if let Some(err) = feed.error() {
                return Err(err);
            }
            return Ok(());
        }
        self.buffer_pending_video(bgrx, pts);
        let step = self
            .feed
            .as_ref()
            .ok_or("the writer is closed")?
            .push("vsrc", bgrx, pts, self.frame_len())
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
            self.buffer_pending_audio(bytes, pts);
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
                        feed.push("asrc", buf, *t, sound_len(buf))?;
                    }
                    self.audio_pushed_to_current = true;
                } else {
                    feed.push("asrc", bytes, pts, sound_len(bytes))?;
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
        feed.push("asrc", bytes, pts, sound_len(bytes))?;
        if let Some(err) = feed.error() {
            return Err(err);
        }
        Ok(())
    }

    /// Timestamps come from the session (pauses already left out): nothing to stop here.
    pub(super) fn pause(&mut self, _paused: bool) {}

    /// That source has nothing more: it is ended, the muxer stops waiting for it.
    pub(super) fn lane_ended(&mut self, audio: bool, _at: Duration) {
        self.audio_ended |= audio;
        // the sound held back for a fallback goes in before its lane is closed: an ended lane
        // that never got a buffer leaves a track the file cannot be opened with
        if audio && self.audio && !self.audio_pushed_to_current {
            match self.push_pending_audio() {
                Ok(()) => self.audio_pushed_to_current = true,
                // (`finish` tries again and reports it)
                Err(why) => crate::log!(
                    "[opencircle] recording: the held sound could not be written before its lane ended: {why}"
                ),
            }
        }
        let Some(feed) = &self.feed else { return };
        match (audio, self.audio, self.video.is_some()) {
            (true, true, _) => feed.end("asrc"),
            (false, _, true) => feed.end("vsrc"),
            _ => {}
        }
    }

    /// Nothing to tell: dropping the feed stops the pipeline.
    pub(super) fn abandon(self) {}

    pub(super) fn finish(mut self) -> Result<(), String> {
        // a push that fails (the sound lane was ended while its sound was held) must not keep
        // the end of stream from the muxer: the file would be empty
        let mut first_err = None;
        if self.audio && !self.audio_pushed_to_current {
            let pending = std::mem::take(&mut self.pending_audio);
            self.pending_audio_bytes = 0;
            if let Some(feed) = self.feed.as_ref() {
                for (bytes, pts) in pending {
                    if let Err(why) = feed.push("asrc", &bytes, pts, sound_len(&bytes)) {
                        first_err = Some(why);
                        break;
                    }
                }
                // (a lane that was ended while its sound was held still gets the sound first)
                if first_err.is_none() && self.audio_ended {
                    feed.end("asrc");
                }
            }
        }
        let done = match self.feed.take() {
            Some(feed) => feed.finish(CLOSE, &self.path),
            None => Err("the writer is closed".into()),
        };
        match first_err {
            Some(why) => done.and(Err(why)),
            None => done,
        }
    }
}

#[cfg(test)]
mod tests {
    /// A picture is never written into a container without an encoder for it (the export hung
    /// on a name without an extension): refused at once, before any pipeline is built.
    #[test]
    fn a1_a_picture_needs_a_container_that_holds_it() {
        assert!(super::writable_with_picture("mp4", true).is_ok());
        assert!(super::writable_with_picture("webm", true).is_ok());
        assert!(super::writable_with_picture("ogg", false).is_ok());
        for ext in ["", "ogg", "m4a", "bin"] {
            assert!(super::writable_with_picture(ext, true).is_err(), "{ext:?}");
        }
    }

    use super::*;

    fn hd() -> VideoFmt {
        VideoFmt::of(1280, 720, 30)
    }

    const CODECS: [&str; 5] = ["enc", "decodebin", "avdec", "videoconvert", "audioconvert"];

    /// R-16: a copy of every container is demuxer -> appsinks, appsrcs -> muxer only: nothing
    /// that decodes, encodes or converts, whatever the container.
    #[test]
    fn r16_the_copy_pipelines_have_no_encoder_decoder_or_converter() {
        let all = |_: &str| true;
        let caps = "video/x-h264, stream-format=(string)avc";
        for (ext, audio_only, audio) in [
            ("mp4", false, true),
            ("mp4", false, false),
            ("webm", false, true),
            ("ogg", true, true),
        ] {
            let dec = copy_demux_line(all, Path::new("/s/in"), ext, audio_only, audio).unwrap();
            let mux = copy_mux_line(
                all,
                Path::new(&format!("/d/o.{ext}")),
                (!audio_only).then_some(caps),
                audio.then_some("audio/x-opus"),
            )
            .unwrap();
            for line in [&dec, &mux] {
                for word in CODECS {
                    assert!(!line.contains(word), "{word} in {line}");
                }
            }
            assert!(
                dec.contains("demux") && mux.contains("mux name=mux"),
                "{dec} / {mux}"
            );
            assert_eq!(dec.contains("d.audio_0"), audio && !audio_only, "{dec}");
            // each stream asks the muxer for ITS pad by name: an unnamed request takes the first
            // template whatever the caps, and the picture then cannot link ("not-linked")
            assert_eq!(mux.contains("mux.video_%u"), !audio_only, "{mux}");
            assert_eq!(mux.contains("mux.audio_%u"), audio, "{mux}");
            assert!(
                mux.contains("caps=\""),
                "the demuxer's caps are the source's: {mux}"
            );
        }
    }

    #[test]
    fn r16_a_missing_demuxer_is_named_and_an_unknown_container_is_refused() {
        let no_qt = |e: &str| e != "qtdemux";
        let why = copy_demux_line(no_qt, Path::new("/i.mp4"), "mp4", false, true);
        assert_eq!(why.unwrap_err(), "Cutting needs GStreamer plugins: qtdemux");
        let all = |_: &str| true;
        assert!(copy_demux_line(all, Path::new("/i.avi"), "avi", false, true).is_err());
        assert!(copy_mux_line(all, Path::new("/o.avi"), None, None).is_err());
    }

    /// P-10 follow-up: the sound kept of `[0.5 s, 1.5 s)` of buffers of any size, and the pictures
    /// kept of the same range at 30 fps, are the same length within one picture.
    #[test]
    fn p10_the_sound_and_the_picture_kept_have_the_same_length() {
        let (start, end) = (Duration::from_millis(500), Duration::from_millis(1500));
        for buffer in [480u128, 1024, 1600, 4800, 7777] {
            let (mut kept, mut at) = (0u128, 0u128);
            while frames_ns(at) < 3_000_000_000 {
                let t = Duration::from_nanos(frames_ns(at) as u64);
                if let Some((skip, take)) = audio_cut(t, buffer, start, end) {
                    kept += take - skip;
                }
                at += buffer;
            }
            let sound = kept as f64 / 48_000.0;
            let pictures = (0..90)
                .map(|n| Duration::from_millis(n * 1000 / 30))
                .filter(|t| *t >= start && *t < end)
                .count() as f64
                / 30.0;
            assert!(
                (sound - pictures).abs() <= 1.0 / 30.0,
                "{buffer}: {sound} vs {pictures}"
            );
            assert!((sound - 1.0).abs() < 0.001, "{buffer}: {sound}");
        }
        // outside the range: nothing
        assert_eq!(audio_cut(Duration::from_secs(2), 1024, start, end), None);
        assert_eq!(audio_cut(Duration::ZERO, 1024, start, end), None);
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

    /// v063 P3-6: the writer takes the screen's B, G, R, x as it is and converts on several
    /// threads (one converter thread was the recording's CPU ceiling at 2880x1800).
    #[test]
    fn p3_6_the_pipeline_takes_bgrx_and_converts_on_more_threads() {
        let p = pipeline(Path::new("/t/rec.mp4"), Some(hd()), false, 4);
        assert!(p.contains("format=BGRx,width=1280"), "{p}");
        assert!(p.contains("videoconvert n-threads=4"), "{p}");
        assert!(!p.contains("format=RGBA"), "{p}");
    }

    /// v063 P3-6: a trim decodes straight to the order the writer takes (no swap per frame on
    /// the way); every other decode (thumbnails, checks) still reads RGBA.
    #[test]
    fn p3_6_a_trim_decodes_to_the_writers_byte_order() {
        let trim = decode_line("\"/t/a.mp4\"", false, false, true);
        assert!(
            trim.contains("format=BGRx") && !trim.contains("RGBA"),
            "{trim}"
        );
        let other = decode_line("\"/t/a.mp4\"", false, false, false);
        assert!(
            other.contains("format=RGBA") && !other.contains("BGRx"),
            "{other}"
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
                false,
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

    /// An 8 s clip whose sound starts at 6 s, made with `gst-launch-1.0` (tests' own muxer
    /// queues are unbounded, the recorder's are not). Err when that tool is not installed.
    fn late_sound_clip(path: &Path) -> Result<(), String> {
        let q = "queue max-size-buffers=0 max-size-bytes=0 max-size-time=0";
        let line = format!(
            "mp4mux name=mux ! filesink location=\"{}\" \
             videotestsrc pattern=snow num-buffers=240 ! \
             video/x-raw,width=640,height=360,framerate=30/1 ! \
             x264enc key-int-max=60 tune=zerolatency bitrate=4000 ! {q} ! mux.video_%u \
             audiotestsrc num-buffers=400 samplesperbuffer=1024 timestamp-offset=6000000000 ! \
             audio/x-raw,rate=48000,channels=2 ! opusenc ! {q} ! mux.audio_%u",
            path.display()
        );
        let done = std::process::Command::new("gst-launch-1.0")
            .arg("-e")
            .args(line.split_whitespace())
            .output()
            .map_err(|e| format!("gst-launch-1.0: {e}"))?;
        match done.status.success() && path.exists() {
            true => Ok(()),
            false => Err(String::from_utf8_lossy(&done.stderr).into_owned()),
        }
    }

    /// The times (s) of a video file's keyframes, read from its compressed buffers (the demuxer
    /// side of the stream copy; no decoding): where a cut can start.
    fn keyframes_of(path: &Path) -> Vec<f64> {
        let Some(gst) = Gst::get() else {
            return Vec::new();
        };
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let Ok(line) = copy_demux_line(|e| gst.has(e), path, ext, false, false) else {
            return Vec::new();
        };
        let Ok(dec) = gst.decode(&line) else {
            return Vec::new();
        };
        let (mut keys, mut idle) = (Vec::new(), std::time::Instant::now());
        while !dec.ended(false) && idle.elapsed() < STALL {
            let Some(s) = dec.pull(false, Duration::from_millis(20)) else {
                continue;
            };
            idle = std::time::Instant::now();
            if let (false, Some(t)) = (s.is_delta(), s.pts()) {
                keys.push(t.as_secs_f64());
            }
        }
        keys
    }

    /// A file's length by decoding it with this backend's own decoder: from the first buffer's
    /// start to the last one's end.
    fn length_of(path: &Path) -> Option<Duration> {
        let gst = Gst::get()?;
        let audio = gst.has_audio(path);
        let dec = gst
            .decode(&decode_line(
                &quote_location(path),
                path.extension().is_some_and(|e| e == "ogg"),
                audio,
                false,
            ))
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
                true => {
                    super::super::tests::trim_a_real_clip(ext, video, length_of, picture_of);
                    super::super::tests::copy_a_real_clip(
                        ext,
                        video,
                        length_of,
                        picture_of,
                        keyframes_of,
                        0.0,
                    );
                    if ext == "mp4" {
                        super::super::tests::copy_a_clip_whose_sound_starts_late(
                            ext,
                            length_of,
                            late_sound_clip,
                        );
                    }
                }
                false => eprintln!("{ext}: plugins missing, the real trim was not run"),
            }
        }
    }

    /// R-18: a stream copy carries the sound only when asked (a sound alone: always; a picture:
    /// when the file has one and the copy is not "without sound", then it is not even looked for).
    #[test]
    fn r18_the_sound_is_carried_only_when_wanted() {
        let looked = std::cell::Cell::new(0);
        let has = |yes| {
            let looked = &looked;
            move || {
                looked.set(looked.get() + 1);
                yes
            }
        };
        assert!(wants_audio(false, false, has(true)));
        assert!(!wants_audio(false, false, has(false)));
        assert!(
            !wants_audio(false, true, has(true)),
            "without sound drops it"
        );
        assert!(
            wants_audio(true, false, has(false)),
            "a sound alone is the sound"
        );
        assert_eq!(looked.get(), 2, "without sound never looks for one");
        // sound only out of an MP4 / WebM is the sound's own demux into the Ogg muxer, no picture
        let all = |_: &str| true;
        for ext in ["mp4", "webm"] {
            let dec = copy_demux_line(all, Path::new("/s/in"), ext, true, true).unwrap();
            let mux =
                copy_mux_line(all, Path::new("/d/o.ogg"), None, Some("audio/x-opus")).unwrap();
            assert!(!dec.contains("vsink") && dec.contains("asink"), "{dec}");
            assert!(
                dec.contains("d.audio_0"),
                "the sound's own pad, not the first: {dec}"
            );
            assert!(mux.starts_with("oggmux") && !mux.contains("vsrc"), "{mux}");
        }
    }

    /// R-18: Opus out of an MP4 gets its Ogg headers (OpusHead + OpusTags) in the caps; caps that
    /// have them, or are not Opus, are left alone.
    #[test]
    fn r18_opus_without_headers_gets_them_for_ogg() {
        let c = opus_headers_caps(
            "audio/x-opus, rate=(int)48000, channels=(int)2, channel-mapping-family=(int)0",
        )
        .expect("headers added");
        assert!(c.contains("streamheader=(buffer)<4f707573486561"), "{c}");
        assert!(c.contains(", 4f70757354616773"), "{c}");
        assert!(opus_headers_caps(&c).is_none(), "already has them");
        assert!(opus_headers_caps("audio/mpeg, rate=(int)48000").is_none());
        let c =
            opus_headers_caps("audio/x-opus, bitrate=(int)64000, rate=(int)44100, channels=(int)1")
                .unwrap();
        // rate 44100 = 44 ac 00 00 (LE), channels 1: not the bitrate's 64000
        assert!(c.contains("0101380144ac0000"), "{c}");
    }

    /// R-18: the GIF's decode line scales to the given size before the RGBA convert, with one
    /// picture at its sink.
    #[test]
    fn r18_the_gif_decode_line_scales_before_the_convert_with_one_buffer() {
        let line = gif_decode_line("filesrc location=\"/s/in.mp4\" ! decodebin", (800, 450));
        let at = |w: &str| line.find(w).unwrap_or_else(|| panic!("{w} in {line}"));
        assert!(at("videoscale") < at("videoconvert"), "{line}");
        assert!(line.contains("width=800,height=450"), "{line}");
        assert!(line.contains("max-buffers=1"), "{line}");
    }

    /// R-18: the three exports of a real clip (the shared check, this backend's readers).
    #[test]
    fn r18_the_real_exports_have_their_streams() {
        let Some(gst) = Gst::get().filter(|g| g.has("decodebin")) else {
            return eprintln!("no GStreamer decoders: the real exports were not run");
        };
        if !(gst.has("x264enc") && gst.has("mp4mux") && gst.has("opusenc") && gst.has("oggmux")) {
            return eprintln!("plugins missing: the real exports were not run");
        }
        super::super::tests::export_a_real_clip(
            "ogg",
            |p| {
                (
                    !keyframes_of(p).is_empty(),
                    Gst::get().is_some_and(|g| g.has_audio(p)),
                )
            },
            length_of,
            picture_of,
        );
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
        // Caps the pictures cannot meet (a 16 x 16 size for 64 x 64 pictures) between queue and
        // x264enc: the line links and starts (an unlinkable format such as GRAY16_LE is refused
        // when the line is built, and `try_fallbacks` never runs), set_state(PLAYING) returns
        // ASYNC, appsrc push returns OK while queued, and then `not-negotiated` arrives
        // asynchronously on the bus.
        let bad = good.replace(
            "video/x-raw,format=I420 ! queue ! x264enc",
            "video/x-raw,format=I420,width=16,height=16 ! queue ! x264enc",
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
        // (the encoder gives its first buffer a frame or two later: the next frames confirm it)
        for i in 1..30u64 {
            if imp.confirmed {
                break;
            }
            imp.video(&frame, Duration::from_millis(i * 33))
                .expect("frame after the fallback");
        }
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
        for i in 30..35u64 {
            let pts = Duration::from_millis(i * 33);
            imp.video(&frame, pts).expect("video frame");
            imp.audio(&pcm, pts).expect("audio chunk");
        }
        imp.finish().expect("finish mp4");

        let meta = std::fs::metadata(&out).expect("output mp4 exists");
        assert!(meta.len() > 0, "output mp4 must be non-empty");
        if gst.has("decodebin") {
            let line = decode_line(&quote_location(&out), false, true, false);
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

    /// R-17 step 2: pre-confirmation RGBA video hold is capped by bytes (~64 MiB, at least 1 frame)
    /// so 4K recordings (3840x2160 = ~33.2 MB/frame) never retain 16 frames (~530 MB).
    #[test]
    fn r17s_pending_video_buffer_caps_memory_at_4k() {
        let mut imp = Imp {
            path: PathBuf::from("/tmp/r17s-mem-cap.mp4"),
            feed: None,
            video: Some(VideoFmt::of(3840, 2160, 30)),
            audio: false,
            fallbacks: vec![("sw".into(), "fakesink".into())],
            pending_video: Vec::new(),
            pending_video_bytes: 0,
            pending_video_capped_logged: false,
            pending_audio_bytes: 0,
            pending_audio: Vec::new(),
            audio_pushed_to_current: false,
            confirmed: false,
            audio_ended: false,
            probe_since: None,
        };
        let frame_4k = vec![0u8; 3840 * 2160 * 4]; // 33,177,600 bytes (~31.6 MiB)
        let mut kept = 0usize;
        for i in 0..16u64 {
            if imp.buffer_pending_video(&frame_4k, Duration::from_millis(i * 33)) {
                kept += 1;
            }
            assert!(
                imp.pending_video_bytes <= MAX_PENDING_VIDEO_BYTES,
                "4K hold {} bytes exceeded cap {} after frame {i}",
                imp.pending_video_bytes,
                MAX_PENDING_VIDEO_BYTES
            );
        }
        assert!(kept >= 1, "must hold at least 1 frame");
        assert_eq!(
            kept, 2,
            "64 MiB holds 2 4K RGBA frames (~63.3 MiB), drops the rest"
        );
        assert_eq!(imp.pending_video.len(), 2);
        assert_eq!(imp.pending_video_bytes, 2 * frame_4k.len());
        assert!(imp.pending_video_capped_logged, "cap drop is logged once");

        // Even a single frame larger than the cap is kept once ("at least 1 frame"), 2nd dropped.
        imp.mark_confirmed();
        assert_eq!(imp.pending_video_bytes, 0);
        imp.confirmed = false;
        imp.pending_video_capped_logged = false;
        let huge = vec![0u8; MAX_PENDING_VIDEO_BYTES + 1024];
        assert!(imp.buffer_pending_video(&huge, Duration::ZERO));
        assert_eq!(imp.pending_video.len(), 1);
        assert!(!imp.buffer_pending_video(&huge, Duration::from_millis(33)));
        assert_eq!(imp.pending_video.len(), 1);
        assert!(imp.pending_video_capped_logged);
    }

    /// R-17 step 2: the early audio hold is capped by bytes (~8 MiB), the oldest buffers are kept.
    #[test]
    fn r17s_pending_audio_buffer_is_capped_by_bytes() {
        let mut imp = Imp {
            path: PathBuf::from("/tmp/r17s-audio-cap.mp4"),
            feed: None,
            video: Some(VideoFmt::of(1280, 720, 30)),
            audio: true,
            fallbacks: vec![("sw".into(), "fakesink".into())],
            pending_video: Vec::new(),
            pending_video_bytes: 0,
            pending_video_capped_logged: false,
            pending_audio_bytes: 0,
            pending_audio: Vec::new(),
            audio_pushed_to_current: false,
            confirmed: false,
            audio_ended: false,
            probe_since: None,
        };
        let chunk = vec![0u8; 1024 * 1024];
        let kept = (0..20u64)
            .filter(|i| imp.buffer_pending_audio(&chunk, Duration::from_millis(*i)))
            .count();
        assert_eq!(kept, 8);
        assert_eq!(imp.pending_audio_bytes, MAX_PENDING_AUDIO_BYTES);
        imp.mark_confirmed();
        assert_eq!(imp.pending_audio_bytes, 0);
    }

    // ---- hunt 064 regressions: the real recorder and copy cut (skipped without the plugins) ----

    /// The real plugins the recorder and the copy cut need, or `None` (CI has none: skipped).
    fn real_plugins() -> Option<&'static Gst> {
        Gst::get().filter(|g| {
            [
                "x264enc",
                "mp4mux",
                "opusenc",
                "qtdemux",
                "appsrc",
                "decodebin",
            ]
            .iter()
            .all(|e| g.has(e))
        })
    }

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("oc-h064-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A 320 x 240 BGRx picture; its green byte is the frame number (mod 200).
    fn tagged_frame(n: u32) -> Vec<u8> {
        let mut f = vec![0u8; 320 * 240 * 4];
        for (i, px) in f.chunks_mut(4).enumerate() {
            let top = i / 320 < 120;
            px.copy_from_slice(&if top {
                [30, (n % 200) as u8, 220, 255]
            } else {
                [220, (n % 200) as u8, 30, 255]
            });
        }
        f
    }

    /// 1600 stereo frames (33 ms) of a tone.
    fn tone_of(n: u32) -> Vec<f32> {
        (0..1600u32)
            .flat_map(|k| {
                let t = (n * 1600 + k) as f32;
                let s = (t * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.3;
                [s, s]
            })
            .collect()
    }

    fn at_frame(n: u32) -> Duration {
        Duration::from_nanos(u64::from(n) * 1_000_000_000 / 30)
    }

    /// Records `frames` frames of picture and sound into `imp`; the wall time it took.
    fn drive(imp: &mut Imp, frames: std::ops::Range<u32>) -> Duration {
        let start = std::time::Instant::now();
        for n in frames {
            imp.video_bgrx(&tagged_frame(n), at_frame(n)).unwrap();
            imp.audio(&tone_of(n), at_frame(n)).unwrap();
        }
        start.elapsed()
    }

    fn drive_video(imp: &mut Imp, frames: std::ops::Range<u32>) {
        for n in frames {
            imp.video_bgrx(&tagged_frame(n), at_frame(n)).unwrap();
        }
    }

    /// Two candidates for a recording to `path`: the first has `lookahead` frames of latency (a
    /// hardware encoder warming up), the second is the plain software one.
    fn slow_then_x264(path: &Path, lookahead: u32) -> Vec<(String, String)> {
        let v = VideoFmt::of(320, 240, 30);
        let good = pipeline_with(path, Some(v), true, 2, H264Enc::X264);
        let slow = good.replacen(
            "tune=zerolatency",
            &format!("rc-lookahead={lookahead} sync-lookahead=0"),
            1,
        );
        assert_ne!(slow, good);
        vec![("slow".into(), slow), ("x264".into(), good)]
    }

    /// Whether the MP4 at `out` has a sound buffer (read through the copy demux, no decoder).
    fn has_sound(gst: &'static Gst, out: &Path) -> bool {
        let line = copy_demux_line(|e| gst.has(e), out, "mp4", false, true).unwrap();
        let dec = gst.decode(&line).unwrap();
        let t = std::time::Instant::now();
        let mut sound = false;
        while !sound && !dec.ended(true) && t.elapsed() < Duration::from_secs(5) {
            let _ = dec.pull(false, Duration::from_millis(10));
            sound = dec.pull(true, Duration::from_millis(20)).is_some();
        }
        sound
    }

    /// Hunt 064 gst-1: a push that fails in `finish` (the sound lane ended while its sound was
    /// still held, the encoder not yet confirmed) must not keep the end of stream from the muxer:
    /// the file stays playable.
    #[test]
    fn h064_1_finish_sends_the_end_of_stream_when_the_held_sound_cannot_be_pushed() {
        let Some(gst) = real_plugins() else {
            return eprintln!("GStreamer plugins missing, not run");
        };
        let dir = scratch("finish");
        let out = dir.join("rec.mp4");
        let pipes = slow_then_x264(&out, 60);
        let mut imp =
            Imp::open_pipelines(gst, &out, Some(VideoFmt::of(320, 240, 30)), true, pipes).unwrap();
        // (a sound under a fifth of the picture's length is dropped by the demuxer as a preview)
        drive(&mut imp, 0..20);
        assert!(
            !imp.confirmed && !imp.pending_audio.is_empty(),
            "sound is held"
        );
        imp.lane_ended(true, at_frame(20));
        drive_video(&mut imp, 20..60);
        imp.finish().expect("finish");
        assert!(
            picture_of(&out).is_some_and(|(n, ..)| n > 0),
            "a playable picture"
        );
        assert!(has_sound(gst, &out), "the held sound is in the file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Hunt 064 gst-1: whatever fails pushing the held sound, `finish` still ends the stream: the
    /// muxer closes the file (it used to stay 0 bytes) and the failure is still reported.
    #[test]
    fn h064_1_finish_closes_the_file_after_a_failed_push_and_reports_it() {
        let Some(gst) = real_plugins() else {
            return eprintln!("GStreamer plugins missing, not run");
        };
        let dir = scratch("finish2");
        let out = dir.join("rec.mp4");
        let pipes = slow_then_x264(&out, 60);
        let mut imp =
            Imp::open_pipelines(gst, &out, Some(VideoFmt::of(320, 240, 30)), true, pipes).unwrap();
        drive(&mut imp, 0..10);
        // the sound lane is ended behind the recorder's back: the held sound cannot be pushed
        imp.feed.as_ref().unwrap().end("asrc");
        assert!(imp.finish().is_err(), "the failed push is reported");
        assert!(
            std::fs::metadata(&out).is_ok_and(|m| m.len() > 0),
            "the stream was ended"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Hunt 064 gst-2: an encoder with frames of latency in front of a fallback must not hold the
    /// caller for `MUX_PROBE_WAIT` on every frame (the capture's queue then drops frames): the
    /// wait is spent once.
    #[test]
    fn h064_2_a_slow_first_encoder_does_not_block_every_frame() {
        let Some(gst) = real_plugins() else {
            return eprintln!("GStreamer plugins missing, not run");
        };
        let dir = scratch("slow");
        let out = dir.join("rec.mp4");
        let pipes = slow_then_x264(&out, 20);
        let mut imp =
            Imp::open_pipelines(gst, &out, Some(VideoFmt::of(320, 240, 30)), true, pipes).unwrap();
        let wall = drive(&mut imp, 0..60);
        imp.finish().expect("finish");
        // 2 s of frames: one wait of 0.5 s at most, never 13 s
        assert!(wall < Duration::from_secs(4), "60 frames took {wall:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// A recording of `frames` frames (2 s fragments), finished or left as a crash leaves it.
    fn record_clip(path: &Path, gst: &'static Gst, frames: u32, finish: bool) {
        let v = VideoFmt::of(320, 240, 30);
        let good = pipeline_with(path, Some(v), true, 2, H264Enc::X264);
        let mut imp =
            Imp::open_pipelines(gst, path, Some(v), true, vec![("x264".into(), good)]).unwrap();
        drive(&mut imp, 0..frames);
        match finish {
            true => imp.finish().unwrap(),
            false => {
                std::thread::sleep(Duration::from_millis(500));
                imp.abandon()
            }
        }
    }

    /// Hunt 064 gst-4: a file the demuxer cannot read fails the copy at once with the pipeline's
    /// own words, not after the 10 s wait with "cannot be cut without re-encoding".
    #[test]
    fn h064_4_copy_cut_of_an_unreadable_file_fails_fast_with_the_cause() {
        let Some(gst) = real_plugins() else {
            return eprintln!("GStreamer plugins missing, not run");
        };
        let dir = scratch("seek");
        let whole = dir.join("whole.mp4");
        record_clip(&whole, gst, 90, true);
        let bytes = std::fs::read(&whole).unwrap();
        let cut = dir.join("truncated.mp4");
        std::fs::write(&cut, &bytes[..bytes.len() / 3]).unwrap();
        let stop = AtomicBool::new(false);
        let t = std::time::Instant::now();
        let r = trim_copy(
            &cut,
            &dir.join("out.mp4"),
            Duration::from_secs(1),
            Duration::from_secs(2),
            false,
            false,
            &stop,
            &mut |_| {},
        );
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "took {:?}",
            t.elapsed()
        );
        let why = r.expect_err("a truncated file cannot be cut");
        assert!(!why.contains("re-encoding"), "{why}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Hunt 064 gst-5: a pull that times out builds no sample, so nothing is unreffed: no
    /// GStreamer-CRITICAL ("gst_mini_object_unref: assertion 'mini_object != NULL' failed").
    #[test]
    fn h064_5_a_timed_out_pull_logs_no_critical() {
        let Some(gst) = Gst::get().filter(|g| g.has("appsrc") && g.has("appsink")) else {
            return eprintln!("GStreamer app elements missing, not run");
        };
        static CRITICALS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let handler = gtk::glib::log_set_handler(
            Some("GStreamer"),
            gtk::glib::LogLevels::all(),
            false,
            false,
            |_, _, msg| {
                if msg.contains("mini_object") {
                    CRITICALS.fetch_add(1, Ordering::SeqCst);
                }
            },
        );
        // nothing is ever pushed into the source: every pull times out
        let dec = gst.decode("appsrc name=none ! appsink name=vsink").unwrap();
        for _ in 0..3 {
            assert!(dec.pull(false, Duration::from_millis(30)).is_none());
        }
        drop(dec);
        gtk::glib::log_remove_handler(Some("GStreamer"), handler);
        assert_eq!(
            CRITICALS.load(Ordering::SeqCst),
            0,
            "a NULL sample was unreffed"
        );
    }
    /// Hunt 064 gst-3: a copy cut begins on the keyframe at or before the in-point, also of a
    /// fragmented file that was never finished (it used to begin on its second fragment, whatever
    /// the in-point).
    #[test]
    fn h064_3_copy_cut_of_a_crash_leftover_honours_the_in_point() {
        let Some(gst) = real_plugins() else {
            return eprintln!("GStreamer plugins missing, not run");
        };
        let dir = scratch("inpoint");
        for finished in [true, false] {
            let src = dir.join(format!("rec-{finished}.mp4"));
            record_clip(&src, gst, 240, finished);
            let keys = keyframes_of(&src);
            for start in [1.0f64, 2.5, 4.0] {
                let end = start + 2.0;
                let out = dir.join(format!("cut-{finished}-{start}.mp4"));
                let stop = AtomicBool::new(false);
                trim_copy(
                    &src,
                    &out,
                    Duration::from_secs_f64(start),
                    Duration::from_secs_f64(end),
                    false,
                    false,
                    &stop,
                    &mut |_| {},
                )
                .unwrap();
                let key = keys
                    .iter()
                    .rev()
                    .find(|k| **k <= start + 1e-6)
                    .copied()
                    .unwrap_or(0.0);
                let kept = length_of(&out).expect("a cut with a length").as_secs_f64();
                assert!(
                    kept + 0.1 >= end - key - 1.0 / 30.0 && kept <= end - key + 0.1,
                    "finished={finished} {start}-{end}: kept {kept:.3} s, the key is at {key:.3}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Hunt 064 gst-6: every picture a recording was given is shown by a player that honours the
    /// MP4's edit list (the last one used to be cut off: 89 of 90).
    #[test]
    fn h064_6_a_recording_shows_every_frame_it_was_given() {
        let Some(gst) = real_plugins() else {
            return eprintln!("GStreamer plugins missing, not run");
        };
        if std::process::Command::new("ffprobe")
            .arg("-version")
            .output()
            .is_err()
        {
            return eprintln!("ffprobe missing, not run");
        }
        let dir = scratch("frames");
        let out = dir.join("rec.mp4");
        record_clip(&out, gst, 90, true);
        let probe = std::process::Command::new("ffprobe")
            .args(["-v", "error", "-count_frames", "-select_streams", "v:0"])
            .args(["-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"])
            .arg(&out)
            .output()
            .unwrap();
        let shown = String::from_utf8_lossy(&probe.stdout).trim().to_string();
        assert_eq!(shown, "90", "frames a player shows out of 90 pushed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Hunt 064 gst-1 (review): a sound lane that was ended while its sound was still held back
    /// (after a late fallback the new pipeline has had none of it) gets the sound before the end
    /// of stream: the track is not empty.
    #[test]
    fn h064_1_finish_pushes_the_held_sound_of_an_ended_lane_first() {
        let Some(gst) = real_plugins() else {
            return eprintln!("GStreamer plugins missing, not run");
        };
        let dir = scratch("finish3");
        let out = dir.join("rec.mp4");
        let pipes = slow_then_x264(&out, 60);
        let mut imp =
            Imp::open_pipelines(gst, &out, Some(VideoFmt::of(320, 240, 30)), true, pipes).unwrap();
        drive(&mut imp, 0..20);
        assert!(!imp.audio_pushed_to_current && !imp.pending_audio.is_empty());
        imp.audio_ended = true;
        drive_video(&mut imp, 20..60);
        imp.finish().expect("finish");
        assert!(has_sound(gst, &out), "the held sound is in the file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An MP4 box of `kind` with `body` bytes of payload.
    fn bx(kind: &[u8; 4], body: usize) -> Vec<u8> {
        let mut b = ((body + 8) as u32).to_be_bytes().to_vec();
        b.extend(kind);
        b.resize(body + 8, 0);
        b
    }

    fn unfinished(parts: &[Vec<u8>]) -> bool {
        unfinished_in(&mut std::io::Cursor::new(parts.concat()))
    }

    /// Review of hunt 064 gst-3: which MP4s are "never finished" (read from their start).
    #[test]
    fn h064_3_mp4_unfinished_tells_a_crash_leftover_from_the_other_layouts() {
        let (ftyp, mdat, moov, moof) = (
            bx(b"ftyp", 16),
            bx(b"mdat", 64),
            bx(b"moov", 32),
            bx(b"moof", 32),
        );
        // our finished file: no fragments
        assert!(!unfinished(&[ftyp.clone(), mdat.clone(), moov.clone()]));
        // a crash leftover: the first fragment's moov, then fragments, no index
        assert!(unfinished(&[
            ftyp.clone(),
            mdat.clone(),
            moov.clone(),
            moof.clone(),
            mdat.clone()
        ]));
        // fragments with the index closed by mfro (another tool's finished file)
        let mfro = [&16u32.to_be_bytes()[..], b"mfro", &[0; 8]].concat();
        assert!(!unfinished(&[
            ftyp.clone(),
            moov.clone(),
            moof.clone(),
            mdat.clone(),
            bx(b"mfra", 8),
            mfro
        ]));
        // a file cut short, or empty
        assert!(!unfinished(&[ftyp.clone(), bx(b"mdat", 64)[..20].to_vec()]));
        assert!(!unfinished(&[]));
        // a leftover cut inside its last fragment is still a leftover
        let cut = [ftyp.clone(), moov.clone(), moof.clone(), mdat.clone()].concat();
        assert!(unfinished_in(&mut std::io::Cursor::new(
            cut[..cut.len() - 10].to_vec()
        )));
        // a size of 0 (to the end of the file) and a size under a header end the walk
        assert!(!unfinished(&[
            ftyp.clone(),
            vec![0; 4],
            b"mdat".to_vec(),
            vec![0; 40],
            moof.clone()
        ]));
        assert!(!unfinished(&[
            ftyp.clone(),
            vec![0, 0, 0, 4],
            b"free".to_vec(),
            vec![0; 40],
            moof.clone()
        ]));
        // garbage, and 64-bit sizes that overflow the walk
        assert!(!unfinished(&[vec![0x42; 200]]));
        let big = [&1u32.to_be_bytes()[..], b"mdat", &u64::MAX.to_be_bytes()].concat();
        assert!(!unfinished(&[ftyp.clone(), big, vec![0; 40], moof.clone()]));
        let near = [
            &1u32.to_be_bytes()[..],
            b"mdat",
            &(u64::MAX - 20).to_be_bytes(),
        ]
        .concat();
        assert!(!unfinished(&[ftyp, near, vec![0; 40]]));
    }

    /// Review of hunt 064 gst-3: the scan for the keyframe before the in-point stops when cancelled.
    #[test]
    fn h064_3_key_before_stops_when_cancelled() {
        let Some(gst) = real_plugins() else {
            return eprintln!("GStreamer plugins missing, not run");
        };
        let dir = scratch("keycancel");
        let src = dir.join("rec.mp4");
        record_clip(&src, gst, 60, true);
        let stop = AtomicBool::new(true);
        let r = key_before(gst, &src, "mp4", Duration::from_secs(1), &stop);
        assert_eq!(r, Err("cancelled".to_string()));
        let go = AtomicBool::new(false);
        assert!(
            key_before(gst, &src, "mp4", Duration::from_secs(1), &go)
                .unwrap()
                .is_some()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // fuzz064: arbitrary bytes as a recording to trim.
    #[test]
    fn fuzz_unfinished_in_never_panics() {
        use crate::shared::fuzz_kit::fuzz;
        let seed = [
            &16u32.to_be_bytes()[..],
            b"ftypisom\0\0\0\0",
            &8u32.to_be_bytes()[..],
            b"moov",
            &8u32.to_be_bytes()[..],
            b"moof",
            &16u32.to_be_bytes()[..],
            b"mfro\0\0\0\0\0\0\0\x10",
        ]
        .concat();
        fuzz(
            "unfinished_in",
            &[&seed],
            &[b"moof", b"mfro", b"\0\0\0\x01"],
            |b| {
                let _ = super::unfinished_in(&mut std::io::Cursor::new(b.to_vec()));
            },
        );
    }
}
