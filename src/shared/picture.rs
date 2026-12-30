//! Pictures: crops of the frozen frame (cutting, scaling for export, stacking) and
//! PNG encoding, the one writer every feature and the test harness use.

use iced::Rectangle;

/// A crop of the frozen frame, in physical pixels.
#[derive(Clone)]
pub struct Crop {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Its size only (a log line, not megabytes of pixels).
impl std::fmt::Debug for Crop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Crop({}x{})", self.width, self.height)
    }
}

/// Cuts `area` (logical px) out of an RGBA frame whose pixels are `scale` times the
/// logical size. Edges round outwards; `None` if nothing is left on the frame.
pub fn crop(rgba: &[u8], width: u32, height: u32, scale: f32, area: Rectangle) -> Option<Crop> {
    let [x0, y0, x1, y1] = crop_bounds(width, height, scale, area)?;
    if rgba.len() < width as usize * height as usize * 4 {
        return None;
    }
    let row = |y: u32| {
        let start = ((y * width + x0) * 4) as usize;
        &rgba[start..start + ((x1 - x0) * 4) as usize]
    };
    Some(Crop {
        width: x1 - x0,
        height: y1 - y0,
        rgba: (y0..y1).flat_map(row).copied().collect(),
    })
}

/// The frame pixels `crop` takes for `area`: `[x0, y0, x1, y1]`, ends exclusive.
pub fn crop_bounds(width: u32, height: u32, scale: f32, area: Rectangle) -> Option<[u32; 4]> {
    let edge =
        |v: f32, max: u32, round: fn(f32) -> f32| (round(v * scale).max(0.0) as u32).min(max);
    let (x0, y0) = (
        edge(area.x, width, f32::floor),
        edge(area.y, height, f32::floor),
    );
    let x1 = edge(area.x + area.width, width, f32::ceil);
    let y1 = edge(area.y + area.height, height, f32::ceil);
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

/// `items.filter_map(f)` with the items spread over the cores (order kept): for work that is
/// more than ~50 ms per item (decoding a screenshot), never for small jobs.
pub fn par_filter_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> Option<R> + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    if threads < 2 || items.len() < 2 {
        return items.iter().filter_map(f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: std::sync::Mutex<Vec<(usize, R)>> = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads.min(items.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    if let Some(r) = f(item) {
                        done.lock().unwrap_or_else(|e| e.into_inner()).push((i, r));
                    }
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap_or_else(|e| e.into_inner());
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, r)| r).collect()
}

/// Tests: a `w` x `h` picture that compresses like a screenshot (flat areas, edges, "text").
#[cfg(test)]
pub fn screenshot_like(w: u32, h: u32, seed: u32) -> Crop {
    let mut rgba = vec![255u8; (w * h * 4) as usize];
    let mut x = seed.wrapping_mul(2654435761).wrapping_add(1);
    for y in 0..h {
        for px in 0..w {
            let i = ((y * w + px) * 4) as usize;
            let band = ((y / 40 + seed) % 5) as u8 * 12;
            let glyph = (px / 7 + y / 11) % 3 == 0 && (y % 40) < 14 && (px % 640) < 420;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let v = if glyph {
                30 + (x & 7) as u8
            } else {
                235 - band
            };
            rgba[i] = v;
            rgba[i + 1] = v.saturating_add((px / 64) as u8 & 15);
            rgba[i + 2] = v.saturating_sub(((y / 64) as u8) & 15);
        }
    }
    Crop {
        width: w,
        height: h,
        rgba,
    }
}

/// The size `fit_long_edge` gives a `width` x `height` picture.
pub fn fitted_size(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let long = width.max(height);
    if max_edge == 0 || long <= max_edge {
        return (width, height);
    }
    let shrink =
        |v: u32| ((u64::from(v) * u64::from(max_edge)).div_ceil(u64::from(long)) as u32).max(1);
    (shrink(width), shrink(height))
}

/// `crop` shrunk to a long edge of `max_edge` px by averaging boxes of pixels: several times
/// faster than `fit_long_edge`'s bicubic for a big reduction (a 30:1 thumbnail), as sharp as a
/// thumbnail needs. As it is when it already fits.
pub fn thumbnail_long_edge(crop: &Crop, max_edge: u32) -> Option<Crop> {
    let (width, height) = fitted_size(crop.width, crop.height, max_edge);
    let source = image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(
        crop.width,
        crop.height,
        crop.rgba.as_slice(),
    )?;
    let small = image::imageops::thumbnail(&source, width, height);
    Some(Crop {
        width,
        height,
        rgba: small.into_raw(),
    })
}

/// `crop` scaled down (bicubic, so text stays sharp) until its long edge is at
/// most `max_edge` px; as it is when it already fits or `max_edge` is 0.
pub fn fit_long_edge(crop: Crop, max_edge: u32) -> Crop {
    let (width, height) = fitted_size(crop.width, crop.height, max_edge);
    if (width, height) == (crop.width, crop.height) {
        return crop;
    }
    let Some(source) = image::RgbaImage::from_raw(crop.width, crop.height, crop.rgba) else {
        unreachable!("a Crop's buffer is width * height * 4 bytes");
    };
    let scaled = image::imageops::resize(&source, width, height, image::imageops::CatmullRom);
    Crop {
        width,
        height,
        rgba: scaled.into_raw(),
    }
}

/// `fit_long_edge` over the cores, for a very big picture (Copy all's stacked steps): the same
/// Catmull-Rom filter, within 3 levels of the one-core result (`resize_par`).
pub fn fit_long_edge_par(crop: Crop, max_edge: u32) -> Crop {
    let (width, height) = fitted_size(crop.width, crop.height, max_edge);
    if (width, height) == (crop.width, crop.height) {
        return crop;
    }
    resize_par(&crop, width, height)
}

/// For each of `dst` outputs of a `src`-long line: the first input and the weights (Catmull-Rom,
/// widened by the shrink ratio, summing to 1), as the `image` crate's resize makes them.
fn taps(src: usize, dst: usize) -> Vec<(usize, Vec<f32>)> {
    let ratio = src as f32 / dst as f32;
    let width = ratio.max(1.0);
    let kernel = |x: f32| {
        let x = x.abs();
        match x {
            x if x < 1.0 => (1.5 * x - 2.5) * x * x + 1.0,
            x if x < 2.0 => ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0,
            _ => 0.0,
        }
    };
    (0..dst)
        .map(|o| {
            let centre = (o as f32 + 0.5) * ratio;
            let first = ((centre - 2.0 * width).floor().max(0.0)) as usize;
            let last = (((centre + 2.0 * width).ceil()) as usize).min(src);
            let mut w: Vec<f32> = (first..last)
                .map(|i| kernel((i as f32 + 0.5 - centre) / width))
                .collect();
            let sum: f32 = w.iter().sum();
            w.iter_mut().for_each(|v| *v /= sum);
            (first, w)
        })
        .collect()
}

/// `crop` scaled to `width` x `height` with the same Catmull-Rom filter, the rows split over the
/// cores (the horizontal pass over the source rows, then the vertical one over the output rows;
/// a rounded 8-bit picture between them: within 3 levels of the `image` crate's resize).
fn resize_par(crop: &Crop, width: u32, height: u32) -> Crop {
    let (sw, sh, dw, dh) = (
        crop.width as usize,
        crop.height as usize,
        width as usize,
        height as usize,
    );
    let (across, down) = (taps(sw, dw), taps(sh, dh));
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let round = |v: f32| (v + 0.5).clamp(0.0, 255.0) as u8;
    // horizontal: every source row to `dw` px
    let mut mid = vec![0u8; sh * dw * 4];
    let rows_per = sh.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (band, out) in mid.chunks_mut(rows_per * dw * 4).enumerate() {
            let (across, src) = (&across, &crop.rgba);
            s.spawn(move || {
                for (r, line) in out.chunks_exact_mut(dw * 4).enumerate() {
                    let row = &src[(band * rows_per + r) * sw * 4..][..sw * 4];
                    for (x, (first, w)) in across.iter().enumerate() {
                        let mut acc = [0f32; 4];
                        for (k, wk) in w.iter().enumerate() {
                            let p = &row[(first + k) * 4..][..4];
                            (0..4).for_each(|c| acc[c] += wk * f32::from(p[c]));
                        }
                        (0..4).for_each(|c| line[x * 4 + c] = round(acc[c]));
                    }
                }
            });
        }
    });
    // vertical: every output row from the rows it covers
    let mut rgba = vec![0u8; dw * dh * 4];
    let rows_per = dh.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (band, out) in rgba.chunks_mut(rows_per * dw * 4).enumerate() {
            let (down, mid) = (&down, &mid);
            s.spawn(move || {
                for (r, line) in out.chunks_exact_mut(dw * 4).enumerate() {
                    let (first, w) = &down[band * rows_per + r];
                    for (i, px) in line.iter_mut().enumerate() {
                        let acc: f32 = (w.iter().enumerate())
                            .map(|(k, wk)| wk * f32::from(mid[(first + k) * dw * 4 + i]))
                            .sum();
                        *px = round(acc);
                    }
                }
            });
        }
    });
    Crop {
        width,
        height,
        rgba,
    }
}

