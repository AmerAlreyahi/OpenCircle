use crate::core::image as raster;
use crate::core::{Rectangle, Size};
use crate::graphics;

use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::collections::hash_map;

#[derive(Debug)]
pub struct Pipeline {
    cache: RefCell<Cache>,
}

impl Pipeline {
    pub fn new() -> Self {
        Self {
            cache: RefCell::new(Cache::default()),
        }
    }

    pub fn load(
        &self,
        handle: &raster::Handle,
    ) -> Result<raster::Allocation, raster::Error> {
        let mut cache = self.cache.borrow_mut();
        let image = cache.allocate(handle)?;

        #[allow(unsafe_code)]
        Ok(unsafe {
            raster::allocate(handle, Size::new(image.width(), image.height()))
        })
    }

    pub fn dimensions(&self, handle: &raster::Handle) -> Option<Size<u32>> {
        let mut cache = self.cache.borrow_mut();
        let image = cache.allocate(handle).ok()?;

        Some(Size::new(image.width(), image.height()))
    }

    pub fn draw(
        &mut self,
        handle: &raster::Handle,
        filter_method: raster::FilterMethod,
        bounds: Rectangle,
        opacity: f32,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        transform: tiny_skia::Transform,
        clip_mask: Option<&tiny_skia::Mask>,
    ) {
        let mut cache = self.cache.borrow_mut();

        let Ok(image) = cache.allocate(handle) else {
            return;
        };

        let width_scale = bounds.width / image.width() as f32;
        let height_scale = bounds.height / image.height() as f32;

        let transform = transform.pre_scale(width_scale, height_scale);

        let quality = match filter_method {
            raster::FilterMethod::Linear => tiny_skia::FilterQuality::Bilinear,
            raster::FilterMethod::Nearest => tiny_skia::FilterQuality::Nearest,
        };

        pixels.draw_pixmap(
            (bounds.x / width_scale) as i32,
            (bounds.y / height_scale) as i32,
            image,
            &tiny_skia::PixmapPaint {
                quality,
                opacity,
                ..Default::default()
            },
            transform,
            clip_mask,
        );
    }

    /// OpenCircle patch (#23): `draw` for an image that lands pixel for
    /// pixel (`transform` and `bounds` scale it by exactly 1, whole-pixel
    /// offset), clipped to the whole pixels `clip` (x0, y0, x1, y1;
    /// what the clip mask holds, `engine::pixel_rect`): rows copied where the
    /// image is opaque, else a plain premultiplied source-over. Upstream ran
    /// tiny-skia's per-pixel pipeline with the mask (an order of magnitude
    /// slower), and every frame redraws the frozen screen under whatever moved.
    /// `false` (nothing drawn): not such an image; `draw` it.
    pub fn blit(
        &mut self,
        handle: &raster::Handle,
        bounds: Rectangle,
        transform: tiny_skia::Transform,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip: [u32; 4],
        opacity: f32,
        under: Option<u32>,
        nearest: bool,
    ) -> bool {
        let mut cache = self.cache.borrow_mut();
        if cache.allocate(handle).is_err() {
            return true; // nothing to draw (as `draw`)
        }
        let Some(Some(image)) = cache.entries.get(&handle.id()) else {
            return false;
        };
        // (Linear: only where the result is the image's own bytes)
        if !nearest && !image.opaque {
            return false;
        }
        let (iw, ih) = (image.width, image.height);
        let (ws, hs) = (bounds.width / iw as f32, bounds.height / ih as f32);
        let whole = |v: f32| (v - v.round()).abs() < 1e-3;
        let t = transform;
        if t.kx != 0.0 || t.ky != 0.0 {
            return false;
        }
        // (S-18: a faded one too, over whatever is there: a page or a look
        // coming through; the pipeline took ~75 ms a 3440x1440 frame)
        let faded = opacity < 1.0;
        if (faded && !(nearest && image.opaque && under.is_none()))
            || (t.sx * ws - 1.0).abs() > 1e-5
            || (t.sy * hs - 1.0).abs() > 1e-5
            || !whole(t.tx)
            || !whole(t.ty)
        {
            return nearest
                && image.opaque
                && scaled(image, bounds, t, pixels, clip, opacity, under);
        }
        // where `draw` puts it: its position truncated to whole pixels (as
        // `draw` hands it to `draw_pixmap`), so the frozen tiles and the edge
        // strips, placed a quarter pixel in against float error, are blitted
        // too (#134: they went through the pipeline, ~20 ms a frame of the
        // opening on the 4-core VM)
        let x = (bounds.x / ws) as i32 as i64 + t.tx.round() as i64;
        let y = (bounds.y / hs) as i32 as i64 + t.ty.round() as i64;
        let (w, h) = (pixels.width(), pixels.height());
        let Ok(dst) = bytemuck::try_cast_slice_mut::<u8, u32>(pixels.data_mut())
        else {
            return false;
        };
        let [cx0, cy0, cx1, cy1] = clip.map(i64::from);
        let x0 = x.max(cx0).max(0);
        let x1 = (x + i64::from(iw)).min(cx1).min(i64::from(w));
        let y0 = y.max(cy0).max(0);
        let y1 = (y + i64::from(ih)).min(cy1).min(i64::from(h));
        if x0 >= x1 || y0 >= y1 {
            return true;
        }
        let n = (x1 - x0) as usize;
        // (#89: on all cores when big, the edge glow's strips under a pan)
        rows(dst, w as usize, n, y0 as usize..y1 as usize, |row, dst| {
            let s = (row as i64 - y) as usize * iw as usize + (x0 - x) as usize;
            let (src, dst) = (&image.pixels[s..s + n], &mut dst[x0 as usize..x0 as usize + n]);
            if faded {
                let part = (opacity.max(0.0) * 256.0).round() as u32;
                for (d, &s) in dst.iter_mut().zip(src) {
                    *d = between(*d, s, part);
                }
            } else if image.opaque {
                dst.copy_from_slice(src);
            } else {
                // (no branch: the compiler turns it into vector code; a clear
                // pixel leaves `d`, an opaque one replaces it, exactly)
                for (d, &s) in dst.iter_mut().zip(src) {
                    *d = over(s, *d);
                }
            }
        });
        true
    }

