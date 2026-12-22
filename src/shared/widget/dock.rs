//! Where a widget docks: THE rules for the nearest side (the strip and the chat), the nearest
//! of a few anchors (the overlay's bar), and beside an area (Snip's toolbar, the recording
//! bar). Pure functions over rectangles; no other module does this arithmetic (arch test).
use iced::{Point, Rectangle, Size};

use super::screen;
use super::spot::GAP;
use crate::shared::config::BarAnchor;

/// How a widget docks (what its kind in `host::WIDGETS` asks for).
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dock {
    None,
    /// To the left or right edge, whichever its middle is nearer (`nearest_side`).
    Sides,
    /// To the nearest of these spots (`nearest_anchor`): the overlay's bar.
    Anchors(&'static [BarAnchor]),
    /// Next to the picked area (`beside`).
    BesideArea,
}

/// Whether a widget `r` let go on a screen `width` wide docks to the left edge: its middle is
/// in the left half.
pub fn nearest_side(r: Rectangle, width: f32) -> bool {
    r.center_x() < width / 2.0
}

/// The anchor whose spot is nearest to `at` (none: no anchors). The first of equals wins.
pub fn nearest_anchor<A: Copy>(anchors: &[A], at: Point, spot: impl Fn(A) -> Point) -> Option<A> {
    let off = |a: &A| spot(*a).distance(at);
    anchors
        .iter()
        .copied()
        .min_by(|a, b| off(a).total_cmp(&off(b)))
}

/// Where a widget of `size` goes: `chosen`, unless it would cover something `blocked`: then the
/// free anchor nearest to it; none free, `chosen`.
pub fn free_anchor<A: Copy>(
    chosen: A,
    anchors: &[A],
    blocked: &[Rectangle],
    size: Size,
    spot: impl Fn(A) -> Point,
) -> A {
    let clear = |a: A| {
        blocked
            .iter()
            .all(|b| !b.intersects(&Rectangle::new(spot(a), size)))
    };
    let home = spot(chosen);
    let mut all = anchors.to_vec();
    all.sort_by(|a, b| spot(*a).distance(home).total_cmp(&spot(*b).distance(home)));
    all.into_iter().find(|a| clear(*a)).unwrap_or(chosen)
}

/// Where a menu of `size` opens from a floating `button`: on the side of `work`'s middle,
/// `gap` away, centred on the button, then moved only as far as keeps `gap` from every edge
/// of `work`.
// ponytail: a menu taller than `work` overruns its bottom; scroll it if one ever does.
pub fn beside_button(button: Rectangle, size: Size, work: Rectangle, gap: f32) -> Point {
    let from_left = Rectangle {
        x: button.x - work.x,
        ..button
    };
    let x = match nearest_side(from_left, work.width) {
        true => button.x + button.width + gap,
        false => button.x - gap - size.width,
    };
    let y = (button.center_y() - size.height / 2.0)
        .min(work.y + work.height - gap - size.height)
        .max(work.y + gap);
    Point::new(x.round(), y.round())
}

/// Where a widget of size `bar` goes next to `area` (logical px): centred under it, else
/// above it, else inside its top edge, else inside its bottom edge; on the screen of `screens`
/// (work areas) that holds the larger part of the area; never off that screen, and never over
/// `avoid` (the handle being dragged) nor `keep_off` (the translate pill, which never moves; the
/// Steps strip) while another spot is free; none clear, the first that fits (today's spot).
/// Snip's toolbar and the recording bar.
pub fn beside(
    area: Rectangle,
    bar: Size,
    screens: &[Rectangle],
    avoid: Option<Point>,
    keep_off: &[Rectangle],
) -> Point {
    let screen = (screen::holding(screens, area)
        .and_then(|i| screens.get(i))
        .copied())
    .unwrap_or(area);
    let part = area.intersection(&screen).unwrap_or(area);
    let (top, bottom) = (screen.y + GAP, screen.y + screen.height - GAP - bar.height);
    let x = (part.center_x() - bar.width / 2.0)
        .min(screen.x + screen.width - GAP - bar.width)
        .max(screen.x + GAP);
    let spots = [
        part.y + part.height + GAP,
        part.y - GAP - bar.height,
        part.y + GAP,
        part.y + part.height - GAP - bar.height,
    ];
    let fits = |y: f32| y >= top && y <= bottom;
    // The handle's own reach around it stays clear.
    let clear = |y: f32| {
        let r = Rectangle::new(Point::new(x, y), bar).expand(GAP);
        avoid.is_none_or(|p| !r.contains(p)) && keep_off.iter().all(|k| !r.intersects(k))
    };
    let y = (spots.iter().copied())
        .find(|&y| fits(y) && clear(y))
        .or_else(|| spots.iter().copied().find(|&y| fits(y)))
        .unwrap_or(bottom);
    // on whole px: a bar on half px drew sliver quads (crisp, too)
    Point::new(x.round(), y.min(bottom).max(top).round())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::widget::screen::holding;

    const SCREEN: Size = Size::new(1920.0, 1080.0);
    const BAR: Size = Size::new(400.0, 56.0);

    fn on_screen(p: Point) -> bool {
        p.x >= GAP
            && p.y >= GAP
            && p.x + BAR.width <= SCREEN.width - GAP
            && p.y + BAR.height <= SCREEN.height - GAP
    }

    /// `beside` with the one rectangle to keep off the toolbar's old callers gave.
    fn dock(
        a: Rectangle,
        bar: Size,
        s: &[Rectangle],
        h: Option<Point>,
        k: Option<Rectangle>,
    ) -> Point {
        beside(a, bar, s, h, k.as_slice())
    }

    fn sel(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(w, h))
    }

    #[test]
    fn snips_toolbar_docks_below_then_above_then_inside_never_off_screen() {
        let work = [Rectangle::with_size(SCREEN)];
        let at = |a: Rectangle| dock(a, BAR, &work, None, None);
        // Room below: centred under the area.
        let a = sel(800.0, 300.0, 200.0, 100.0);
        assert_eq!(at(a), Point::new(700.0, 416.0));
        // None below: above.
        let low = sel(800.0, 950.0, 200.0, 100.0);
        assert_eq!(at(low).y, 950.0 - GAP - BAR.height);
        // As tall as the screen: inside its top edge.
        let tall = sel(100.0, 0.0, 600.0, 1080.0);
        assert_eq!(at(tall).y, GAP);
        // Corners and edges: always fully on the screen.
        for a in [
            sel(0.0, 0.0, 30.0, 30.0),
            sel(1890.0, 1050.0, 30.0, 30.0),
            sel(0.0, 0.0, 1920.0, 1080.0),
            sel(-300.0, 500.0, 320.0, 40.0),
        ] {
            assert!(on_screen(at(a)), "{a:?} -> {:?}", at(a));
        }
    }

    #[test]
    fn snips_toolbar_keeps_off_the_handle_being_dragged() {
        let work = [Rectangle::with_size(SCREEN)];
        let a = sel(800.0, 300.0, 200.0, 100.0);
        let below = dock(a, BAR, &work, None, None);
        // Dragging the bottom edge's handle down into where the toolbar sits.
        let handle = Point::new(900.0, 430.0);
        let moved = dock(a, BAR, &work, Some(handle), None);
        assert!(!Rectangle::new(moved, BAR).expand(GAP).contains(handle));
        assert_eq!(moved.y, 300.0 - GAP - BAR.height, "above instead");
        // A handle far away changes nothing.
        assert_eq!(
            dock(a, BAR, &work, Some(Point::new(10.0, 10.0)), None),
            below
        );
    }

    #[test]
    fn snips_toolbar_keeps_off_the_translate_pill() {
        // #172: a whole-screen area translated from More: the toolbar sat
        // inside its top edge, under the pill (fixed at top centre)
        let work = [Rectangle::with_size(SCREEN)];
        let whole = sel(0.0, 0.0, SCREEN.width, SCREEN.height);
        let pill = sel(SCREEN.width / 2.0 - 140.0, 14.0, 280.0, 36.0);
        assert_eq!(dock(whole, BAR, &work, None, None).y, GAP, "inside the top");
        let p = dock(whole, BAR, &work, None, Some(pill));
        assert!(!Rectangle::new(p, BAR).intersects(&pill));
        assert_eq!(p.y, SCREEN.height - GAP - BAR.height, "inside the bottom");
        // an area lower down: under it as always
        let a = sel(800.0, 300.0, 200.0, 100.0);
        assert_eq!(
            dock(a, BAR, &work, None, Some(pill)),
            dock(a, BAR, &work, None, None)
        );
    }

    /// Design state 8: the toolbar docks on the screen holding the larger
    /// part of the area, whole, never across the bezel.
    #[test]
    fn snips_toolbar_goes_to_the_screen_with_the_larger_part_of_the_area() {
        // Two screens side by side; the area spans both, low on the left one
        // (little room under it there) and high on the right one.
        let left = sel(0.0, 0.0, 1920.0, 1080.0);
        let right = sel(1920.0, -600.0, 1280.0, 1800.0);
        // 420 px on the left, 380 on the right: the left one, above the area
        let a = sel(1500.0, 900.0, 800.0, 150.0);
        assert_eq!(holding(&[left, right], a), Some(0));
        let p = dock(a, BAR, &[left, right], None, None);
        let r = Rectangle::new(p, BAR);
        assert!(r.x >= left.x + GAP && r.x + r.width <= left.x + left.width - GAP);
        assert_eq!(p.y, 900.0 - GAP - BAR.height, "above it: no room below");
        // mostly on the right: under the area there
        let b = sel(1800.0, 900.0, 800.0, 150.0);
        assert_eq!(holding(&[left, right], b), Some(1));
        let p = dock(b, BAR, &[left, right], None, None);
        let r = Rectangle::new(p, BAR);
        assert!(r.x >= right.x + GAP && r.x + r.width <= right.x + right.width - GAP);
        assert_eq!(
            p.y,
            900.0 + 150.0 + GAP,
            "under the area on the right screen"
        );
        // on neither (past the desktop's edge): the nearest one
        assert_eq!(
            holding(&[left, right], sel(5000.0, 0.0, 10.0, 10.0)),
            Some(1)
        );
    }

    /// K4-2 (the Snip toolbar avoids the Steps strip): beside an area, the toolbar never covers
    /// the strip, docked at any edge, while a side is free; it takes the next side in order.
    #[test]
    fn k4_2_the_toolbar_keeps_off_a_strip_at_any_edge() {
        let work = [Rectangle::with_size(SCREEN)];
        let a = sel(800.0, 300.0, 200.0, 100.0);
        let today = dock(a, BAR, &work, None, None);
        let under = Rectangle::new(today, BAR);
        // a strip docked right/left (tall, at the screen edge) is not near: nothing moves
        let right = sel(SCREEN.width - 12.0 - 112.0, 200.0, 112.0, 600.0);
        let left = sel(12.0, 200.0, 112.0, 600.0);
        for strip in [right, left] {
            assert_eq!(beside(a, BAR, &work, None, &[strip]), today);
        }
        // a strip (any side) over the spot under the area: the next side, above, clear of it
        for strip in [
            sel(under.x + 100.0, under.y - 10.0, 112.0, 400.0), // "right"/"left" strip, tall
            sel(under.x, under.y, 112.0, 400.0),
            sel(0.0, under.y + 20.0, SCREEN.width, 40.0), // "bottom" strip
            sel(0.0, under.y - 30.0, SCREEN.width, 60.0), // "top" strip
        ] {
            let p = beside(a, BAR, &work, None, &[strip]);
            let r = Rectangle::new(p, BAR);
            assert!(!r.intersects(&strip), "{strip:?} -> {r:?}");
            assert!(on_screen(p), "{p:?}");
        }
        let strip = sel(under.x, under.y, 112.0, 400.0);
        assert_eq!(
            beside(a, BAR, &work, None, &[strip]).y,
            300.0 - GAP - BAR.height,
            "above: the next side in today's order"
        );
    }

    /// K4-2: with no side free, the toolbar keeps today's spot (never nowhere, never off screen).
    #[test]
    fn k4_2_no_free_side_keeps_todays_spot() {
        let work = [Rectangle::with_size(SCREEN)];
        let a = sel(800.0, 300.0, 200.0, 100.0);
        let all = Rectangle::with_size(SCREEN);
        assert_eq!(
            beside(a, BAR, &work, None, &[all]),
            dock(a, BAR, &work, None, None)
        );
    }

    /// K4-2 RTL: the strip docks at the left; the toolbar centred on the area still clears it,
    /// and a strip beside it that the toolbar's width would touch pushes it to the next side.
    #[test]
    fn k4_2_rtl_left_strip() {
        let work = [Rectangle::with_size(SCREEN)];
        let a = sel(60.0, 300.0, 200.0, 100.0); // an area near the left edge
        let strip = sel(12.0, 380.0, 112.0, 400.0); // the left strip, under the area's left part
        let p = beside(a, BAR, &work, None, &[strip]);
        assert!(!Rectangle::new(p, BAR).intersects(&strip), "{p:?}");
        assert!(on_screen(p));
    }

    /// K4-1: the side a widget docks to is the half its middle is in.
    #[test]
    fn k4_1_nearest_side_and_anchor() {
        assert!(nearest_side(sel(100.0, 0.0, 200.0, 50.0), 1000.0));
        assert!(!nearest_side(sel(700.0, 0.0, 200.0, 50.0), 1000.0));
        // the chat card's drags (a short one stays, a long one crosses the middle)
        let right = sel(1920.0 - 16.0 - 640.0, 14.0, 640.0, 900.0);
        assert!(
            !nearest_side(right + iced::Vector::new(-500.0, 30.0), 1920.0),
            "a short drag stays"
        );
        assert!(nearest_side(
            right + iced::Vector::new(-1000.0, 30.0),
            1920.0
        ));
        let left = sel(16.0, 14.0, 640.0, 900.0);
        assert!(!nearest_side(left + iced::Vector::new(1200.0, 0.0), 1920.0));
        let spots = [Point::new(0.0, 0.0), Point::new(100.0, 0.0)];
        let at = |i: usize| spots[i];
        assert_eq!(nearest_anchor(&[0, 1], Point::new(70.0, 5.0), at), Some(1));
        assert_eq!(nearest_anchor::<usize>(&[], Point::ORIGIN, at), None);
    }
}
