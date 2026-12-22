//! A soft glow behind a hero page (About): one radial alpha ramp in the Active Look's two colours,
//! drawn once into a small texture (dithered, so it never bands) and blitted at the logo's size, so
//! a redraw is one blit and idle costs nothing (no timer, no animation). Only the part the page
//! shows is made: from 60 px over the centre down to the ramp's end. One handle per look and mode.
use std::cell::RefCell;

use iced::widget::image::Handle;
use iced::widget::{container, image};
use iced::{Color, ContentFit, Element, Fill};

use super::themes;

/// The texture: 512 px across the 1300 px square the glow spans, from `ROWS_ABOVE` rows over its
/// centre to the ramp's end below it.
const SIDE: u32 = 512;
const ROWS: u32 = 316;
const ROWS_ABOVE: u32 = 60;
/// The glow's logical width, and the ramp's falloff (`a * (1 - t) ^ FALL`), reaching 0 at the edge.
const WIDTH: f32 = 1300.0;
const FALL: f32 = 2.4;
/// The strongest alpha, on a dark theme and on a light one.
const PEAK_DARK: f32 = 0.30;
const PEAK_LIGHT: f32 = 0.17;

/// The centre's row, in logical px from the top of the glow.
#[cfg(test)]
const CENTRE_Y: f32 = ROWS_ABOVE as f32 * WIDTH / SIDE as f32;

fn height() -> f32 {
    ROWS as f32 * WIDTH / SIDE as f32
}

/// Noise in -0.5..0.5 for a pixel (the same every run: the goldens stay equal).
fn noise(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65535.0 - 0.5
}

fn render(from: Color, to: Color, peak: f32) -> Vec<u8> {
    let radius = SIDE as f32 / 2.0;
    let mut out = Vec::with_capacity((SIDE * ROWS * 4) as usize);
    for y in 0..ROWS {
        let dy = y as f32 + 0.5 - ROWS_ABOVE as f32;
        for x in 0..SIDE {
            let dx = x as f32 + 0.5 - radius;
            let t = ((dx * dx + dy * dy).sqrt() / radius).min(1.0);
            let alpha = (peak * (1.0 - t).powf(FALL) * 255.0 + noise(x, y)).round();
            // the colour moves to the second stop by 60 % of the radius
            let m = (t * 1.6).min(1.0);
            let mix = |a: f32, b: f32| ((a + (b - a) * m) * 255.0).round() as u8;
            out.extend([
                mix(from.r, to.r),
                mix(from.g, to.g),
                mix(from.b, to.b),
                alpha.clamp(0.0, 255.0) as u8,
            ]);
        }
    }
    out
}

/// A look's two colours and the mode: the key of the one cached texture.
type Key = ([u8; 4], [u8; 4], bool);

thread_local! {
    static CACHE: RefCell<Option<(Key, Handle)>> = const { RefCell::new(None) };
}

fn handle(from: Color, to: Color, light: bool) -> Handle {
    let key = (from.into_rgba8(), to.into_rgba8(), light);
    CACHE.with_borrow_mut(|cache| match cache {
        Some((of, h)) if *of == key => h.clone(),
        _ => {
            let peak = if light { PEAK_LIGHT } else { PEAK_DARK };
            let h = Handle::from_rgba(SIDE, ROWS, render(from, to, peak));
            *cache = Some((key, h.clone()));
            h
        }
    })
}

/// Frees the cached texture (Settings closed: nothing draws it until it opens again).
pub fn forget() {
    CACHE.take();
}

#[cfg(test)]
pub(crate) fn cached() -> bool {
    CACHE.with_borrow(Option::is_some)
}

/// The glow of the look `(from, to)`, centred across its box and `CENTRE_Y` down from the box's top.
pub fn glow<'a, Message: 'a>(from: Color, to: Color) -> Element<'a, Message> {
    let picture = image(handle(from, to, themes::current().light))
        .width(WIDTH)
        .height(height())
        .content_fit(ContentFit::Fill);
    container(picture)
        .center_x(Fill)
        .width(Fill)
        .height(Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::kit::tokens::settings::{ABOUT_LOGO, ABOUT_TOP};

    /// The glow is centred on About's logo, and fades out within its texture: the ramp reaches 0
    /// at its edge, the centre is the peak (within the dither's one level).
    #[test]
    fn the_glow_is_centred_on_the_logo_and_fades_to_nothing() {
        assert!(
            (CENTRE_Y - (ABOUT_TOP + ABOUT_LOGO / 2.0)).abs() < 1.0,
            "{CENTRE_Y}"
        );
        let (from, to) = (
            Color::from_rgb8(10, 132, 255),
            Color::from_rgb8(94, 92, 230),
        );
        let px = render(from, to, PEAK_DARK);
        let alpha = |x: u32, y: u32| px[((y * SIDE + x) * 4 + 3) as usize];
        let peak = (PEAK_DARK * 255.0).round() as i32;
        assert!((i32::from(alpha(SIDE / 2, ROWS_ABOVE)) - peak).abs() <= 1);
        assert_eq!(alpha(0, ROWS - 1), 0, "the corner");
        assert!(alpha(SIDE / 2, ROWS - 1) <= 1, "the ramp's end");
    }
}
