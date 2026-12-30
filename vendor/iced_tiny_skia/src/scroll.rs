//! OpenCircle patch (2026-12-30): a scrolled area is moved, not drawn again. Each frame of a scroll
//! redrew the whole page (~25 ms at 3200x2000, about twice that on a laptop). Its pixels are on
//! screen already: they are copied to their new place, and only the strip that comes into view and
//! what else changed is drawn.
//!
//! The scroll area says where it is and how far it went (`scrolled`), but nothing relies on it: the
//! frame before, moved by that much, is compared with the new one item by item, and every
//! difference is damage. A wrong hint costs a redraw, never a wrong picture.
use crate::core::{Background, Point, Rectangle, Size, Vector};
use crate::graphics::Image;
use crate::graphics::text::Text;
use crate::layer::{self, Item, Layer};
use crate::Primitive;
use crate::core::renderer::Quad;

use std::cell::Cell;

thread_local! {
    static SCROLLED: Cell<Option<(Rectangle, f32)>> = const { Cell::new(None) };
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
}

/// The area `area` (logical px of its window) moved its content by `by` (down: positive) since the
/// last frame.
pub fn scrolled(area: Rectangle, by: f32) {
    SCROLLED.set(Some((area, by)));
}

/// The scale of the window drawn last: a move by whole pixels of the screen can be copied.
pub fn scale() -> f32 {
    SCALE.get()
}

/// The hint, once.
pub fn hint(scale: f32) -> Option<(Rectangle, f32)> {
    SCALE.set(scale);
    SCROLLED.take()
}

/// The moves of some frames as one: of the same area, some of them none.
pub(crate) fn since<'a>(
    moves: impl Iterator<Item = &'a Option<(Rectangle, f32)>>,
) -> Option<(Rectangle, f32)> {
    let mut all: Option<(Rectangle, f32)> = None;
    for (area, by) in moves.flatten() {
        match &mut all {
            None => all = Some((*area, *by)),
            Some((same, sum)) if same == area => *sum += by,
            Some(_) => return None,
        }
    }
    all.filter(|(_, by)| *by != 0.0)
}

/// The area's sides that are never copied, logical px: the round corners of the card it fills
/// reach a little into them.
const SIDE: f32 = 4.0;

/// One thing drawn: where, cut to what, and what it is.
struct Mark<'a> {
    what: What<'a>,
    place: Rectangle,
    clip: Rectangle,
    drawn: Vec<Rectangle>,
}