/// `crop` as file bytes: PNG (alpha kept), or JPEG at quality 85 (no alpha: a
/// see-through pixel, a cut-out background, is blended on white).
pub fn encode(crop: &Crop, format: crate::shared::config::Format) -> Result<Vec<u8>, String> {
    match format {
        crate::shared::config::Format::Png => encode_png(crop.width, crop.height, &crop.rgba),
        crate::shared::config::Format::Jpeg => encode_jpeg(crop, 85),
    }
}

/// `crop`'s pixels as RGB with its alpha blended onto white (no black where it
/// is see-through), for the formats without alpha (JPEG, PDF).
pub fn rgb_on_white(crop: &Crop) -> Vec<u8> {
    let (pixels, _) = crop.rgba.as_chunks::<4>();
    let over = |c: u8, a: u16| ((u16::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
    (pixels.iter())
        .flat_map(|&[r, g, b, a]| [over(r, a.into()), over(g, a.into()), over(b, a.into())])
        .collect()
}

/// A JPEG's side is at most 65,535 px (a long capture can be taller: it is a PNG then).
pub fn fits_jpeg(crop: &Crop) -> bool {
    crop.width.max(crop.height) <= u32::from(u16::MAX)
}

/// `crop` as a JPEG of `quality` (1..=100); its alpha is blended onto white.
pub fn encode_jpeg(crop: &Crop, quality: u8) -> Result<Vec<u8>, String> {
    let rgb = rgb_on_white(crop);
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .encode(
            &rgb,
            crop.width,
            crop.height,
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Between stacked crops (several selections sent as one image).
pub const STACK_GAP: u32 = 16;

/// `crops` one under the other, left-aligned, `STACK_GAP` px of white between
/// them and right of the narrower ones. `None` for no crops.
pub fn stack_crops(crops: &[Crop]) -> Option<Crop> {
    let width = crops.iter().map(|c| c.width).max()?;
    let gaps = STACK_GAP * (crops.len() as u32 - 1);
    let height = crops.iter().map(|c| c.height).sum::<u32>() + gaps;
    let mut rgba = vec![255; width as usize * height as usize * 4];
    let mut y = 0;
    for c in crops {
        let row = c.width as usize * 4;
        for (i, line) in c.rgba.chunks_exact(row).enumerate() {
            let at = (y + i) * width as usize * 4;
            rgba[at..at + row].copy_from_slice(line);
        }
        y += (c.height + STACK_GAP) as usize;
    }
    Some(Crop {
        width,
        height,
        rgba,
    })
}

/// A monitor's frozen frame for `stitch`: its origin (physical desktop px),
/// width, height and RGBA.
pub type Part<'a> = ((i32, i32), u32, u32, &'a [u8]);

/// `area` (physical desktop px `[x0, y0, x1, y1]`, ends exclusive) cut out of
/// every frame it meets, pixel for pixel: the desktop's physical px are one
/// grid on every monitor whatever its scale, so nothing is resampled. Where no
/// monitor is (screens offset), white, as between stacked crops. `None`: empty.
pub fn stitch(frames: &[Part<'_>], area: [i32; 4]) -> Option<Crop> {
    let [x0, y0, x1, y1] = area;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (width, height) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut rgba = vec![255; width * height * 4];
    for &((fx, fy), fw, fh, px) in frames {
        let (fw, fh) = (fw as i32, fh as i32);
        let (left, top) = (x0.max(fx), y0.max(fy));
        let (right, bottom) = (x1.min(fx + fw), y1.min(fy + fh));
        if right <= left || bottom <= top || px.len() < fw as usize * fh as usize * 4 {
            continue;
        }
        let n = (right - left) as usize * 4;
        for y in top..bottom {
            let from = ((y - fy) as usize * fw as usize + (left - fx) as usize) * 4;
            let to = ((y - y0) as usize * width + (left - x0) as usize) * 4;
            rgba[to..to + n].copy_from_slice(&px[from..from + n]);
        }
    }
    Some(Crop {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}

/// Writes an RGBA image as an 8-bit PNG.
pub fn write_png(
    path: &std::path::Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), String> {
    std::fs::write(path, encode_png(width, height, rgba)?).map_err(|e| e.to_string())
}

/// An RGBA image as 8-bit PNG bytes.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    encode_png_with(width, height, rgba, png::Compression::default())
}

/// `rgba` has no see-through pixel (a screenshot): a PNG of it needs no alpha channel.
pub fn is_opaque(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255)
}

/// `encode_png` at a chosen compression (the Lens page wants `Fast`). An opaque picture is
/// written as RGB (a quarter smaller to compress, no useless fourth byte; every viewer and
/// `capture::decode_png` read it back as the same pixels), one with see-through pixels as RGBA.
pub fn encode_png_with(
    width: u32,
    height: u32,
    rgba: &[u8],
    compression: png::Compression,
) -> Result<Vec<u8>, String> {
    use std::io::Write as _;
    let opaque = is_opaque(rgba);
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_compression(compression);
        encoder.set_color(if opaque {
            png::ColorType::Rgb
        } else {
            png::ColorType::Rgba
        });
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        if !opaque {
            writer.write_image_data(rgba).map_err(|e| e.to_string())?;
        } else {
            // streamed in bands of rows: no second, 3/4-size copy of the whole picture
            let mut stream = writer.stream_writer().map_err(|e| e.to_string())?;
            let mut band = Vec::with_capacity(width as usize * 3 * 64);
            for rows in rgba.chunks(width as usize * 4 * 64) {
                band.clear();
                band.extend(
                    rows.as_chunks::<4>()
                        .0
                        .iter()
                        .flat_map(|p| [p[0], p[1], p[2]]),
                );
                stream.write_all(&band).map_err(|e| e.to_string())?;
            }
            stream.finish().map_err(|e| e.to_string())?;
        }
        writer.finish().map_err(|e| e.to_string())?; // the IEND chunk: its error is not dropped
    }
    Ok(out)
}

/// Timings on real-size input (release): `cargo test --release p4_perf -- --ignored --nocapture`.
/// The middle of `crop` in `size`'s shape, scaled to it, its corners rounded off
/// by `radius` px (for thumbnails: the renderer draws a picture square).
pub fn cover_thumbnail(crop: &Crop, size: (u32, u32), radius: f32) -> Option<Crop> {
    let (w, h) = (u64::from(crop.width), u64::from(crop.height));
    let across = (h * u64::from(size.0) / u64::from(size.1)).clamp(1, w.max(1));
    let down = (w * u64::from(size.1) / u64::from(size.0)).clamp(1, h.max(1));
    let (left, top) = ((w - across.min(w)) / 2, (h - down.min(h)) / 2);
    let mut middle = Vec::with_capacity((across * down * 4) as usize);
    for y in top..top + down {
        let at = ((y * w + left) * 4) as usize;
        middle.extend_from_slice(crop.rgba.get(at..at + (across * 4) as usize)?);
    }
    let picture = image::RgbaImage::from_raw(across as u32, down as u32, middle)?;
    let mut rgba = image::imageops::thumbnail(&picture, size.0, size.1).into_raw();
    for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i as u32 % size.0, i as u32 / size.0);
        let dx = (radius - (x.min(size.0 - 1 - x) as f32 + 0.5)).max(0.0);
        let dy = (radius - (y.min(size.1 - 1 - y) as f32 + 0.5)).max(0.0);
        let inside = (radius + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
        px[3] = (f32::from(px[3]) * inside) as u8;
    }
    Some(Crop {
        width: size.0,
        height: size.1,
        rgba,
    })
}

/// The image crate's own default `max_alloc` (512 MiB): a picture whose RGBA is bigger than this
/// fails to decode anyway, so it is refused up front from its header, cheaply.
const MAX_PICTURE_BYTES: u64 = 512 << 20;

/// Four moments of the animated GIF at `path`, evenly apart, two by two in one picture (its middle
/// part at most `SIDE` px each); `None`: it does not move.
pub fn gif_moments(path: &std::path::Path) -> Result<Option<Crop>, String> {
    use image::AnimationDecoder;
    const SIDE: u32 = 768;
    /// Pixels looked at over all its frames (a long or big one by its beginning).
    const MOST: u64 = 300_000_000;
    let frames = || {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut gif = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(file))
            .map_err(|e| e.to_string())?;
        let (w, h) = image::ImageDecoder::dimensions(&gif);
        let one = (u64::from(w) * u64::from(h)).max(1);
        if one * 4 > MAX_PICTURE_BYTES / 8 {
            return Err("the GIF is too big".to_string());
        }
        // (a frame can say it is far bigger than the picture it is in: room for the picture, the
        // frame and what comes out, all of the picture's size, and no more)
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(3 * 4 * one);
        image::ImageDecoder::set_limits(&mut gif, limits).map_err(|e| e.to_string())?;
        let most = (MOST / one).clamp(4, 600) as usize;
        Ok(gif.into_frames().take(most).map_while(Result::ok))
    };
    let count = frames()?.count();
    if count < 2 {
        return Ok(None);
    }
    let wanted: Vec<usize> = (0..4).map(|i| i * (count - 1) / 3).collect();
    let mut shots = Vec::with_capacity(4);
    for (n, frame) in frames()?.enumerate() {
        for _ in wanted.iter().filter(|w| **w == n) {
            let shot = image::DynamicImage::ImageRgba8(frame.buffer().clone());
            // (`thumbnail` would make a small one bigger)
            shots.push(match shot.width().max(shot.height()) > SIDE {
                true => shot.thumbnail(SIDE, SIDE).into_rgba8(),
                false => shot.into_rgba8(),
            });
        }
    }
    let (w, h) = shots.first().ok_or("the GIF has no frame")?.dimensions();
    let mut sheet = image::RgbaImage::from_pixel(2 * w, 2 * h, image::Rgba([255; 4]));
    for (i, shot) in shots.iter().enumerate() {
        let i = i as u32;
        image::imageops::overlay(&mut sheet, shot, (i % 2 * w).into(), (i / 2 * h).into());
    }
    Ok(Some(Crop {
        rgba: sheet.into_raw(),
        width: 2 * w,
        height: 2 * h,
    }))
}

/// Blocking: a picture file, any format the image crate reads here.
pub fn read_file(path: &std::path::Path) -> Result<Crop, String> {
    let open = || {
        image::ImageReader::open(path)
            .and_then(|r| r.with_guessed_format())
            .map_err(|e| e.to_string())
    };
    // A header can claim any size: a 600-byte JPEG saying 12000 x 12000 decodes to ~1 GB.
    // ponytail: no cap on how many pictures open at once; add one if several big files hurt.
    if let Ok((w, h)) = open()?.into_dimensions()
        && u64::from(w) * u64::from(h) * 4 > MAX_PICTURE_BYTES
    {
        // the decoder's own refusal, shown like any other unreadable picture
        return Err(
            image::ImageError::Limits(image::error::LimitError::from_kind(
                image::error::LimitErrorKind::DimensionError,
            ))
            .to_string(),
        );
    }
    let picture = open()?.decode().map_err(|e| e.to_string())?.into_rgba8();
    Ok(Crop {
        width: picture.width(),
        height: picture.height(),
        rgba: picture.into_raw(),
    })
}

#[cfg(test)]
mod p4_perf {
    use super::*;

    fn time<T>(what: &str, f: impl FnOnce() -> T) -> T {
        let t = std::time::Instant::now();
        let r = f();
        println!("PERF {what}: {:?}", t.elapsed());
        r
    }

    fn png_with(c: &Crop, rgb: bool, comp: png::Compression, filter: Option<png::Filter>) -> usize {
        let data: Vec<u8> = if rgb {
            c.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect()
        } else {
            c.rgba.clone()
        };
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, c.width, c.height);
        e.set_compression(comp);
        if let Some(f) = filter {
            e.set_filter(f);
        }
        e.set_color(if rgb {
            png::ColorType::Rgb
        } else {
            png::ColorType::Rgba
        });
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().unwrap();
        w.write_image_data(&data).unwrap();
        w.finish().unwrap();
        out.len()
    }

    #[test]
    #[ignore = "timing run"]
    fn p4_perf_png_and_ask_ai() {
        let c = screenshot_like(2880, 1800, 3);
        use png::{Compression as C, Filter as F};
        for (name, rgb, comp, f) in [
            ("RGBA Balanced adaptive (today)", false, C::Balanced, None),
            ("RGBA Fast", false, C::Fast, None),
            ("RGB Fast", true, C::Fast, None),
            ("RGB Fast Sub", true, C::Fast, Some(F::Sub)),
            ("RGB Balanced Sub", true, C::Balanced, Some(F::Sub)),
            ("RGB Balanced adaptive", true, C::Balanced, None),
        ] {
            let t = std::time::Instant::now();
            let n = png_with(&c, rgb, comp, f);
            println!("PERF PNG {name}: {:?} {n} B", t.elapsed());
        }
        let big = time("Ask AI old: encode_png full res", || {
            encode_png(c.width, c.height, &c.rgba).unwrap()
        });
        println!("PERF   -> {} B, base64 {} B", big.len(), big.len() * 4 / 3);
        let t = std::time::Instant::now();
        let small = fit_long_edge(c.clone(), 1568);
        println!("PERF fit_long_edge CatmullRom 1568: {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let th = thumbnail_long_edge(&c, 1568).unwrap();
        println!("PERF thumbnail_long_edge 1568: {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let j = encode_jpeg(&small, 85).unwrap();
        println!("PERF jpeg q85 of 1568: {:?} {} B", t.elapsed(), j.len());
        let t = std::time::Instant::now();
        let p = encode_png_with(
            small.width,
            small.height,
            &small.rgba,
            png::Compression::Fast,
        )
        .unwrap();
        println!("PERF png fast of 1568: {:?} {} B", t.elapsed(), p.len());
        let _ = th;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::{Point, Size};

    /// A `w` x `h` frame of one colour.
    fn plain(w: u32, h: u32, c: u8) -> Vec<u8> {
        [c, c, c, 255].repeat((w * h) as usize)
    }

    /// The stitched crop as one letter per pixel: its colour's frame ('a' = 10,
    /// 'b' = 20, ...), '.' = white.
    fn letters(c: &Crop) -> Vec<String> {
        let (px, _) = c.rgba.as_chunks::<4>();
        (px.chunks(c.width as usize))
            .map(|row| {
                (row.iter())
                    .map(|p| match p[0] {
                        255 => '.',
                        v => (b'a' + v / 10 - 1) as char,
                    })
                    .collect()
            })
            .collect()
    }

    /// P4 item 2: an opaque picture is an RGB PNG, one with see-through pixels stays RGBA, and
    /// both read back as the same pixels.
    #[test]
    fn p4_2_an_opaque_png_has_no_alpha_channel_and_reads_back_the_same() {
        let colour_of = |png: &[u8]| {
            png::Decoder::new(std::io::Cursor::new(png))
                .read_info()
                .unwrap()
                .info()
                .color_type
        };
        let solid = screenshot_like(37, 21, 4);
        assert!(is_opaque(&solid.rgba));
        for comp in [png::Compression::Fast, png::Compression::default()] {
            let png = encode_png_with(37, 21, &solid.rgba, comp).unwrap();
            assert_eq!(colour_of(&png), png::ColorType::Rgb);
            let back = image::load_from_memory(&png).unwrap().into_rgba8();
            assert_eq!(back.into_raw(), solid.rgba);
        }
        let mut clear = solid.rgba.clone();
        clear[3] = 0;
        assert!(!is_opaque(&clear));
        let png = encode_png(37, 21, &clear).unwrap();
        assert_eq!(colour_of(&png), png::ColorType::Rgba);
        assert_eq!(
            image::load_from_memory(&png)
                .unwrap()
                .into_rgba8()
                .into_raw(),
            clear
        );
    }

    /// P4 item 8: the resize over the cores is the same picture as the `image` crate's.
    #[test]
    fn p4_8_the_parallel_resize_matches_the_image_crates() {
        let c = screenshot_like(900, 1300, 5);
        let (w, h) = fitted_size(c.width, c.height, 500);
        let par = resize_par(&c, w, h);
        let source = image::RgbaImage::from_raw(c.width, c.height, c.rgba.clone()).unwrap();
        let one = image::imageops::resize(&source, w, h, image::imageops::CatmullRom);
        assert_eq!((par.width, par.height), (one.width(), one.height()));
        let worst = par
            .rgba
            .iter()
            .zip(one.as_raw())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(worst <= 3, "off by {worst}");
    }

    #[test]
    fn a_crop_across_screens_is_stitched_pixel_for_pixel() {
        // side by side: 4x2 'a' at the origin, 3x2 'b' right of it
        let (a, b) = (plain(4, 2, 10), plain(3, 2, 20));
        let side = [((0, 0), 4, 2, &a[..]), ((4, 0), 3, 2, &b[..])];
        let c = stitch(&side, [2, 0, 6, 2]).unwrap();
        assert_eq!(letters(&c), ["aabb", "aabb"]);
        // stacked: 'b' under 'a'
        let stacked = [((0, 0), 4, 2, &a[..]), ((0, 2), 3, 2, &b[..])];
        let c = stitch(&stacked, [1, 1, 4, 3]).unwrap();
        assert_eq!(letters(&c), ["aaa", "bb."]);
        // offset, a screen of another scale left of and above the primary
        // (its frame is in desktop px like any other: a 150 % screen is just
        // more px); the gap between them white
        let big = plain(3, 3, 30);
        let offset = [((0, 0), 4, 2, &a[..]), ((-3, -2), 3, 3, &big[..])];
        let c = stitch(&offset, [-2, -1, 2, 2]).unwrap();
        assert_eq!(letters(&c), ["cc..", "ccaa", "..aa"]);
        assert!(stitch(&side, [3, 0, 3, 2]).is_none());
    }

    /// 4x3 frame, pixel (x, y) = [x, y, 0, 255].
    fn frame() -> Vec<u8> {
        (0..3u8)
            .flat_map(|y| (0..4u8).flat_map(move |x| [x, y, 0, 255]))
            .collect()
    }

    #[test]
    fn crop_is_in_physical_pixels() {
        // Scale 2: logical (0.5, 0.5) 1x1 = physical (1, 1) 2x2.
        let area = Rectangle::new(Point::new(0.5, 0.5), Size::new(1.0, 1.0));
        let c = crop(&frame(), 4, 3, 2.0, area).unwrap();
        assert_eq!((c.width, c.height), (2, 2));
        assert_eq!(
            c.rgba,
            [1, 1, 0, 255, 2, 1, 0, 255, 1, 2, 0, 255, 2, 2, 0, 255]
        );

        // Scale 1.5, fractional edges round outwards: x 1.2..2.1 → 1..3, y 0..1.5 → 0..2.
        let area = Rectangle::new(Point::new(0.8, 0.0), Size::new(0.6, 1.0));
        let c = crop(&frame(), 4, 3, 1.5, area).unwrap();
        assert_eq!((c.width, c.height), (2, 2));
        assert_eq!(&c.rgba[..4], [1, 0, 0, 255]);
    }

    fn solid(width: u32, height: u32) -> Crop {
        Crop {
            width,
            height,
            rgba: (0..width * height)
                .flat_map(|_| [200, 100, 50, 255])
                .collect(),
        }
    }

    #[test]
    fn export_scales_the_long_edge_down_only() {
        // 4K landscape -> 1568 wide, aspect kept (rounded up, never 0).
        let c = fit_long_edge(solid(3840, 2160), 1568);
        assert_eq!((c.width, c.height), (1568, 882));
        assert_eq!(c.rgba.len(), 1568 * 882 * 4);
        // Flat colour stays that colour (no ringing on a flat area).
        assert!(
            c.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [200, 100, 50, 255])
        );
        // Tall: the height is the long edge.
        let c = fit_long_edge(solid(500, 3000), 1568);
        assert_eq!((c.width, c.height), (262, 1568));
        // Already small, or 0 = original: untouched (never enlarged).
        let c = fit_long_edge(solid(800, 600), 1568);
        assert_eq!((c.width, c.height), (800, 600));
        let c = fit_long_edge(solid(3840, 2160), 0);
        assert_eq!((c.width, c.height), (3840, 2160));
        // A sliver keeps at least one pixel.
        let c = fit_long_edge(solid(5000, 1), 1000);
        assert_eq!((c.width, c.height), (1000, 1));
    }

    #[test]
    fn export_writes_png_or_jpeg() {
        use crate::shared::config::Format;
        let c = solid(40, 30);
        let png = encode(&c, Format::Png).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let jpeg = encode(&c, Format::Jpeg).unwrap();
        assert_eq!(&jpeg[..3], [0xff, 0xd8, 0xff], "JPEG magic");
        let back = image::load_from_memory(&jpeg).unwrap().into_rgb8();
        assert_eq!(back.dimensions(), (40, 30));
        let [r, g, b] = back.get_pixel(20, 15).0;
        let near = |a: u8, b: u8| a.abs_diff(b) <= 4;
        assert!(near(r, 200) && near(g, 100) && near(b, 50), "{r} {g} {b}");
    }

    #[test]
    fn crop_clamps_to_the_frame() {
        let area = Rectangle::new(Point::new(-5.0, 1.0), Size::new(100.0, 100.0));
        let c = crop(&frame(), 4, 3, 1.0, area).unwrap();
        assert_eq!((c.width, c.height), (4, 2));
        assert_eq!(c.rgba.len(), 4 * 2 * 4);
        let off = Rectangle::new(Point::new(10.0, 10.0), Size::new(5.0, 5.0));
        assert!(crop(&frame(), 4, 3, 1.0, off).is_none());
    }

    #[test]
    fn stacked_crops_keep_their_pixels() {
        let red = Crop {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 255, 0, 0, 255],
        };
        let blue = Crop {
            width: 1,
            height: 2,
            rgba: vec![0, 0, 255, 255, 0, 0, 255, 255],
        };
        let s = stack_crops(&[red, blue]).unwrap();
        assert_eq!((s.width, s.height), (2, 1 + STACK_GAP + 2));
        let px = |x: u32, y: u32| &s.rgba[((y * 2 + x) * 4) as usize..][..4];
        assert_eq!(px(1, 0), [255, 0, 0, 255]);
        assert_eq!(px(0, 1), [255; 4], "the gap");
        assert_eq!(px(0, 1 + STACK_GAP), [0, 0, 255, 255]);
        assert_eq!(px(1, 1 + STACK_GAP), [255; 4], "beside the narrow one");
        assert!(stack_crops(&[]).is_none());
    }
}

/// fuzz064: crop / stitch / stack stay inside their frames for any area and scale.
#[cfg(test)]
mod fuzz064 {
    use super::*;
    use crate::shared::fuzz_kit::prop;

    #[test]
    fn prop_crop_bounds_inside_the_frame() {
        prop("crop_bounds", 20_000, |r| {
            let (w, h) = (r.below(300) as u32, r.below(300) as u32);
            let area = Rectangle {
                x: r.wild_f32(),
                y: r.wild_f32(),
                width: r.wild_f32(),
                height: r.wild_f32(),
            };
            let scale = r.wild_f32();
            if let Some([x0, y0, x1, y1]) = crop_bounds(w, h, scale, area) {
                assert!(x0 < x1 && x1 <= w && y0 < y1 && y1 <= h);
            }
            let rgba = vec![7u8; (w * h * 4) as usize];
            if let Some(c) = crop(&rgba, w, h, scale, area) {
                assert_eq!(c.rgba.len(), (c.width * c.height * 4) as usize);
            }
        });
    }

    #[test]
    fn prop_stitch_and_stack_never_panic() {
        prop("stitch", 5_000, |r| {
            let frames: Vec<(i32, i32, u32, u32, Vec<u8>)> = (0..r.below(4))
                .map(|_| {
                    let (w, h) = (r.below(40) as u32, r.below(40) as u32);
                    let px = vec![1u8; (w * h * 4) as usize];
                    // (realistic desktop origins: i32-edge origins overflow `fx + fw`, hardening only)
                    (
                        r.below(200_000) as i32 - 100_000,
                        r.below(200_000) as i32 - 100_000,
                        w,
                        h,
                        px,
                    )
                })
                .collect();
            let parts: Vec<Part> = frames
                .iter()
                .map(|f| ((f.0, f.1), f.2, f.3, &f.4[..]))
                .collect();
            let x0 = r.below(200) as i32 - 100;
            let y0 = r.below(200) as i32 - 100;
            let area = [x0, y0, x0 + r.below(80) as i32, y0 + r.below(80) as i32];
            if let Some(c) = stitch(&parts, area) {
                assert_eq!(c.rgba.len(), (c.width * c.height * 4) as usize);
            }
            let crops: Vec<Crop> = (0..r.below(4))
                .map(|_| {
                    let (w, h) = (1 + r.below(30) as u32, 1 + r.below(30) as u32);
                    Crop {
                        width: w,
                        height: h,
                        rgba: vec![0; (w * h * 4) as usize],
                    }
                })
                .collect();
            if let Some(c) = stack_crops(&crops) {
                assert_eq!(c.rgba.len(), (c.width * c.height * 4) as usize);
            }
        });
    }

    /// What Studio's Open picture does with a user's file (`app/windows/studio.rs` `read_picture`).
    // slow: debug-build decodes of mutated JPEG headers pass the 2 s mark (that is how F5 surfaced);
    // run with `FUZZ_SLOW=1 FUZZ_SECS=600 cargo test -- --ignored fuzz_picture`
    #[test]
    #[ignore]
    fn fuzz_picture_file_decode_never_panics() {
        use crate::shared::fuzz_kit::fuzz;
        let img = image::RgbaImage::from_fn(9, 7, |x, y| {
            image::Rgba([x as u8 * 20, y as u8 * 30, 99, 255])
        });
        let mut jpg = Vec::new();
        image::DynamicImage::ImageRgba8(img.clone())
            .to_rgb8()
            .write_to(
                &mut std::io::Cursor::new(&mut jpg),
                image::ImageFormat::Jpeg,
            )
            .unwrap();
        let mut webp = Vec::new();
        img.write_to(
            &mut std::io::Cursor::new(&mut webp),
            image::ImageFormat::WebP,
        )
        .unwrap();
        fuzz(
            "picture",
            &[&jpg, &webp],
            &[b"\xff\xd8\xff", b"\xff\xc0", b"RIFF", b"WEBPVP8L", b"VP8X"],
            |b| {
                let _ = image::ImageReader::new(std::io::Cursor::new(b))
                    .with_guessed_format()
                    .map(|r| r.decode().map(|d| d.into_rgba8()));
            },
        );
    }
}
