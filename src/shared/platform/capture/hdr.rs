//! HDR screens (H-01, public #166). With HDR on, Windows composes the desktop in linear
//! scRGB (1.0 = 80 nits) and raises SDR content to the user's "SDR content brightness", so
//! an 8-bit grab comes out washed out or too bright. One formula (`pixel`) turns that back
//! into the sRGB the user sees: everything up to SDR white keeps its exact colours; a
//! highlight above it has no brighter value to go to in SDR, so it keeps its hue at full
//! brightness and rolls off softly towards white. `hdr.hlsl` is the same formula on the
//! GPU (stills, long capture, live layer, recording); here it runs on the CPU (live pin). The OS side is `win_hdr.rs`.
#![cfg_attr(not(windows), allow(dead_code))]

use std::sync::{Mutex, OnceLock};

/// Up to this (times SDR white) a sample is ordinary content: a half-float white can sit
/// 0.05 % above 1.0, and those pixels are not highlights.
const LIMIT: f32 = 1.001;

/// DXGI's colour spaces of an output that is composed in HDR: scRGB and HDR10 (PQ, BT.2020).
const HDR_SPACES: [i32; 2] = [1, 12];

/// `DISPLAYCONFIG_SDR_WHITE_LEVEL` (1000 = 80 nits) in nits; none when Windows did not say.
pub fn white_nits(level: u32) -> Option<f32> {
    (level > 0).then_some(level as f32 * 80.0 / 1000.0)
}

/// What a screen is for a capture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Screen {
    Sdr,
    /// In HDR, with its SDR white level in nits.
    Hdr(f32),
    /// In HDR, but the white level could not be asked: converting would guess, so it is
    /// read the ordinary way.
    Unknown,
}

/// A screen as the OS describes it: where it is (physical desktop px) and its colour space
/// (`DXGI_COLOR_SPACE_TYPE`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub rect: (i32, i32, u32, u32),
    pub color_space: i32,
}

/// Which of `displays` holds the desktop point, if that one is in HDR.
pub fn hdr_at(displays: &[Display], x: i32, y: i32) -> Option<usize> {
    let inside =
        |v: i32, from: i32, len: u32| v >= from && i64::from(v) < i64::from(from) + i64::from(len);
    let at = displays
        .iter()
        .position(|d| inside(x, d.rect.0, d.rect.2) && inside(y, d.rect.1, d.rect.3))?;
    HDR_SPACES.contains(&displays[at].color_space).then_some(at)
}

/// Why a screen could not be duplicated.
#[derive(Debug, Clone, PartialEq)]
pub enum Why {
    /// This process already duplicates that screen (a recording, a long capture, live
    /// translate): Windows allows one.
    Busy,
    /// Turned screens are only duplicated for stills.
    Rotated,
    /// The area is not on one screen.
    Outside,
    Failed(String),
}

impl Why {
    /// What `DuplicateOutput` answered: `E_INVALIDARG` is its documented "already
    /// duplicating this output", `DXGI_ERROR_NOT_CURRENTLY_AVAILABLE` "too many".
    pub fn of(hresult: i32, message: String) -> Why {
        match hresult as u32 {
            0x8007_0057 | 0x887A_0022 => Why::Busy,
            _ => Why::Failed(message),
        }
    }

    /// Trying again can't help until the screen list changes.
    pub fn lasting(&self) -> bool {
        matches!(self, Why::Rotated | Why::Outside)
    }
}

impl std::fmt::Display for Why {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Why::Busy => f.write_str("this screen is already duplicated"),
            Why::Rotated => f.write_str("a rotated monitor"),
            Why::Outside => f.write_str("the area is not on one monitor"),
            Why::Failed(why) => f.write_str(why),
        }
    }
}

