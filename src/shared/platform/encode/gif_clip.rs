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
/// The most the first pass may keep of the clip (the boxes that changed from one picture to the
/// next, so a screen recording takes little): a clip that fits is decoded ONCE; one that does not
/// (a long, busy one) is decoded a second time. This is the peak of the pictures held.
const KEEP_BYTES: usize = 64 << 20;
/// The palette index written for a pixel that did not change (the GIF's transparent colour).
const CLEAR: u8 = 255;

/// The rectangle `(left, top, width, height)` where `now` differs from `before` (same size, `w`
/// items a row), or `None` when they are equal. Rows are compared as slices and only the rows that
/// differ are scanned for their first and last difference.
fn changed<T: PartialEq>(
    before: &[T],
    now: &[T],
    w: usize,
) -> Option<(usize, usize, usize, usize)> {
    let rows = now.len() / w;
    let row = |y: usize| (&before[y * w..(y + 1) * w], &now[y * w..(y + 1) * w]);
    let differs = |y: usize| row(y).0 != row(y).1;
    let top = (0..rows).find(|&y| differs(y))?;
    let bottom = (top..rows).rfind(|&y| differs(y))?;
    let (mut left, mut right) = (w, 0);
    for y in top..=bottom {
        let (a, b) = row(y);
        if a == b {
            continue;
        }
        left = left.min(a.iter().zip(b).position(|(p, q)| p != q)?);
        right = right.max(
            w - 1
                - a.iter()
                    .rev()
                    .zip(b.iter().rev())
                    .position(|(p, q)| p != q)?,
        );
    }
    Some((left, top, right - left + 1, bottom - top + 1))
}

/// What is kept of one small picture: the box that differs from the one before it (the whole
/// picture for the first, or one of another size), as RGBA rows; `rect: None` = identical.
struct Delta {
    to: (u32, u32),
    whole: bool,
    rect: Option<(usize, usize, usize, usize)>,
    rgba: Vec<u8>,
    /// Steps before this one that had no picture: the one before stays for them.
    missed: u32,
}

impl Delta {
    /// The picture before, for one more step.
    fn same(to: (u32, u32)) -> Delta {
        Delta {
            to,
            whole: false,
            rect: None,
            rgba: Vec::new(),
            missed: 0,
        }
    }
}

/// Cuts pictures into `Delta`s against the one before.
#[derive(Default)]
struct Differ {
    last: Vec<u8>,
    to: (u32, u32),
}

impl Differ {
    fn push(&mut self, small: &[u8], to: (u32, u32)) -> Delta {
        let w = to.0 as usize;
        if self.to != to || self.last.len() != small.len() {
            self.to = to;
            self.last.clear();
            self.last.extend_from_slice(small);
            let rect = Some((0, 0, w, to.1 as usize));
            return Delta {
                to,
                whole: true,
                rect,
                rgba: small.to_vec(),
                missed: 0,
            };
        }
        let rect = changed(self.last.as_chunks::<4>().0, small.as_chunks::<4>().0, w);
        let mut rgba = Vec::new();
        if let Some((l, t, rw, rh)) = rect {
            rgba.reserve(rw * rh * 4);
            for y in t..t + rh {
                let at = (y * w + l) * 4;
                rgba.extend_from_slice(&small[at..at + rw * 4]);
                self.last[at..at + rw * 4].copy_from_slice(&small[at..at + rw * 4]);
            }
        }
        Delta {
            to,
            whole: false,
            rect,
            rgba,
            missed: 0,
        }
    }
}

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

