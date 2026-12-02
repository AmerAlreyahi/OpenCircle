//! Which screen a widget is on, and what of it a widget may use. THE one rule for each:
//! `holding` (the screen with the larger part of a rectangle, else the nearest),
//! `active` (the screen of the action), `work_area` (the screen less the taskbar and panels
//! on all four edges). Physical px unless a function says logical.
use iced::{Point, Rectangle, Size};

use crate::shared::platform::monitor::{self, Place};

/// Which of `rects` holds the larger part of `r` (the first on a tie); with none sharing a
/// pixel with it (held past the desktop's edge, in a gap between offset screens): the nearest.
/// `None` only with no rects. Any one unit, the same for both.
pub fn holding(rects: &[Rectangle], r: Rectangle) -> Option<usize> {
    let part = |s: &Rectangle| r.intersection(s).map_or(0.0, |i| i.width * i.height);
    let most = (rects.iter().enumerate()).fold(None, |best: Option<(usize, f32)>, (i, s)| {
        match (part(s), best) {
            (p, Some((_, m))) if p > m => Some((i, p)),
            (p, None) if p > 0.0 => Some((i, p)),
            _ => best,
        }
    });
    if let Some((i, _)) = most {
        return Some(i);
    }
    let c = r.center();
    let off = |w: &Rectangle| {
        let dx = (w.x - c.x).max(c.x - w.x - w.width).max(0.0);
        let dy = (w.y - c.y).max(c.y - w.y - w.height).max(0.0);
        dx * dx + dy * dy
    };
    (0..rects.len()).min_by(|a, b| off(&rects[*a]).total_cmp(&off(&rects[*b])))
}

/// The monitor of `places` holding a window at `at` (`size`, logical px at the window's own
/// `scale`: it changes as the window crosses to another DPI, so ask after it stopped).
pub fn holding_place(places: &[Place], at: Point, size: Size, scale: f32) -> Option<Place> {
    let px = (at.x * scale).round() as i32;
    let py = (at.y * scale).round() as i32;
    holding_px(places, (px, py), size, scale)
}

/// The same for a window at `at` in physical px (`size` logical px at `scale`).
pub fn holding_px(places: &[Place], at: (i32, i32), size: Size, scale: f32) -> Option<Place> {
    let r = Rectangle::new(
        Point::new(at.0 as f32, at.1 as f32),
        Size::new(size.width * scale, size.height * scale),
    );
    let rects: Vec<Rectangle> = places.iter().map(Place::rect).collect();
    holding(&rects, r).map(|i| places[i])
}

/// The screen of an action: `from` (the screen of the widget it came from), else the one
/// holding the pointer (physical px), else the first; `None` with no screens.
pub fn active_of(
    places: &[Place],
    from: Option<Place>,
    pointer: Option<(i32, i32)>,
) -> Option<Place> {
    let under = pointer.and_then(|(x, y)| {
        let at = Rectangle::new(Point::new(x as f32, y as f32), Size::new(1.0, 1.0));
        let rects: Vec<Rectangle> = places.iter().map(Place::rect).collect();
        let i = holding(&rects, at)?;
        // (the nearest is no answer here: the pointer is on a screen or on none)
        rects[i].intersection(&at).map(|_| places[i])
    });
    from.or(under).or_else(|| places.first().copied())
}

/// The screens and the pointer (physical px) a test says there are.
#[cfg(test)]
type Faked = (Vec<Place>, Option<(i32, i32)>);

#[cfg(test)]
thread_local! {
    /// Tests: the screens and the pointer `active` sees (the machine's own are not asked).
    static SCREENS: std::cell::RefCell<Option<Faked>> = const { std::cell::RefCell::new(None) };
}

/// Tests: these screens and this pointer from now on, on this thread.
#[cfg(test)]
pub fn test_screens(places: Vec<Place>, pointer: Option<(i32, i32)>) {
    SCREENS.with(|s| *s.borrow_mut() = Some((places, pointer)));
}

/// The screen a widget opens on (owner, 2026-11-29: every widget opens on the ACTIVE screen):
/// `from`, else the pointer's. `None` where the app cannot place windows (Wayland: the
/// desktop does) or cannot list screens: the opener then leaves it to the desktop.
pub fn active(from: Option<Place>) -> Option<Place> {
    #[cfg(test)]
    return SCREENS.with(|s| {
        let s = s.borrow();
        let (places, pointer) = s.as_ref()?;
        active_of(places, from, *pointer)
    });
    #[cfg(not(test))]
    {
        use crate::shared::platform::capture;
        if !monitor::can_hide_windows() {
            return None;
        }
        active_of(&monitor::places(), from, capture::pointer())
    }
}

/// Every screen (physical px); in tests the ones `test_screens` says (none by default).
pub fn all() -> Vec<Place> {
    #[cfg(test)]
    return SCREENS.with(|s| {
        s.borrow()
            .as_ref()
            .map(|(p, _)| p.clone())
            .unwrap_or_default()
    });
    #[cfg(not(test))]
    monitor::places()
}

