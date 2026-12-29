//! Replays of real long captures (frames as the stitcher got them on the
//! Windows VM, `OPENCIRCLE_LONG_DUMP`), checked against the true page.
//!
//! The pages (docs/internal tooling, a local HTML file in Edge) draw a
//! ruler down their right edge, inside the strip matching ignores
//! (`scrollbar_strip`): each device row of the document in its own colour
//! (red = row & 255, green = row >> 8, blue = 0x55). Fixed bars cover it.
//! So every row of the result says which document row it came from, and the
//! true page is: the first frame's top bar, every document row once and in
//! order, the last frame's bottom bar.
//!
//! A fixture is two files in `testdata/replay/`: `<name>.png`, every
//! distinct row of the recording once (RGB), and `<name>.txt`, the size
//! (`w h`) then one line per frame: its rows as runs `start+len` of the
//! PNG's rows. Frames that scroll share their rows, so a few hundred frames
//! cost about one page.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::{BothWays, Push, Stitcher};

/// The ruler's blue: a row whose ruler pixel has it is a document row.
const RULER_B: u8 = 0x55;

struct Tape {
    w: usize,
    h: usize,
    frames: Vec<Vec<u8>>,
}

impl Tape {
    fn load(png_bytes: &[u8], runs: &str) -> Tape {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png_bytes))
            .read_info()
            .unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgb);
        let dict: Vec<u8> = (buf.as_chunks::<3>().0.iter())
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect();
        let mut lines = runs.lines();
        let size: Vec<usize> = (lines.next().unwrap().split(' '))
            .map(|v| v.parse().unwrap())
            .collect();
        let (w, h) = (size[0], size[1]);
        assert_eq!(w, info.width as usize);
        let stride = w * 4;
        let frames = lines
            .map(|line| {
                let mut f = Vec::with_capacity(stride * h);
                for run in line.split(' ') {
                    let (start, len) = run.split_once('+').unwrap();
                    let (start, len): (usize, usize) =
                        (start.parse().unwrap(), len.parse().unwrap());
                    f.extend_from_slice(&dict[start * stride..(start + len) * stride]);
                }
                assert_eq!(f.len(), stride * h);
                f
            })
            .collect();
        Tape { w, h, frames }
    }

    /// The ruler's column: the one near the right edge most rows of the first frame have it in.
    fn ruler_x(&self) -> usize {
        let f = &self.frames[0];
        let count = |x: usize| {
            (0..self.h)
                .filter(|&y| f[(y * self.w + x) * 4 + 2] == RULER_B)
                .count()
        };
        let x = (self.w.saturating_sub(12)..self.w)
            .max_by_key(|&x| count(x))
            .unwrap();
        assert!(count(x) > self.h / 2, "no ruler in the first frame");
        x
    }
}

/// The document row a row (`w` px of RGBA) shows, by its ruler pixel at `x`.
fn code(row: &[u8], x: usize) -> Option<usize> {
    let p = &row[x * 4..x * 4 + 3];
    (p[2] == RULER_B).then(|| p[0] as usize | (p[1] as usize) << 8)
}

struct Score {
    /// Stitched height and the true page's.
    height: usize,
    truth: usize,
    /// Rows that are not the true page's row there (plus the rows missing
    /// or too many at the end).
    wrong: usize,
    frames: usize,
    /// Stitch time per frame: mean and worst.
    mean: Duration,
    worst: Duration,
}

/// `from`: the frame it starts at, played back to the first one (the page scrolled up),
/// then on to the last.
fn replay(tape: &Tape, from: usize) -> Score {
    let x = tape.ruler_x();
    let stride = tape.w * 4;
    let codes =
        |f: &[u8]| -> Vec<Option<usize>> { f.chunks_exact(stride).map(|r| code(r, x)).collect() };
    let first = codes(&tape.frames[0]);
    let top = first.iter().position(Option::is_some).unwrap();
    // expected: row k (under the top bar) is document row k + c0
    let c0 = first[top].unwrap() - top;
    let last = codes(tape.frames.last().unwrap());
    let bot = last.iter().rev().position(Option::is_some).unwrap();
    let max = (tape.frames.iter())
        .flat_map(|f| codes(f).into_iter().flatten())
        .max()
        .unwrap();
    let truth = max - c0 + 1 + bot;
    let mut st = BothWays::new(tape.w as u32, tape.h as u32);
    let (mut all, mut worst) = (Duration::ZERO, Duration::ZERO);
    let log = std::env::var_os("OPENCIRCLE_REPLAY_LOG").is_some();
    let order: Vec<usize> = (0..=from).rev().chain(1..tape.frames.len()).collect();
    for &i in &order {
        let f = &tape.frames[i];
        let t = Instant::now();
        let push = st.push(f);
        let took = t.elapsed();
        (all, worst) = (all + took, worst.max(took));
        if log {
            let shown = codes(f).into_iter().flatten().next();
            eprintln!(
                "{i}: {push:?}, {} (true row at the top: {shown:?})",
                st.step
            );
        }
        let _: Push = push;
    }
    let (px, _, h) = st.finish();
    let height = h as usize;
    let want = |k: usize| (k >= top && k + bot < truth).then(|| k + c0);
    let wrong = (0..height.min(truth))
        .filter(|&k| code(&px[k * stride..(k + 1) * stride], x) != want(k))
        .count()
        + height.abs_diff(truth);
    Score {
        height,
        truth,
        wrong,
        frames: order.len(),
        mean: all / order.len() as u32,
        worst,
    }
}