/// The picture `rgba` (`w` x `h`) scaled to `to` (the image crate's `thumbnail`, an averaging
/// filter several times faster than its triangle resize): the same bytes when it is already
/// that size, else one new small picture. The source is wrapped, not copied.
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
        false => Cow::Owned(image::imageops::thumbnail(&img, tw, th).into_raw()),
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
    // a picture is kept every `STEP` of the clip's time (a 30 fps source gives every third);
    // with it, the steps that passed without one: each shows the picture before for longer
    let kept = |due: &mut Duration, at: Duration| -> Option<u32> {
        (at >= *due).then(|| {
            let missed = ((at - *due).as_nanos() / STEP.as_nanos()) as u32;
            *due = STEP * (at.as_nanos() / STEP.as_nanos() + 1) as u32;
            missed
        })
    };
    let span_s = span.as_secs_f64().max(0.001);
    let total = (span_s * f64::from(FPS)).ceil().max(1.0) as usize;
    let every = (total / SAMPLES).max(1);
    progress(0.0);

    let begun = std::time::Instant::now();
    // pass 1: pixels of pictures spread over the clip; where the clip's boxes that changed fit
    // `KEEP_BYTES` they are kept too (no second decode)
    let mut trained: Vec<u8> = Vec::new();
    let mut store: Option<Vec<Delta>> = Some(Vec::new());
    let (mut held, mut differ) = (0usize, Differ::default());
    let (mut due, mut n) = (Duration::ZERO, 0usize);
    pictures(&mut |rgba, w, h, at| {
        check()?;
        if let Some(missed) = kept(&mut due, at) {
            let to = size(w, h);
            let sample = n % every == 0;
            if sample || store.is_some() {
                let small = scale(rgba, (w, h), to)?;
                if sample {
                    // every 4th pixel is enough to train the table (a few MB for all pictures)
                    for px in small.as_chunks::<4>().0.iter().step_by(4) {
                        trained.extend(px);
                    }
                }
                if let Some(all) = store.as_mut() {
                    let mut delta = differ.push(&small, to);
                    delta.missed = missed;
                    held += delta.rgba.len();
                    match held > KEEP_BYTES {
                        true => store = None, // too busy to keep: decoded again below
                        false => all.push(delta),
                    }
                }
            }
            n += 1;
        }
        progress((at.as_secs_f64() / span_s * 0.45).clamp(0.0, 0.45) as f32);
        Ok(())
    })?;
    if trained.is_empty() {
        return Err("the recording gave no picture".into());
    }
    let first = begun.elapsed();
    // (speed 10: the same quality / time trade-off as the Studio's GIF)
    // (255 colours: index `CLEAR` is kept free for "unchanged since the last picture")
    let table = color_quant::NeuQuant::new(10, usize::from(CLEAR), &trained);
    drop(trained);
    let mut palette = table.color_map_rgb();
    palette.resize(256 * 3, 0);
    let trained_at = begun.elapsed();

    // pass 2: every kept picture through the table into the file
    let mut out = Out {
        file: Some(std::io::BufWriter::new(
            std::fs::File::create(dst).map_err(|e| format!("could not write the GIF: {e}"))?,
        )),
        enc: None,
        palette: &palette,
        table: &table,
        canvas: Vec::new(),
        to: (0, 0),
        cores: std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(8),
    };
    let mut written = 0usize;
    match store {
        Some(all) => {
            let count = all.len();
            for (i, delta) in all.into_iter().enumerate() {
                check()?;
                out.put(delta)?;
                written += 1;
                progress((0.45 + 0.54 * (i + 1) as f64 / count as f64) as f32);
            }
        }
        None => {
            let mut differ = Differ::default();
            due = Duration::ZERO;
            pictures(&mut |rgba, w, h, at| {
                check()?;
                let Some(missed) = kept(&mut due, at) else {
                    return Ok(());
                };
                let to = size(w, h);
                let small = scale(rgba, (w, h), to)?;
                let mut delta = differ.push(&small, to);
                delta.missed = missed;
                out.put(delta)?;
                written += 1;
                progress((0.45 + at.as_secs_f64() / span_s * 0.54).clamp(0.45, 0.99) as f32);
                Ok(())
            })?;
        }
    }
    if written == 0 {
        return Err("the recording gave no picture".into());
    }
    // the last picture stays to the end of the range
    let steps = span.as_nanos().div_ceil(STEP.as_nanos()) as u32;
    let to = out.to;
    for _ in (due.as_nanos() / STEP.as_nanos()) as u32..steps {
        out.put(Delta::same(to))?;
    }
    drop(out); // writes the trailer
    crate::log!(
        "[opencircle] gif: {written} pictures; decode+scale {:?}, palette {:?}, index+write {:?}",
        first,
        trained_at - first,
        begun.elapsed() - trained_at
    );
    progress(1.0);
    Ok(())
}

/// The GIF being written: the palette, the picture on screen so far (as indexes) and the encoder.
struct Out<'a> {
    file: Option<std::io::BufWriter<std::fs::File>>,
    enc: Option<gif::Encoder<std::io::BufWriter<std::fs::File>>>,
    palette: &'a [u8],
    table: &'a color_quant::NeuQuant,
    canvas: Vec<u8>,
    /// The size of the last picture written.
    to: (u32, u32),
    cores: usize,
}

