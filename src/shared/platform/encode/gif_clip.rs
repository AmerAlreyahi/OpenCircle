//! R-18 "Save as GIF": the one export that re-encodes. A recording's range at `FPS` frames a
//! second, at most `MAX_WIDTH` px wide (scaled, never cropped, never enlarged), ONE colour table
//! for the whole clip (trained on pictures spread over it, so colours do not flicker between
//! frames). The OS decodes the pictures (`imp::frames`); everything else is here, so both
//! systems write the same GIF.
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::imp;

/// Frames a second.
pub const FPS: u32 = 10;
/// The widest picture written.
pub const MAX_WIDTH: u32 = 800;
/// A clip longer than this gets the menu's "Long clips make large GIFs" line.
pub const WARN_AFTER: Duration = Duration::from_secs(15);
/// A clip longer than this is not offered as a GIF.
pub const MAX_LEN: Duration = Duration::from_secs(60);

const STEP: Duration = Duration::from_millis(1000 / FPS as u64);
/// Pictures the colour table is trained on.
const SAMPLES: usize = 24;

/// The size a `w` x `h` picture is written at: at most `MAX_WIDTH` wide, the ratio kept.
pub fn size(w: u32, h: u32) -> (u32, u32) {
    match w <= MAX_WIDTH {
        true => (w.max(1), h.max(1)),
        false => (
            MAX_WIDTH,
            ((u64::from(h) * u64::from(MAX_WIDTH) + u64::from(w) / 2) / u64::from(w)).max(1) as u32,
        ),
    }
}

/// The picture `rgba` (`w` x `h`) scaled to `to` (the image crate's triangle filter): the same
/// bytes when it is already that size, else one new small picture. The source is wrapped, not copied.
fn scale<'a>(
    rgba: &'a [u8],
    (w, h): (u32, u32),
    (tw, th): (u32, u32),
) -> Result<std::borrow::Cow<'a, [u8]>, String> {
    use std::borrow::Cow;
    let img = image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(w, h, rgba)
        .ok_or("a picture of the recording could not be read")?;
    Ok(match (w, h) == (tw, th) {
        true => Cow::Borrowed(rgba),
        false => Cow::Owned(
            image::imageops::resize(&img, tw, th, image::imageops::FilterType::Triangle).into_raw(),
        ),
    })
}

/// What the writer is fed: `Pictures` is called with a closure that takes `(rgba, width, height,
/// time since the range's start)` for each picture, in order.
pub(super) type Each<'a> = &'a mut dyn FnMut(&[u8], u32, u32, Duration) -> Result<(), String>;
type Pictures<'a> = &'a dyn Fn(Each) -> Result<(), String>;

/// Writes `[start, end]` of `src` to `dst` as a GIF.
pub(super) fn write(
    src: &Path,
    dst: &Path,
    start: Duration,
    end: Duration,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    if end <= start {
        return Err("trim range is empty".into());
    }
    if end - start > MAX_LEN {
        return Err("a clip this long is not saved as a GIF".into());
    }
    let pictures = |each: Each| imp::frames(src, start, end, cancel, each);
    write_with(&pictures, dst, end - start, cancel, progress)
}

