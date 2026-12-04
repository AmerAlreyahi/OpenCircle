//! Where a widget goes on a screen: a `Spot` turned into a physical `Place` (what
//! `place_window` takes), RTL-aware, on the work area of the screen it opens on. THE
//! rules for a default corner, for beside an area (`dock::beside`) and for keeping a rectangle
//! inside an area (`inside`).
use iced::{Point, Rectangle, Size};

use super::{dock, screen};
use crate::shared::platform::monitor::Place;

/// Between a bar or chip and the selection, and the minimum distance to screen edges (logical px).
pub const GAP: f32 = 16.0;

/// A corner of the work area a widget sits in, at a margin from its edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    /// Bottom right, bottom left in a right-to-left language (the result widget, the live controller).
    BottomEnd,
    /// Bottom right in any language (the tray's side: the update pill).
    BottomRight,
    /// Top centre, `y` down.
    TopCentre,
}

/// Where a widget opens, on a screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    /// `Corner` at (`x`, `y`) logical px from the work area's edges.
    Corner(Corner, f32, f32),
    /// Next to an area of the desktop (physical px), outside its pixels (`dock::beside`).
    BesideArea(Rectangle),
    /// Where the desktop says (physical px).
    At((i32, i32)),
    /// Centred in the work area.
    Centre,
}

impl Spot {
    /// The window of `size` (logical px) for this spot on `work` (the work area of its screen;
    /// `screen::work_area`), in physical px at the scale of that screen: `place_window` takes it
    /// as it is, so a mixed-DPI desktop puts it where it says, not at the opening monitor's scale.
    pub fn place(self, work: Place, size: Size, rtl: bool) -> Place {
        self.place_clear(work, size, rtl, &[])
    }

    /// `place`, a spot beside an area also keeping off `keep_off` (physical px: the Steps strip)
    /// while another spot is free.
    pub fn place_clear(self, work: Place, size: Size, rtl: bool, keep_off: &[Rectangle]) -> Place {
        let s = work.scale;
        let px = |v: f32| (v * s).round() as i32;
        let (w, h) = (px(size.width), px(size.height));
        let (x0, y0) = work.origin;
        let (x1, y1) = (x0 + work.px.0 as i32, y0 + work.px.1 as i32);
        let origin = match self {
            Spot::Corner(corner, mx, my) => {
                let (mx, my) = (px(mx), px(my));
                let right = (x1 - w - mx).max(x0);
                let y = match corner {
                    Corner::TopCentre => y0 + my,
                    _ => (y1 - h - my).max(y0),
                };
                let x = match (corner, rtl) {
                    (Corner::TopCentre, _) => x0 + ((work.px.0 as i32 - w) / 2).max(0),
                    (Corner::BottomEnd, true) => x0 + mx,
                    _ => right,
                };
                (x, y)
            }
            Spot::BesideArea(area) => {
                // the rule is logical (GAP): the area and the screen read at this screen's scale
                let k = |v: f32| v / s;
                let logical = |r: Rectangle| {
                    Rectangle::new(
                        Point::new(k(r.x), k(r.y)),
                        Size::new(k(r.width), k(r.height)),
                    )
                };
                let screen = logical(Rectangle::new(
                    Point::new(x0 as f32, y0 as f32),
                    Size::new(work.px.0 as f32, work.px.1 as f32),
                ));
                let off: Vec<Rectangle> = keep_off.iter().map(|r| logical(*r)).collect();
                let at = dock::beside(logical(area), size, &[screen], None, &off);
                (px(at.x), px(at.y))
            }
            Spot::At(at) => at,
            Spot::Centre => (
                x0 + ((work.px.0 as i32 - w) / 2).max(0),
                y0 + ((work.px.1 as i32 - h) / 2).max(0),
            ),
        };
        Place {
            origin,
            px: (w as u32, h as u32),
            scale: s,
        }
    }

    /// `place` on the screen `from` (else the pointer's) opens on: its work area, all four
    /// edges. `None` where the desktop places windows (see `screen::active`).
    pub fn place_active(self, from: Option<Place>, size: Size, rtl: bool) -> Option<Place> {
        let on = screen::active(from)?;
        Some(self.place(screen::work_area(on), size, rtl))
    }
}

/// `at` (a window's top-left) moved the least that puts a window of `size` inside `area`.
pub fn inside(at: Point, size: Size, area: Rectangle) -> Point {
    let fit = |v: f32, lo: f32, whole: f32, side: f32| v.min(lo + whole - side).max(lo);
    Point::new(
        fit(at.x, area.x, area.width, size.width),
        fit(at.y, area.y, area.height, size.height),
    )
}

