//! R-19: the soft line round what is recorded, from the pick to the stop (owner, 2026-12-30: "no
//! indicator what I'm recording", then "softer", then the same as the active screen border): the
//! chosen look's glow, strongest at the area's edge and gone within
//! `REACH`, no hard line in it, its corners round, dimmed while paused. It lies just OUTSIDE the area, so none of it is
//! in the recorded pixels; a side with no room there (a maximised window, a whole screen) is drawn
//! inside the screen's edge where our windows stay out of the capture. Four thin windows, one a
//! side: a window as big as the area would keep a picture of all of it. Pure geometry and pixels.
use super::record_bar::Phase;
use crate::shared::platform::monitor::Place;
use crate::shared::platform::shape::Px;

/// The glow is the screen edge's (`circle::screens::edge`), turned outwards: the chosen look's two
/// colours, the first near the area, the second further out (logical px, live translate's depths).
const DEPTH: [f32; 2] = [14.0, 34.0];
const REACH: f32 = DEPTH[1];
/// Stronger than the screen edge's own alphas: a small area on a busy page has to be seen.
const BOOST: f32 = 1.5;
const FALL: f32 = 2.2;
/// The active border's corner radius (logical px).
const CORNER: f32 = 14.0;
const PAUSED: f32 = 0.45;
/// The line X11 shows instead of the glow (logical px).
const LINE: f32 = 2.0;

/// The look's two glow colours: red, green, blue, alpha.
pub type Glow = [[f32; 4]; 2];

/// The four sides (physical px, at their screen's scale) of the box they lie round.
#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    pub sides: Vec<Place>,
    /// Left, top, right, bottom, desktop px: where the glow is strongest.
    edge: [i32; 4],
    /// Such a side is the screen's own edge: its glow goes into the screen, as the active border's.
    inward: [bool; 4],
    pub paused: bool,
}

/// The ring around `area` (physical desktop px) on `screen`; `inside`: a side with no room outside
/// goes into the screen. `None`: no pixel of ring on the screen.
pub fn ring(area: Px, screen: Place, paused: bool, inside: bool) -> Option<Ring> {
    let px = |v: f32| (v * screen.scale).round().max(1.0) as i32;
    let (reach, room) = (px(REACH), px(DEPTH[0]));
    let s = screen.rect();
    let (sx0, sy0) = (s.x as i32, s.y as i32);
    let on = [sx0, sy0, sx0 + s.width as i32, sy0 + s.height as i32];
    let mut edge = [
        area.0,
        area.1,
        area.0 + area.2 as i32,
        area.1 + area.3 as i32,
    ];
    // out of the area is up for the right and the bottom side
    let out = [-1, -1, 1, 1];
    let inward: [bool; 4] = std::array::from_fn(|i| inside && (on[i] - edge[i]) * out[i] < room);
    // the box the four windows leave free
    let mut free = edge;
    for i in (0..4).filter(|i| inward[*i]) {
        edge[i] = on[i];
        free[i] = on[i] - out[i] * reach;
    }
    let [x0, y0, x1, y1] = free;
    if inside && (x1 <= x0 || y1 <= y0) {
        return None;
    }
    let (fx0, fy0) = ((x0 - reach).max(on[0]), (y0 - reach).max(on[1]));
    let (fx1, fy1) = ((x1 + reach).min(on[2]), (y1 + reach).min(on[3]));
    let (top, foot) = (y0.clamp(fy0, fy1.max(fy0)), y1.clamp(fy0, fy1.max(fy0)));
    let sides: Vec<Place> = [
        (fx0, fy0, fx1, y0),
        (fx0, y1, fx1, fy1),
        (fx0, top, x0, foot),
        (x1, top, fx1, foot),
    ]
    .into_iter()
    .filter(|(l, t, r, b)| r > l && b > t)
    .map(|(l, t, r, b)| Place {
        origin: (l, t),
        px: ((r - l) as u32, (b - t) as u32),
        scale: screen.scale,
    })
    .collect();
    (!sides.is_empty()).then_some(Ring {
        sides,
        edge,
        inward,
        paused,
    })
}

