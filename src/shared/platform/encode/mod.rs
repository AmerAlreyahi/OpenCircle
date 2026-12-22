//! Writing a recording to a file (R-04): one interface, the OS encoder behind it.
//! - Windows (`mf`): Media Foundation's Sink Writer, H.264 on the GPU's encoder (Microsoft's
//!   software one without), AAC, fragmented MP4; audio only is `.m4a` (also fragmented).
//! - Linux (`gst`): GStreamer through the dlopen loader (`platform::gst`): x264 + MP4 where
//!   installed, else VP8 + WebM (explicit bitrate), Opus; audio only is `.ogg`.
//!
//! The session (`snip::record::session`) owns a `Box<dyn Sink>` on its own thread; frames are
//! RGBA, audio is interleaved stereo 48 kHz `f32`.
use std::path::Path;
use std::time::Duration;

pub mod gif_clip;
#[cfg(target_os = "linux")]
mod gst;
#[cfg(windows)]
mod mf;

#[cfg(target_os = "linux")]
use gst as imp;
#[cfg(windows)]
use mf as imp;

/// Resolution target for a screen recording (R-17).
/// Lower targets scale the WHOLE recorded area down keeping the aspect ratio (even dimensions),
/// never cropping, and never upscaling a smaller area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecordScale {
    /// Keep the captured area's full resolution (still capped at `MAX_SIDE` on the long edge).
    #[default]
    Original,
    /// Fit inside 1920x1080 (or 1080x1920 for portrait), keeping aspect ratio.
    P1080,
    /// Fit inside 1280x720 (or 720x1280 for portrait), keeping aspect ratio.
    P720,
}

/// Recording frame-rate presets (R-17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecordFps {
    Fps15,
    #[default]
    Fps30,
    Fps60,
}

impl RecordFps {
    pub const fn as_u32(self) -> u32 {
        match self {
            RecordFps::Fps15 => 15,
            RecordFps::Fps30 => 30,
            RecordFps::Fps60 => 60,
        }
    }
}

/// Visual quality / file-size trade-off for screen recordings (R-17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QualityLevel {
    /// Balanced screen-content default (~1.5-2.5 Mbit/s at 1080p30 for slides, rising for motion).
    #[default]
    Standard,
    /// Sharper text and smoother fast motion, larger files.
    High,
    /// Smaller files for long meetings and sharing.
    Small,
}

/// Encoder quality settings for a screen recording (R-17).
/// `Default` is the best-optimised choice (`Original` / `30 fps` / `Standard`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordQuality {
    pub scale: RecordScale,
    pub fps: RecordFps,
    pub level: QualityLevel,
}

impl Default for RecordQuality {
    fn default() -> Self {
        Self {
            scale: RecordScale::Original,
            fps: RecordFps::Fps30,
            level: QualityLevel::Standard,
        }
    }
}

impl RecordQuality {
    /// Converts user recording settings into the encoder's `RecordQuality`.
    pub fn from_config(rc: &crate::shared::config::RecordingConfig) -> Self {
        use crate::shared::config::{RecordingQuality, RecordingResolution};
        let scale = match rc.resolution {
            RecordingResolution::Original => RecordScale::Original,
            RecordingResolution::P1080 => RecordScale::P1080,
            RecordingResolution::P720 => RecordScale::P720,
        };
        let fps = match rc.fps {
            15 => RecordFps::Fps15,
            60 => RecordFps::Fps60,
            _ => RecordFps::Fps30,
        };
        let level = match rc.quality {
            RecordingQuality::Standard => QualityLevel::Standard,
            RecordingQuality::High => QualityLevel::High,
            RecordingQuality::Small => QualityLevel::Small,
        };
        Self { scale, fps, level }
    }
}

/// The picture: every frame pushed is `from.0 * from.1 * 4` RGBA bytes, `fps` of them a second;
/// it is written `width` x `height` (scaled, never cut, when `from` exceeds `scale` or `MAX_SIDE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoFmt {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub from: (u32, u32),
    pub level: QualityLevel,
}

impl VideoFmt {
    /// A picture of frames `w` x `h` (even sides: the caller rounds), written at `fit` of it
    /// with the default `Standard` quality level.
    pub fn of(w: u32, h: u32, fps: u32) -> VideoFmt {
        let (width, height) = fit(w, h);
        VideoFmt {
            width,
            height,
            fps,
            from: (w, h),
            level: QualityLevel::Standard,
        }
    }

    /// A picture of frames `w` x `h` configured by `quality` (scales down keeping aspect ratio,
    /// never crops, never upscales).
    pub fn with_quality(w: u32, h: u32, quality: RecordQuality) -> VideoFmt {
        let (width, height) = fit_scale(w, h, quality.scale);
        VideoFmt {
            width,
            height,
            fps: quality.fps.as_u32(),
            from: (w, h),
            level: quality.level,
        }
    }

    /// Overrides the frame rate (used when an explicit session fps is supplied).
    pub fn with_fps(mut self, fps: u32) -> VideoFmt {
        self.fps = fps.max(1);
        self
    }

    /// Bytes of one frame as pushed.
    pub fn frame_bytes(&self) -> usize {
        self.from.0 as usize * self.from.1 as usize * 4
    }
}

/// What a recording is written as, chosen by `plan` (the file's extension says which).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    pub ext: &'static str,
    /// H.264 (else VP8 / audio only).
    pub h264: bool,
}

/// Keyframe interval in frames: one IDR every 2 seconds (`fps * 2`, at least 1).
pub const fn keyframe_interval(fps: u32) -> u32 {
    let gop = fps.saturating_mul(2);
    if gop == 0 { 1 } else { gop }
}

/// Screen-content rate-control targets derived from `VideoFmt` (R-17).
/// Used by both Media Foundation and GStreamer so both platforms share the same bitrate envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RatePlan {
    /// Target / mean bitrate in bits per second (slides / normal desktop content).
    pub mean_bps: u32,
    /// Peak bitrate cap in bits per second (VBV maxrate / PeakConstrainedVBR cap for motion).
    pub peak_bps: u32,
    /// Windows Media Foundation `CODECAPI_AVEncCommonQuality` (0..=100, higher = sharper).
    pub mf_quality: u32,
    /// x264 CRF (`quantizer` with `pass=qual`, lower = sharper).
    pub x264_crf: u32,
    /// VP8 `cq-level` (lower = sharper).
    pub vp8_cq: u32,
}

impl RatePlan {
    pub fn for_video(v: VideoFmt) -> RatePlan {
        // Milli-bits per pixel per frame:
        // Standard = 0.032 bpp/f (~1.99 Mbps mean, ~4.98 Mbps peak at 1080p30)
        // High     = 0.056 bpp/f (~3.48 Mbps mean, ~8.71 Mbps peak at 1080p30)
        // Small    = 0.018 bpp/f (~1.12 Mbps mean, ~2.80 Mbps peak at 1080p30)
        let (milli_bpp, mf_quality, x264_crf, vp8_cq) = match v.level {
            QualityLevel::Standard => (32u64, 70, 24, 28),
            QualityLevel::High => (56, 85, 20, 20),
            QualityLevel::Small => (18, 55, 28, 36),
        };
        let px_per_sec = u64::from(v.width) * u64::from(v.height) * u64::from(v.fps);
        let mean_bps = (px_per_sec * milli_bpp / 1000).clamp(300_000, 25_000_000) as u32;
        let peak_bps = (u64::from(mean_bps) * 5 / 2).clamp(750_000, 40_000_000) as u32;
        RatePlan {
            mean_bps,
            peak_bps,
            mf_quality,
            x264_crf,
            vp8_cq,
        }
    }
}

/// Target / mean bitrate in bits per second for `v` (screen-content VBR target; ~2.0 Mbps at
/// 1080p30 Standard, with a 2.5x peak cap in `RatePlan::for_video`).
#[cfg(test)]
pub fn bitrate(v: VideoFmt) -> u32 {
    RatePlan::for_video(v).mean_bps
}

/// The longest side written (hardware H.264 tops out near 4096).
pub const MAX_SIDE: u32 = 3840;

/// Even sides (the encoders' 4:2:0 needs them), at most `MAX_SIDE` on the long edge, scaled with
/// the same ratio: the size a recording of `w` x `h` is written at.
pub fn fit(w: u32, h: u32) -> (u32, u32) {
    fit_scale(w, h, RecordScale::Original)
}