enum What<'a> {
    Quad(&'a (Quad, Background)),
    Shape(&'a Item<Primitive>),
    Image(&'a Image),
    Text(&'a Text),
}

/// Moves the pixels of the scrolled area in `pixels` (`last` as drawn, 4 bytes each, `width` a row) and
/// returns what must be drawn for them to show `now`, and the area; `None`: draw as ever.
pub fn copy(
    pixels: &mut [u8],
    width: usize,
    last: &[Layer],
    now: &[Layer],
    scale: f32,
    (area, by): (Rectangle, f32),
) -> Option<(Vec<Rectangle>, Rectangle)> {
    let rows = (by * scale).round();
    if rows == 0.0 || (by * scale - rows).abs() > 0.01 {
        return None;
    }
    // the whole pixels inside the area
    let height = pixels.len() / (4 * width).max(1);
    let x0 = ((area.x + SIDE) * scale).ceil().max(0.0) as usize;
    let y0 = (area.y * scale).ceil().max(0.0) as usize;
    let x1 = (((area.x + area.width - SIDE) * scale).floor().max(0.0) as usize).min(width);
    let y1 = (((area.y + area.height) * scale).floor().max(0.0) as usize).min(height);
    let by_rows = rows.abs() as usize;
    if x1 <= x0 || y1 <= y0 || by_rows * 2 >= y1 - y0 {
        return None;
    }
    let area = Rectangle::new(
        Point::new(x0 as f32 / scale, y0 as f32 / scale),
        Size::new((x1 - x0) as f32 / scale, (y1 - y0) as f32 / scale),
    );

    // (`damage::group` drops what is thinner than 1 logical px: the part of a pixel between the
    // area and its whole pixels is drawn with 2 px of its inside)
    let clear = Rectangle { y: area.y + 2.0, height: area.height - 4.0, ..area };
    // outside the area: as ever; inside: the frame before, moved, against the new one
    let mut damage: Vec<Rectangle> = Layer::frame_damage(last, now)
        .into_iter()
        .flat_map(|r| outside(r, clear))
        .collect();
    let step = Vector::new(0.0, by);
    let before = marks(last, step, area);
    let after = marks(now, Vector::ZERO, area);
    let mut at = 0;
    for b in &after {
        let found = before[at..].iter().position(|a| same(a, b, step, area));
        let Some(skipped) = found else {
            damage.extend(b.drawn.iter().copied());
            continue;
        };
        damage.extend(before[at..at + skipped].iter().flat_map(|a| a.drawn.iter().copied()));
        at += skipped + 1;
        // (cut elsewhere: only what one of the two shows)
        let a = &before[at - 1];
        for r in layer::apart(a.clip, b.clip) {
            damage.extend(b.drawn.iter().filter_map(|d| d.intersection(&r)));
        }
    }
    damage.extend(before[at..].iter().flat_map(|a| a.drawn.iter().copied()));
    // the strip that came into view
    let strip = match by > 0.0 {
        true => Rectangle { height: by, ..area },
        false => Rectangle { y: area.y + area.height + by, height: -by, ..area },
    };
    damage.push(strip);

    let inside: f32 = (damage.iter())
        .filter_map(|r| r.intersection(&area))
        .map(|r| r.area())
        .sum();
    if inside > area.area() * 0.7 {
        return None; // (nothing won)
    }

    let mut row = |from: usize, to: usize| {
        let from = (from * width + x0) * 4..(from * width + x1) * 4;
        pixels.copy_within(from, (to * width + x0) * 4);
    };
    match rows > 0.0 {
        true => (y0 + by_rows..y1).rev().for_each(|y| row(y - by_rows, y)),
        false => (y0..y1 - by_rows).for_each(|y| row(y + by_rows, y)),
    }
    Some((damage, area))
}

/// What the layers draw in `area`, in the order they do, all of it `step` further.
fn marks(layers: &[Layer], step: Vector, area: Rectangle) -> Vec<Mark<'_>> {
    let mut out = Vec::new();
    for layer in layers {
        let mut add = |what, place: Rectangle, clip: Rectangle, drawn: Vec<Rectangle>| {
            let clip = clip.intersection(&layer.bounds).map(|c| c + step);
            let Some(clip) = clip.and_then(|c| c.intersection(&area)) else {
                return;
            };
            let drawn: Vec<_> = (drawn.into_iter())
                .filter_map(|d| (d + step).intersection(&clip))
                .collect();
            if !drawn.is_empty() {
                out.push(Mark { what, place: place + step, clip, drawn });
            }
        };
        for q in &layer.quads {
            let (quad, _) = q;
            let s = quad.shadow;
            let reach = 1.0 + s.blur_radius + s.offset.x.abs().max(s.offset.y.abs());
            let drawn = vec![quad.bounds.expand(reach)];
            add(What::Quad(q), quad.bounds, Rectangle::INFINITE, drawn);
        }
        for item in &layer.primitives {
            let t = item.transformation();
            let drawn = (item.as_slice().iter())
                .flat_map(layer::drawn_primitive)
                .map(|r| r * t)
                .collect();
            let at = t.translation();
            let place = Rectangle::new(Point::new(at.x, at.y), Size::ZERO);
            add(What::Shape(item), place, item.clip_bounds(), drawn);
        }
        for image in &layer.images {
            let (bounds, clip) = match image {
                Image::Raster { bounds, clip_bounds, .. }
                | Image::Vector { bounds, clip_bounds, .. } => (*bounds, *clip_bounds),
            };
            let drawn = vec![image.bounds().expand(1.0)];
            add(What::Image(image), bounds, clip, drawn);
        }
        for item in &layer.text {
            let group = item.transformation();
            for text in item.as_slice() {
                let (place, clip) = match text {
                    Text::Paragraph { position, clip_bounds, transformation, .. }
                    | Text::Editor { position, clip_bounds, transformation, .. } => (
                        Rectangle::new(*position, Size::ZERO) * *transformation,
                        *clip_bounds * *transformation,
                    ),
                    Text::Cached { bounds, clip_bounds, .. } => (*bounds, *clip_bounds),
                    Text::Raw { transformation, .. } => (
                        Rectangle::new(Point::ORIGIN, Size::ZERO) * *transformation,
                        Rectangle::INFINITE,
                    ),
                };
                let clip = (clip * group).intersection(&item.clip_bounds());
                let drawn = layer::drawn_bounds(text).map(|d| d * group);
                if let (Some(clip), Some(drawn)) = (clip, drawn) {
                    add(What::Text(text), place * group, clip, vec![drawn]);
                }
            }
        }
    }
    out
}

/// The same thing in the same place (`a` has been moved by `step`).
fn same(a: &Mark<'_>, b: &Mark<'_>, step: Vector, area: Rectangle) -> bool {
    let near = |x: f32, y: f32| x == y || (x - y).abs() < 0.02;
    let (p, q) = (a.place, b.place);
    let place = near(p.y, q.y) && near(p.x, q.x) && near(p.width, q.width) && near(p.height, q.height);
    match (&a.what, &b.what) {
        (What::Quad((qa, fa)), What::Quad((qb, fb))) => {
            let look = qa.border == qb.border && qa.shadow == qb.shadow && fa == fb;
            // (one plain colour behind all of the area, before and now, wherever it starts)
            let plain = || {
                matches!(fa, Background::Color(_)) && fills(p - step, qa, area) && fills(q, qb, area)
            };
            look && (place || plain())
        }
        _ if !place => false,
        (What::Shape(a), What::Shape(b)) => {
            let scale = a.transformation().scale_factor() == b.transformation().scale_factor();
            scale && a.as_slice() == b.as_slice()
        }
        (What::Image(a), What::Image(b)) => match (a, b) {
            (Image::Raster { image: a, .. }, Image::Raster { image: b, .. }) => {
                layer::same_look(a, b)
            }
            (Image::Vector { svg: a, .. }, Image::Vector { svg: b, .. }) => a == b,
            _ => false,
        },
        (What::Text(a), What::Text(b)) => same_text(a, b),
        _ => false,
    }
}

fn same_text(a: &Text, b: &Text) -> bool {
    match (a, b) {
        (
            Text::Paragraph { paragraph: a, color: ca, transformation: ta, .. },
            Text::Paragraph { paragraph: b, color: cb, transformation: tb, .. },
        ) => a == b && ca == cb && ta.scale_factor() == tb.scale_factor(),
        (
            Text::Editor { editor: a, color: ca, transformation: ta, .. },
            Text::Editor { editor: b, color: cb, transformation: tb, .. },
        ) => a == b && ca == cb && ta.scale_factor() == tb.scale_factor(),
        (
            Text::Cached {
                content: a,
                color: ca,
                size: sa,
                line_height: la,
                font: fa,
                align_x: xa,
                align_y: ya,
                shaping: ha,
                ..
            },
            Text::Cached {
                content: b,
                color: cb,
                size: sb,
                line_height: lb,
                font: fb,
                align_x: xb,
                align_y: yb,
                shaping: hb,
                ..
            },
        ) => {
            a == b && ca == cb && sa == sb && la == lb && fa == fb && xa == xb && ya == yb && ha == hb
        }
        _ => false, // (raw text: drawn again)
    }
}

/// All of `area` lies inside `quad` at `at`, clear of its edge and its round corners.
fn fills(at: Rectangle, quad: &Quad, area: Rectangle) -> bool {
    let edge = quad.border.width;
    let inner = Rectangle {
        x: at.x + edge,
        y: at.y + edge,
        width: at.width - 2.0 * edge,
        height: at.height - 2.0 * edge,
    };
    let (ax1, ay1) = (area.x + area.width, area.y + area.height);
    let (ix1, iy1) = (inner.x + inner.width, inner.y + inner.height);
    if area.x < inner.x || area.y < inner.y || ax1 > ix1 || ay1 > iy1 {
        return false;
    }
    let r = quad.border.radius;
    let r = r.top_left.max(r.top_right).max(r.bottom_left).max(r.bottom_right);
    let r = (r.min(at.width / 2.0).min(at.height / 2.0) - edge).max(0.0);
    // each corner of the area is inside the quarter circle beside it
    [(area.x - inner.x), (ix1 - ax1)].into_iter().all(|x| {
        [(area.y - inner.y), (iy1 - ay1)].into_iter().all(|y| {
            let (dx, dy) = ((r - x).max(0.0), (r - y).max(0.0));
            dx.hypot(dy) <= (r - 1.0).max(0.0) || dx == 0.0 || dy == 0.0
        })
    })
}

/// `r` without `hole`.
fn outside(r: Rectangle, hole: Rectangle) -> Vec<Rectangle> {
    match r.intersection(&hole) {
        None => vec![r],
        Some(both) => layer::apart(r, both),
    }
}