impl Ring {
    /// How far (logical px) a desktop pixel's middle is from the ring's strongest part; `None`: in
    /// the area, clear of the glow.
    fn far(&self, x: i32, y: i32, scale: f32) -> Option<f32> {
        let [x0, y0, x1, y1] = self.edge.map(|v| v as f32);
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        // into the area from each side
        let to = [x - x0, y - y0, x1 - x, y1 - y].map(|v| v / scale);
        let out = (to[0].min(to[2]).min(0.0)).hypot(to[1].min(to[3]).min(0.0));
        if out > 0.0 {
            return Some(out);
        }
        let near = |a: usize, b: usize| {
            let side = |i: usize| if self.inward[i] { to[i] } else { f32::MAX };
            side(a).min(side(b))
        };
        let (h, v) = (near(0, 2), near(1, 3));
        // the active border's round corner
        let far = match h < CORNER && v < CORNER {
            true => (CORNER - (CORNER - h).hypot(CORNER - v)).max(0.0),
            false => h.min(v),
        };
        (far < REACH).then_some(far)
    }

    /// The ring at a desktop pixel: RGBA, premultiplied.
    fn at(&self, x: i32, y: i32, scale: f32, glow: Glow) -> [f32; 4] {
        let Some(far) = self.far(x, y, scale) else {
            return [0.0; 4];
        };
        let layer = |i: usize| {
            let [r, g, b, a] = glow[i];
            let fall = (1.0 - far / DEPTH[i]).clamp(0.0, 1.0).powf(FALL);
            let a = (a * BOOST).min(1.0) * fall;
            [r * a, g * a, b * a, a]
        };
        let (near, wide) = (layer(0), layer(1));
        let on = if self.paused { PAUSED } else { 1.0 };
        std::array::from_fn(|i| (near[i] + wide[i] * (1.0 - near[3])) * on)
    }

    /// `side`'s picture in the look's `glow`: RGBA, premultiplied.
    pub fn picture(&self, side: &Place, glow: Glow) -> Vec<u8> {
        let (ox, oy) = side.origin;
        let (w, h) = (side.px.0 as i32, side.px.1 as i32);
        let pixels = (0..h).flat_map(|y| (0..w).map(move |x| (x, y)));
        pixels
            .flat_map(|(x, y)| {
                (self.at(ox + x, oy + y, side.scale, glow)).map(|v| (v * 255.0).round() as u8)
            })
            .collect()
    }

    /// The part of `side` (its own px) that is the line alone: where a window has no alpha of its
    /// own (X11) it is cut to that.
    // ponytail: X11 shows the line without its glow; paint `picture` there once a compositor is
    // known to run.
    pub fn line(&self, side: &Place) -> Vec<Px> {
        let by = (LINE * side.scale).round().max(1.0) as i32;
        // an inward side's line starts at its edge, any other's ends there
        let at = |i: usize, outer: bool| match self.inward[i] == outer {
            true => self.edge[i],
            false if (i < 2) == outer => self.edge[i] - by,
            false => self.edge[i] + by,
        };
        let [l, t, r, b] = std::array::from_fn(|i| at(i, true));
        let [il, it, ir, ib] = std::array::from_fn(|i| at(i, false));
        let (ox, oy) = side.origin;
        let (w, h) = (side.px.0 as i32, side.px.1 as i32);
        [
            (l, t, r, it),
            (l, ib, r, b),
            (l, it, il, ib),
            (ir, it, r, ib),
        ]
        .into_iter()
        .map(|(l, t, r, b)| {
            let (l, t) = ((l - ox).max(0), (t - oy).max(0));
            (l, t, (r - ox).min(w), (b - oy).min(h))
        })
        .filter(|(l, t, r, b)| r > l && b > t)
        .map(|(l, t, r, b)| (l, t, (r - l) as u32, (b - t) as u32))
        .collect()
    }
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

    const GLOW: Glow = [[1.0, 0.0, 0.0, 0.42], [0.0, 0.0, 1.0, 0.26]];
    const SCREEN: Place = Place {
        origin: (0, 0),
        px: (1920, 1080),
        scale: 1.0,
    };

    /// The ring's opacity at a desktop pixel as its windows show it (none there: 0).
    fn seen(r: &Ring, x: i32, y: i32) -> u8 {
        let of = |s: &Place| {
            let (px, py) = (x - s.origin.0, y - s.origin.1);
            let on = px >= 0 && py >= 0 && px < s.px.0 as i32 && py < s.px.1 as i32;
            on.then(|| r.picture(s, GLOW)[((py * s.px.0 as i32 + px) * 4 + 3) as usize])
        };
        let all: Vec<u8> = r.sides.iter().filter_map(of).collect();
        assert!(all.len() < 2, "one window a pixel");
        all.first().copied().unwrap_or(0)
    }

