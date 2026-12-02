//! The Linux encoder: GStreamer `appsrc` -> convert -> encoder -> muxer -> `filesink`.
//! The sources are live and stamp each buffer as it arrives, and a paused pipeline's clock
//! stands still, so a pause leaves no gap. L3 / L4 (docs/internal/reports-060): `x264enc` needs
//! no `h264parse` for `mp4mux`; `mp4mux` fragments only with `first-moov-then-finalise` on
//! 1.20 (a crash leaves a playable file); `vp8enc` wants an explicit bitrate and threads.
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::{FileSink, Plan, VideoFmt, bitrate};
use crate::shared::platform::gst::{Decode, Feed, Gst, Sample, quote_location};

/// How long closing the file may take.
const CLOSE: Duration = Duration::from_secs(20);

pub(super) struct Imp {
    feed: Feed,
    video: bool,
    audio: bool,
}

/// What the installed plugins can write, or which are missing (named: the words are shown).
fn plan_with(has: impl Fn(&str) -> bool, video: bool) -> Result<Plan, String> {
    let all = |names: &[&str]| names.iter().all(|n| has(n));
    match video {
        false if all(&["opusenc", "oggmux"]) => {
            return Ok(Plan {
                ext: "ogg",
                h264: false,
            });
        }
        true if all(&["x264enc", "mp4mux", "opusenc"]) => {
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
    let wanted: &[&str] = match (video, has("x264enc") || !has("vp8enc")) {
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

/// The pipeline for `path` (its extension picks the muxer).
fn pipeline(path: &Path, video: Option<VideoFmt>, audio: bool, threads: u32) -> String {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let file = path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let mux = match ext {
        "mp4" => "mp4mux name=mux fragment-duration=1000 fragment-mode=first-moov-then-finalise",
        "webm" => "webmmux name=mux",
        _ => "oggmux name=mux",
    };
    let mut line = format!("{mux} ! filesink location=\"{file}\"");
    if let Some(v) = video {
        let kbps = bitrate(v) / 1000;
        // over the encoders' limit: scaled (not cut) to what is written
        let scale = match v.from == (v.width, v.height) {
            true => String::new(),
            false => format!(
                "videoscale ! video/x-raw,width={},height={} ! ",
                v.width, v.height
            ),
        };
        let enc = match ext {
            "mp4" => format!(
                "x264enc speed-preset=ultrafast tune=zerolatency bitrate={kbps} key-int-max={}",
                v.fps * 2
            ),
            _ => format!(
                "vp8enc deadline=1 cpu-used=8 threads={threads} target-bitrate={} keyframe-max-dist={}",
                bitrate(v),
                v.fps * 2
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

impl Imp {
    pub(super) fn open(path: &Path, video: Option<VideoFmt>, audio: bool) -> Result<Imp, String> {
        let gst = Gst::get().ok_or("Recording needs GStreamer (your system's video plugins)")?;
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(4)) as u32;
        let line = pipeline(path, video, audio, threads);
        let names: &[&'static str] = match (video.is_some(), audio) {
            (true, true) => &["vsrc", "asrc"],
            (true, false) => &["vsrc"],
            _ => &["asrc"],
        };
        let feed = gst.feed(&line, names)?;
        Ok(Imp {
            feed,
            video: video.is_some(),
            audio,
        })
    }

    pub(super) fn video(&mut self, rgba: &[u8], pts: Duration) -> Result<(), String> {
        match self.video {
            true => self.feed.push("vsrc", rgba, pts),
            false => Ok(()),
        }
    }

    pub(super) fn audio(&mut self, pcm: &[f32], pts: Duration) -> Result<(), String> {
        if !self.audio {
            return Ok(());
        }
        // SAFETY: f32 has no padding; the same bytes, read as bytes.
        let bytes = unsafe {
            std::slice::from_raw_parts(pcm.as_ptr() as *const u8, std::mem::size_of_val(pcm))
        };
        self.feed.push("asrc", bytes, pts)
    }

    /// Timestamps come from the session (pauses already left out): nothing to stop here.
    pub(super) fn pause(&mut self, _paused: bool) {}

    /// Nothing to tell: dropping the feed stops the pipeline.
    pub(super) fn abandon(self) {}

    pub(super) fn finish(self) -> Result<(), String> {
        self.feed.finish(CLOSE)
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
        let no_x264 = |e: &str| e != "x264enc";
        assert_eq!(
            plan_with(no_x264, true),
            Ok(Plan {
                ext: "webm",
                h264: false
            })
        );
        assert_eq!(
            plan_with(no_x264, false),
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
        assert!(p.contains("webmmux") && p.contains("threads=3"), "{p}");
        assert!(
            p.contains(&format!("target-bitrate={}", bitrate(hd()))),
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
}