/// `at` (a window's physical rectangle) moved the least that puts it clear of every `blocked`
/// rectangle (a widget it must not cover), inside `work`, a `GAP` (scaled) from the blocker. Where
/// no spot clears them all, the last blockers are given up one by one (`blocked` is in order of
/// importance: the Steps strip before a toast, W-G2); where none exists, or nothing is in the
/// way, `at` itself (W-G).
pub fn clear_of(at: Rectangle, work: Rectangle, scale: f32, blocked: &[Rectangle]) -> Rectangle {
    (1..=blocked.len())
        .rev()
        .find_map(|n| {
            let (kept, to) = (&blocked[..n], clear_of_all(at, work, scale, &blocked[..n]));
            kept.iter().all(|b| !b.intersects(&to)).then_some(to)
        })
        .unwrap_or(at)
}

fn clear_of_all(at: Rectangle, work: Rectangle, scale: f32, blocked: &[Rectangle]) -> Rectangle {
    let gap = GAP * scale;
    let free = |r: &Rectangle| blocked.iter().all(|b| !b.intersects(r));
    if free(&at) {
        return at;
    }
    let mut tries = Vec::new();
    for b in blocked.iter().filter(|b| b.intersects(&at)) {
        let (cx, cy) = (at.x, at.y);
        for (x, y) in [
            (b.x - gap - at.width, cy),
            (b.x + b.width + gap, cy),
            (cx, b.y - gap - at.height),
            (cx, b.y + b.height + gap),
        ] {
            let p = inside(Point::new(x, y), Size::new(at.width, at.height), work);
            tries.push(Rectangle::new(p, at.size()));
        }
    }
    let from = Point::new(at.x, at.y);
    (tries.into_iter().filter(free))
        .min_by(|a, b| {
            Point::new(a.x, a.y)
                .distance(from)
                .total_cmp(&Point::new(b.x, b.y).distance(from))
        })
        .unwrap_or(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(x: i32, y: i32, w: u32, h: u32, scale: f32) -> Place {
        Place {
            origin: (x, y),
            px: (w, h),
            scale,
        }
    }

    /// The two screens of a mixed-DPI desktop.
    fn screens() -> [Place; 2] {
        [
            place(0, 0, 1920, 1080, 1.0),
            place(1920, 0, 2880, 1620, 1.5),
        ]
    }

    const SIZE: Size = Size::new(200.0, 100.0);

    #[test]
    fn a_corner_is_physical_on_each_screen_at_its_own_scale() {
        let [a, b] = screens();
        let c = Spot::Corner(Corner::BottomEnd, 16.0, 16.0);
        let on_a = c.place(a, SIZE, false);
        assert_eq!(
            (on_a.origin, on_a.px),
            ((1920 - 200 - 16, 1080 - 100 - 16), (200, 100))
        );
        // 1.5: the margin, the size and the origin are all physical px
        let on_b = c.place(b, SIZE, false);
        assert_eq!(
            (on_b.origin, on_b.px, on_b.scale),
            ((4800 - 300 - 24, 1620 - 150 - 24), (300, 150), 1.5)
        );
    }

    #[test]
    fn the_end_corner_mirrors_in_rtl_and_the_right_one_does_not() {
        let [a, b] = screens();
        for w in [a, b] {
            let s = w.scale;
            let end = Spot::Corner(Corner::BottomEnd, 16.0, 16.0).place(w, SIZE, true);
            assert_eq!(
                end.origin.0,
                w.origin.0 + (16.0 * s).round() as i32,
                "bottom left"
            );
            let right = Spot::Corner(Corner::BottomRight, 16.0, 12.0).place(w, SIZE, true);
            assert_eq!(
                right.origin.0,
                w.origin.0 + w.px.0 as i32 - right.px.0 as i32 - (16.0 * s).round() as i32
            );
            assert_eq!(
                right.origin.1,
                w.origin.1 + w.px.1 as i32 - right.px.1 as i32 - (12.0 * s).round() as i32
            );
        }
    }

    #[test]
    fn top_centre_and_centre() {
        let [a, b] = screens();
        let top = Spot::Corner(Corner::TopCentre, 0.0, 84.0).place(b, SIZE, false);
        assert_eq!(top.origin, (1920 + (2880 - 300) / 2, 126));
        let mid = Spot::Centre.place(a, SIZE, false);
        assert_eq!(mid.origin, ((1920 - 200) / 2, (1080 - 100) / 2));
        let mid = Spot::Centre.place(b, SIZE, false);
        assert_eq!(
            (mid.origin, mid.px),
            ((1920 + (2880 - 300) / 2, (1620 - 150) / 2), (300, 150))
        );
        // wider than the work area: top centre never goes left of it
        let narrow = place(100, 50, 100, 60, 1.0);
        assert_eq!(
            Spot::Corner(Corner::TopCentre, 0.0, 5.0)
                .place(narrow, SIZE, false)
                .origin,
            (100, 55)
        );
        // bigger than the work area: its top-left corner, never off it
        let small = place(100, 50, 100, 60, 1.0);
        assert_eq!(Spot::Centre.place(small, SIZE, false).origin, (100, 50));
    }

    #[test]
    fn at_keeps_the_physical_point_and_takes_the_scale_for_the_size() {
        let [_, b] = screens();
        let p = Spot::At((2500, 40)).place(b, SIZE, false);
        assert_eq!((p.origin, p.px, p.scale), ((2500, 40), (300, 150), 1.5));
    }

    /// The area is physical: on screen 2 (1.5) the toolbar goes under it by `GAP` logical px,
    /// and a whole screen leaves it inside the top edge.
    #[test]
    fn beside_an_area_on_each_screen() {
        let [a, b] = screens();
        let area = |x: f32, y: f32| Rectangle::new(Point::new(x, y), Size::new(600.0, 300.0));
        let on_a = Spot::BesideArea(area(300.0, 200.0)).place(a, SIZE, false);
        assert_eq!(on_a.origin, (300 + 300 - 100, 200 + 300 + 16));
        let on_b = Spot::BesideArea(area(2400.0, 300.0)).place(b, SIZE, false);
        // area logical 1600/1.5 .. : under it, GAP logical = 24 physical
        assert_eq!(on_b.origin.1, 300 + 300 + 24);
        assert_eq!(on_b.px, (300, 150));
        assert!(on_b.origin.0 >= 1920 + 24 && on_b.origin.0 + 300 <= 4800 - 24);
        // the whole screen: no room under or above: inside its top edge
        let whole = Rectangle::new(Point::new(1920.0, 0.0), Size::new(2880.0, 1620.0));
        let p = Spot::BesideArea(whole).place(b, SIZE, false);
        assert_eq!(p.origin.1, 24);
    }

    #[test]
    fn inside_moves_the_least() {
        let area = Rectangle::new(Point::new(100.0, 50.0), Size::new(400.0, 300.0));
        let s = Size::new(100.0, 100.0);
        assert_eq!(
            inside(Point::new(0.0, 0.0), s, area),
            Point::new(100.0, 50.0)
        );
        assert_eq!(
            inside(Point::new(450.0, 340.0), s, area),
            Point::new(400.0, 250.0)
        );
        assert_eq!(
            inside(Point::new(200.0, 100.0), s, area),
            Point::new(200.0, 100.0)
        );
    }

    /// W-G: a window over a blocker moves the least that clears it, inside the work area; nothing
    /// in the way, or nowhere to go: it stays.
    #[test]
    fn w_g_clear_of_moves_the_least_and_stays_inside() {
        let work = Rectangle::new(Point::ORIGIN, Size::new(956.0, 835.0));
        let strip = Rectangle::new(Point::new(798.0, 268.0), Size::new(146.0, 260.0));
        // the XL result widget (494 x 384) at the bottom-end corner, over the strip's lower half
        let widget = Rectangle::new(Point::new(446.0, 435.0), Size::new(494.0, 384.0));
        assert!(widget.intersects(&strip), "set up");
        let to = clear_of(widget, work, 1.0, &[strip]);
        assert!(!to.intersects(&strip), "{to:?}");
        assert!(work.contains(Point::new(to.x, to.y)) && to.x + to.width <= 956.0);
        assert!(to.y + to.height <= 835.0 && to.y >= 0.0);
        // not in the way: unchanged
        let far = Rectangle::new(Point::new(10.0, 10.0), Size::new(100.0, 50.0));
        assert_eq!(clear_of(far, work, 1.0, &[strip]), far);
        // nowhere to go: unchanged
        let all = Rectangle::new(Point::ORIGIN, Size::new(956.0, 835.0));
        assert_eq!(clear_of(widget, work, 1.0, &[all]), widget);
    }

    /// W-G2 (Windows VM, XL on 956 x 835): the "Saved" toast sits where the widget would go left
    /// of the strip, so no spot clears both: the strip, the more important, is still cleared.
    #[test]
    fn w_g2_the_strip_is_cleared_although_a_toast_is_in_the_way() {
        let work = Rectangle::new(Point::ORIGIN, Size::new(956.0, 795.0));
        let strip = Rectangle::new(Point::new(798.0, 288.0), Size::new(146.0, 260.0));
        let toast = Rectangle::new(Point::new(351.0, 374.0), Size::new(253.0, 47.0));
        let widget = Rectangle::new(Point::new(446.0, 395.0), Size::new(494.0, 384.0));
        let to = clear_of(widget, work, 1.0, &[strip, toast]);
        assert!(!to.intersects(&strip), "{to:?}");
        assert!(
            to.x >= 0.0 && to.y >= 0.0 && to.x + to.width <= 956.0 && to.y + to.height <= 795.0
        );
    }
}
