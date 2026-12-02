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
#[allow(dead_code)] // hooks for upcoming recording quality settings UI (R-17)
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
#[allow(dead_code)] // hooks for upcoming recording quality settings UI (R-17)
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
#[allow(dead_code)] // hooks for upcoming recording quality settings UI (R-17)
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

/// Re-encodes `[start, end]` of `src` into `dst` (exact-frame cut), reporting progress `0.0..=1.0`
/// and aborting if `cancel` becomes `true`.
pub fn trim_file(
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

/// A file being written. `video` is none for audio only, `audio` none for a silent recording.
pub struct FileSink(imp::Imp);

impl FileSink {
    pub fn open(
        path: &Path,
        video: Option<VideoFmt>,
        audio: bool,
    ) -> Result<Box<dyn Sink>, String> {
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
    fn audio(&mut self, pcm: &[f32], pts: Duration) -> Result<(), String>;
    /// The recording is paused (`true`) or goes on (nothing is pushed in between).
    fn pause(&mut self, _paused: bool) {}
    /// Writes the rest and closes the file.
    fn finish(self: Box<Self>) -> Result<(), String>;
    /// Gives the file up on purpose (a stopped trim): no warning about an unfinished writer.
    fn abandon(self: Box<Self>) {}
}

impl Sink for FileSink {
    fn video(&mut self, rgba: &[u8], pts: Duration) -> Result<(), String> {
        self.0.video(rgba, pts)
    }
    fn audio(&mut self, pcm: &[f32], pts: Duration) -> Result<(), String> {
        self.0.audio(pcm, pts)
    }
    fn pause(&mut self, paused: bool) {
        self.0.pause(paused);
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
        trim_file(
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
        let why = trim_file(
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
}