/// Scales `w` x `h` down to fit `scale` (and `MAX_SIDE`) while keeping the aspect ratio and
/// producing even dimensions >= 2. Never crops and never upscales a smaller area.
pub fn fit_scale(w: u32, h: u32, scale: RecordScale) -> (u32, u32) {
    let (w, h) = (w.max(2), h.max(2));
    // First apply the encoder's hard MAX_SIDE cap (same behaviour as `fit`).
    let long = w.max(h);
    let (w, h) = match long > MAX_SIDE {
        true => (
            (u64::from(w) * u64::from(MAX_SIDE) / u64::from(long)) as u32,
            (u64::from(h) * u64::from(MAX_SIDE) / u64::from(long)) as u32,
        ),
        false => (w, h),
    };
    let (max_long, max_short) = match scale {
        RecordScale::Original => return (w.max(2) & !1, h.max(2) & !1),
        RecordScale::P1080 => (1920u32, 1080u32),
        RecordScale::P720 => (1280u32, 720u32),
    };
    // Orient the bounding box to match the source (landscape vs portrait).
    let (box_w, box_h) = match w >= h {
        true => (max_long, max_short),
        false => (max_short, max_long),
    };
    if w <= box_w && h <= box_h {
        return (w.max(2) & !1, h.max(2) & !1);
    }
    let round_even = |num: u64, den: u64, limit: u32| -> u32 {
        let q = ((num + den / 2) / den) as u32;
        // Nearest even integer, clamped to [2, limit].
        let even = if q.is_multiple_of(2) {
            q
        } else {
            q.saturating_add(1)
        };
        even.clamp(2, limit)
    };
    // Choose the tighter axis so the whole recorded area fits inside box_w x box_h.
    if u64::from(w) * u64::from(box_h) >= u64::from(h) * u64::from(box_w) {
        let new_h = round_even(u64::from(h) * u64::from(box_w), u64::from(w), box_h);
        (box_w & !1, new_h)
    } else {
        let new_w = round_even(u64::from(w) * u64::from(box_h), u64::from(h), box_w);
        (new_w, box_h & !1)
    }
}

/// The words of a video that cannot be played or trimmed for want of an H.264 decoder (Linux);
/// the app shows `rec_err_h264` for it.
pub const NO_H264: &str = "no H.264 decoder";

/// Per-thread setup the encoder's OS needs on the thread that writes (Windows: COM).
pub fn thread_init() {
    imp::thread_init();
}

/// How a recording would be written on this PC (`video`: a screen recording, else audio only),
/// or why it cannot: the words are shown to the user.
pub fn plan(video: bool) -> Result<Plan, String> {
    imp::plan(video)
}

/// How a trim is written: `Copy` moves the compressed streams as they are (no encoder, no
/// quality loss, starts at the keyframe at or before the in-point); `Exact` re-encodes to cut at
/// the very frame (slower).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    Copy,
    Exact,
}

/// The length of a recording whose header does not say it (`imp::length_of`): a worker's job, it
/// reads the file to its end. `None`: it could not be told.
pub fn length_of(src: &Path) -> Option<Duration> {
    imp::length_of(src)
}

/// Writes `[start, end]` of `src` into `dst` the way `how` says, reporting progress `0.0..=1.0`
/// and aborting if `cancel` becomes `true`. `whole`: both handles are at the ends, so there is
/// nothing to cut and the file is just copied (no processing, whatever `how` says).
#[allow(clippy::too_many_arguments)]
pub fn save_cut(
    how: Cut,
    whole: bool,
    src: &Path,
    dst: &Path,
    start: Duration,
    end: Duration,
    audio_only: bool,
    cancel: &std::sync::atomic::AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    match (whole, how) {
        (true, _) => copy_file(src, dst, cancel, progress),
        (false, Cut::Copy) => trim_copy(src, dst, start, end, audio_only, cancel, progress),
        (false, Cut::Exact) => trim_exact(src, dst, start, end, audio_only, cancel, progress),
    }
}

/// The other ways to save a recording (R-18; the MP4 is `save_cut`): `NoSound` and `SoundOnly`
/// copy the compressed streams (no encoder, no decoder); `Gif` is the one re-encode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Export {
    NoSound,
    SoundOnly,
    Gif,
}

/// Writes `[start, end]` of `src` into `dst` the way `how` says (see `Export`), reporting
/// progress `0.0..=1.0` and aborting if `cancel` becomes `true`; a stopped export leaves no `dst`.
pub fn export(
    how: Export,
    src: &Path,
    dst: &Path,
    start: Duration,
    end: Duration,
    cancel: &std::sync::atomic::AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    match how {
        Export::NoSound => copy_streams(src, dst, start, end, false, true, cancel, progress),
        Export::SoundOnly => copy_streams(src, dst, start, end, true, false, cancel, progress),
        Export::Gif => {
            let done = gif_clip::write(src, dst, start, end, cancel, progress);
            if done.is_err() {
                let _ = std::fs::remove_file(dst);
            }
            done
        }
    }
}

/// A plain byte copy of `src` to `dst`, by chunks so the progress moves and a stop is seen
/// within one chunk; a stopped copy leaves no `dst`.
pub fn copy_file(
    src: &Path,
    dst: &Path,
    cancel: &std::sync::atomic::AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    use std::io::{Read, Write};
    use std::sync::atomic::Ordering;
    let mut run = || -> std::io::Result<Result<(), String>> {
        let mut from = std::fs::File::open(src)?;
        let total = from.metadata()?.len().max(1);
        let mut to = std::fs::File::create(dst)?;
        let mut buf = vec![0u8; 1 << 20];
        let mut done = 0u64;
        progress(0.0);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Ok(Err("cancelled".into()));
            }
            let n = from.read(&mut buf)?;
            if n == 0 {
                break;
            }
            to.write_all(&buf[..n])?;
            done += n as u64;
            progress((done as f64 / total as f64).min(0.99) as f32);
        }
        to.sync_all()?;
        progress(1.0);
        Ok(Ok(()))
    };
    let res = run().map_err(|e| format!("could not copy the recording: {e}"))?;
    if res.is_err() {
        let _ = std::fs::remove_file(dst);
    }
    res
}

/// Cuts `[start, end]` of `src` into `dst` WITHOUT re-encoding: the compressed streams are
/// copied, starting at the keyframe at or before `start` (nothing the user kept is lost), so a
/// copy can run up to one GOP longer at the front.
pub fn trim_copy(
    src: &Path,
    dst: &Path,
    start: Duration,
    end: Duration,
    audio_only: bool,
    cancel: &std::sync::atomic::AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    copy_streams(src, dst, start, end, audio_only, false, cancel, progress)
}

/// `trim_copy`; `no_sound` copies the picture's stream alone (R-18 "Save without sound").
#[allow(clippy::too_many_arguments)]
fn copy_streams(
    src: &Path,
    dst: &Path,
    start: Duration,
    end: Duration,
    audio_only: bool,
    no_sound: bool,
    cancel: &std::sync::atomic::AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    if end <= start {
        return Err("trim range is empty".into());
    }
    let done = imp::trim_copy(src, dst, start, end, audio_only, no_sound, cancel, progress);
    // a copy that ended early (stopped, or failed) leaves nothing behind
    if done.is_err() {
        let _ = std::fs::remove_file(dst);
    }
    done
}

/// Re-encodes `[start, end]` of `src` into `dst` (exact-frame cut), reporting progress `0.0..=1.0`
/// and aborting if `cancel` becomes `true`. The explicit "Exact cut (slower)" choice.
pub fn trim_exact(
    src: &Path,
    dst: &Path,
    start: Duration,
    end: Duration,
    audio_only: bool,
    cancel: &std::sync::atomic::AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    if end <= start {
        return Err("trim range is empty".into());
    }
    imp::trim_file(src, dst, start, end, audio_only, cancel, progress)
}

