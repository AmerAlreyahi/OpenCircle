//! R-19: the ring drawn just OUTSIDE a recorded area while it records (inner edge = the area's
//! outer edge, so none of it is in the recorded pixels), dashed while paused. Pure geometry: the
//! window is the area grown by the ring's width and clipped to its screen; the ring is that
//! window less the area (`shape::holed`), cut into dashes when paused.
use super::record_bar::Phase;
use crate::features::snip::record::placement::Target;
use crate::shared::platform::monitor::Place;
use crate::shared::platform::shape::{Px, holed};

const WIDTH: f32 = 2.0;
const DASH: u32 = 8;
const GAP: u32 = 6;

/// The ring's window (physical px, at its screen's scale) and the pieces of it that show
/// (window px).
#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    pub at: Place,
    pub pieces: Vec<Px>,
    pub paused: bool,
}

/// The ring around `area` (physical desktop px) on `screen`, none when the area has no
/// pixel of ring on it.
pub fn ring(area: Px, screen: Place, paused: bool) -> Option<Ring> {
    let w = (WIDTH * screen.scale).round().max(WIDTH) as i32;
    let s = screen.rect();
    let (sx0, sy0) = (s.x as i32, s.y as i32);
    let (sx1, sy1) = (sx0 + s.width as i32, sy0 + s.height as i32);
    let (x0, y0) = ((area.0 - w).max(sx0), (area.1 - w).max(sy0));
    let (x1, y1) = (
        (area.0 + area.2 as i32 + w).min(sx1),
        (area.1 + area.3 as i32 + w).min(sy1),
    );
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (ww, wh) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let pieces = holed(ww, wh, (area.0 - x0, area.1 - y0, area.2, area.3), &[]);
    if pieces.is_empty() {
        return None;
    }
    Some(Ring {
        at: Place {
            origin: (x0, y0),
            px: (ww, wh),
            scale: screen.scale,
        },
        pieces: if paused { dashed(&pieces) } else { pieces },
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

/// The ring a recording shows now: only an AREA that is recording or paused, only where a
/// window can be cut (`can_cut`: Windows, X11; no ring on Wayland).
pub fn shown(
    target: Target,
    region: Option<Px>,
    screen: Place,
    phase: Option<Phase>,
    can_cut: bool,
) -> Option<Ring> {
    let paused = match phase? {
        Phase::Recording => false,
        Phase::Paused => true,
        _ => return None,
    };
    if !can_cut || target != Target::Area {
        return None;
    }
    // what is written: the even-rounded size (`record_begin`), so the ring hugs the real picture
    let (x, y, w, h) = region?;
    ring((x, y, w & !1, h & !1), screen, paused)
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
        r.pieces.iter().any(|&(px, py, w, h)| {
            (ox + px..ox + px + w as i32).contains(&x) && (oy + py..oy + py + h as i32).contains(&y)
        })
    }

    /// R19-1: an area has a ring of 4 sides just outside it; no pixel of the area is covered.
    #[test]
    fn r19_1_four_sides_outside_the_area() {
        let r = ring((100, 100, 300, 200), SCREEN, false).unwrap();
        assert_eq!(r.at.origin, (98, 98));
        assert_eq!(r.at.px, (304, 204));
        assert_eq!(r.pieces.len(), 4);
        let area = 300 * 200;
        let ring_px: u32 = r.pieces.iter().map(|p| p.2 * p.3).sum();
        assert_eq!(ring_px, 304 * 204 - area, "2 px all round");
        for (x, y) in [(100, 100), (399, 299), (250, 150)] {
            assert!(!covered(&r, x, y), "inside the area at {x},{y}");
        }
        for (x, y) in [(98, 98), (99, 200), (400, 200), (250, 300), (401, 301)] {
            assert!(covered(&r, x, y), "ring at {x},{y}");
        }
    }

    /// R19-2: at a screen edge the part off-screen is not drawn.
    #[test]
    fn r19_2_clipped_at_the_screen_edge() {
        let r = ring((0, 0, 400, 300), SCREEN, false).unwrap();
        assert_eq!(r.at.origin, (0, 0));
        assert_eq!(r.at.px, (402, 302));
        assert_eq!(r.pieces.len(), 2, "right and bottom only");
        let far = ring((1520, 780, 400, 300), SCREEN, false).unwrap();
        assert_eq!(far.at.origin, (1518, 778));
        assert_eq!(far.at.px, (402, 302), "ends at the screen's own edge");
        assert_eq!(far.pieces.len(), 2, "left and top only");
    }

    /// R19-3: paused is the same ring as dashes (gaps in it, same outer frame).
    #[test]
    fn r19_3_paused_is_dashed() {
        let solid = ring((100, 100, 300, 200), SCREEN, false).unwrap();
        let dashes = ring((100, 100, 300, 200), SCREEN, true).unwrap();
        assert!(dashes.paused && !solid.paused);
        assert_eq!(dashes.at, solid.at);
        assert!(dashes.pieces.len() > solid.pieces.len());
        let px = |r: &Ring| r.pieces.iter().map(|p| p.2 * p.3).sum::<u32>();
        assert!(px(&dashes) < px(&solid));
        assert!(!covered(&dashes, 250, 150), "never inside the area");
        assert!(covered(&dashes, 98, 98), "the corner starts a dash");
    }

    /// R19-4: the ring is 2 px at 100 % and as wide in physical px at 200 %.
    #[test]
    fn r19_4_the_width_follows_the_scale() {
        let hi = Place {
            scale: 2.0,
            ..SCREEN
        };
        assert_eq!(
            ring((100, 100, 300, 200), hi, false).unwrap().at.px,
            (308, 208)
        );
    }

    /// R19-10: an odd-sized region is recorded even-rounded: the ring's inner edge is that rect.
    #[test]
    fn r19_10_the_ring_hugs_the_recorded_even_rect() {
        let odd = shown(
            Target::Area,
            Some((101, 100, 301, 201)),
            SCREEN,
            Some(Phase::Recording),
            true,
        );
        let even = ring((101, 100, 300, 200), SCREEN, false);
        assert_eq!(odd, even);
    }

    /// R19-5: whole screen, a window, audio, a countdown and a stop have no ring; Windows/X11
    /// only (`can_cut`); recording and paused have one.
    #[test]
    fn r19_5_only_an_area_that_records_has_a_ring() {
        let area = Some((100, 100, 300, 200));
        let at = |t, p, can| shown(t, area, SCREEN, p, can);
        assert!(at(Target::Area, Some(Phase::Recording), true).is_some());
        assert!(at(Target::Area, Some(Phase::Paused), true).is_some_and(|r| r.paused));
        assert!(at(Target::WholeScreen, Some(Phase::Recording), true).is_none());
        assert!(at(Target::Window, Some(Phase::Recording), true).is_none());
        assert!(
            at(Target::Area, Some(Phase::Recording), false).is_none(),
            "Wayland"
        );
        for p in [None, Some(Phase::Ready), Some(Phase::Saving)] {
            assert!(at(Target::Area, p, true).is_none(), "{p:?}");
        }
    }
}
