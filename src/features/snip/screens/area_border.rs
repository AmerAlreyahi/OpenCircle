//! R-19: the ring round what is recorded, from the pick to the stop (owner, 2026-12-30: "no
//! indicator what I'm recording"), dashed while paused. It lies just OUTSIDE the area, so none of
//! it is in the recorded pixels; a side with no room there (a maximised window, a whole screen) is
//! drawn inside the screen's edge where our windows stay out of the capture. Pure geometry: the
//! window is the area grown by the ring's width, cut to the ring.
use super::record_bar::Phase;
use crate::shared::platform::monitor::Place;
use crate::shared::platform::shape::{Px, holed};

/// The accent's line, and the thin one of the other tone round it: seen on any picture.
const WIDTH: f32 = 3.0;
const EDGE: f32 = 1.0;
const DASH: u32 = 8;
const GAP: u32 = 6;

/// The ring's window (physical px, at its screen's scale) and the pieces of it that show
/// (window px): the accent's, and the thin line's round them.
#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    pub at: Place,
    pub pieces: Vec<Px>,
    pub edge: Vec<Px>,
    pub paused: bool,
}

/// The ring around `area` (physical desktop px) on `screen`; `inside`: a side past the screen's
/// edge goes inside it. `None`: no pixel of ring on the screen.
pub fn ring(area: Px, screen: Place, paused: bool, inside: bool) -> Option<Ring> {
    let px = |v: f32| (v * screen.scale).round().max(v) as i32;
    let (line, edge) = (px(WIDTH), px(EDGE));
    let all = line + edge;
    let s = screen.rect();
    let (sx0, sy0) = (s.x as i32, s.y as i32);
    let (sx1, sy1) = (sx0 + s.width as i32, sy0 + s.height as i32);
    // the area's sides, moved in where the ring has no room outside
    let (mut x0, mut y0) = (area.0, area.1);
    let (mut x1, mut y1) = (area.0 + area.2 as i32, area.1 + area.3 as i32);
    if inside {
        (x0, y0) = (x0.max(sx0 + all), y0.max(sy0 + all));
        (x1, y1) = (x1.min(sx1 - all), y1.min(sy1 - all));
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
    }
    // the box `by` px round them, on the screen
    let round = |by: i32| {
        let (l, t) = ((x0 - by).max(sx0), (y0 - by).max(sy0));
        let (r, b) = ((x1 + by).min(sx1), (y1 + by).min(sy1));
        (l, t, (r - l).max(0) as u32, (b - t).max(0) as u32)
    };
    let (outer, inner) = (round(all), round(line));
    if outer.2 == 0 || outer.3 == 0 {
        return None;
    }
    let local = |r: Px| (r.0 - outer.0, r.1 - outer.1, r.2, r.3);
    let thin = holed(outer.2, outer.3, local(inner), &[]);
    let hole = (
        x0 - inner.0,
        y0 - inner.1,
        (x1 - x0) as u32,
        (y1 - y0) as u32,
    );
    let pieces: Vec<Px> = (holed(inner.2, inner.3, hole, &[]).into_iter())
        .map(|(x, y, w, h)| (x + inner.0 - outer.0, y + inner.1 - outer.1, w, h))
        .collect();
    if pieces.is_empty() {
        return None;
    }
    Some(Ring {
        at: Place {
            origin: (outer.0, outer.1),
            px: (outer.2, outer.3),
            scale: screen.scale,
        },
        pieces: if paused { dashed(&pieces) } else { pieces },
        edge: if paused { Vec::new() } else { thin },
        paused,
    })
}

/// Each band cut into dashes along its long side.
fn dashed(bands: &[Px]) -> Vec<Px> {
    let mut out = Vec::new();
    for &(x, y, w, h) in bands {
        let (len, across) = if w >= h { (w, h) } else { (h, w) };
        let mut at = 0;
        while at < len {
            let n = DASH.min(len - at);
            out.push(match w >= h {
                true => (x + at as i32, y, n, across),
                false => (x, y + at as i32, across, n),
            });
            at += DASH + GAP;
        }
    }
    out
}