/// The two passes over `pictures`: the colour table, then the file.
fn write_with(
    pictures: Pictures,
    dst: &Path,
    span: Duration,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    let check = || match cancel.load(Ordering::Relaxed) {
        true => Err("cancelled".to_string()),
        false => Ok(()),
    };
    // a picture is kept every `STEP` of the clip's time (a 30 fps source gives every third)
    let kept = |due: &mut Duration, at: Duration| -> bool {
        let keep = at >= *due;
        if keep {
            *due = STEP * (at.as_nanos() / STEP.as_nanos() + 1) as u32;
        }
        keep
    };
    let span_s = span.as_secs_f64().max(0.001);
    let total = (span_s * f64::from(FPS)).ceil().max(1.0) as usize;
    let every = (total / SAMPLES).max(1);
    progress(0.0);

    // pass 1: pixels of pictures spread over the clip
    let mut trained: Vec<u8> = Vec::new();
    let (mut due, mut n) = (Duration::ZERO, 0usize);
    pictures(&mut |rgba, w, h, at| {
        check()?;
        if kept(&mut due, at) {
            if n % every == 0 {
                // every 4th pixel is enough to train the table (a few MB for all pictures)
                let small = scale(rgba, (w, h), size(w, h))?;
                for px in small.as_chunks::<4>().0.iter().step_by(4) {
                    trained.extend(px);
                }
            }
            n += 1;
        }
        progress((at.as_secs_f64() / span_s * 0.3).clamp(0.0, 0.3) as f32);
        Ok(())
    })?;
    if trained.is_empty() {
        return Err("the recording gave no picture".into());
    }
    // (speed 10: the same quality / time trade-off as the Studio's GIF)
    let table = color_quant::NeuQuant::new(10, 256, &trained);
    drop(trained);
    let mut palette = table.color_map_rgb();
    palette.resize(256 * 3, 0);

    // pass 2: every kept picture through the table into the file
    let mut file = Some(std::io::BufWriter::new(
        std::fs::File::create(dst).map_err(|e| format!("could not write the GIF: {e}"))?,
    ));
    let mut enc: Option<gif::Encoder<_>> = None;
    let (mut due, mut written) = (Duration::ZERO, 0usize);
    pictures(&mut |rgba, w, h, at| {
        check()?;
        if !kept(&mut due, at) {
            return Ok(());
        }
        let to = size(w, h);
        let small = scale(rgba, (w, h), to)?;
        let (w16, h16) = (
            u16::try_from(to.0).map_err(|_| "too wide for a GIF")?,
            u16::try_from(to.1).map_err(|_| "too tall for a GIF")?,
        );
        if enc.is_none() {
            let out = file.take().expect("the file is taken once");
            let mut e = gif::Encoder::new(out, w16, h16, &palette).map_err(|e| e.to_string())?;
            e.set_repeat(gif::Repeat::Infinite)
                .map_err(|e| e.to_string())?;
            enc = Some(e);
        }
        let indexed: Vec<u8> = small
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| table.index_of(p) as u8)
            .collect();
        let mut frame = gif::Frame::from_indexed_pixels(w16, h16, indexed, None);
        frame.delay = (100 / FPS) as u16;
        enc.as_mut()
            .expect("opened above")
            .write_frame(&frame)
            .map_err(|e| e.to_string())?;
        written += 1;
        progress((0.3 + at.as_secs_f64() / span_s * 0.69).clamp(0.3, 0.99) as f32);
        Ok(())
    })?;
    if written == 0 {
        return Err("the recording gave no picture".into());
    }
    drop(enc); // writes the trailer
    progress(1.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R-18: the sizes: never wider than 800, the ratio kept, never enlarged.
    #[test]
    fn r18_gif_size_is_at_most_800_wide_scaled_never_cropped_or_enlarged() {
        assert_eq!(size(1920, 1080), (800, 450));
        assert_eq!(size(3840, 1600), (800, 333));
        assert_eq!(size(800, 600), (800, 600));
        assert_eq!(size(640, 360), (640, 360));
        assert_eq!(size(2000, 1), (800, 1));
        assert_eq!(size(1080, 1920), (800, 1422));
    }

    /// R-18: 10 fps; the warning is above 15 s (not at 15 s); 60 s is the last length offered.
    #[test]
    fn r18_gif_rates_and_lengths() {
        assert_eq!(FPS, 10);
        assert_eq!(MAX_WIDTH, 800);
        assert!(Duration::from_secs(15) <= WARN_AFTER);
        assert!(Duration::from_millis(15_001) > WARN_AFTER);
        assert!(Duration::from_secs(60) <= MAX_LEN);
        assert!(Duration::from_millis(60_001) > MAX_LEN);
    }

    fn temp(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("oc-gif-{}-{tag}.gif", std::process::id()))
    }

    /// A synthetic 30 fps feed of `secs` seconds, 1600 x 900, the left half red, the right blue.
    fn feed(secs: u32) -> impl Fn(Each) -> Result<(), String> {
        move |each| {
            let (w, h) = (1600u32, 900u32);
            let mut px = vec![255u8; (w * h * 4) as usize];
            for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let left = (i as u32 % w) < w / 2;
                p[..3].copy_from_slice(&if left { [220, 30, 30] } else { [30, 30, 220] });
            }
            for n in 0..secs * 30 {
                each(&px, w, h, Duration::from_millis(u64::from(n) * 1000 / 30))?;
            }
            Ok(())
        }
    }

    /// R-18: a 2 s clip of a 30 fps feed is 20 frames, 800 x 450, 10 cs each, with the colours
    /// kept; no encoder of the recorder is opened (the GIF has its own writer).
    #[test]
    fn r18_the_gif_has_ten_frames_a_second_800_wide_and_the_colours() {
        let dst = temp("bounds");
        let stop = AtomicBool::new(false);
        let mut seen = Vec::new();
        let opened = super::super::ENCODERS_OPENED.with(std::cell::Cell::get);
        write_with(&feed(2), &dst, Duration::from_secs(2), &stop, &mut |p| {
            seen.push(p)
        })
        .unwrap();
        assert_eq!(seen.last(), Some(&1.0));
        assert!(seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
        assert_eq!(
            super::super::ENCODERS_OPENED.with(std::cell::Cell::get),
            opened
        );
        let mut d = gif::DecodeOptions::new();
        d.set_color_output(gif::ColorOutput::RGBA);
        let mut r = d.read_info(std::fs::File::open(&dst).unwrap()).unwrap();
        assert_eq!((r.width(), r.height()), (800, 450));
        let mut frames = 0;
        let mut first = None;
        while let Some(f) = r.read_next_frame().unwrap() {
            assert_eq!(f.delay, 10);
            first.get_or_insert_with(|| f.buffer.to_vec());
            frames += 1;
        }
        assert_eq!(frames, 20);
        let px = first.unwrap();
        let at = |x: usize| &px[(225 * 800 + x) * 4..(225 * 800 + x) * 4 + 3];
        assert!(at(100)[0] > 150 && at(100)[2] < 100, "red {:?}", at(100));
        assert!(at(700)[2] > 150 && at(700)[0] < 100, "blue {:?}", at(700));
        let _ = std::fs::remove_file(dst);
    }

    /// R-18: a stop is seen at once ("cancelled"); a clip over 60 s is refused before any
    /// decoding and leaves no file.
    #[test]
    fn r18_gif_stops_on_cancel_and_refuses_over_a_minute() {
        let dst = temp("stop");
        let stop = AtomicBool::new(false);
        let begun = std::time::Instant::now();
        let why = write_with(&feed(20), &dst, Duration::from_secs(20), &stop, &mut |p| {
            if p > 0.0 {
                stop.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(why, Err("cancelled".to_string()));
        assert!(begun.elapsed() < Duration::from_secs(5));
        let _ = std::fs::remove_file(&dst);
        let long = write(
            Path::new("none.mp4"),
            &dst,
            Duration::ZERO,
            MAX_LEN + Duration::from_millis(1),
            &stop,
            &mut |_| {},
        );
        assert!(long.unwrap_err().contains("not saved as a GIF"));
        assert!(!dst.exists());
    }
}