    /// OpenCircle patch (B-01): `draw` for an opaque image shown Linear and
    /// enlarged (above 100 % zoom), straight into the pixels: tiny-skia's
    /// bilinear pipeline with a clip mask cost ~100 ms a frame on a 3K
    /// picture, every frame of a drag. `false` (nothing drawn): not such an
    /// image; `draw` it.
    pub fn draw_enlarged(
        &mut self,
        handle: &raster::Handle,
        bounds: Rectangle,
        transform: tiny_skia::Transform,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip: [u32; 4],
    ) -> bool {
        let mut cache = self.cache.borrow_mut();
        if cache.allocate(handle).is_err() {
            return true;
        }
        let Some(Some(image)) = cache.entries.get(&handle.id()) else {
            return false;
        };
        image.opaque
            && !TINY_SKIA_ENLARGE.get()
            && blit_bilinear_enlarged(image, bounds, transform, pixels, clip)
    }

    /// OpenCircle patch (G-02): an image shown Linear at 4 times its
    /// size or more, with round corners (`radius`: top left, top right,
    /// bottom right, bottom left, before `transform`): `spread`. `false`
    /// (nothing drawn): not such an image.
    pub fn draw_spread(
        &mut self,
        handle: &raster::Handle,
        bounds: Rectangle,
        transform: tiny_skia::Transform,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip: [u32; 4],
        radius: [f32; 4],
    ) -> bool {
        let mut cache = self.cache.borrow_mut();
        if cache.allocate(handle).is_err() {
            return true;
        }
        let Some(Some(image)) = cache.entries.get(&handle.id()) else {
            return false;
        };
        spread(image, bounds, transform, pixels, clip, radius)
    }

    /// OpenCircle patch (#89): an image's size and whether it is opaque,
    /// loaded now if it isn't (`None`: it can't be).
    pub fn loaded(&self, handle: &raster::Handle) -> Option<(u32, u32, bool)> {
        let mut cache = self.cache.borrow_mut();
        let _ = cache.allocate(handle).ok()?;
        let image = cache.entries.get(&handle.id())?.as_ref()?;
        Some((image.width, image.height, image.opaque))
    }

