//! HDR screens (H-01, public #166). With HDR on, Windows composes the desktop in linear
//! scRGB (1.0 = 80 nits) and raises SDR content to the user's "SDR content brightness", so
//! an 8-bit grab comes out washed out or too bright. One formula (`pixel`) turns that back
//! into the sRGB the user sees: everything up to SDR white keeps its exact colours; a
//! highlight above it has no brighter value to go to in SDR, so it keeps its hue at full
//! brightness and rolls off softly towards white. `hdr.hlsl` is the same formula on the
//! GPU (screen frames: long capture, live layer, recording); here it runs on the CPU
//! (stills, live pin). The OS side is `win_hdr.rs`.
#![cfg_attr(not(windows), allow(dead_code))]

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Up to this (times SDR white) a sample is ordinary content: a half-float white can sit
/// 0.05 % above 1.0, and those pixels are not highlights.
const LIMIT: f32 = 1.001;

/// DXGI's colour spaces of an output that is composed in HDR: scRGB and HDR10 (PQ, BT.2020).
const HDR_SPACES: [i32; 2] = [1, 12];

/// `DISPLAYCONFIG_SDR_WHITE_LEVEL` (1000 = 80 nits) in nits; 80 when unknown.
pub fn white_nits(level: u32) -> f32 {
    match level {
        0 => 80.0,
        n => n as f32 * 80.0 / 1000.0,
    }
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

/// The grab of one screen: not HDR (`white` none) is today's `sdr` grab, untouched; on an HDR
/// screen `hdr`, falling back to `sdr` when it fails (logged once, never an error of its own).
pub fn picture<T>(
    white: Option<f32>,
    hdr: impl FnOnce(f32) -> Result<T, String>,
    sdr: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let Some(white) = white else {
        return sdr();
    };
    hdr(white).or_else(|why| {
        failed(&why);
        sdr()
    })
}

/// An HDR capture that did not work, said once per run.
pub fn failed(why: &str) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        crate::log!("[opencircle] HDR capture failed ({why}); the ordinary grab");
    }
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

/// Half-float scRGB rows (`pitch` bytes apart, `bpp` bytes a pixel: 8 = RGBA, 6 = RGB) as an
/// opaque RGBA picture; `None` when `src` does not hold `h` such rows.
pub fn to_sdr(
    src: &[u8],
    pitch: usize,
    bpp: usize,
    (w, h): (u32, u32),
    white: f32,
) -> Option<Vec<u8>> {
    let (w, h) = (w as usize, h as usize);
    let row = w.checked_mul(bpp)?;
    if bpp < 6 || row == 0 || h == 0 || pitch < row || src.len() < (h - 1) * pitch + row {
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
            for (p, q) in from[..row].chunks_exact(bpp).zip(to.as_chunks_mut::<4>().0) {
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
        let out = to_sdr(&rgba16(&[px]), 8, 8, (1, 1), white).unwrap();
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
    /// towards white, continuously and monotonically; no sample wraps or darkens.
    #[test]
    fn h_01_ac2_highlights_roll_off_softly() {
        let mut last = 0;
        for m in [1.0f32, 1.01, 1.25, 2.0, 4.0, 12.5, 1000.0] {
            let [r, g, b, _] = one([2.5 * m, 0.5, 0.5], 200.0);
            assert_eq!(r, 255, "{m}");
            assert_eq!(g, b);
            assert!(
                g >= last || m <= 1.25 && last - g <= 20,
                "{m}: {g} after {last}"
            );
            last = g;
        }
        assert!(last >= 254, "a very bright red is near white: {last}");
        // at the knee nothing jumps
        let (under, over) = (one([2.5, 0.5, 0.5], 200.0), one([2.51, 0.5, 0.5], 200.0));
        assert!(under[1].abs_diff(over[1]) <= 1, "{under:?} {over:?}");
        assert_eq!(one([f32::INFINITY, 0.0, 0.0], 80.0)[0], 255);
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
    /// came in, the 6-byte form (xcap's stills) converts the same, and short input is refused.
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
        let rgba = to_sdr(&padded, 40, 8, (2, 2), 200.0).unwrap();
        assert_eq!(
            rgba,
            [
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255
            ]
        );
        let rgb: Vec<u8> = tight.chunks(8).flat_map(|p| p[..6].to_vec()).collect();
        assert_eq!(to_sdr(&rgb, 12, 6, (2, 2), 200.0).unwrap(), rgba);
        // the last row needs no padding after it
        assert!(to_sdr(&padded[..56], 40, 8, (2, 2), 200.0).is_some());
        assert!(to_sdr(&padded[..55], 40, 8, (2, 2), 200.0).is_none());
        assert!(to_sdr(&tight, 8, 8, (2, 2), 200.0).is_none());
        assert!(to_sdr(&tight, 0, 8, (0, 0), 200.0).is_none());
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
        let out = to_sdr(&rgba16(&px), w as usize * 8, 8, (w, h), 200.0).unwrap();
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
        assert_eq!(white_nits(1000), 80.0);
        assert_eq!(white_nits(6000), 480.0);
        assert_eq!(white_nits(0), 80.0);
    }

    /// H-01-AC5: not HDR = the old grab, byte for byte, and the HDR capture is never tried; a
    /// failed HDR capture gives the old grab, not an error.
    #[test]
    fn h_01_ac5_sdr_screens_keep_the_old_path_and_a_failed_hdr_one_falls_back() {
        let old = || Ok(vec![1u8, 2, 3, 4]);
        let never = |_| -> Result<Vec<u8>, String> { panic!("HDR on an SDR screen") };
        assert_eq!(picture(None, never, old), Ok(vec![1, 2, 3, 4]));
        assert_eq!(
            picture(Some(200.0), |w| Ok(vec![w as u8]), old),
            Ok(vec![200])
        );
        for _ in 0..2 {
            let got = picture(Some(200.0), |_| Err("no".to_string()), old);
            assert_eq!(got, Ok(vec![1, 2, 3, 4]));
        }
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
                std::hint::black_box(to_sdr(src, w as usize * 8, 8, (w, h), 200.0));
            }
            eprintln!("PERF HDR to SDR 3840x2160, {name}: {:?}", t.elapsed() / 10);
        }
    }
}