/// The source of a screen's frames: the duplication (`duplicate`, with the white level on an
/// HDR screen), or, where an HDR one is busy or turned, Windows' screen capture (`capture`).
pub fn open<S>(
    screen: Screen,
    duplicate: impl FnOnce(Option<f32>) -> Result<S, Why>,
    capture: impl FnOnce(f32) -> Result<S, String>,
) -> Result<S, Why> {
    match screen {
        Screen::Sdr => duplicate(None),
        Screen::Unknown => {
            failed("white level", "Windows did not give the SDR white level");
            Err(Why::Failed("SDR white level unknown".into()))
        }
        Screen::Hdr(white) => duplicate(Some(white)).or_else(|why| match why {
            Why::Busy | Why::Rotated => capture(white).map_err(|e| {
                failed("screen capture", &e);
                Why::Failed(e)
            }),
            why => {
                failed("duplication", &why.to_string());
                Err(why)
            }
        }),
    }
}

/// One still of a screen: not HDR is the ordinary grab (`gdi`), untouched; an HDR screen is
/// `take`n from its source (`open`); a duplication with no frame in time is followed by
/// Graphics Capture; then the ordinary grab (logged, never an error of its own).
pub fn still<S, T>(
    screen: Screen,
    duplicate: impl FnOnce(f32) -> Result<S, Why>,
    capture: impl Fn(f32) -> Result<S, String>,
    take: impl Fn(S, f32) -> Result<T, String>,
    gdi: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let white = match screen {
        Screen::Sdr => return gdi(),
        Screen::Hdr(white) => white,
        Screen::Unknown => {
            failed("white level", "Windows did not give the SDR white level");
            return gdi();
        }
    };
    let mut duplicated = false;
    let source = open(
        screen,
        |_| duplicate(white).inspect(|_| duplicated = true),
        &capture,
    );
    (source.map_err(|why| why.to_string()))
        .and_then(|source| take(source, white))
        .or_else(|why| match duplicated {
            true => capture(white).and_then(|source| take(source, white)),
            false => Err(why),
        })
        .or_else(|why| {
            failed("still", &why);
            gdi()
        })
}

/// `true` the first time in this run for `what`.
pub fn once(what: &str) -> bool {
    static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let new = !said.iter().any(|s| s == what);
    if new {
        said.push(what.into());
    }
    new
}

/// An HDR capture that did not work, said once per run for each kind; `true` when said.
pub fn failed(kind: &str, why: &str) -> bool {
    let new = once(kind);
    if new {
        crate::log!("[opencircle] HDR {kind} failed ({why}); the ordinary grab");
    }
    new
}

/// What an arriving frame is, by its `DXGI_FORMAT`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// B8G8R8A8: already what the user sees (a full-screen SDR app, even on an HDR screen).
    Sdr,
    /// FP16 scRGB: to be converted.
    Hdr,
}

pub fn frame_kind(format: i32) -> Option<Kind> {
    match format {
        87 => Some(Kind::Sdr),
        10 => Some(Kind::Hdr),
        _ => None,
    }
}

/// Whether a duplicated frame holds the desktop, by the documented signs: a present time,
/// accumulated frames, or dirty / move rectangles. A first frame without any (only the
/// pointer moved) can be an empty, black surface.
pub fn has_picture(present: i64, accumulated: u32, metadata: u32) -> bool {
    present != 0 || accumulated != 0 || metadata != 0
}

/// A duplicated surface of a turned screen (`rotation`: `DXGI_MODE_ROTATION`, 2 = 90, 3 =
/// 180, 4 = 270 degrees; `w` x `h` as the surface is, 4 bytes a pixel) as the screen shows
/// it (90 and 270: `h` x `w`).
pub fn turn(px: &[u8], (w, h): (u32, u32), rotation: i32) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let (tw, th) = match rotation {
        2 | 4 => (h, w),
        _ => (w, h),
    };
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..th {
        for x in 0..tw {
            let (sx, sy) = match rotation {
                2 => (y, h - 1 - x),
                3 => (w - 1 - x, h - 1 - y),
                4 => (w - 1 - y, x),
                _ => (x, y),
            };
            let at = (sy * w + sx) * 4;
            out.extend_from_slice(&px[at..at + 4]);
        }
    }
    out
}