    pub fn trim_cache(&mut self) {
        self.cache.borrow_mut().trim();
    }
}

/// OpenCircle patch (#89): an opaque image scaled by any amount and placed
/// at any fraction of a pixel, Nearest: each device pixel takes the image
/// pixel under its middle (tiny-skia's Nearest, `nearest`), a column table
/// per draw. The overlay's zoom redraws the whole frozen screen every frame
/// of its ease (tiny-skia's pipeline: ~75 ms a 4K frame). At `opacity` below
/// 1 it is drawn over `under` (the one opaque colour beneath it, known to
/// the caller: the dim folded into the picture, one pass), and needs it.
/// `false`: not drawable so (a flipped image, a faded one over unknown pixels).
fn scaled(
    image: &Entry,
    bounds: Rectangle,
    t: tiny_skia::Transform,
    pixels: &mut tiny_skia::PixmapMut<'_>,
    clip: [u32; 4],
    opacity: f32,
    under: Option<u32>,
) -> bool {
    let (iw, ih) = (image.width as usize, image.height as usize);
    let Some((ox, sx, oy, sy)) = placed(image.width, image.height, bounds, t) else {
        return false;
    };
    let under = match under {
        _ if opacity >= 1.0 => None,
        Some(under) => Some(under),
        None => return false,
    };
    let (w, h) = (pixels.width(), pixels.height());
    let Ok(dst) = bytemuck::try_cast_slice_mut::<u8, u32>(pixels.data_mut()) else {
        return false;
    };
    let [x0, y0, x1, y1] = [clip[0], clip[1], clip[2].min(w), clip[3].min(h)];
    let (mut cols, mut first) = (Vec::with_capacity((x1.saturating_sub(x0)) as usize), None);
    for x in x0..x1 {
        if let Some(u) = nearest(x, ox, sx, iw) {
            let _ = first.get_or_insert(x as usize);
            cols.push(u as u32);
        }
    }
    let Some(xa) = first else {
        return true; // nothing of it in the clip
    };
    let n = cols.len();
    // faded: each byte p * o + under * (1 - o), rounded, 8 pixels at a time
    // (the compiler turns the fixed arrays into vector code)
    let o = (opacity.clamp(0.0, 1.0) * 255.0).round() as u16;
    let lift: Option<[u16; 32]> = under.map(|u| {
        std::array::from_fn(|i| u16::from(u.to_ne_bytes()[i % 4]) * (255 - o))
    });
    let fade = |d: &mut [u8], l: &[u16]| {
        for (d, &l) in d.iter_mut().zip(l) {
            let t = u16::from(*d) * o + l + 128;
            *d = ((t + (t >> 8)) >> 8) as u8;
        }
    };
    // only the rows the image covers (drawn within the clip, the clip is the
    // whole window: a 9x loupe cell walked all 1271 rows, and on all cores)
    let ys = (y0..y1).filter(|&y| nearest(y, oy, sy, ih).is_some());
    let (Some(ya), Some(yb)) = (ys.clone().next(), ys.last()) else {
        return true;
    };
    rows(dst, w as usize, n, ya as usize..yb as usize + 1, |y, row| {
        let Some(v) = nearest(y as u32, oy, sy, ih) else {
            return;
        };
        let at = &image.pixels[v * iw..(v + 1) * iw];
        let row = &mut row[xa..xa + n];
        for (p, &u) in row.iter_mut().zip(&cols) {
            *p = at[u as usize];
        }
        if let Some(lift) = &lift {
            let bytes: &mut [u8] = bytemuck::cast_slice_mut(row);
            let mut chunks = bytes.chunks_exact_mut(32);
            for chunk in &mut chunks {
                let chunk: &mut [u8; 32] = chunk.try_into().expect("32 bytes");
                fade(chunk, lift);
            }
            fade(chunks.into_remainder(), lift);
        }
    });
    true
}