    /// R19-1: a line just outside the area on all four sides, going out softly, round at the
    /// corners; no pixel of the area is covered.
    #[test]
    fn r19_1_four_soft_sides_outside_the_area() {
        for inside in [false, true] {
            let r = ring((100, 100, 300, 200), SCREEN, false, inside).unwrap();
            assert_eq!(r.sides.len(), 4);
            for (x, y) in [(100, 100), (399, 299), (250, 150)] {
                assert_eq!(seen(&r, x, y), 0, "inside the area at {x},{y}");
            }
            for (x, y) in [(99, 200), (400, 200), (250, 99), (250, 300)] {
                assert!(seen(&r, x, y) > 170, "its edge at {x},{y}");
            }
            let out: Vec<u8> = (1..=35).map(|d| seen(&r, 100 - d, 200)).collect();
            assert!(
                out.windows(2).all(|w| w[0] >= w[1]),
                "softer outwards: {out:?}"
            );
            let steps = out.windows(2).map(|w| w[0] - w[1]).max();
            assert!(
                steps < Some(28) && out[34] == 0,
                "no hard line in it: {out:?}"
            );
            assert_eq!(seen(&r, 74, 74), 0, "a round corner");
            let left = r
                .sides
                .iter()
                .find(|s| s.origin.0 < 100 && s.origin.1 == 100);
            let row = r.picture(left.unwrap(), GLOW);
            let (far, near) = (&row[15 * 4..16 * 4], &row[33 * 4..34 * 4]);
            assert!(
                near[0] > near[2] && far[0] == 0 && far[2] > 0,
                "{near:?} {far:?}"
            );
        }
    }

    /// R19-2: at a screen edge a side with no room outside is drawn inside it where our windows
    /// are not filmed, else left out; a whole screen the same.
    #[test]
    fn r19_2_a_side_at_the_screens_edge() {
        let at_corner = (0, 0, 400, 300);
        let out = ring(at_corner, SCREEN, false, false).unwrap();
        assert_eq!(out.sides.len(), 2, "right and bottom only");
        assert_eq!(seen(&out, 1, 150), 0);
        let ins = ring(at_corner, SCREEN, false, true).unwrap();
        for (x, y) in [(0, 150), (200, 0), (400, 150), (200, 300)] {
            assert!(seen(&ins, x, y) > 170, "{x},{y}");
        }
        assert_eq!((seen(&ins, 200, 150), seen(&ins, 399, 150)), (0, 0));
        let whole = (0, 0, 1920, 1080);
        assert_eq!(ring(whole, SCREEN, false, false), None);
        let whole = ring(whole, SCREEN, false, true).unwrap();
        for (x, y) in [(0, 500), (1919, 500), (900, 0), (900, 1079)] {
            assert!(seen(&whole, x, y) > 170, "{x},{y}");
        }
        assert_eq!(seen(&whole, 900, 500), 0);
        // from the screen's edge inwards, as the active border
        let into: Vec<u8> = (0..35).map(|x| seen(&whole, x, 500)).collect();
        assert!(into.windows(2).all(|w| w[0] >= w[1]), "{into:?}");
        assert!(seen(&whole, 6, 6) > seen(&whole, 6, 500), "round corners");
        assert_eq!(whole.line(&whole.sides[2]), [(0, 0, 2, 1012)]);
    }

    /// R19-3: paused is the same ring, dimmed.
    #[test]
    fn r19_3_paused_is_dimmed() {
        let on = ring((100, 100, 300, 200), SCREEN, false, true).unwrap();
        let paused = ring((100, 100, 300, 200), SCREEN, true, true).unwrap();
        assert_eq!(on.sides, paused.sides);
        let (a, b) = (seen(&on, 99, 200), seen(&paused, 99, 200));
        assert!(b > 60 && u16::from(b) * 2 < u16::from(a) + 10, "{a} {b}");
    }

    /// R19-4: as wide in physical px at 200 %; X11's cut is the line alone, on every side.
    #[test]
    fn r19_4_the_width_follows_the_scale() {
        let hi = Place {
            scale: 2.0,
            ..SCREEN
        };
        let r = ring((100, 100, 300, 200), hi, false, true).unwrap();
        assert_eq!(r.sides[0].px, (436, 68));
        let lines: Vec<_> = r.sides.iter().map(|s| r.line(s)).collect();
        assert_eq!(lines[0], [(64, 64, 308, 4)]);
        assert_eq!(lines[1], [(64, 0, 308, 4)]);
        assert_eq!((lines[2][0].2, lines[3][0].2), (4, 4));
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