/// An IEEE half float (scRGB's samples).
fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let (e, m) = (i32::from((bits >> 10) & 31), f32::from(bits & 1023));
    sign * match e {
        0 => m * 2f32.powi(-24),
        31 if m == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + m / 1024.0) * 2f32.powi(e - 15),
    }
}

/// Linear light in 0..=1 as an sRGB byte (a table made once: highlights need it per pixel).
fn encode(c: f32) -> u8 {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    let bytes = BYTES.get_or_init(|| {
        (0..=u16::MAX)
            .map(|i| {
                let c = f32::from(i) / 65535.0;
                let s = if c <= 0.003_130_8 {
                    c * 12.92
                } else {
                    1.055 * c.powf(1.0 / 2.4) - 0.055
                };
                (s * 255.0 + 0.5) as u8
            })
            .collect()
    });
    bytes[(c * 65535.0 + 0.5) as usize]
}

/// One scRGB pixel as the sRGB the user sees; `scale` = 80 / SDR white nits. Negative
/// samples (colours outside sRGB) and NaN become 0.
pub fn pixel(rgb: [f32; 3], scale: f32) -> [u8; 3] {
    // (not `clamp`: `max` takes NaN to 0)
    #[allow(clippy::manual_clamp)]
    let mut c = rgb.map(|v| (v * scale).max(0.0).min(1000.0));
    let m = c[0].max(c[1]).max(c[2]);
    if m > LIMIT {
        // a highlight: the same hue at full brightness, then softly to white
        let t = 1.0 - 1.0 / m;
        c = c.map(|v| v / m + (1.0 - v / m) * t * t);
    }
    c.map(|v| encode(v.min(1.0)))
}