/// The ring a recording shows now: from the pick on (Ready, 3-2-1) until it stops, only where a
/// window can be cut (`can_cut`: Windows, X11; no ring on Wayland). `keeps_out`: our windows are
/// not in the capture.
pub fn shown(
    region: Option<Px>,
    screen: Place,
    phase: Option<Phase>,
    can_cut: bool,
    keeps_out: bool,
) -> Option<Ring> {
    let phase = phase?;
    if !can_cut || !matches!(phase, Phase::Ready | Phase::Recording | Phase::Paused) {
        return None;
    }
    // what is written: the even-rounded size (`record_begin`), so the ring hugs the real picture
    let (x, y, w, h) = region?;
    let inside = keeps_out || phase != Phase::Recording;
    let area = (x, y, w & !1, h & !1);
    ring(area, screen, phase == Phase::Paused, inside)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Place = Place {
        origin: (0, 0),
        px: (1920, 1080),
        scale: 1.0,
    };

    fn covered(r: &Ring, x: i32, y: i32) -> bool {
        let (ox, oy) = r.at.origin;
        (r.pieces.iter().chain(&r.edge)).any(|&(px, py, w, h)| {
            (ox + px..ox + px + w as i32).contains(&x) && (oy + py..oy + py + h as i32).contains(&y)
        })
    }

    /// R19-1: an area has a ring of 4 sides just outside it, 3 px and a thin line; no pixel of
    /// the area is covered.
    #[test]
    fn r19_1_four_sides_outside_the_area() {
        for inside in [false, true] {
            let r = ring((100, 100, 300, 200), SCREEN, false, inside).unwrap();
            assert_eq!((r.at.origin, r.at.px), ((96, 96), (308, 208)));
            let px = |p: &[Px]| p.iter().map(|p| p.2 * p.3).sum::<u32>();
            assert_eq!(px(&r.pieces), 306 * 206 - 300 * 200, "3 px all round");
            assert_eq!(px(&r.edge), 308 * 208 - 306 * 206, "and 1 px round it");
            for (x, y) in [(100, 100), (399, 299), (250, 150)] {
                assert!(!covered(&r, x, y), "inside the area at {x},{y}");
            }
            for (x, y) in [(96, 96), (99, 200), (400, 200), (250, 300), (403, 303)] {
                assert!(covered(&r, x, y), "ring at {x},{y}");
            }
        }
    }

    /// R19-2: at a screen edge a side with no room outside is drawn inside it where our windows
    /// are not filmed, else left out; a whole screen the same.
    #[test]
    fn r19_2_a_side_at_the_screens_edge() {
        let at_corner = (0, 0, 400, 300);
        let out = ring(at_corner, SCREEN, false, false).unwrap();
        assert_eq!((out.at.origin, out.at.px), ((0, 0), (404, 304)));
        assert_eq!(out.pieces.len(), 2, "right and bottom only");
        assert!(!covered(&out, 1, 150));
        let ins = ring(at_corner, SCREEN, false, true).unwrap();
        assert_eq!(ins.at, out.at);
        for (x, y) in [(1, 150), (200, 1), (401, 150), (200, 301)] {
            assert!(covered(&ins, x, y), "{x},{y}");
        }
        assert!(!covered(&ins, 200, 150) && !covered(&ins, 399, 150));
        let whole = (0, 0, 1920, 1080);
        assert_eq!(ring(whole, SCREEN, false, false), None);
        let whole = ring(whole, SCREEN, false, true).unwrap();
        assert_eq!((whole.at.origin, whole.at.px), ((0, 0), (1920, 1080)));
        for (x, y) in [(0, 500), (1919, 500), (900, 0), (900, 1079)] {
            assert!(covered(&whole, x, y), "{x},{y}");
        }
        assert!(!covered(&whole, 4, 4) && !covered(&whole, 1915, 1075));
    }

    /// R19-3: paused is the same ring as dashes (gaps in it, same outer frame).
    #[test]
    fn r19_3_paused_is_dashed() {
        let solid = ring((100, 100, 300, 200), SCREEN, false, true).unwrap();
        let dashes = ring((100, 100, 300, 200), SCREEN, true, true).unwrap();
        assert!(dashes.paused && !solid.paused);
        assert_eq!(dashes.at, solid.at);
        assert!(dashes.pieces.len() > solid.pieces.len());
        let px = |r: &Ring| r.pieces.iter().map(|p| p.2 * p.3).sum::<u32>();
        assert!(px(&dashes) < px(&solid));
        assert!(!covered(&dashes, 250, 150), "never inside the area");
        assert!(covered(&dashes, 97, 97), "the corner starts a dash");
    }

    /// R19-4: the ring is as wide in physical px at 200 %.
    #[test]
    fn r19_4_the_width_follows_the_scale() {
        let hi = Place {
            scale: 2.0,
            ..SCREEN
        };
        let r = ring((100, 100, 300, 200), hi, false, true).unwrap();
        assert_eq!(r.at.px, (316, 216));
    }

    /// R19-10: an odd-sized region is recorded even-rounded: the ring's inner edge is that rect.
    #[test]
    fn r19_10_the_ring_hugs_the_recorded_even_rect() {
        let region = Some((101, 100, 301, 201));
        let odd = shown(region, SCREEN, Some(Phase::Recording), true, true);
        assert_eq!(odd, ring((101, 100, 300, 200), SCREEN, false, true));
    }

    /// R19-5: from the pick (Ready) to the stop, a whole screen too; not once it is saved, not
    /// where no window can be cut (Wayland), and never where it would be filmed.
    #[test]
    fn r19_5_what_is_recorded_is_marked_from_the_pick_to_the_stop() {
        let area = Some((100, 100, 300, 200));
        let at = |region, p, cut, out| shown(region, SCREEN, p, cut, out);
        for p in [Phase::Ready, Phase::Recording, Phase::Paused] {
            let r = at(area, Some(p), true, false).unwrap();
            assert_eq!(r.paused, p == Phase::Paused);
            assert!(at(area, Some(p), false, true).is_none(), "Wayland");
            assert!(at(None, Some(p), true, true).is_none(), "sound only");
        }
        for p in [None, Some(Phase::Saving)] {
            assert!(at(area, p, true, true).is_none(), "{p:?}");
        }
        let whole = Some((0, 0, 1920, 1080));
        assert!(at(whole, Some(Phase::Recording), true, true).is_some());
        assert!(
            at(whole, Some(Phase::Recording), true, false).is_none(),
            "filmed"
        );
        assert!(
            at(whole, Some(Phase::Ready), true, false).is_some(),
            "not yet"
        );
    }
}