macro_rules! tape {
    ($name:literal) => {
        Tape::load(
            include_bytes!(concat!("../testdata/replay/", $name, ".png")),
            include_str!(concat!("../testdata/replay/", $name, ".txt")),
        )
    };
}

/// Every recording, replayed: as tall as the true page, every row the
/// true page's. (`OPENCIRCLE_REPLAY_LOG=1` prints each frame's decision.)
#[test]
fn real_recordings_replay_to_the_true_page() {
    replayed(|_| vec![0]);
}

/// The same recordings started part of the way down: up to the page's top, then down to its
/// end (1.1.0, both ways).
#[test]
fn real_recordings_started_in_the_middle_replay_to_the_true_page() {
    replayed(|frames| vec![frames / 2, frames - 1]);
}

fn replayed(starts: impl Fn(usize) -> Vec<usize>) {
    let mut bad = Vec::new();
    for (name, tape) in recordings() {
        for from in starts(tape.frames.len()) {
            let s = replay(&tape, from);
            let what = format!(
                "{name} from frame {from}: {} of {} px, {} rows wrong; {} frames, {:.1} ms a frame, worst {:.1}",
                s.height,
                s.truth,
                s.wrong,
                s.frames,
                s.mean.as_secs_f64() * 1000.0,
                s.worst.as_secs_f64() * 1000.0
            );
            eprintln!("{what}");
            if s.wrong > 0 {
                bad.push(what);
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

fn recordings() -> Vec<(&'static str, Tape)> {
    vec![
        ("steps", tape!("steps")),
        ("flick", tape!("flick")),
        ("chat", tape!("chat")),
        ("smooth", tape!("smooth")),
        ("anim", tape!("anim")),
        ("dpr25", tape!("dpr25")),
    ]
}

/// A fixture from a folder of frames (`OPENCIRCLE_LONG_DUMP`'s PNGs, in
/// name order): `OPENCIRCLE_REPLAY_IN=<folder> OPENCIRCLE_REPLAY_OUT=<path
/// without extension> cargo test record_replay -- --ignored`.
#[test]
#[ignore]
fn record_replay() {
    let dir = std::env::var("OPENCIRCLE_REPLAY_IN").expect("OPENCIRCLE_REPLAY_IN=<folder>");
    let out = std::env::var("OPENCIRCLE_REPLAY_OUT").expect("OPENCIRCLE_REPLAY_OUT=<path>");
    let mut paths: Vec<_> = (std::fs::read_dir(&dir).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
        .collect();
    paths.sort();
    // every n-th frame only (a slower grab), for a long still stretch of a
    // spinner: `OPENCIRCLE_REPLAY_EVERY=n`
    let every = std::env::var("OPENCIRCLE_REPLAY_EVERY").map_or(1, |v| v.parse().unwrap());
    let paths: Vec<_> = paths.into_iter().step_by(every).collect();
    let (mut seen, mut dict) = (HashMap::<Vec<u8>, usize>::new(), Vec::<u8>::new());
    let (mut size, mut text) = (None, String::new());
    let mut prev: Option<Vec<u8>> = None;
    for path in &paths {
        let frame = crate::shared::platform::capture::decode_png(std::io::BufReader::new(
            std::fs::File::open(path).unwrap(),
        ))
        .unwrap();
        let (buf, w, h) = (frame.rgba, frame.width as usize, frame.height as usize);
        assert_eq!(*size.get_or_insert((w, h)), (w, h));
        if prev.as_ref() == Some(&buf) {
            continue;
        }
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for row in buf.chunks_exact(w * 4) {
            let rgb: Vec<u8> = (row.as_chunks::<4>().0.iter())
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            let n = seen.len();
            let i = *seen.entry(rgb.clone()).or_insert_with(|| {
                dict.extend_from_slice(&rgb);
                n
            });
            match runs.last_mut() {
                Some((s, l)) if *s + *l == i => *l += 1,
                _ => runs.push((i, 1)),
            }
        }
        let line: Vec<String> = runs.iter().map(|(s, l)| format!("{s}+{l}")).collect();
        text.push_str(&line.join(" "));
        text.push('\n');
        prev = Some(buf);
    }
    let (w, h) = size.expect("no frames");
    let mut png_out = Vec::new();
    let mut enc = png::Encoder::new(&mut png_out, w as u32, seen.len() as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_compression(png::Compression::High);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(&dict).unwrap();
    writer.finish().unwrap();
    std::fs::write(format!("{out}.png"), png_out).unwrap();
    std::fs::write(format!("{out}.txt"), format!("{w} {h}\n{text}")).unwrap();
    eprintln!(
        "{} frames, {} distinct rows",
        text.lines().count(),
        seen.len()
    );
}

/// Cost per frame on a big area (release: `cargo test --release stitch_cost -- --ignored --nocapture`).
#[test]
#[ignore]
fn stitch_cost() {
    use super::synth;
    let (w, vh) = (1720, 1440);
    let page = synth::readme(w, 12_000, 1.0, 2);
    let b = synth::Browser::new(page, vh, 60, 0, 0);
    let pos = synth::smooth(100.0, 60, 3, 0, b.max_scroll() + 50, 3);
    let frames: Vec<_> = pos.iter().map(|&s| b.frame(s)).collect();
    let mut st = Stitcher::new(w as u32, vh as u32);
    let (mut all, mut worst) = (Duration::ZERO, Duration::ZERO);
    for f in &frames {
        let t = Instant::now();
        st.push(&f.px);
        let e = t.elapsed();
        (all, worst) = (all + e, worst.max(e));
    }
    println!(
        "{} frames to {} px: {:.1} ms a frame, worst {:.1} ms",
        frames.len(),
        st.height(),
        all.as_secs_f64() * 1000.0 / frames.len() as f64,
        worst.as_secs_f64() * 1000.0
    );
}

/// The slow frames of a real capture (owner's laptop, 2026-12-28: 230-640 ms each): short lines
/// on a wide screen differ in few places, so no wrong offset is given up early; worst where
/// the page went too far to be found (`cargo test --release sparse_cost -- --ignored --nocapture`).
#[test]
#[ignore]
fn sparse_cost() {
    use super::synth;
    let (w, vh) = (1920, 1080);
    let mut rng = synth::Rng::new(5);
    let mut page = synth::Img::white(w, 9000);
    for y in (10..8980).step_by(24) {
        let mut x = 300;
        for _ in 0..rng.range(8, 40) {
            let cw = rng.range(3, 9) as usize;
            page.fill(x, y, cw, rng.range(8, 13) as usize, [40, 40, 50]);
            x += cw + 3;
        }
    }
    let frame = |s: usize| &page.px[s * w * 4..(s + vh) * w * 4];
    for (name, step) in [("steps of 100", 100), ("too far", 1030)] {
        let mut st = BothWays::new(w as u32, vh as u32);
        let (mut all, mut n) = (Duration::ZERO, 0);
        for s in (0..7000).step_by(step) {
            let t = Instant::now();
            let push = st.push(frame(s));
            (all, n) = (all + t.elapsed(), n + 1);
            assert_eq!(push == Push::Rejected, step > vh * 9 / 10 && s > 0, "{s}");
        }
        println!(
            "{name}: {:.1} ms a frame",
            all.as_secs_f64() * 1000.0 / f64::from(n)
        );
    }
}

/// Where each frame of a recording lands (all of them found).
fn places(tape: &Tape) -> Vec<isize> {
    let mut st = BothWays::new(tape.w as u32, tape.h as u32);
    (tape.frames.iter())
        .map(|f| {
            assert_ne!(st.push(f), Push::Rejected);
            st.step.at
        })
        .collect()
}

/// A message box and a spinner float over a page of near-equal lines (Windows VM, 2026-12-24):
/// both are in the page gathered so far, so the true place scored worse than one 120 px on that
/// shared fewer rows, and six lines came twice.
#[test]
fn a_box_floating_over_lookalike_lines_leaves_no_seam() {
    assert_eq!(places(&tape!("floating")), [0, 204, 324]);
}

/// Lines that repeat every 60 px, moved by 120: they look unmoved, and the few rows that did
/// change fitted 240 to the pixel. The rows that did not change have a say as well.
#[test]
fn repeating_lines_moved_by_their_own_period_are_followed() {
    assert_eq!(places(&tape!("periodic")), [0, 120]);
}

/// The same page scrolled up: the wrong place fitted its few rows to the pixel, the true one
/// nearly twice as many but for the box and the spinner. Few and perfect does not win.
#[test]
fn a_perfect_match_of_few_rows_does_not_beat_the_true_place() {
    assert_eq!(places(&tape!("upward")), [0, -145, -341]);
}

/// The fifth frame was caught half drawn (Edge, Windows VM, 2026-12-29): left of x = 512 the page
/// had not moved yet, right of it it had. It got into the page (half a page standing still looks
/// like a side panel) and no frame after it was found again.
#[test]
fn a_half_drawn_frame_does_not_lose_the_page() {
    let tape = tape!("torn");
    let at = places(&tape);
    assert_eq!(at, [0, 58, 92, 122, 152, 175, 454, 509]);
    let mut st = BothWays::new(tape.w as u32, tape.h as u32);
    for f in &tape.frames {
        st.push(f);
    }
    // nothing of it stays: the picture is every other frame's
    let (page, ..) = st.finish();
    for (i, f) in tape.frames.iter().enumerate().filter(|(i, _)| *i != 4) {
        let from = at[i] as usize * tape.w * 4;
        assert!(page[from..from + f.len()] == f[..], "frame {i}");
    }
}

/// Real frames (`OPENCIRCLE_REPLAY_IN`), some dropped at random as on a busy PC: every frame
/// must land where the page's ruler (24-bit row number at `x`) says it is.
/// `OPENCIRCLE_WANDER="<first> <end>"` = the seeds.
#[test]
#[ignore]
fn dropped_frames_of_a_recording() {
    let dir = std::env::var("OPENCIRCLE_REPLAY_IN").expect("OPENCIRCLE_REPLAY_IN=<folder>");
    let mut paths: Vec<_> = (std::fs::read_dir(&dir).unwrap())
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    let (mut size, x) = ((0, 0), 632);
    let mut frames: Vec<(Vec<u8>, isize)> = Vec::new();
    for p in &paths {
        let f = crate::shared::platform::capture::decode_png(std::io::BufReader::new(
            std::fs::File::open(p).unwrap(),
        ))
        .unwrap();
        size = (f.width, f.height);
        let i = (f.height as usize / 2 * f.width as usize + x) * 4;
        let row = f.rgba[i..]
            .iter()
            .take(3)
            .fold(0, |n, c| n << 8 | *c as isize);
        frames.push((f.rgba, row - f.height as isize / 2));
    }
    let seeds = std::env::var("OPENCIRCLE_WANDER").unwrap_or("0 20".into());
    let (a, b) = seeds.split_once(' ').unwrap();
    let (mut wrong, mut lost, mut late) = (0, 0, 0);
    let (mut took, mut n) = (Duration::ZERO, 0u32);
    for seed in a.parse::<u64>().unwrap()..b.parse().unwrap() {
        let mut rng = super::synth::Rng::new(seed * 7919 + 1);
        let most = (seed % 12) as u32;
        let (mut st, mut i, mut log) = (BothWays::new(size.0, size.1), 0, Vec::new());
        while i < frames.len() {
            let t = Instant::now();
            let push = st.push(&frames[i].0);
            (took, n) = (took + t.elapsed(), n + 1);
            log.push(format!(
                "{i} true {}: {push:?} {}",
                frames[i].1 - frames[0].1,
                st.step
            ));
            lost += usize::from(push == Push::Rejected);
            let off = st.step.at != frames[i].1 - frames[0].1;
            // (a small move taken for none is made good by the next frame)
            late += usize::from(off && push == Push::NoMovement);
            let there = !off || matches!(push, Push::Rejected | Push::NoMovement);
            if !there {
                wrong += 1;
                println!(
                    "WRONG seed {seed}\n  {}",
                    log[log.len().saturating_sub(4)..].join("\n  ")
                );
                break;
            }
            i += 1 + rng.range(0, most + 1) as usize;
        }
    }
    println!(
        "{a}..{b}: {wrong} wrong, {lost} frames lost, {late} late, {:?} a frame",
        took / n.max(1)
    );
}