/// Half-float scRGB RGBA rows (`pitch` bytes apart) as an opaque RGBA picture; `None` when
/// `src` does not hold `h` such rows.
pub fn to_sdr(src: &[u8], pitch: usize, (w, h): (u32, u32), white: f32) -> Option<Vec<u8>> {
    let (w, h) = (w as usize, h as usize);
    let row = w.checked_mul(8)?;
    if row == 0 || h == 0 || pitch < row || src.len() < (h - 1) * pitch + row {
        return None;
    }
    let scale = 80.0 / white.max(80.0);
    // every half float once: its byte, or above white (the slow path, highlights only)
    const OVER: u16 = 0x100;
    let table: Vec<u16> = (0..=u16::MAX)
        .map(|bits| {
            let v = (half(bits) * scale).max(0.0);
            match v > LIMIT {
                true => OVER,
                false => u16::from(encode(v.min(1.0))),
            }
        })
        .collect();
    let mut out = vec![0u8; w * h * 4];
    super::in_parts(src, pitch, &mut out, w * 4, |from, to| {
        for (from, to) in from.chunks(pitch).zip(to.chunks_exact_mut(w * 4)) {
            for (p, q) in from[..row]
                .as_chunks::<8>()
                .0
                .iter()
                .zip(to.as_chunks_mut::<4>().0)
            {
                let at = |i: usize| u16::from_le_bytes([p[i], p[i + 1]]);
                let s = [at(0), at(2), at(4)];
                let t = s.map(|bits| table[usize::from(bits)]);
                let c = match (t[0] | t[1] | t[2]) & OVER {
                    0 => t.map(|v| v as u8),
                    _ => pixel(s.map(half), scale),
                };
                *q = [c[0], c[1], c[2], 255];
            }
        }
    });
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// f32 as half-float bits (test data; round to nearest).
    pub(crate) fn bits(v: f32) -> u16 {
        let sign = if v < 0.0 { 0x8000 } else { 0 };
        let a = v.abs();
        let (mut lo, mut hi) = (0u16, 0x7c00u16);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if half(mid) <= a { lo = mid } else { hi = mid }
        }
        sign | if a - half(lo) <= half(hi) - a { lo } else { hi }
    }

    fn rgba16(px: &[[f32; 3]]) -> Vec<u8> {
        (px.iter())
            .flat_map(|p| [p[0], p[1], p[2], 0.25])
            .flat_map(|v| bits(v).to_le_bytes())
            .collect()
    }

    fn linear(v: u8) -> f32 {
        let s = f32::from(v) / 255.0;
        if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }

    fn one(px: [f32; 3], white: f32) -> [u8; 4] {
        let out = to_sdr(&rgba16(&[px]), 8, (1, 1), white).unwrap();
        out.try_into().unwrap()
    }

    /// H-01-AC1: SDR content at the user's SDR brightness keeps its exact colours: every sRGB
    /// value, at 80, 200 and 480 nits (and the slider's odd steps), comes back as it was.
    #[test]
    fn h_01_ac1_ordinary_content_keeps_its_exact_colours() {
        for white in [80.0, 200.0, 203.2, 240.0, 480.0] {
            for v in 0..=255u8 {
                let at = linear(v) * white / 80.0;
                assert_eq!(one([at; 3], white), [v, v, v, 255], "{v} at {white}");
            }
            // pure colours and a UI blue
            for c in [[255, 0, 0], [0, 255, 0], [0, 0, 255], [10, 132, 255]] {
                let at = c.map(|v| linear(v) * white / 80.0);
                assert_eq!(one(at, white), [c[0], c[1], c[2], 255], "{c:?} at {white}");
            }
        }
    }

    /// H-01-AC1: scRGB 1.0 is SDR white only at 80 nits; above that the same sample is grey
    /// (the washed-out bug is showing it, and the white above it, unscaled).
    #[test]
    fn h_01_ac1_scrgb_one_is_scaled_by_the_sdr_white_level() {
        assert_eq!(one([1.0; 3], 80.0), [255; 4]);
        assert_eq!(one([1.0; 3], 200.0)[0], 170);
        assert_eq!(one([1.0; 3], 480.0)[0], 113);
    }

    /// H-01-AC2: highlights above SDR white keep their hue at full brightness and roll off
    /// towards white. The other channels of a red over white dip by at most 4 levels (124 to
    /// 120, near 1.08 x white) before they rise to white; nothing jumps.
    #[test]
    fn h_01_ac2_highlights_roll_off_softly() {
        let at = |m: f32| one([2.5 * m, 0.5, 0.5], 200.0);
        let flat = at(1.0);
        assert_eq!(flat[..3], [255, 124, 124]);
        let (mut last, mut low) = (flat[1], flat[1]);
        for i in 1..=3000 {
            let [r, g, b, _] = at(1.0 + i as f32 / 1000.0);
            assert_eq!((r, g), (255, b), "{i}");
            assert!(g.abs_diff(last) <= 1, "a jump at {i}: {last} {g}");
            // only down before the dip, only up after it
            assert!(i <= 100 || g >= last, "{i}: {g} after {last}");
            (last, low) = (g, low.min(g));
        }
        assert_eq!(low, 120);
        assert_eq!([at(2.0)[1], at(4.0)[1], at(12.5)[1]], [154, 201, 237]);
        assert!(at(1000.0)[1] >= 254, "a very bright red is near white");
        assert_eq!(one([f32::INFINITY, 0.0, 0.0], 80.0)[0], 255);
        // a neutral highlight is flat white
        assert_eq!(one([9.0; 3], 200.0), [255; 4]);
    }

    /// H-01-AC1: wide-gamut colours (negative scRGB) and NaN clip to 0, never wrap.
    #[test]
    fn h_01_ac1_wide_gamut_and_negative_samples_clip() {
        assert_eq!(one([-0.5, 1.0, -0.1], 80.0), [0, 255, 0, 255]);
        assert_eq!(
            one([f32::NAN, f32::NEG_INFINITY, 0.0], 80.0),
            [0, 0, 0, 255]
        );
    }

    /// H-01-AC3: row padding is skipped, the order is R, G, B, A with alpha opaque whatever
    /// came in, and short input is refused.
    /// (B, G, R, A is the shader's order: H-01-AC6, `win_hdr.rs`.)
    #[test]
    fn h_01_ac3_padding_channel_order_and_alpha() {
        let px = [[2.5, 0.0, 0.0], [0.0, 2.5, 0.0], [0.0, 0.0, 2.5], [2.5; 3]];
        let tight = rgba16(&px);
        let mut padded = Vec::new();
        for row in tight.chunks(16) {
            padded.extend_from_slice(row);
            padded.extend_from_slice(&[0xab; 24]);
        }
        let rgba = to_sdr(&padded, 40, (2, 2), 200.0).unwrap();
        assert_eq!(
            rgba,
            [
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255
            ]
        );
        // the last row needs no padding after it
        assert!(to_sdr(&padded[..56], 40, (2, 2), 200.0).is_some());
        assert!(to_sdr(&padded[..55], 40, (2, 2), 200.0).is_none());
        assert!(to_sdr(&tight, 8, (2, 2), 200.0).is_none());
        assert!(to_sdr(&tight, 0, (0, 0), 200.0).is_none());
    }

    /// H-01-AC3: a screen-sized picture (converted on several threads) is, pixel for pixel,
    /// the formula the GPU runs too.
    #[test]
    fn h_01_ac3_the_threaded_table_matches_the_formula() {
        let (w, h) = (1031u32, 1033u32);
        let samples = [0.0f32, 0.001, 0.2, 0.9999, 1.5, 2.5, 2.502, 3.0, 40.0, -1.0];
        let px: Vec<[f32; 3]> = (0..(w * h) as usize)
            .map(|i| [samples[i % 10], samples[i / 7 % 10], samples[i / 1031 % 10]])
            .collect();
        let out = to_sdr(&rgba16(&px), w as usize * 8, (w, h), 200.0).unwrap();
        for (p, q) in px.iter().zip(out.as_chunks::<4>().0) {
            let want = pixel(p.map(|v| half(bits(v))), 0.4);
            assert_eq!(q[..3], want, "{p:?}");
        }
    }

    /// H-01-AC4: detection from display data: only the screen at that point, and only when it
    /// is composed in HDR (mixed setups; a point off every screen is not HDR).
    #[test]
    fn h_01_ac4_only_an_hdr_screen_is_detected() {
        let d = |x, color_space| Display {
            rect: (x, 0, 3840, 2160),
            color_space,
        };
        // SDR (sRGB, 0) left, HDR10 (12) middle, scRGB (1) right
        let displays = [d(-3840, 0), d(0, 12), d(3840, 1)];
        assert_eq!(hdr_at(&displays, -1, 5), None);
        assert_eq!(hdr_at(&displays, 0, 0), Some(1));
        assert_eq!(hdr_at(&displays, 3839, 2159), Some(1));
        assert_eq!(hdr_at(&displays, 3840, 0), Some(2));
        assert_eq!(hdr_at(&displays, 0, 2160), None);
        assert_eq!(hdr_at(&[], 0, 0), None);
        assert_eq!(white_nits(1000), Some(80.0));
        assert_eq!(white_nits(6000), Some(480.0));
        assert_eq!(white_nits(0), None);
    }

    /// A fake source: how it was opened.
    #[derive(Debug, PartialEq)]
    enum From {
        Duplication(Option<f32>),
        Capture(f32),
    }

    fn opened(screen: Screen, duplication: Option<Why>) -> Result<From, String> {
        open(
            screen,
            |white| duplication.map_or(Ok(From::Duplication(white)), Err),
            |white| Ok(From::Capture(white)),
        )
        .map_err(|why| why.to_string())
    }

    /// H-01-AC5: which source a stream takes: HDR or not, busy, turned, failed, unknown.
    #[test]
    fn h_01_ac5_the_path_of_a_stream() {
        use Screen::{Hdr, Sdr, Unknown};
        assert_eq!(opened(Sdr, None), Ok(From::Duplication(None)));
        assert_eq!(opened(Hdr(200.0), None), Ok(From::Duplication(Some(200.0))));
        for why in [Why::Busy, Why::Rotated] {
            assert_eq!(
                opened(Hdr(200.0), Some(why.clone())),
                Ok(From::Capture(200.0))
            );
            // an SDR screen keeps the ordinary grab, as before
            assert!(opened(Sdr, Some(why)).is_err());
        }
        assert!(opened(Hdr(200.0), Some(Why::Failed("gone".into()))).is_err());
        assert!(opened(Hdr(200.0), Some(Why::Outside)).is_err());
        assert!(Why::Rotated.lasting() && Why::Outside.lasting() && !Why::Busy.lasting());
        assert!(opened(Unknown, None).is_err());
        assert_eq!(Why::of(0x8007_0057_u32 as i32, "x".into()), Why::Busy);
        assert_eq!(Why::of(0x887A_0022_u32 as i32, "x".into()), Why::Busy);
        assert_eq!(
            Why::of(0x8007_0005_u32 as i32, "x".into()),
            Why::Failed("x".into())
        );
    }

    /// H-01-AC5: a still: an SDR or unknown-white screen keeps the old grab, byte for byte,
    /// and no source is opened; a failed HDR one falls back to it; a busy one is captured.
    #[test]
    fn h_01_ac5_the_path_of_a_still() {
        let old = vec![1u8, 2, 3, 4];
        let run = |screen, duplication: Option<Why>, take: Result<(), ()>| {
            still(
                screen,
                |w| duplication.map_or(Ok(From::Duplication(Some(w))), Err),
                |w| Ok(From::Capture(w)),
                |from, _| match take {
                    Ok(()) => Ok(match from {
                        From::Duplication(_) => vec![10],
                        From::Capture(_) => vec![20],
                    }),
                    Err(()) => Err("no frame".to_string()),
                },
                || Ok(old.clone()),
            )
            .unwrap()
        };
        for screen in [Screen::Sdr, Screen::Unknown] {
            let never = |_| -> Result<From, Why> { panic!("HDR on {screen:?}") };
            let got = still(
                screen,
                never,
                |_| unreachable!(),
                |_, _| unreachable!(),
                || Ok(old.clone()),
            );
            assert_eq!(got, Ok(old.clone()), "{screen:?}");
        }
        assert_eq!(run(Screen::Hdr(200.0), None, Ok(())), [10]);
        assert_eq!(run(Screen::Hdr(200.0), Some(Why::Busy), Ok(())), [20]);
        assert_eq!(run(Screen::Hdr(200.0), None, Err(())), old);
        // no frame from the duplication in time: Graphics Capture before the ordinary grab
        let second = still(
            Screen::Hdr(200.0),
            |w| Ok(From::Duplication(Some(w))),
            |w| Ok(From::Capture(w)),
            |from, _| match from {
                From::Duplication(_) => Err("no frame in time".to_string()),
                From::Capture(_) => Ok(vec![20]),
            },
            || Ok(old.clone()),
        );
        assert_eq!(second, Ok(vec![20]));
        let failed = Some(Why::Failed("no".into()));
        assert_eq!(run(Screen::Hdr(200.0), failed, Ok(())), old);
    }

    /// H-01-AC5: the first failure of each kind is said, not only the run's first.
    #[test]
    fn h_01_ac5_each_kind_of_failure_is_logged_once() {
        assert!(failed("test kind a", "x"));
        assert!(!failed("test kind a", "y"));
        assert!(failed("test kind b", "x"));
    }

    /// H-01-AC3: a frame is handled by its own format, and only the two asked for; a first
    /// frame without any documented sign of a picture is not one.
    #[test]
    fn h_01_ac3_frames_by_their_format_and_their_signs() {
        assert_eq!(frame_kind(87), Some(Kind::Sdr)); // DXGI_FORMAT_B8G8R8A8_UNORM
        assert_eq!(frame_kind(10), Some(Kind::Hdr)); // DXGI_FORMAT_R16G16B16A16_FLOAT
        assert_eq!(frame_kind(24), None); // R10G10B10A2 was not asked for
        assert!(!has_picture(0, 0, 0));
        assert!(has_picture(5, 0, 0) && has_picture(0, 1, 0) && has_picture(0, 0, 16));
    }

    /// H-01-AC3: a turned screen's surface is turned back.
    #[test]
    fn h_01_ac3_rotated_surfaces() {
        // a 3 x 2 surface, its pixels numbered:  0 1 2 / 3 4 5
        let px: Vec<u8> = (0..6u8).flat_map(|i| [i; 4]).collect();
        let got = |r| -> Vec<u8> { turn(&px, (3, 2), r).chunks(4).map(|p| p[0]).collect() };
        assert_eq!(got(1), [0, 1, 2, 3, 4, 5]);
        assert_eq!(got(2), [3, 0, 4, 1, 5, 2]); // 2 wide, 3 tall
        assert_eq!(got(3), [5, 4, 3, 2, 1, 0]);
        assert_eq!(got(4), [2, 5, 1, 4, 0, 3]);
    }

    /// The Windows calls can't run here: this holds them to the logic tested above.
    #[test]
    fn h_01_the_windows_code_is_wired_to_the_logic() {
        let win = include_str!("win.rs");
        let body = |from: &str| win.split(from).nth(1).unwrap().split("\n}").next().unwrap();
        assert!(body("pub fn grab(m: &super::Monitor)").contains("super::hdr::still("));
        for call in [
            "hdr::frame_kind(",
            "hdr::has_picture(",
            "hdr::turn(",
            "Why::of(",
        ] {
            assert!(win.contains(call), "win.rs: {call}");
        }
        let frames = include_str!("frames.rs");
        for call in ["hdr::open(", "dup.source(", "dup.hold(", "kept::or_hold("] {
            assert!(frames.contains(call), "frames.rs: {call}");
        }
        // both readers (next, next_into) drop a failed duplication so it is made again
        assert_eq!(frames.matches("Err(e) => self.lost(e),").count(), 2);
        assert!(frames.contains("self.dup.lost("));
        let live = include_str!("../../../features/snip/capture/live.rs");
        assert!(live.contains("hdr::frame_kind("));
        assert!(include_str!("../../../main.rs").contains("win_hdr::warm()"));
        // the screens are listed in real px whoever asks, and the thread is left as it was
        let list = include_str!("win_hdr.rs")
            .split("fn screens()")
            .nth(1)
            .unwrap();
        let at = |what: &str| list.find(what).unwrap();
        let listed = at("let listed = list_screens();");
        assert!(at("SetThreadDpiAwarenessContext(DPI_AWARENESS") < listed);
        assert!(listed < at("SetThreadDpiAwarenessContext(before);"));
    }

    #[test]
    #[ignore = "perf probe: cargo test --release h_01_probe -- --ignored --nocapture"]
    fn h_01_probe() {
        let (w, h) = (3840u32, 2160u32);
        for (name, v) in [("a white page", 2.5f32), ("all highlights", 9.0)] {
            let src = rgba16(&[[v; 3]]).repeat((w * h) as usize);
            let t = std::time::Instant::now();
            for _ in 0..10 {
                let src = std::hint::black_box(&src);
                std::hint::black_box(to_sdr(src, w as usize * 8, (w, h), 200.0));
            }
            eprintln!("PERF HDR to SDR 3840x2160, {name}: {:?}", t.elapsed() / 10);
        }
    }
}