/// OpenCircle patch (B-01): `draw` for an opaque image enlarged on both axes
/// with Linear, byte for byte what tiny-skia's `draw_pixmap` (fill_rect of a
/// Bilinear pattern) writes, minus its per-pixel pipeline and the mask: the
/// same f32 transform and span rounding (non-AA scan conversion, 26.6 edges),
/// the same 2x2 float weights, the same source-over and rounding. `false`:
/// not an enlargement (flipped, skewed, shrunk), nothing drawn.
fn blit_bilinear_enlarged(
    image: &Entry,
    bounds: Rectangle,
    t: tiny_skia::Transform,
    pixels: &mut tiny_skia::PixmapMut<'_>,
    clip: [u32; 4],
) -> bool {
    use tiny_skia::{Point, Transform};
    let (iw, ih) = (image.width as usize, image.height as usize);
    // as `draw`: the scale, then the whole-pixel position it hands tiny-skia
    let (ws, hs) = (bounds.width / image.width as f32, bounds.height / image.height as f32);
    let t = t.pre_scale(ws, hs);
    if t.kx != 0.0 || t.ky != 0.0 || !(t.sx > 1.0 && t.sy > 1.0) {
        return false;
    }
    let (x, y) = ((bounds.x / ws) as i32, (bounds.y / hs) as i32);
    // the pattern's inverse (pattern moved to x, y, then `t`)
    let Some(inv) = Transform::from_translate(x as f32, y as f32).post_concat(t).invert() else {
        return false;
    };
    // the rect path, mapped as tiny-skia maps it, then its edges in 26.6
    let mut corners = [
        Point::from_xy(x as f32, y as f32),
        Point::from_xy(x as f32 + image.width as f32, y as f32 + image.height as f32),
    ];
    t.map_points(&mut corners);
    let six = |v: f32| (v * 64.0) as i32;
    let round = |v: i32| i64::from((v + 32) >> 6);
    let (cx0, cx1) = (round(six(corners[0].x)), round(six(corners[1].x)));
    let (cy0, cy1) = (round(six(corners[0].y)), round(six(corners[1].y)));
    let (w, h) = (pixels.width(), pixels.height());
    let Ok(dst) = bytemuck::try_cast_slice_mut::<u8, u32>(pixels.data_mut()) else {
        return false;
    };
    let lo = |c: u32| i64::from(c);
    let (xa, xb) = (cx0.max(lo(clip[0])).max(0), cx1.min(lo(clip[2])).min(lo(w)));
    let (ya, yb) = (cy0.max(lo(clip[1])).max(0), cy1.min(lo(clip[3])).min(lo(h)));
    if xa >= xb || ya >= yb {
        return true;
    }
    const FACTOR: f32 = 1.0 / 255.0;
    let lut: [f32; 256] = std::array::from_fn(|i| i as f32 * FACTOR);
    // a sample position: (first image index, second, weight of the second)
    let tap = |at: f32, scale: f32, shift: f32, n: usize| {
        let c = at * scale + shift;
        let f = (c + 0.5) - (c + 0.5).floor();
        let top = (n as f32).next_down();
        let pick = |v: f32| v.clamp(0.0, top) as usize;
        let first = c + -0.5;
        (pick(first), pick(first + 1.0), f)
    };
    let cols: Vec<_> = (xa..xb).map(|d| tap(d as f32 + 0.5, inv.sx, inv.tx, iw)).collect();
    let n = cols.len();
    rows(dst, w as usize, n, ya as usize..yb as usize, |row_y, row| {
        let (v0, v1, fy) = tap(row_y as f32 + 0.5, inv.sy, inv.ty, ih);
        let (r0, r1) = (&image.pixels[v0 * iw..][..iw], &image.pixels[v1 * iw..][..iw]);
        let wy = [1.0 - fy, fy];
        for (p, &(u0, u1, fx)) in row[xa as usize..xa as usize + n].iter_mut().zip(&cols) {
            let wx = [1.0 - fx, fx];
            let taps = [(r0[u0], wx[0] * wy[0]), (r0[u1], wx[1] * wy[0]), (r1[u0], wx[0] * wy[1]), (r1[u1], wx[1] * wy[1])];
            let mut s = [0.0f32; 4];
            for (px, wt) in taps {
                for (c, b) in px.to_ne_bytes().into_iter().enumerate() {
                    s[c] = wt * lut[b as usize] + s[c];
                }
            }
            let ia = 1.0 - s[3];
            let d = p.to_ne_bytes();
            let out: [u8; 4] = std::array::from_fn(|c| {
                let v = lut[d[c] as usize] * ia + s[c];
                (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8
            });
            *p = u32::from_ne_bytes(out);
        }
    });
    true
}

/// OpenCircle patch (G-02): `image` spread smoothly over the whole pixels of
/// `bounds`, its round corners anti-aliased. Its colours are worked out in
/// 8.8 fixed point and dithered (half a level, fixed to the screen, so a part
/// redrawn is the same), for a soft picture enlarged in 8 bits shows steps.
/// Only the clip's pixels cost anything, and there is no big picture to make:
/// a dragged card's blurred ground is another one each frame.
/// A see-through image (its soft shadow) is laid over what is there.
fn spread(
    image: &Entry,
    bounds: Rectangle,
    t: tiny_skia::Transform,
    pixels: &mut tiny_skia::PixmapMut<'_>,
    clip: [u32; 4],
    radius: [f32; 4],
) -> bool {
    const NOISE: [[i32; 4]; 4] =
        [[8, 136, 40, 168], [200, 72, 232, 104], [56, 184, 24, 152], [248, 120, 216, 88]];
    let (iw, ih) = (image.width as usize, image.height as usize);
    let Some((ox, sx, oy, sy)) = placed(image.width, image.height, bounds, t) else {
        return false;
    };
    if sx < 4.0 || sy < 4.0 {
        return false;
    }
    let (left, top) = (ox.round() as i64, oy.round() as i64);
    let (wide, tall) = ((sx * iw as f64).round() as i64, (sy * ih as f64).round() as i64);
    let (w, h) = (i64::from(pixels.width()), i64::from(pixels.height()));
    let Ok(dst) = bytemuck::try_cast_slice_mut::<u8, u32>(pixels.data_mut()) else {
        return false;
    };
    let [cx0, cy0, cx1, cy1] = clip.map(i64::from);
    let (x0, x1) = (left.max(cx0).max(0), (left + wide).min(cx1).min(w));
    let (y0, y1) = (top.max(cy0).max(0), (top + tall).min(cy1).min(h));
    if x0 >= x1 || y0 >= y1 {
        return true;
    }
    // a pixel's middle between two of the image's: the first, the second and
    // the second's share (of 4096); past its outer ones the same one twice
    let place = |i: i64, scale: f64, n: usize| {
        let u = (i as f64 + 0.5) / scale - 0.5;
        match (u <= 0.0, u >= (n - 1) as f64) {
            (true, _) => (0, 0, 0),
            (_, true) => (n - 1, n - 1, 0),
            _ => (u as usize, u as usize + 1, (u.fract() * 4096.0) as i32),
        }
    };
    // the runs of columns between the same two: where one starts and ends, the
    // two and the first column's share, to which each next one adds `grow`
    let mut runs: Vec<(i64, i64, usize, usize, i32)> = Vec::new();
    for x in 0..wide {
        let (u0, u1, f) = place(x, sx, iw);
        match runs.last_mut() {
            Some(r) if (r.2, r.3) == (u0, u1) => r.1 = x + 1,
            _ => runs.push((x, x + 1, u0, u1, f)),
        }
    }
    let grow = (4096.0 / sx) as i32;
    let half = (wide as f32 / 2.0, tall as f32 / 2.0);
    let radius = radius.map(|r| (r * t.sx).clamp(0.0, half.0.min(half.1)));
    let round = radius.iter().fold(0.0f32, |a, &r| a.max(r)).ceil() as i64;
    // how much of the pixel at (x, y) of the shape is in it
    let covers = |x: i64, y: i64| {
        let (x, y) = (x as f32 + 0.5 - half.0, y as f32 + 0.5 - half.1);
        let r = radius[match (x < 0.0, y < 0.0) {
            (true, true) => 0,
            (false, true) => 1,
            (false, false) => 2,
            (true, false) => 3,
        }];
        let (qx, qy) = (x.abs() - half.0 + r, y.abs() - half.1 + r);
        let depth = if qx > 0.0 && qy > 0.0 { r - qx.hypot(qy) } else { r - qx.max(qy) };
        (depth + 0.5).clamp(0.0, 1.0)
    };
    // (counted for more than they are: each is worked out, not copied, and a
    // tall narrow strip's rows are far apart in memory)
    let n = (x1 - x0) as usize;
    rows(dst, w as usize, 10 * n, y0 as usize..y1 as usize, |row, dst| {
        let y = row as i64 - top;
        let (v0, v1, f) = place(y, sy, ih);
        let (a, b) = (&image.pixels[v0 * iw..][..iw], &image.pixels[v1 * iw..][..iw]);
        // this row's colours at the image's columns, 8.8
        let line: Vec<[i32; 4]> = (a.iter().zip(b))
            .map(|(a, b)| {
                let (a, b) = (a.to_ne_bytes().map(i32::from), b.to_ne_bytes().map(i32::from));
                std::array::from_fn(|i| a[i] * 256 + (((b[i] - a[i]) * f) >> 4))
            })
            .collect();
        // half a level of noise, by the column of the first of four pixels
        let noise: [[i32; 16]; 4] = std::array::from_fn(|x| {
            std::array::from_fn(|i| NOISE[row % 4][(x + i / 4) % 4] * 256)
        });
        let mut ink = vec![0u32; n];
        for &(from, to, u0, u1, f) in &runs {
            let (start, end) = ((left + from).max(x0), (left + to).min(x1));
            if start >= end {
                continue;
            }
            // 16.16 from here, four pixels at a time and only by adding:
            // vector code on any CPU
            let (a, b) = (&line[u0], &line[u1]);
            let skip = (start - left - from) as i32;
            let mut four = noise[start as usize % 4];
            let mut by = [0i32; 16];
            for c in 0..4 {
                let apart = b[c] - a[c];
                let each = (apart * grow) >> 4;
                let mut v = a[c] * 256 + ((apart * f) >> 4) + each * skip;
                for k in 0..4 {
                    four[k * 4 + c] += v;
                    by[k * 4 + c] = each * 4;
                    v += each;
                }
            }
            let out = &mut ink[(start - x0) as usize..(end - x0) as usize];
            for px in out.chunks_mut(4) {
                let mut bytes = [0u8; 16];
                for ((o, v), by) in bytes.iter_mut().zip(&mut four).zip(&by) {
                    *o = (*v >> 16) as u8;
                    *v += by;
                }
                px.copy_from_slice(&bytemuck::cast::<_, [u32; 4]>(bytes)[..px.len()]);
            }
        }
        // the ends of a row in a round corner, and what is whole between them
        let dst = &mut dst[x0 as usize..x1 as usize];
        let corner = if y < round || y >= tall - round { round } else { 0 };
        let from = (left + corner - x0).clamp(0, n as i64) as usize;
        let to = (left + wide - corner - x0).clamp(from as i64, n as i64) as usize;
        for i in (0..from).chain(to..n) {
            let a = (covers(x0 + i as i64 - left, y) * 255.0 + 0.5) as u32;
            let s = ink[i].to_ne_bytes().map(|v| ((u32::from(v) * a + 127) / 255) as u8);
            dst[i] = over(u32::from_ne_bytes(s), dst[i]);
        }
        match image.opaque {
            true => dst[from..to].copy_from_slice(&ink[from..to]),
            false => {
                for (d, &s) in dst[from..to].iter_mut().zip(&ink[from..to]) {
                    *d = over(s, *d);
                }
            }
        }
    });
    true
}

/// OpenCircle patch (#89): where `scaled` puts an `iw` x `ih` image drawn
/// in `bounds` by `t`: (x of its corner, device px per image px across, y,
/// down). `None`: flipped or skewed.
pub(crate) fn placed(
    iw: u32,
    ih: u32,
    bounds: Rectangle,
    t: tiny_skia::Transform,
) -> Option<(f64, f64, f64, f64)> {
    let sx = f64::from(t.sx) * f64::from(bounds.width) / f64::from(iw);
    let sy = f64::from(t.sy) * f64::from(bounds.height) / f64::from(ih);
    let ox = f64::from(t.sx) * f64::from(bounds.x) + f64::from(t.tx);
    let oy = f64::from(t.sy) * f64::from(bounds.y) + f64::from(t.ty);
    (t.kx == 0.0 && t.ky == 0.0 && sx > 0.0 && sy > 0.0).then_some((ox, sx, oy, sy))
}

/// OpenCircle patch (#89): the image px (of `n`) Nearest puts in device px
/// `d`, for an image whose corner is at `o` with `s` device px per image px:
/// the one under the pixel's middle. `None`: outside the image.
pub(crate) fn nearest(d: u32, o: f64, s: f64, n: usize) -> Option<usize> {
    let u = ((f64::from(d) + 0.5 - o) / s).floor();
    (u >= 0.0 && u < n as f64).then_some(u as usize)
}

/// OpenCircle patch (#89): `each(y, row)` over the rows `ys` of a `w` px wide
/// image, split between the CPU's cores when there are many pixels (a whole
/// screen each frame of the wheel zoom); in order on one core when few.
/// `px`: the pixels `each` works on in a row (the threads are started for
/// those, not for the row's width: a loupe's strip of a few hundred px
/// started them on each draw, ~0.2 ms here, more on a VM).
pub(crate) fn rows(
    data: &mut [u32],
    w: usize,
    px: usize,
    ys: std::ops::Range<usize>,
    each: impl Fn(usize, &mut [u32]) + Sync,
) {
    let data = &mut data[ys.start * w..ys.end * w];
    if !threaded(ys.len(), px) {
        for (i, row) in data.chunks_exact_mut(w).enumerate() {
            each(ys.start + i, row);
        }
        return;
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let band = ys.len().div_ceil(cores).max(1);
    SPLIT.set(SPLIT.get() + 1);
    if cores == 1 {
        for (i, row) in data.chunks_exact_mut(w).enumerate() {
            each(ys.start + i, row);
        }
        return;
    }
    std::thread::scope(|scope| {
        for (b, chunk) in data.chunks_mut(band * w).enumerate() {
            let each = &each;
            let _ = scope.spawn(move || {
                for (i, row) in chunk.chunks_exact_mut(w).enumerate() {
                    each(ys.start + b * band + i, row);
                }
            });
        }
    });
}

thread_local! {
    /// OpenCircle patch (B-01), tests: draw enlarged Linear pictures through
    /// tiny-skia as before, to compare them with `blit_bilinear_enlarged`.
    pub static TINY_SKIA_ENLARGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// OpenCircle patch (#89): how often `rows` split its work between the
    /// cores on this thread (tests: a small redraw never does).
    pub static SPLIT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// OpenCircle patch (#89): `rows` splits `n` rows of `px` pixels between the
/// cores from a megapixel (a zoomed screen; starting the threads costs more
/// than copying a damaged strip on one core, ~0.2 ms here, more on a VM).
pub(crate) fn threaded(n: usize, px: usize) -> bool {
    n * px >= 1 << 20
}

#[derive(Debug, Default)]
struct Cache {
    entries: FxHashMap<raster::Id, Option<Entry>>,
    hits: FxHashSet<raster::Id>,
}

impl Cache {
    pub fn allocate(
        &mut self,
        handle: &raster::Handle,
    ) -> Result<tiny_skia::PixmapRef<'_>, raster::Error> {
        let id = handle.id();

        // OpenCircle patch (#23): pixels handed over as RGBA are converted
        // straight from their bytes (upstream copied them into an image first,
        // then premultiplied pixel by pixel); opaque ones (a frozen screen, a
        // translation) only swap red and blue. The first full-screen frame
        // of a new image cost tens of ms in this conversion.
        if let (hash_map::Entry::Vacant(entry), raster::Handle::Rgba { width, height, pixels, .. }) =
            (self.entries.entry(id), handle)
            && *width > 0
            && *height > 0
            && pixels.len() == *width as usize * *height as usize * 4
        {
            // in one pass, on every core for a screen (`rows`): a 3440x1440
            // frozen screen took ~13 ms on one core, then another pass for
            // `opaque`
            let w = *width as usize;
            let mut buffer = vec![0u32; pixels.len() / 4];
            let translucent = std::sync::atomic::AtomicBool::new(false);
            rows(&mut buffer, w, w, 0..*height as usize, |y, row| {
                let from = &pixels[y * w * 4..(y + 1) * w * 4];
                let mut alpha = 255;
                for (p, q) in from.as_chunks::<4>().0.iter().zip(row) {
                    alpha &= p[3];
                    *q = match p[3] {
                        255 => u32::from_ne_bytes([p[2], p[1], p[0], 255]),
                        a => bytemuck::cast(
                            tiny_skia::ColorU8::from_rgba(p[2], p[1], p[0], a)
                                .premultiply(),
                        ),
                    };
                }
                if alpha != 255 {
                    translucent.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            });
            let opaque = !translucent.into_inner();
            let _ = entry.insert(Some(Entry {
                width: *width,
                height: *height,
                pixels: buffer,
                opaque,
            }));
        }

        if let hash_map::Entry::Vacant(entry) = self.entries.entry(id) {
            let image = match graphics::image::load(handle) {
                Ok(image) => image,
                Err(error) => {
                    let _ = entry.insert(None);

                    return Err(error);
                }
            };

            if image.width() == 0 || image.height() == 0 {
                return Err(raster::Error::Empty);
            }

            let mut buffer =
                vec![0u32; image.width() as usize * image.height() as usize];

            for (i, pixel) in image.pixels().enumerate() {
                let [r, g, b, a] = pixel.0;

                buffer[i] = bytemuck::cast(
                    tiny_skia::ColorU8::from_rgba(b, g, r, a).premultiply(),
                );
            }

            let _ = entry.insert(Some(Entry {
                width: image.width(),
                height: image.height(),
                pixels: buffer,
                opaque: false,
            }));
        }

        let _ = self.hits.insert(id);

        Ok(self
            .entries
            .get(&id)
            .unwrap()
            .as_ref()
            .map(|entry| {
                tiny_skia::PixmapRef::from_bytes(
                    bytemuck::cast_slice(&entry.pixels),
                    entry.width,
                    entry.height,
                )
                .expect("Build pixmap from image bytes")
            })
            .expect("Image should be allocated"))
    }

    fn trim(&mut self) {
        self.entries.retain(|key, _| self.hits.contains(key));
        self.hits.clear();
    }
}

#[derive(Debug)]
struct Entry {
    width: u32,
    height: u32,
    pixels: Vec<u32>,
    /// Every pixel is opaque (OpenCircle patch: `Pipeline::blit` copies it).
    opaque: bool,
}

/// `part` / 256 of the way from `d` to `s`: two channels at a time in one word.
#[inline]
fn between(d: u32, s: u32, part: u32) -> u32 {
    const PAIR: u32 = 0x00ff_00ff;
    let mixed = |d: u32, s: u32| {
        ((d & PAIR) * (256 - part) + (s & PAIR) * part + 0x0080_0080) >> 8 & PAIR
    };
    mixed(d, s) | (mixed(d >> 8, s >> 8) << 8)
}

/// `s` over `d`, both premultiplied: two channels at a time in one word.
#[inline]
fn over(s: u32, d: u32) -> u32 {
    const PAIR: u32 = 0x00ff_00ff;
    let keep = 255 - (u32::from_le_bytes(s.to_ne_bytes()) >> 24);
    // x / 255, rounded, exact for x <= 255 * 255
    let faded = |pair: u32| {
        let x = pair * keep + 0x0080_0080;
        ((x + ((x >> 8) & PAIR)) >> 8) & PAIR
    };
    s.wrapping_add(faded(d & PAIR) | (faded((d >> 8) & PAIR) << 8))
}

#[cfg(test)]
mod tests {
    use super::over;

    /// Channel by channel, for every alpha: `s + d * (255 - a) / 255`, rounded.
    #[test]
    fn over_is_source_over() {
        for a in 0..=255u16 {
            for d in 0..=255u16 {
                let s = [a, a / 2, a / 3, a].map(|v| v as u8);
                let under = [d, 255 - d, d / 2, 255].map(|v| v as u8);
                let want: [u8; 4] = std::array::from_fn(|i| {
                    let x = u32::from(under[i]) * u32::from(255 - a);
                    s[i] + ((x * 2 + 255) / 510) as u8
                });
                let got = over(u32::from_ne_bytes(s), u32::from_ne_bytes(under));
                assert_eq!(got.to_ne_bytes(), want, "{a} over {d}");
            }
        }
    }
}
