//! A quiet scene in the theme's own colours (owner, 2026-12-28: never loud ones): what the floating
//! widgets' sample stands on, so its glass has something to blur.
use iced::Color;
use iced::widget::image::Handle;

use super::colour::mix;
use super::themes::c;

/// The scene `w` x `h` px, its corners cut at `radius`: three soft discs and a few lines on the
/// theme's deepest surface.
pub fn picture(w: u32, h: u32, radius: f32) -> Handle {
    let t = c();
    let ground = mix(t.bg, t.track, 0.6);
    let (wf, hf) = (w as f32, h as f32);
    // (centre x, centre y, radius) in shares of the height, from the width's share; the colour
    let discs = [
        (0.27 * wf, 1.0 * hf, 1.0 * hf, mix(ground, t.accent, 0.28)),
        (0.80 * wf, 0.0, 0.9 * hf, mix(ground, t.accent, 0.18)),
        (0.44 * wf, 0.28 * hf, 0.62 * hf, mix(ground, t.accent, 0.62)),
        (
            0.60 * wf,
            0.92 * hf,
            0.56 * hf,
            mix(
                mix(ground, t.accent, 0.7),
                super::tile::raised_hover(),
                0.45,
            ),
        ),
    ];
    let ink = mix(ground, t.text, 0.45);
    let lines = [(0.40, 0.70), (0.55, 0.62), (0.70, 0.54)];
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let mut colour = ground;
            for (cx, cy, r, fill) in discs {
                let inside = (r - (fx - cx).hypot(fy - cy) + 0.5).clamp(0.0, 1.0);
                colour = mix(colour, fill, inside);
            }
            for (at, far) in lines {
                let (y0, half) = (at * hf, 0.026 * hf);
                let (a, b) = (0.62 * wf, (0.62 + (far - 0.5)) * wf);
                let nearest = fx.clamp(a, b);
                let inside = (half - (fx - nearest).hypot(fy - y0) + 0.5).clamp(0.0, 1.0);
                colour = mix(colour, ink, inside * 0.6);
            }
            // round corners, in the picture itself (the renderer rounds only spread-out ones)
            let past = |v: f32, n: f32| (radius - v).max(v - (n - radius)).max(0.0);
            let out = past(fx, wf).hypot(past(fy, hf)) - radius;
            let alpha = (0.5 - out).clamp(0.0, 1.0);
            let Color { r, g, b, .. } = colour;
            px.extend([r, g, b, alpha].map(|v| (v * 255.0).round() as u8));
        }
    }
    Handle::from_rgba(w, h, px)
}
