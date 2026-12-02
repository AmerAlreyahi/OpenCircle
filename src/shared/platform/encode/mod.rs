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

/// The picture: every frame pushed is `from.0 * from.1 * 4` RGBA bytes, `fps` of them a second;
/// it is written `width` x `height` (scaled, never cut, when `from` is over the encoders' limit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoFmt {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub from: (u32, u32),
}

impl VideoFmt {
    /// A picture of frames `w` x `h` (even sides: the caller rounds), written at `fit` of it.
    pub fn of(w: u32, h: u32, fps: u32) -> VideoFmt {
        let (width, height) = fit(w, h);
        VideoFmt {
            width,
            height,
            fps,
            from: (w, h),
        }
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

/// Roughly 0.08 bit per pixel per frame (1080p30 about 5 Mbps), in bits per second.
pub fn bitrate(v: VideoFmt) -> u32 {
    let bps = u64::from(v.width) * u64::from(v.height) * u64::from(v.fps) * 8 / 100;
    bps.clamp(500_000, 40_000_000) as u32
}

/// The longest side written (hardware H.264 tops out near 4096).
pub const MAX_SIDE: u32 = 3840;

/// Even sides (the encoders' 4:2:0 needs them), at most `MAX_SIDE` on the long edge, scaled with
/// the same ratio: the size a recording of `w` x `h` is written at.
pub fn fit(w: u32, h: u32) -> (u32, u32) {
    let long = w.max(h);
    let (w, h) = match long > MAX_SIDE {
        true => (
            (u64::from(w) * u64::from(MAX_SIDE) / u64::from(long)) as u32,
            (u64::from(h) * u64::from(MAX_SIDE) / u64::from(long)) as u32,
        ),
        false => (w, h),
    };
    (w.max(2) & !1, h.max(2) & !1)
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
        assert_eq!(bitrate(hd(30)), 4_976_640);
        assert!(bitrate(hd(60)) > bitrate(hd(30)));
        assert_eq!(bitrate(VideoFmt::of(64, 64, 30)), 500_000);
    }

    /// R04-70: a size is made even; one over the limit is SCALED with its ratio (never cut).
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

    #[test]
    fn odd_pictures_and_empty_recordings_are_refused_before_any_encoder_starts() {
        let odd = VideoFmt {
            width: 101,
            height: 100,
            fps: 30,
            from: (101, 100),
        };
        assert!(FileSink::open(Path::new("/x/a.mp4"), Some(odd), true).is_err());
        assert!(FileSink::open(Path::new("/x/a.mp4"), None, false).is_err());
    }
}