/// What the taskbar and panels take from `place`: `[left, top, right, bottom]` logical px.
pub fn insets(place: Place) -> [f32; 4] {
    monitor::work_insets(place.logical_origin(), place.size(), place.scale)
}

/// What the taskbar takes of the bottom of the screen at `origin` (`size`, logical px at
/// `scale`), logical px: the overlay's own layout (its bar, its toolbar) keeps above it.
// ponytail: the overlay lays out above the bottom edge only; a widget window uses the four
// edges (`work_area`). Upgrade: the overlay's `work` as a rectangle, with its own slice.
pub fn bottom_inset(origin: Point, size: Size, scale: f32) -> f32 {
    // X11 has one `_NET_WORKAREA` over every monitor (not this screen's) and the overlay never
    // used it: only Windows knows a taskbar per monitor.
    match cfg!(windows) {
        true => monitor::work_insets(origin, size, scale)[3],
        false => 0.0,
    }
}

/// `place` less `insets` (logical px, as `insets` gives them): where a widget may sit.
pub fn work_of(place: Place, insets: [f32; 4]) -> Place {
    let px = |v: f32| (v * place.scale).round() as i32;
    let [l, t, r, b] = insets.map(px);
    let (w, h) = (place.px.0 as i32, place.px.1 as i32);
    Place {
        origin: (place.origin.0 + l, place.origin.1 + t),
        px: ((w - l - r).max(1) as u32, (h - t - b).max(1) as u32),
        scale: place.scale,
    }
}

/// THE work area of a screen: all four edges (a taskbar on the left or top counts too).
pub fn work_area(place: Place) -> Place {
    work_of(place, insets(place))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32, w: u32, h: u32, scale: f32) -> Place {
        Place {
            origin: (x, y),
            px: (w, h),
            scale,
        }
    }

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(w, h))
    }

    #[test]
    fn holding_takes_the_larger_part_then_the_nearest() {
        let (left, right) = (r(0.0, 0.0, 1920.0, 1080.0), r(1920.0, 0.0, 1280.0, 1080.0));
        assert_eq!(
            holding(&[left, right], r(1500.0, 900.0, 800.0, 150.0)),
            Some(0)
        );
        assert_eq!(
            holding(&[left, right], r(1800.0, 900.0, 800.0, 150.0)),
            Some(1)
        );
        // on neither: the nearest, not the first
        assert_eq!(holding(&[left, right], r(5000.0, 0.0, 10.0, 10.0)), Some(1));
        assert_eq!(holding(&[left, right], r(-900.0, 0.0, 10.0, 10.0)), Some(0));
        assert_eq!(holding(&[], left), None);
    }

    /// Two screens at 1.0 and 1.5: a window is held by its physical rectangle, whatever scale
    /// its own window reports.
    #[test]
    fn holding_place_reads_a_window_at_its_own_scale() {
        let a = at(0, 0, 1920, 1080, 1.0);
        let b = at(1920, 0, 2880, 1620, 1.5);
        // logical 1400 x at 1.5 is physical 2100: on b; at 1.0 it is on a
        let size = Size::new(200.0, 100.0);
        assert_eq!(
            holding_place(&[a, b], Point::new(1400.0, 100.0), size, 1.5),
            Some(b)
        );
        assert_eq!(
            holding_place(&[a, b], Point::new(1400.0, 100.0), size, 1.0),
            Some(a)
        );
    }

    #[test]
    fn the_active_screen_is_the_source_widgets_then_the_pointers_then_the_first() {
        let a = at(0, 0, 1920, 1080, 1.0);
        let b = at(1920, 0, 2880, 1620, 1.5);
        assert_eq!(active_of(&[a, b], None, Some((2500, 300))), Some(b));
        assert_eq!(active_of(&[a, b], None, Some((100, 300))), Some(a));
        assert_eq!(active_of(&[a, b], Some(a), Some((2500, 300))), Some(a));
        assert_eq!(active_of(&[a, b], None, None), Some(a));
        // a pointer on no screen is no answer: the first
        assert_eq!(active_of(&[a, b], None, Some((-50, -50))), Some(a));
        assert_eq!(active_of(&[], None, Some((1, 1))), None);
    }

    /// A taskbar on the LEFT (physical 48 px at 1.5 = 32 logical) takes the left of the work
    /// area, not only the bottom as the old bottom inset did.
    #[test]
    fn the_work_area_counts_a_left_taskbar() {
        let b = at(1920, 0, 2880, 1620, 1.5);
        let w = work_of(b, [32.0, 0.0, 0.0, 0.0]);
        assert_eq!((w.origin, w.px), ((1968, 0), (2832, 1620)));
        let all = work_of(b, [32.0, 10.0, 4.0, 40.0]);
        assert_eq!((all.origin, all.px), ((1968, 15), (2826, 1545)));
        assert_eq!(all.scale, 1.5);
        // no insets: the screen
        assert_eq!(work_of(b, [0.0; 4]), b);
    }
}