impl Out<'_> {
    /// The palette index of every pixel of `rgba`; screens have few colours, so the last answers
    /// are kept (the table's search is slow), and a big box is split over the cores.
    fn index(&self, rgba: &[u8]) -> Vec<u8> {
        let px = rgba.as_chunks::<4>().0;
        let mut out = vec![0u8; px.len()];
        let table = self.table;
        let one = |src: &[[u8; 4]], dst: &mut [u8]| {
            let mut seen = [None::<(u32, u8)>; 4096];
            for (p, o) in src.iter().zip(dst) {
                let key = u32::from_le_bytes(*p);
                let slot = &mut seen[(key.wrapping_mul(0x9E37_79B1) >> 20) as usize];
                *o = match *slot {
                    Some((k, ix)) if k == key => ix,
                    _ => {
                        let ix = table.index_of(p) as u8;
                        *slot = Some((key, ix));
                        ix
                    }
                };
            }
        };
        match px.len() < 150_000 || self.cores < 2 {
            true => one(px, &mut out),
            false => {
                let chunk = px.len().div_ceil(self.cores);
                std::thread::scope(|s| {
                    for (src, dst) in px.chunks(chunk).zip(out.chunks_mut(chunk)) {
                        s.spawn(move || one(src, dst));
                    }
                });
            }
        }
        out
    }

    /// Writes one picture: only the changed rectangle is stored; its unchanged pixels are
    /// transparent and the frame is kept (not erased) under the next one; an identical picture is
    /// one pixel (a picture of another size than the last: a whole frame).
    fn put(&mut self, d: Delta) -> Result<(), String> {
        // (nothing is on screen before the first picture)
        if self.enc.is_some() {
            for _ in 0..d.missed {
                self.put(Delta::same(self.to))?;
            }
        }
        let (w16, h16) = (
            u16::try_from(d.to.0).map_err(|_| "too wide for a GIF")?,
            u16::try_from(d.to.1).map_err(|_| "too tall for a GIF")?,
        );
        if self.enc.is_none() {
            let out = self.file.take().expect("the file is taken once");
            let mut e =
                gif::Encoder::new(out, w16, h16, self.palette).map_err(|e| e.to_string())?;
            e.set_repeat(gif::Repeat::Infinite)
                .map_err(|e| e.to_string())?;
            self.enc = Some(e);
        }
        let w = d.to.0 as usize;
        let one_pixel = || gif::Frame::from_indexed_pixels(1, 1, vec![CLEAR], Some(CLEAR));
        let mut frame = match d.rect {
            None => one_pixel(),
            Some((l, t, rw, rh)) => {
                let new = self.index(&d.rgba);
                if d.whole {
                    let f = gif::Frame::from_indexed_pixels(w16, h16, new.as_slice(), None);
                    self.canvas = new;
                    f
                } else {
                    let rows = |y: usize| (y * w + l)..(y * w + l + rw);
                    let old: Vec<u8> = (t..t + rh)
                        .flat_map(|y| self.canvas[rows(y)].iter().copied())
                        .collect();
                    for (k, y) in (t..t + rh).enumerate() {
                        self.canvas[rows(y)].copy_from_slice(&new[k * rw..(k + 1) * rw]);
                    }
                    match changed(&old, &new, rw) {
                        None => one_pixel(),
                        Some((cl, ct, cw, ch)) => {
                            let mut part = Vec::with_capacity(cw * ch);
                            for y in ct..ct + ch {
                                part.extend((cl..cl + cw).map(|x| {
                                    let i = y * rw + x;
                                    match old[i] == new[i] {
                                        true => CLEAR,
                                        false => new[i],
                                    }
                                }));
                            }
                            let mut f = gif::Frame::from_indexed_pixels(
                                cw as u16,
                                ch as u16,
                                part,
                                Some(CLEAR),
                            );
                            (f.left, f.top) = ((l + cl) as u16, (t + ct) as u16);
                            f
                        }
                    }
                }
            }
        };
        self.to = d.to;
        frame.dispose = gif::DisposalMethod::Keep;
        frame.delay = (100 / FPS) as u16;
        self.enc
            .as_mut()
            .expect("opened above")
            .write_frame(&frame)
            .map_err(|e| e.to_string())
    }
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

    /// B-10: a recording with gaps (a picture that stayed up for long) plays at its own speed:
    /// the picture before fills every step without one, the last one the rest of the range.
    #[test]
    fn b10_a_gif_of_a_recording_with_gaps_keeps_its_length() {
        let dst = temp("gaps");
        let gaps = |each: Each| {
            let px = vec![255u8; 64 * 64 * 4];
            for at in [0, 500, 600] {
                each(&px, 64, 64, Duration::from_millis(at))?;
            }
            Ok(())
        };
        let stop = AtomicBool::new(false);
        write_with(&gaps, &dst, Duration::from_secs(2), &stop, &mut |_| {}).unwrap();
        let mut r = gif::DecodeOptions::new()
            .read_info(std::fs::File::open(&dst).unwrap())
            .unwrap();
        let mut hundredths = 0;
        while let Some(f) = r.read_next_frame().unwrap() {
            hundredths += u32::from(f.delay);
        }
        assert_eq!(hundredths, 200);
        let _ = std::fs::remove_file(dst);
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

    /// W-E: two pictures that differ only in a small box: the second GIF frame is that box (with
    /// the rest transparent), an identical third one is a single pixel.
    #[test]
    fn w_e_a_frame_stores_only_the_changed_box() {
        let dst = temp("delta");
        let stop = AtomicBool::new(false);
        let (w, h) = (400u32, 300u32);
        let pic = |bx: Option<(u32, u32)>| {
            let mut px = vec![255u8; (w * h * 4) as usize];
            for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (i as u32 % w, i as u32 / w);
                let on =
                    bx.is_some_and(|(bx, by)| x >= bx && x < bx + 20 && y >= by && y < by + 10);
                p[..3].copy_from_slice(&if on { [30, 200, 30] } else { [220, 30, 30] });
            }
            px
        };
        let (a, b) = (pic(None), pic(Some((100, 50))));
        let pictures = |each: Each| {
            each(&a, w, h, Duration::ZERO)?;
            each(&b, w, h, Duration::from_millis(100))?;
            each(&b, w, h, Duration::from_millis(200))
        };
        write_with(
            &pictures,
            &dst,
            Duration::from_millis(300),
            &stop,
            &mut |_| {},
        )
        .unwrap();
        let mut r = gif::DecodeOptions::new()
            .read_info(std::fs::File::open(&dst).unwrap())
            .unwrap();
        let mut rects = Vec::new();
        while let Some(f) = r.read_next_frame().unwrap() {
            rects.push((f.left, f.top, f.width, f.height, f.transparent));
        }
        assert_eq!(rects[0], (0, 0, 400, 300, None));
        assert_eq!(rects[1], (100, 50, 20, 10, Some(CLEAR)));
        assert_eq!((rects[2].2, rects[2].3), (1, 1));
        let _ = std::fs::remove_file(dst);
    }

    /// W-E: a picture of another size than the one before is written whole (no panic).
    #[test]
    fn w_e_a_picture_of_another_size_is_a_whole_frame() {
        let dst = temp("resize");
        let stop = AtomicBool::new(false);
        let pic = |w: u32, h: u32| vec![200u8; (w * h * 4) as usize];
        let (a, b) = (pic(400, 300), pic(200, 100));
        let pictures = |each: Each| {
            each(&a, 400, 300, Duration::ZERO)?;
            each(&b, 200, 100, Duration::from_millis(100))
        };
        write_with(
            &pictures,
            &dst,
            Duration::from_millis(200),
            &stop,
            &mut |_| {},
        )
        .unwrap();
        let mut r = gif::DecodeOptions::new()
            .read_info(std::fs::File::open(&dst).unwrap())
            .unwrap();
        let mut sizes = Vec::new();
        while let Some(f) = r.read_next_frame().unwrap() {
            sizes.push((f.left, f.top, f.width, f.height));
        }
        assert_eq!(sizes, [(0, 0, 400, 300), (0, 0, 200, 100)]);
        let _ = std::fs::remove_file(dst);
    }

    /// A1: a clip whose changes fit the memory cap is decoded ONCE; a busy one (every picture
    /// all new) is decoded a second time, as before. Both write the same frame count.
    #[test]
    fn a1_a_clip_that_fits_is_decoded_once() {
        let stop = AtomicBool::new(false);
        let busy = |each: Each| {
            let (w, h) = (1600u32, 900u32);
            for n in 0..180u32 {
                let mut px = vec![255u8; (w * h * 4) as usize];
                for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let v = ((i as u32 % w) / 6 + n * 7) as u8;
                    p[..3].copy_from_slice(&[v, v.wrapping_mul(3), 255 - v]);
                }
                each(&px, w, h, Duration::from_millis(u64::from(n) * 1000 / 30))?;
            }
            Ok(())
        };
        let quiet = feed(6);
        let run = |source: &dyn Fn(Each) -> Result<(), String>, tag: &str| {
            let calls = std::cell::Cell::new(0);
            let pictures = |each: Each| {
                calls.set(calls.get() + 1);
                source(each)
            };
            let dst = temp(tag);
            write_with(&pictures, &dst, Duration::from_secs(6), &stop, &mut |_| {}).unwrap();
            let mut r = gif::DecodeOptions::new()
                .read_info(std::fs::File::open(&dst).unwrap())
                .unwrap();
            let mut frames = 0;
            while r.read_next_frame().unwrap().is_some() {
                frames += 1;
            }
            let _ = std::fs::remove_file(dst);
            (calls.get(), frames)
        };
        assert_eq!(
            run(&quiet, "quiet"),
            (1, 60),
            "a still screen: decoded once"
        );
        assert_eq!(
            run(&busy, "busy"),
            (2, 60),
            "all new every picture: over the cap"
        );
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