// Tests: how many encoders this thread has opened (a copy must open none).
#[cfg(test)]
thread_local! {
    pub(crate) static ENCODERS_OPENED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// A time `t` (ns on Linux, 100 ns on Windows; `u64::MAX` is "none") moved `shift` earlier, never
/// below 0: the one shift of a cut for presentation and decode times (a stream copy starts at 0).
pub(crate) fn moved_time(t: u64, shift: u64) -> u64 {
    match t == u64::MAX {
        true => t,
        false => t.saturating_sub(shift),
    }
}

/// One picture held back until the next one's time says how long it lasted (times and lengths
/// in 100 ns). Windows' writer lays out a fragmented MP4 by the lengths, not the times. Its H.264
/// encoder fills gaps with repeated pictures (a recording that falls behind `fps` keeps its
/// length); this keeps it so with an encoder that does not.
#[cfg(any(windows, test))]
pub(crate) struct HeldPicture<T>(Option<(T, i64)>);

#[cfg(any(windows, test))]
impl<T> Default for HeldPicture<T> {
    fn default() -> Self {
        HeldPicture(None)
    }
}

#[cfg(any(windows, test))]
impl<T> HeldPicture<T> {
    /// Holds `picture`, shown from `at`; gives back the one before it with its length.
    pub(crate) fn push(&mut self, picture: T, at: i64) -> Option<(T, i64)> {
        let Some((before, since)) = self.0.take() else {
            self.0 = Some((picture, at));
            return None;
        };
        // (a time that went backwards is paid back by the next: the lengths add up to the times)
        let len = (at - since).max(1);
        self.0 = Some((picture, since + len));
        Some((before, len))
    }

    /// The last picture, one frame at `fps` long.
    pub(crate) fn last(&mut self, fps: u32) -> Option<(T, i64)> {
        let (picture, _) = self.0.take()?;
        Some((picture, 10_000_000 / i64::from(fps.max(1))))
    }
}

/// The pictures of a cut from `start`, timed from there. The one on screen at the in-point (the
/// last at or before it) opens the cut at 0: a recording's picture may have begun well before,
/// and without it everything after would run ahead of the sound. One that no other follows is on
/// screen only until its own length is over.
pub(crate) struct FromInPoint<T> {
    start: Duration,
    /// The last picture before the in-point and when its own length ends.
    before: Option<(T, Duration)>,
}

impl<T> FromInPoint<T> {
    pub(crate) fn new(start: Duration) -> Self {
        FromInPoint {
            start,
            before: None,
        }
    }

    /// Takes the source's next picture, shown from `at` for `len` (none or zero: one frame at
    /// `fps`); gives those now due, in order, each with its time in the cut.
    pub(crate) fn push(
        &mut self,
        picture: T,
        at: Duration,
        len: Option<Duration>,
        fps: u32,
    ) -> [Option<(T, Duration)>; 2] {
        if at < self.start {
            let len = len.filter(|l| !l.is_zero());
            let len = len.unwrap_or(Duration::from_secs(1) / fps.max(1));
            self.before = Some((picture, at + len));
            return [None, None];
        }
        let opening = self.before.take().filter(|_| at > self.start);
        [
            opening.map(|(p, _)| (p, Duration::ZERO)),
            Some((picture, at - self.start)),
        ]
    }

    /// No more pictures in the range: the one before the in-point, if none came after it and it
    /// is still on screen there (none for a range past the end of the clip).
    pub(crate) fn end(&mut self) -> Option<(T, Duration)> {
        let (picture, until) = self.before.take()?;
        (until > self.start).then_some((picture, Duration::ZERO))
    }
}

/// A file being written. `video` is none for audio only, `audio` none for a silent recording.
pub struct FileSink(imp::Imp);

impl FileSink {
    pub fn open(
        path: &Path,
        video: Option<VideoFmt>,
        audio: bool,
    ) -> Result<Box<dyn Sink>, String> {
        #[cfg(test)]
        ENCODERS_OPENED.with(|n| n.set(n.get() + 1));
        if video.is_none() && !audio {
            return Err("nothing to record".into());
        }
        if let Some(v) = video
            && (v.width < 2 || v.height < 2 || v.width % 2 != 0 || v.height % 2 != 0 || v.fps == 0)
        {
            return Err(format!(
                "a {}x{} picture cannot be encoded",
                v.width, v.height
            ));
        }
        Ok(Box::new(FileSink(imp::Imp::open(path, video, audio)?)))
    }
}

/// Where frames and sound go. `pts` is the time into the recording, pauses not counted.
pub trait Sink: Send {
    fn video(&mut self, rgba: &[u8], pts: Duration) -> Result<(), String>;
    /// `video` for a picture that is already B, G, R, x (what both OSes' encoders take: no swap).
    fn video_bgrx(&mut self, bgrx: &[u8], pts: Duration) -> Result<(), String> {
        let mut rgba = bgrx.to_vec();
        crate::shared::platform::audio::player::bgrx_to_rgba(&mut rgba);
        self.video(&rgba, pts)
    }
    fn audio(&mut self, pcm: &[f32], pts: Duration) -> Result<(), String>;
    /// The recording is paused (`true`) or goes on (nothing is pushed in between).
    fn pause(&mut self, _paused: bool) {}
    /// The sound (`audio`) or the picture has no more to give, though the other goes on (it
    /// ended long before): the writer must not wait for it (Windows: SendStreamTick; GStreamer:
    /// that source's end of stream). `at` is where the other stream is.
    fn lane_ended(&mut self, _audio: bool, _at: Duration) {}
    /// Writes the rest and closes the file.
    fn finish(self: Box<Self>) -> Result<(), String>;
    /// Gives the file up on purpose (a stopped trim): no warning about an unfinished writer.
    fn abandon(self: Box<Self>) {}
}

impl Sink for FileSink {
    fn video(&mut self, rgba: &[u8], pts: Duration) -> Result<(), String> {
        self.0.video(rgba, pts)
    }
    fn video_bgrx(&mut self, bgrx: &[u8], pts: Duration) -> Result<(), String> {
        self.0.video_bgrx(bgrx, pts)
    }
    fn audio(&mut self, pcm: &[f32], pts: Duration) -> Result<(), String> {
        self.0.audio(pcm, pts)
    }
    fn pause(&mut self, paused: bool) {
        self.0.pause(paused);
    }
    fn lane_ended(&mut self, audio: bool, at: Duration) {
        self.0.lane_ended(audio, at);
    }
    fn finish(self: Box<Self>) -> Result<(), String> {
        self.0.finish()
    }
    fn abandon(self: Box<Self>) {
        self.0.abandon();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clip of `frames` frames at 30 fps (a moving pattern, a 440 Hz tone) written with the
    /// recorder's own `FileSink`, stamped the way a session stamps (no waiting needed).
    /// An error only when the sink cannot be opened (no encoder on this PC).
    pub(super) fn write_clip(path: &Path, video: bool, frames: u32) -> Result<(), String> {
        let mut sink = FileSink::open(path, video.then(|| VideoFmt::of(640, 360, 30)), true)?;
        let mut tone = 0u64;
        for n in 0..frames {
            let pts = Duration::from_millis(u64::from(n) * 1000 / 30);
            if video {
                // the top half red, the bottom half blue (a trim that flips or shears the picture
                // is seen); a little motion in the green
                let mut frame = vec![255u8; 640 * 360 * 4];
                for (i, px) in frame.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let top = i / 640 < 180;
                    *px = match top {
                        true => [220, (n % 40) as u8, 30, 255],
                        false => [30, (n % 40) as u8, 220, 255],
                    };
                }
                sink.video(&frame, pts).unwrap();
            }
            // 1600 stereo frames = 33 ms of the tone
            let mut pcm = Vec::with_capacity(3200);
            for _ in 0..1600 {
                let s = (tone as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.3;
                pcm.extend([s, s]);
                tone += 1;
            }
            sink.audio(&pcm, pts).unwrap();
        }
        sink.finish().unwrap();
        Ok(())
    }

    /// Whether RGBA `px` (`w` x `h`, top-down) shows the test clip upright and unsheared: red at
    /// the left, middle and right of the top quarter, blue at the same columns of the bottom
    /// quarter (a flip swaps them; a sheared row mixes the columns; compression allowed for).
    pub(super) fn red_over_blue(px: &[u8], w: usize, h: usize) -> bool {
        let at = |x: usize, y: usize| -> [u8; 3] {
            let i = (y * w + x) * 4;
            [px[i], px[i + 1], px[i + 2]]
        };
        let red = |p: [u8; 3]| p[0] > 150 && p[2] < 110;
        let blue = |p: [u8; 3]| p[2] > 150 && p[0] < 110;
        px.len() >= w * h * 4
            && [w / 8, w / 2, w * 7 / 8]
                .into_iter()
                .all(|x| red(at(x, h / 4)) && blue(at(x, h * 3 / 4)))
    }

    /// U05B-2: about 2 s are recorded with `FileSink`, 0.5-1.5 s of them are trimmed by this
    /// OS's backend: the copy is one second long (within a frame and a sound buffer), the
    /// original is byte for byte as it was, and a stopped trim fails as "cancelled".
    /// `length_of` is this backend's own reader (a file's length, or none). A PC that cannot
    /// write the clip (no encoder) skips with a note.
    pub(super) fn trim_a_real_clip(
        ext: &str,
        video: bool,
        length_of: fn(&Path) -> Option<Duration>,
        picture_of: fn(&Path) -> Option<(u32, bool, bool)>,
    ) {
        let dir = std::env::temp_dir().join(format!("oc-trim-{}-{ext}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join(format!("rec.{ext}"));
        if let Err(why) = write_clip(&src, video, 60) {
            let _ = std::fs::remove_dir_all(&dir);
            return eprintln!("{ext}: no sink here ({why}), the real trim was not run");
        }
        let before = std::fs::read(&src).unwrap();
        let copy = dir.join(format!("rec-trimmed.{ext}"));
        let stop = std::sync::atomic::AtomicBool::new(false);
        let mut last = 0.0;
        trim_exact(
            &src,
            &copy,
            Duration::from_millis(500),
            Duration::from_millis(1500),
            !video,
            &stop,
            &mut |p| last = p,
        )
        .unwrap();
        assert_eq!(last, 1.0, "progress ends at 1");
        assert_eq!(
            std::fs::read(&src).unwrap(),
            before,
            "the original is untouched"
        );
        let kept = length_of(&copy)
            .expect("the trimmed file has a length")
            .as_secs_f64();
        let whole = length_of(&src)
            .expect("the clip has a length")
            .as_secs_f64();
        assert!(
            (kept - 1.0).abs() <= 1.0 / 30.0,
            "{kept} s kept of 0.5-1.5 s"
        );
        assert!((whole - 2.0).abs() <= 0.1, "{whole} s recorded");
        // (Save as copy and Save trimmed both write this file) a video keeps its PICTURE: the
        // length alone is satisfied by the sound, which is how a trim that wrote no video passed
        if video {
            let (frames, varied, upright) =
                picture_of(&copy).expect("the trimmed file has a video stream");
            assert!(frames >= 20, "{frames} decoded frames for 1 s of video");
            assert!(
                varied,
                "the pictures are not uniform (the pattern's pixels vary)"
            );
            assert!(
                upright,
                "the top stays red, the bottom blue, the rows are not sheared"
            );
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let other = dir.join(format!("stopped.{ext}"));
        let why = trim_exact(
            &src,
            &other,
            Duration::ZERO,
            Duration::from_secs(1),
            !video,
            &stop,
            &mut |_| {},
        );
        assert_eq!(why, Err("cancelled".to_string()));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// R-16: stream copies of a 10 s clip (sound all along), each cut compared with what the cut
    /// must give; a copy that ignores the seek or the stop keeps the whole 10 s and fails both:
    /// - 5-7 s and 8-9 s: each starts on the clip's last keyframe (read from the file) at or
    ///   before its in-point, or up to `max_early` s before that one (GStreamer lands on it
    ///   exactly; Media Foundation's mp4 reader lands up to two GOPs earlier, measured), and
    ///   ends at its out-point;
    /// - audio only: no keyframes, the cut is the range: 2 s and 1 s.
    ///
    /// The picture, the original and the progress (1 at the end) are checked, and no encoder is
    /// opened. A PC without the encoders or the demuxers skips with a note.
    pub(super) fn copy_a_real_clip(
        ext: &str,
        video: bool,
        length_of: fn(&Path) -> Option<Duration>,
        picture_of: fn(&Path) -> Option<(u32, bool, bool)>,
        keyframes_of: fn(&Path) -> Vec<f64>,
        max_early: f64,
    ) {
        let dir = std::env::temp_dir().join(format!("oc-copy-{}-{ext}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join(format!("rec.{ext}"));
        if let Err(why) = write_clip(&src, video, 300) {
            let _ = std::fs::remove_dir_all(&dir);
            return eprintln!("{ext}: no sink here ({why}), the real copy was not run");
        }
        let before = std::fs::read(&src).unwrap();
        let whole = length_of(&src)
            .expect("the clip has a length")
            .as_secs_f64();
        assert!((9.9..=10.2).contains(&whole), "{whole} s recorded");
        // where the pictures of THIS clip can be cut: the file's own keyframes, so a cut starts
        // on the last one at or before `a`
        let keys = keyframes_of(&src);
        assert!(
            !video || keys.first() == Some(&0.0),
            "{ext}: keyframes {keys:?}"
        );
        let cuts: [(u64, u64); 2] = [(5, 7), (8, 9)];
        for (n, (a, b)) in cuts.into_iter().enumerate() {
            // a sound alone is cut where asked (a little over: one packet), a picture on its keyframe
            let from = match video {
                true => keys
                    .iter()
                    .rev()
                    .find(|k| **k <= a as f64)
                    .copied()
                    .unwrap_or(0.0),
                false => a as f64,
            };
            // the backend may start up to `max_early` s before that keyframe, never later
            let early = match video {
                true => max_early,
                false => 0.0,
            };
            let (low, high) = ((b as f64 - from) - 0.1, (b as f64 - from) + early + 0.15);
            let out = dir.join(format!("cut{n}.{ext}"));
            let stop = std::sync::atomic::AtomicBool::new(false);
            let mut last = 0.0;
            let opened = ENCODERS_OPENED.with(std::cell::Cell::get);
            let done = trim_copy(
                &src,
                &out,
                Duration::from_secs(a),
                Duration::from_secs(b),
                !video,
                &stop,
                &mut |p| last = p,
            );
            if let Err(why) = &done
                && why.starts_with("Cutting needs")
            {
                let _ = std::fs::remove_dir_all(&dir);
                return eprintln!("{ext}: {why}, the real copy was not run");
            }
            done.unwrap();
            assert_eq!(
                ENCODERS_OPENED.with(std::cell::Cell::get),
                opened,
                "no encoder"
            );
            assert_eq!(last, 1.0, "progress ends at 1");
            let kept = length_of(&out)
                .expect("the copy has a length")
                .as_secs_f64();
            assert!(
                (low..=high).contains(&kept),
                "{ext}: {a}-{b} s kept {kept} s, wanted {low}-{high} s (keyframes {keys:?})"
            );
            if video {
                let (frames, varied, upright) = picture_of(&out).expect("the copy has a picture");
                assert!(
                    frames >= 25 && varied && upright,
                    "{frames} {varied} {upright}"
                );
            }
        }
        assert_eq!(
            std::fs::read(&src).unwrap(),
            before,
            "the original is untouched"
        );
        // Stop raised in the middle of a copy (from its own progress, after the first picture
        // is written): the copy ends "cancelled" within a deadline and leaves no file
        let stop = std::sync::atomic::AtomicBool::new(false);
        let out = dir.join(format!("stopped.{ext}"));
        let begun = std::time::Instant::now();
        let why = trim_copy(
            &src,
            &out,
            Duration::from_secs(5),
            Duration::from_secs(7),
            !video,
            &stop,
            &mut |p| {
                if p > 0.0 {
                    stop.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            },
        );
        assert_eq!(why, Err("cancelled".to_string()), "{ext}");
        assert!(
            begun.elapsed() < Duration::from_secs(5),
            "{ext}: {:?}",
            begun.elapsed()
        );
        assert!(!out.exists(), "{ext}: a stopped copy leaves no file");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// R-18: a 6 s clip (picture and sound) saved the three other ways, 2-4 s of it, each result
    /// read back by this backend (`streams_of`: whether it has a picture, whether a sound):
    /// - without sound: a picture, no sound, the picture right side up, ~2 s;
    /// - sound only: a sound, no picture, ~2 s;
    /// - GIF: 20 frames of 10 cs, at most 800 wide, the colours kept.
    ///
    /// No encoder of the recorder is opened by any of them; a stop raised after the first progress
    /// ends each within a deadline as "cancelled" and leaves no file. A PC without the encoders
    /// or the demuxers skips with a note.
    pub(super) fn export_a_real_clip(
        sound_ext: &str,
        streams_of: fn(&Path) -> (bool, bool),
        length_of: fn(&Path) -> Option<Duration>,
        picture_of: fn(&Path) -> Option<(u32, bool, bool)>,
    ) {
        let dir = std::env::temp_dir().join(format!("oc-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("rec.mp4");
        if let Err(why) = write_clip(&src, true, 180) {
            let _ = std::fs::remove_dir_all(&dir);
            return eprintln!("no sink here ({why}), the real exports were not run");
        }
        let (a, b) = (Duration::from_secs(2), Duration::from_secs(4));
        let opened = ENCODERS_OPENED.with(std::cell::Cell::get);
        let run = |how, out: &Path, stop: &std::sync::atomic::AtomicBool| {
            let mut last = 0.0;
            let done = export(how, &src, out, a, b, stop, &mut |p| last = p);
            (done, last)
        };
        let go = std::sync::atomic::AtomicBool::new(false);

        let quiet = dir.join("quiet.mp4");
        let (done, last) = run(Export::NoSound, &quiet, &go);
        if let Err(why) = &done
            && why.starts_with("Cutting needs")
        {
            let _ = std::fs::remove_dir_all(&dir);
            return eprintln!("{why}, the real exports were not run");
        }
        done.unwrap();
        assert_eq!(last, 1.0);
        assert_eq!(
            streams_of(&quiet),
            (true, false),
            "without sound: a picture alone"
        );
        let (frames, varied, upright) = picture_of(&quiet).expect("a picture");
        assert!(
            frames >= 25 && varied && upright,
            "{frames} {varied} {upright}"
        );
        let kept = length_of(&quiet).expect("a length").as_secs_f64();
        assert!((1.8..=3.6).contains(&kept), "{kept} s of 2-4 s");

        let sound = dir.join(format!("sound.{sound_ext}"));
        run(Export::SoundOnly, &sound, &go).0.unwrap();
        assert_eq!(streams_of(&sound), (false, true), "sound only: no picture");
        let kept = length_of(&sound).expect("a length").as_secs_f64();
        assert!((1.8..=2.2).contains(&kept), "{kept} s of 2 s");

        let anim = dir.join("clip.gif");
        run(Export::Gif, &anim, &go).0.unwrap();
        let mut d = ::gif::DecodeOptions::new();
        d.set_color_output(::gif::ColorOutput::RGBA);
        let mut r = d.read_info(std::fs::File::open(&anim).unwrap()).unwrap();
        assert_eq!(r.width(), 640, "a 640 px clip is not enlarged");
        let (mut n, mut first) = (0, None);
        while let Some(f) = r.read_next_frame().unwrap() {
            assert_eq!(f.delay, 10);
            first.get_or_insert_with(|| f.buffer.to_vec());
            n += 1;
        }
        assert!((19..=21).contains(&n), "{n} frames for 2 s at 10 fps");
        let px = first.unwrap();
        assert!(
            red_over_blue(&px, r.width() as usize, r.height() as usize),
            "the GIF is upright and keeps its colours"
        );

        assert_eq!(
            ENCODERS_OPENED.with(std::cell::Cell::get),
            opened,
            "no encoder"
        );

        for (how, name) in [
            (Export::NoSound, "stop.mp4"),
            (Export::SoundOnly, "stop.snd"),
            (Export::Gif, "stop.gif"),
        ] {
            let out = if how == Export::SoundOnly {
                dir.join(format!("stop.{sound_ext}"))
            } else {
                dir.join(name)
            };
            let stop = std::sync::atomic::AtomicBool::new(false);
            let begun = std::time::Instant::now();
            let why = export(how, &src, &out, a, b, &stop, &mut |p| {
                if p > 0.0 {
                    stop.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            });
            assert_eq!(why, Err("cancelled".to_string()), "{how:?}");
            assert!(begun.elapsed() < Duration::from_secs(5), "{how:?}");
            assert!(!out.exists(), "{how:?}: a stopped export leaves no file");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// R-16: a clip whose sound starts 6 s after its picture (8 s of picture), made by `make`
    /// (our own recorder cannot write one: its muxer queue blocks the picture): the picture is
    /// all queued for the muxer long before the first sound arrives; the copy must still end
    /// (a blocked push would wait forever), with the whole 7 s asked for. The copy runs on its
    /// own thread and is polled against a deadline; past it the copy is stopped and the test
    /// fails.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(super) fn copy_a_clip_whose_sound_starts_late(
        ext: &str,
        length_of: fn(&Path) -> Option<Duration>,
        make: fn(&Path) -> Result<(), String>,
    ) {
        let dir = std::env::temp_dir().join(format!("oc-late-{}-{ext}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (src, out) = (
            dir.join(format!("rec.{ext}")),
            dir.join(format!("cut.{ext}")),
        );
        if let Err(why) = make(&src) {
            let _ = std::fs::remove_dir_all(&dir);
            return eprintln!("{ext}: no sink here ({why}), the late-sound copy was not run");
        }
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let (s2, o2, st2) = (src.clone(), out.clone(), stop.clone());
        std::thread::spawn(move || {
            let done = trim_copy(
                &s2,
                &o2,
                Duration::ZERO,
                Duration::from_secs(7),
                false,
                &st2,
                &mut |_| {},
            );
            let _ = tx.send(done);
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        let done = loop {
            match rx.try_recv() {
                Ok(done) => break done,
                Err(_) if std::time::Instant::now() >= deadline => {
                    stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    panic!("{ext}: the copy of a clip with late sound did not end in 60 s");
                }
                Err(_) => std::thread::yield_now(),
            }
        };
        if let Err(why) = &done
            && why.starts_with("Cutting needs")
        {
            let _ = std::fs::remove_dir_all(&dir);
            return eprintln!("{ext}: {why}, the late-sound copy was not run");
        }
        done.unwrap();
        let kept = length_of(&out).expect("a length").as_secs_f64();
        assert!((6.9..=7.2).contains(&kept), "{ext}: {kept} s kept of 0-7 s");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// B-10: every picture lasts until the next one's time (a slow capture, a pause the times
    /// already leave out), the last one a frame; none or one picture is fine.
    #[test]
    fn b10_a_picture_lasts_until_the_next_one() {
        const FRAME: i64 = 10_000_000 / 30;
        let mut held = HeldPicture::default();
        assert_eq!(held.last(30), None::<(u8, i64)>, "nothing recorded");
        assert_eq!(held.push(1, 0), None);
        assert_eq!(held.last(30), Some((1, FRAME)), "one picture");
        assert_eq!(held.last(30), None, "written once");
        assert_eq!(held.push(1, 0), None);
        assert_eq!(held.push(2, FRAME), Some((1, FRAME)));
        assert_eq!(held.push(3, 4 * FRAME), Some((2, 3 * FRAME)), "fell behind");
        assert_eq!(held.push(4, 4 * FRAME), Some((3, 1)), "never zero");
        assert_eq!(held.last(30), Some((4, FRAME)));
        // a time that goes backwards: the lengths still add up to last minus first
        assert_eq!(held.push(1, 10), None);
        assert_eq!(held.push(2, 5), Some((1, 1)));
        assert_eq!(held.push(3, 20), Some((2, 9)));
    }

    /// B-10: a cut opens on the picture on screen at its in-point, however long ago it began.
    #[test]
    fn b10_a_cut_opens_on_the_picture_on_screen_at_the_in_point() {
        let ms = Duration::from_millis;
        let long = |n| Some(ms(n));
        let mut cut = FromInPoint::new(ms(500));
        assert_eq!(cut.push(1, ms(0), long(100), 30), [None, None]);
        assert_eq!(cut.push(2, ms(100), long(33), 30), [None, None]);
        assert_eq!(
            cut.push(3, ms(900), long(33), 30),
            [Some((2, ms(0))), Some((3, ms(400)))],
            "another follows: on screen until it, whatever its length says"
        );
        assert_eq!(cut.push(4, ms(933), None, 30), [None, Some((4, ms(433)))]);
        assert_eq!(cut.end(), None);
        // one begun exactly at the in-point replaces the one before it
        let mut cut = FromInPoint::new(ms(500));
        cut.push(1, ms(0), long(500), 30);
        assert_eq!(cut.push(2, ms(500), None, 30), [None, Some((2, ms(0)))]);
        // the last picture, still showing at the in-point: the whole cut
        let mut cut = FromInPoint::new(ms(500));
        cut.push(1, ms(0), long(501), 30);
        assert_eq!(cut.end(), Some((1, ms(0))));
        assert_eq!(cut.end(), None);
        // the clip ended before the in-point: nothing
        for len in [long(500), long(0), None] {
            let mut cut = FromInPoint::new(ms(500));
            cut.push(1, ms(0), len, 30);
            assert_eq!(cut.end(), None, "{len:?}");
        }
        // no length: one frame
        let mut cut = FromInPoint::new(ms(500));
        cut.push(1, ms(490), None, 30);
        assert_eq!(cut.end(), Some((1, ms(0))));
    }

    /// B-10: the pictures a GIF is made of start at the in-point with the one on screen there, also
    /// when it began before. (Times only rise: Windows' encoder fills gaps with repeats.)
    #[test]
    fn b10_the_pictures_of_a_cut_start_at_its_in_point() {
        let dir = crate::shared::paths::test_dir("b10-cut");
        let Ok(ext) = plan(true).map(|p| p.ext) else {
            crate::log!("no video encoder: skipped");
            return;
        };
        let path = dir.join(format!("sparse.{ext}"));
        let mut sink = FileSink::open(&path, Some(VideoFmt::of(64, 64, 30)), false).unwrap();
        // one grey a second: 20, 70, 120, ...
        for n in 0..5u8 {
            let frame = vec![20 + 50 * n; 64 * 64 * 4];
            sink.video(&frame, Duration::from_secs(n.into())).unwrap();
        }
        sink.finish().unwrap();
        let mut shown = Vec::new();
        imp::frames(
            &path,
            Duration::from_millis(1500),
            Duration::from_millis(3500),
            &std::sync::atomic::AtomicBool::new(false),
            &mut |rgba, _, _, at| {
                shown.push((at, rgba[0]));
                Ok(())
            },
        )
        .unwrap();
        let (first, grey) = shown[0];
        assert_eq!(first, Duration::ZERO);
        assert!(grey.abs_diff(70) < 20, "the second picture, not {grey}");
        assert!(shown.windows(2).all(|w| w[0].0 < w[1].0), "{shown:?}");
        assert!(shown.iter().all(|p| p.0 < Duration::from_secs(2)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// B-10: the file is as long as the pictures' times say, not their number / `fps` (a
    /// capture that only manages 10 a second in a 30 fps recording). Windows: run on the VM.
    #[test]
    fn b10_a_recording_that_falls_behind_keeps_its_length() {
        let dir = crate::shared::paths::test_dir("b10-slow");
        let Ok(ext) = plan(true).map(|p| p.ext) else {
            crate::log!("no video encoder: skipped");
            return;
        };
        let path = dir.join(format!("slow.{ext}"));
        let mut sink = FileSink::open(&path, Some(VideoFmt::of(64, 64, 30)), false).unwrap();
        let frame = vec![128u8; 64 * 64 * 4];
        for n in 0..30 {
            sink.video(&frame, Duration::from_millis(n * 100)).unwrap();
        }
        sink.finish().unwrap();
        let secs = length_of(&path).expect("a length").as_secs_f64();
        assert!((2.85..3.15).contains(&secs), "{secs} s for 3 s of pictures");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// R-16, run by hand: `OC_R16_OUT=<file> OC_R16_SECONDS=<n> cargo test r16_vm_make -- --ignored
    /// --nocapture` records a 1080p 30 fps clip with sound (a moving pattern, a tone) with this
    /// OS's own recorder encoder, as fast as it takes frames: a long recording-like file to cut.
    #[test]
    #[ignore = "a manual helper that writes a long file (see the doc)"]
    fn r16_vm_make_a_long_clip() {
        let (Ok(out), Ok(secs)) = (std::env::var("OC_R16_OUT"), std::env::var("OC_R16_SECONDS"))
        else {
            return eprintln!("OC_R16_OUT / OC_R16_SECONDS not set");
        };
        let frames = secs.parse::<u32>().expect("seconds") * 30;
        let began = std::time::Instant::now();
        let mut sink =
            FileSink::open(Path::new(&out), Some(VideoFmt::of(1920, 1080, 30)), true).unwrap();
        // the flat picture is made once; each frame is a copy of it with a bar that moves
        let mut base = vec![255u8; 1920 * 1080 * 4];
        for (i, px) in base.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *px = match i / 1920 < 540 {
                true => [220, 30, 30, 255],
                false => [30, 30, 220, 255],
            };
        }
        let mut frame = base.clone();
        let mut tone = 0u64;
        for n in 0..frames {
            frame.copy_from_slice(&base);
            let x = (n as usize * 7) % 1800;
            for y in 0..1080usize {
                let row = &mut frame[(y * 1920 + x) * 4..(y * 1920 + x + 120) * 4];
                for px in row.as_chunks_mut::<4>().0.iter_mut() {
                    *px = [40, 220, (n % 200) as u8, 255];
                }
            }
            let pts = Duration::from_millis(u64::from(n) * 1000 / 30);
            sink.video(&frame, pts).unwrap();
            let mut pcm = Vec::with_capacity(3200);
            for _ in 0..1600 {
                let v = (tone as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.3;
                pcm.extend([v, v]);
                tone += 1;
            }
            sink.audio(&pcm, pts).unwrap();
        }
        sink.finish().unwrap();
        eprintln!(
            "R16 wrote {frames} frames to {out} in {:.1} s",
            began.elapsed().as_secs_f64()
        );
    }

    /// A1, run by hand on the VMs: `OC_GIF_W=2880 OC_GIF_H=1800 OC_GIF_SECONDS=3 cargo test
    /// a1_vm_export_speed -- --ignored --nocapture` records a screen-like clip with sound (a flat
    /// picture, a gradient box, a moving bar, a tone) with this OS's recorder encoder, then times
    /// every export of the trim view against the clip's length.
    /// `OC_A1_KEEP=<file>` only writes the clip; `OC_A1_SRC=<file>` times that clip; `OC_A1_ONLY=<name>`
    /// times one export (a separate process gives that export's own peak memory).
    #[test]
    #[ignore = "a manual timing (see the doc)"]
    fn a1_vm_export_speed() {
        let env = |k: &str, d: u32| {
            std::env::var(k)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(d)
        };
        let (w, h, secs) = (
            env("OC_GIF_W", 2880),
            env("OC_GIF_H", 1800),
            env("OC_GIF_SECONDS", 3),
        );
        let dir = std::env::temp_dir().join(format!("oc-a1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let given = std::env::var("OC_A1_SRC")
            .ok()
            .map(std::path::PathBuf::from);
        let keep = std::env::var("OC_A1_KEEP")
            .ok()
            .map(std::path::PathBuf::from);
        let src = given
            .clone()
            .or_else(|| keep.clone())
            .unwrap_or_else(|| dir.join("clip.mp4"));
        let (wu, hu) = (w as usize & !1, h as usize & !1);
        let began = std::time::Instant::now();
        let mut sink = given.is_none().then(|| {
            FileSink::open(&src, Some(VideoFmt::of(wu as u32, hu as u32, 30)), true).unwrap()
        });
        let mut base = vec![255u8; if sink.is_some() { wu * hu * 4 } else { 0 }];
        for (i, px) in base.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i % wu, i / wu);
            *px = match (x < wu / 3 && y < hu / 3, y < hu / 8) {
                (true, _) => [(x * 255 / wu) as u8, (y * 255 / hu) as u8, 120, 255],
                (_, true) => [40, 44, 52, 255],
                _ => [245, 245, 247, 255],
            };
        }
        let mut frame = base.clone();
        let mut tone = 0u64;
        for n in 0..if sink.is_some() { secs * 30 } else { 0 } {
            let sink = sink.as_mut().unwrap();
            frame.copy_from_slice(&base);
            let x = (n as usize * 11) % (wu - 200);
            for y in hu / 2..hu / 2 + 200 {
                for px in frame[(y * wu + x) * 4..(y * wu + x + 160) * 4]
                    .as_chunks_mut::<4>()
                    .0
                {
                    *px = [40, 160, (n % 200) as u8, 255];
                }
            }
            let pts = Duration::from_millis(u64::from(n) * 1000 / 30);
            sink.video(&frame, pts).unwrap();
            let mut pcm = Vec::with_capacity(3200);
            for _ in 0..1600 {
                let v = (tone as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.3;
                pcm.extend([v, v]);
                tone += 1;
            }
            sink.audio(&pcm, pts).unwrap();
        }
        if let Some(sink) = sink {
            sink.finish().unwrap();
            eprintln!(
                "A1 {w}x{h} {secs} s clip made in {:.2} s",
                began.elapsed().as_secs_f64()
            );
        }
        if keep.is_some() {
            return;
        }
        let only = std::env::var("OC_A1_ONLY").unwrap_or_default();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let (a, b) = (
            Duration::from_millis(500),
            Duration::from_secs(u64::from(secs)) - Duration::from_millis(500),
        );
        let time = |name: &str, run: &dyn Fn(&Path) -> Result<(), String>| {
            if !only.is_empty() && !name.contains(only.as_str()) {
                return;
            }
            let out = dir.join(format!("out-{}.mp4", name.replace(' ', "_")));
            let began = std::time::Instant::now();
            let done = run(&out);
            let kb = [
                out.clone(),
                out.with_extension("gif"),
                out.with_extension("m4a"),
                out.with_extension("ogg"),
            ]
            .iter()
            .filter_map(|f| std::fs::metadata(f).ok())
            .map(|m| m.len() / 1024)
            .max()
            .unwrap_or(0);
            eprintln!(
                "A1 {name:<14} {:>6.2} s  ({:.2}x the {secs} s clip) {kb} KB {done:?}",
                began.elapsed().as_secs_f64(),
                began.elapsed().as_secs_f64() / f64::from(secs),
            );
        };
        let cut = |how, whole| {
            move |o: &Path| {
                save_cut(
                    how,
                    whole,
                    &dir_src(),
                    o,
                    a,
                    b,
                    false,
                    &std::sync::atomic::AtomicBool::new(false),
                    &mut |_| {},
                )
            }
        };
        fn dir_src() -> std::path::PathBuf {
            std::path::PathBuf::from(std::env::var("OC_A1_SRC").unwrap())
        }
        // SAFETY: a single-threaded test sets its own variable before any reader.
        unsafe { std::env::set_var("OC_A1_SRC", &src) };
        time("save as copy", &cut(Cut::Copy, true));
        time("save as MP4", &cut(Cut::Copy, false));
        time("exact cut", &cut(Cut::Exact, false));
        time("without sound", &|o| {
            export(Export::NoSound, &src, o, a, b, &stop, &mut |_| {})
        });
        time("sound only", &|o| {
            export(
                Export::SoundOnly,
                &src,
                o.with_extension(if cfg!(windows) { "m4a" } else { "ogg" })
                    .as_path(),
                a,
                b,
                &stop,
                &mut |_| {},
            )
        });
        time("gif", &|o| {
            export(
                Export::Gif,
                &src,
                o.with_extension("gif").as_path(),
                a,
                b,
                &stop,
                &mut |_| {},
            )
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// R-16, run by hand on the VMs: `OC_R16_SRC=<file> OC_R16_FROM=<s> OC_R16_TO=<s>
    /// [OC_R16_OUT=<file>] cargo test r16_vm_cut -- --ignored --nocapture` stream-copies that
    /// range and prints how long it took and when the progress moved (a cut deep in a long file
    /// must move from its start, not sit at 0 %).
    #[test]
    #[ignore = "a manual check on a real file (see the doc)"]
    fn r16_vm_cut_a_real_file() {
        let env = |k: &str| std::env::var(k).ok();
        let (Some(src), Some(a), Some(b)) =
            (env("OC_R16_SRC"), env("OC_R16_FROM"), env("OC_R16_TO"))
        else {
            return eprintln!("OC_R16_SRC / OC_R16_FROM / OC_R16_TO not set");
        };
        let src = std::path::PathBuf::from(src);
        let dst = env("OC_R16_OUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("mp4");
                std::env::temp_dir().join(format!("oc-r16-cut.{ext}"))
            });
        let audio_only = matches!(
            dst.extension().and_then(|e| e.to_str()),
            Some("ogg" | "m4a")
        );
        let secs = |v: &str| Duration::from_secs_f64(v.parse().expect("seconds"));
        let stop = std::sync::atomic::AtomicBool::new(false);
        let began = std::time::Instant::now();
        let mut marks: Vec<(u32, f64)> = Vec::new();
        let mut seen = 0u32;
        let done = trim_copy(
            &src,
            &dst,
            secs(&a),
            secs(&b),
            audio_only,
            &stop,
            &mut |p| {
                let tenth = (p * 10.0) as u32;
                if marks.last().is_none_or(|m| m.0 != tenth) {
                    marks.push((tenth, began.elapsed().as_secs_f64()));
                }
                seen += 1;
            },
        );
        let took = began.elapsed().as_secs_f64();
        eprintln!(
            "R16 cut {a}-{b} s of {}: {done:?} in {took:.2} s",
            src.display()
        );
        eprintln!("R16 progress (tenth: seconds in): {marks:?}; {seen} reports");
        eprintln!(
            "R16 out {} bytes -> {}",
            std::fs::metadata(&dst).map_or(0, |m| m.len()),
            dst.display()
        );
        done.unwrap();
    }

    /// R-18, run by hand on the VMs: `OC_R18_SRC=<file> OC_R18_HOW=nosound|sound|gif
    /// OC_R18_FROM=<s> OC_R18_TO=<s> OC_R18_OUT=<file> [OC_R18_STOP_MS=<ms>] cargo test
    /// r18_vm_export -- --ignored --nocapture` exports that range of a real file, prints the
    /// time, the peak memory (Linux) and, with a stop after some milliseconds, whether the
    /// stopped export left a file behind.
    #[test]
    #[ignore = "a manual check on a real file (see the doc)"]
    fn r18_vm_export_a_real_file() {
        let env = |k: &str| std::env::var(k).ok();
        let (Some(src), Some(how), Some(a), Some(b), Some(out)) = (
            env("OC_R18_SRC"),
            env("OC_R18_HOW"),
            env("OC_R18_FROM"),
            env("OC_R18_TO"),
            env("OC_R18_OUT"),
        ) else {
            return eprintln!("OC_R18_SRC / HOW / FROM / TO / OUT not set");
        };
        let how = match how.as_str() {
            "nosound" => Export::NoSound,
            "sound" => Export::SoundOnly,
            _ => Export::Gif,
        };
        let secs = |v: &str| Duration::from_secs_f64(v.parse().expect("seconds"));
        let stop = std::sync::atomic::AtomicBool::new(false);
        let began = std::time::Instant::now();
        let stop_ms = env("OC_R18_STOP_MS").map(|v| v.parse::<u64>().expect("ms"));
        let done = export(
            how,
            Path::new(&src),
            Path::new(&out),
            secs(&a),
            secs(&b),
            &stop,
            &mut |_| {
                if stop_ms.is_some_and(|ms| began.elapsed().as_millis() as u64 >= ms) {
                    stop.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            },
        );
        let peak = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("VmHWM"))
                    .map(str::to_owned)
            });
        eprintln!(
            "R18 {done:?} in {:.2} s; {}; out exists: {}, {} bytes",
            began.elapsed().as_secs_f64(),
            peak.unwrap_or_else(|| "no VmHWM".into()),
            Path::new(&out).exists(),
            std::fs::metadata(&out).map_or(0, |m| m.len()),
        );
        if stop_ms.is_none() {
            done.unwrap();
        }
    }

    /// R-16: nothing trimmed is a plain byte copy that opens no encoder; a stopped one leaves no
    /// file; progress reaches 1.
    #[test]
    fn r16_a_whole_range_is_a_byte_copy_with_no_encoder() {
        let dir = std::env::temp_dir().join(format!("oc-whole-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (src, dst) = (dir.join("a.mp4"), dir.join("b.mp4"));
        let bytes: Vec<u8> = (0..3_000_000u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(&src, &bytes).unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let mut seen = Vec::new();
        let opened = ENCODERS_OPENED.with(std::cell::Cell::get);
        save_cut(
            Cut::Copy,
            true,
            &src,
            &dst,
            Duration::ZERO,
            Duration::from_secs(5),
            false,
            &stop,
            &mut |p| seen.push(p),
        )
        .unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), bytes);
        assert_eq!(seen.last(), Some(&1.0));
        assert!(seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
        assert_eq!(
            ENCODERS_OPENED.with(std::cell::Cell::get),
            opened,
            "no encoder"
        );
        // Exact on a whole range copies too (nothing to cut)
        save_cut(
            Cut::Exact,
            true,
            &src,
            &dst,
            Duration::ZERO,
            Duration::from_secs(5),
            false,
            &stop,
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(ENCODERS_OPENED.with(std::cell::Cell::get), opened);
        // stopped: within one chunk, no file left
        let gone = dir.join("c.mp4");
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let why = copy_file(&src, &gone, &stop, &mut |_| {});
        assert_eq!(why, Err("cancelled".to_string()));
        assert!(!gone.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_bitrate_follows_the_pixels_and_stays_in_range() {
        let hd = |fps| VideoFmt::of(1920, 1080, fps);
        let plan30 = RatePlan::for_video(hd(30));
        // R-17: 1080p30 Standard targets ~1.5-2.5 Mbit/s mean with a higher peak cap for motion.
        assert!(
            (1_500_000..=2_500_000).contains(&plan30.mean_bps),
            "mean_bps={}",
            plan30.mean_bps
        );
        assert!(plan30.peak_bps > plan30.mean_bps);
        assert_eq!(bitrate(hd(30)), plan30.mean_bps);
        assert!(bitrate(hd(60)) > bitrate(hd(30)));
        assert_eq!(bitrate(VideoFmt::of(64, 64, 30)), 300_000);
        // Quality levels order: Small < Standard < High.
        let small = RatePlan::for_video(VideoFmt::with_quality(
            1920,
            1080,
            RecordQuality {
                level: QualityLevel::Small,
                ..Default::default()
            },
        ));
        let high = RatePlan::for_video(VideoFmt::with_quality(
            1920,
            1080,
            RecordQuality {
                level: QualityLevel::High,
                ..Default::default()
            },
        ));
        assert!(small.mean_bps < plan30.mean_bps && plan30.mean_bps < high.mean_bps);
        assert!(small.mf_quality < plan30.mf_quality && plan30.mf_quality < high.mf_quality);
        assert!(high.x264_crf < plan30.x264_crf && plan30.x264_crf < small.x264_crf);
    }

    #[test]
    fn keyframe_interval_is_two_seconds() {
        assert_eq!(keyframe_interval(15), 30);
        assert_eq!(keyframe_interval(30), 60);
        assert_eq!(keyframe_interval(60), 120);
        assert_eq!(keyframe_interval(0), 1);
    }

    /// R04-70 + R-17: a size is made even; one over the limit or chosen scale is SCALED with its
    /// aspect ratio (never cut, never upscaled).
    #[test]
    fn a_size_is_made_even_and_scaled_not_cut() {
        assert_eq!(fit(1921, 1081), (1920, 1080));
        assert_eq!(fit(7680, 4320), (3840, 2160), "same ratio");
        assert_eq!(fit(3440, 1440), (3440, 1440), "under the limit: as it is");
        assert_eq!(fit(5120, 1440), (3840, 1080));
        let v = VideoFmt::of(7680, 4320, 30);
        assert_eq!((v.width, v.height, v.from), (3840, 2160, (7680, 4320)));
        assert_eq!(v.frame_bytes(), 7680 * 4320 * 4);
    }

    /// R-17: RecordQuality defaults and aspect-preserving scaling across aspect ratios.
    #[test]
    fn r17_record_quality_scales_whole_area_keeping_aspect_ratio() {
        let def = RecordQuality::default();
        assert_eq!(def.scale, RecordScale::Original);
        assert_eq!(def.fps, RecordFps::Fps30);
        assert_eq!(def.level, QualityLevel::Standard);

        // 16:9 downscaling
        assert_eq!(fit_scale(3840, 2160, RecordScale::P1080), (1920, 1080));
        assert_eq!(fit_scale(2560, 1440, RecordScale::P1080), (1920, 1080));
        assert_eq!(fit_scale(1920, 1080, RecordScale::P720), (1280, 720));
        // Never upscales smaller areas
        assert_eq!(fit_scale(1280, 720, RecordScale::P1080), (1280, 720));
        assert_eq!(fit_scale(800, 600, RecordScale::P720), (800, 600));
        // Portrait 9:16
        assert_eq!(fit_scale(1080, 1920, RecordScale::P720), (720, 1280));
        assert_eq!(fit_scale(1080, 1920, RecordScale::P1080), (1080, 1920));
        // Ultrawide 21:9 (3440x1440): scaled down keeping aspect ratio, even dimensions
        let (uw, uh) = fit_scale(3440, 1440, RecordScale::P1080);
        assert_eq!((uw, uh), (1920, 804));
        assert_eq!(uw % 2, 0);
        assert_eq!(uh % 2, 0);
        let orig_ar = 3440.0 / 1440.0;
        let scaled_ar = f64::from(uw) / f64::from(uh);
        assert!(
            (orig_ar - scaled_ar).abs() < 0.01,
            "{orig_ar} vs {scaled_ar}"
        );
        // 16:10 (2560x1600) and 4:3 (1600x1200) and 1:1 (1000x1000)
        assert_eq!(fit_scale(2560, 1600, RecordScale::P1080), (1728, 1080));
        assert_eq!(fit_scale(2560, 1600, RecordScale::P720), (1152, 720));
        assert_eq!(fit_scale(1600, 1200, RecordScale::P720), (960, 720));
        assert_eq!(fit_scale(1000, 1000, RecordScale::P720), (720, 720));
        // VideoFmt::with_quality preserves `from` (full captured area) while scaling output
        let q = RecordQuality {
            scale: RecordScale::P720,
            fps: RecordFps::Fps15,
            level: QualityLevel::Small,
        };
        let vf = VideoFmt::with_quality(1920, 1080, q);
        assert_eq!((vf.width, vf.height), (1280, 720));
        assert_eq!(vf.from, (1920, 1080));
        assert_eq!(vf.fps, 15);
        assert_eq!(vf.level, QualityLevel::Small);
        assert_eq!(RecordFps::Fps60.as_u32(), 60);
    }

    #[test]
    fn odd_pictures_and_empty_recordings_are_refused_before_any_encoder_starts() {
        let odd = VideoFmt {
            width: 101,
            height: 100,
            fps: 30,
            from: (101, 100),
            level: QualityLevel::Standard,
        };
        assert!(FileSink::open(Path::new("/x/a.mp4"), Some(odd), true).is_err());
        assert!(FileSink::open(Path::new("/x/a.mp4"), None, false).is_err());
    }

    /// R-17 step 2: RecordingConfig values map faithfully to RecordQuality.
    #[test]
    fn r17s_record_quality_maps_from_recording_config() {
        use crate::shared::config::{RecordingConfig, RecordingQuality, RecordingResolution};
        let def = RecordQuality::from_config(&RecordingConfig::default());
        assert_eq!(def, RecordQuality::default());

        let mut rc = RecordingConfig {
            resolution: RecordingResolution::P720,
            fps: 15,
            quality: RecordingQuality::Small,
            ..Default::default()
        };
        assert_eq!(
            RecordQuality::from_config(&rc),
            RecordQuality {
                scale: RecordScale::P720,
                fps: RecordFps::Fps15,
                level: QualityLevel::Small,
            }
        );

        rc.resolution = RecordingResolution::P1080;
        rc.fps = 60;
        rc.quality = RecordingQuality::High;
        assert_eq!(
            RecordQuality::from_config(&rc),
            RecordQuality {
                scale: RecordScale::P1080,
                fps: RecordFps::Fps60,
                level: QualityLevel::High,
            }
        );
    }
}
