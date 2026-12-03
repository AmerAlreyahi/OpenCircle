//! The overlay's bottom bar geometry (the one action hub, `view`): its size
//! and its docking spots (anchors) inside the work area: bottom centre
//! (default), top centre, bottom left, bottom right. A drag ends at the
//! nearest one; a selection under it sends it to the nearest free one. Also
//! placing small things beside a selection, and the Tab order.
use iced::{Point, Rectangle, Size};

use crate::features::circle::actions::Key;
use crate::features::settings::labs::BarButton;
use crate::shared::config::BarAnchor;
use crate::shared::kit::scale::len;
use crate::shared::kit::tokens::{size, space, widget_e};
use crate::shared::kit::{field, grip};
use crate::shared::widget::scale;

/// Between a bar or chip and the selection, and the minimum distance to screen edges; and
/// where Snip's toolbar docks beside an area (both are `widget::spot`'s).
pub(crate) use crate::shared::widget::spot::{GAP, beside as dock};

/// The bar (the design's search bar, solid): its gap to the work area's edges
/// (above the taskbar), its top spot's distance from the top (clear of the
/// hint pill), its padding (the design's 6 px inside its 1 px edge), the
/// space between its controls and between its pills, its grip's width, its AI
/// field's width with the focus ring, its three pills' widths (Search in
/// browser, Copy text, Translate: fixed, so the bar never changes size), and
/// a pill's width with its icon alone (narrow screens).
pub(crate) const BOTTOM_GAP: f32 = 28.0;
pub(crate) const TOP: f32 = 84.0;
pub(crate) const PAD: f32 = widget_e::TRAY_PAD_X;
pub(crate) const SPACING: f32 = space::GAP;
pub(crate) const PILL_GAP: f32 = widget_e::SEGMENT_GAP;
pub(crate) const HANDLE: f32 = grip::SIZE.width;
#[cfg(test)]
pub(crate) const FIELD: f32 = 270.0 + 2.0 * field::RING;
const MIN_FIELD: f32 = 160.0;
pub(crate) const PILLS: [f32; 3] = [132.0, 88.0, 88.0];
pub(crate) const ICON_PILL: f32 = 36.0;
/// The icon buttons after the pills.
pub(crate) const BUBBLE: f32 = size::ICON_BUTTON;
/// The bar's height: tray padding + raised segment padding + 36 px pills (56 px, the design's `.bar`).
pub(crate) const HEIGHT: f32 =
    widget_e::PILL_H + 2.0 * widget_e::SEGMENT_PAD_Y + 2.0 * widget_e::TRAY_PAD_Y;
/// The Snip toolbar's: 34 px buttons in 3 px segments (52 px, the design's `.stb`).
pub(crate) const SNIP_HEIGHT: f32 =
    BUBBLE + 2.0 * widget_e::SEGMENT_PAD_Y_SNIP + 2.0 * widget_e::TRAY_PAD_Y;
/// The QR code chip: as tall as the bar; its padding across and the space
/// between its parts; the longest QR text it shows, in characters.
pub(crate) const QR_PAD: f32 = 14.0;
pub(crate) const QR_GAP: f32 = 10.0;
pub(crate) const QR_SHOWN: usize = 36;

/// The room the field's text has, `field` wide (its slots and ring aside).
pub(crate) fn text_room(field: f32) -> f32 {
    scale::sized(|| {
        field - 2.0 * len(field::RING) - len(field::SLOTS_LEFT) - len(field::SLOTS_RIGHT)
    })
}

/// The field's width at the Widget size, its ring included.
fn field_w() -> f32 {
    len(270.0) + 2.0 * len(field::RING)
}

/// What Tab can land on in the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// The logo button (opens the AI chat).
    Logo,
    /// The AI field.
    Field,
    /// The Include screen switch.
    Include,
    /// The "AI ↵" badge.
    Badge,
    Button(BarButton),
    /// The quiet x at the bar's end.
    Close,
}

/// The Tab order, as the design's DOM: logo, AI field, AI badge, the pills,
/// then the icon buttons (`shown`, in bar order). A dimmed pill (Search in
/// browser and Copy text before a selection) is skipped, as a disabled
/// control is.
pub fn stops(selected: bool, shown: &[BarButton]) -> Vec<Stop> {
    let live = |b: &BarButton| selected || !matches!(b, BarButton::Search | BarButton::CopyText);
    let pills = shown.iter().filter(|b| b.is_pill() && live(b));
    let icons = shown.iter().filter(|b| !b.is_pill());
    [Stop::Logo, Stop::Field, Stop::Include, Stop::Badge]
        .into_iter()
        .chain(pills.chain(icons).map(|b| Stop::Button(*b)))
        .chain([Stop::Close])
        .collect()
}

/// Where Tab (or Shift+Tab, `back`) goes from `at` (none yet: the first stop
/// going forward, the last going back); it wraps.
pub fn tab(stops: &[Stop], at: Option<Stop>, back: bool) -> Option<Stop> {
    let n = stops.len();
    let i = match at.and_then(|a| stops.iter().position(|s| *s == a)) {
        Some(i) if back => (i + n - 1) % n,
        Some(i) => (i + 1) % n,
        None if back => n.checked_sub(1)?,
        None => 0,
    };
    stops.get(i).copied()
}

/// A shortcut as a tooltip shows it, e.g. "Ctrl+C".
pub(crate) fn key_hint(key: Key) -> String {
    let letter = key.letter.to_ascii_uppercase();
    if key.ctrl {
        format!("Ctrl+{letter}")
    } else {
        letter.to_string()
    }
}

/// The bar without its field: grip, the raised pills segment, and the raised
/// icons + quiet-x segment (style E: no dividers).
fn fixed(pills: [f32; 3], bubbles: f32) -> f32 {
    let seg = 2.0 * len(widget_e::SEGMENT_PAD_X);
    let pills = seg + pills.iter().sum::<f32>() + 2.0 * len(PILL_GAP);
    let icons = seg + bubbles * len(BUBBLE) + len(widget_e::QUIET_X) + bubbles * len(PILL_GAP);
    2.0 * len(PAD) + len(HANDLE) + 3.0 * len(SPACING) + pills + icons
}

/// The pills' widths when labelled, at the Widget size.
fn pills_wide() -> [f32; 3] {
    PILLS.map(len)
}

/// The pills' widths on a screen `width` wide: labelled (`PILLS`), or icons
/// only (`ICON_PILL` each) where the labelled bar would not fit (the design
/// hides their labels on narrow screens).
pub(crate) fn pill_widths(width: f32, bubbles: f32) -> [f32; 3] {
    scale::sized(
        || match fixed(pills_wide(), bubbles) + len(MIN_FIELD) <= width - 2.0 * GAP {
            true => pills_wide(),
            false => [len(ICON_PILL); 3],
        },
    )
}

/// A pill's width with its icon alone, at the Widget size.
pub(crate) fn icon_pill() -> f32 {
    scale::sized(|| len(ICON_PILL))
}

/// The bottom bar's field width and whole size on a `screen` that is `width`
/// wide, with the three pills (`pill_widths`) and `bubbles` round buttons
/// after them: the field gives up width on a narrow screen, then the pills
/// their labels; the buttons never shrink.
pub(crate) fn bottom_size(width: f32, bubbles: f32) -> (f32, Size) {
    scale::sized(|| {
        let fixed = fixed(pill_widths(width, bubbles), bubbles);
        let field = (width - 2.0 * GAP - fixed).clamp(len(MIN_FIELD), field_w());
        (field, Size::new(fixed + field, len(HEIGHT)))
    })
}

/// How long a held bar takes to catch up with the pointer (95 % of the way).
pub(crate) const FOLLOW: std::time::Duration = std::time::Duration::from_millis(50);

/// A held bar drawn at `at`, `since` the last frame, eased toward `to` (where
/// the pointer holds it): critically damped, no overshoot, by the time passed
/// (a late frame catches up more), so uneven mouse events still draw an even
/// glide; within half a pixel it is there.
pub(crate) fn follow(at: Point, to: Point, since: std::time::Duration) -> Point {
    // 95 % in FOLLOW: e^-3 = 5 %
    let left = (-3.0 * since.as_secs_f32() / FOLLOW.as_secs_f32()).exp();
    let p = to + (at - to) * left;
    match p.distance(to) < 0.5 {
        true => to,
        false => p,
    }
}

/// Every spot the bar docks at.
pub(crate) const ANCHORS: [BarAnchor; 6] = [
    BarAnchor::Bottom,
    BarAnchor::Top,
    BarAnchor::BottomLeft,
    BarAnchor::BottomRight,
    BarAnchor::TopLeft,
    BarAnchor::TopRight,
];

/// The bar's top-left at `anchor` on `screen` (`size`), inside the work area
/// (`inset`: how much of the screen's bottom the taskbar takes).
pub(crate) fn anchor_at(anchor: BarAnchor, screen: Size, size: Size, inset: f32) -> Point {
    let bottom = screen.height - inset - BOTTOM_GAP - size.height;
    let centre = (screen.width - size.width) / 2.0;
    let (x, y) = match anchor {
        BarAnchor::Bottom => (centre, bottom),
        BarAnchor::Top => (centre, TOP),
        BarAnchor::BottomLeft => (BOTTOM_GAP, bottom),
        BarAnchor::BottomRight => (screen.width - BOTTOM_GAP - size.width, bottom),
        BarAnchor::TopLeft => (BOTTOM_GAP, TOP),
        BarAnchor::TopRight => (screen.width - BOTTOM_GAP - size.width, TOP),
    };
    Point::new(x.max(GAP), y.max(GAP))
}

/// The anchor nearest to a bar let go at top-left `at`.
pub(crate) fn nearest(at: Point, screen: Size, size: Size, inset: f32) -> BarAnchor {
    let off = |a: BarAnchor| anchor_at(a, screen, size, inset).distance(at);
    let mut all = ANCHORS;
    all.sort_by(|a, b| off(*a).total_cmp(&off(*b)));
    all[0]
}

/// Where the bar goes: `chosen`, unless it would cover something `blocked`
/// (the selection): then the free anchor nearest to it; none free, `chosen`.
pub(crate) fn free(
    chosen: BarAnchor,
    blocked: &[Rectangle],
    screen: Size,
    size: Size,
    inset: f32,
) -> BarAnchor {
    let rect = |a| Rectangle::new(anchor_at(a, screen, size, inset), size);
    let clear = |a| blocked.iter().all(|b| !b.intersects(&rect(a)));
    let home = anchor_at(chosen, screen, size, inset);
    let mut all = ANCHORS;
    all.sort_by(|a, b| {
        let off = |x: BarAnchor| anchor_at(x, screen, size, inset).distance(home);
        off(*a).total_cmp(&off(*b))
    });
    all.into_iter().find(|a| clear(*a)).unwrap_or(chosen)
}

#[cfg(test)]
mod tests {
    /// W02-18: at every Widget size the docking anchors keep the bar inside the screen with the
    /// gap (`GAP`) to its edges, and the bottom ones keep `BOTTOM_GAP` over the taskbar: the
    /// scaled bar is what the anchors are worked out for.
    #[test]
    fn w02_18_the_anchors_keep_their_gap_at_every_size() {
        use crate::shared::config::WidgetSize::{L, M, S, Xl};
        let screen = Size::new(1366.0, 768.0);
        let inset = 40.0;
        for size in [S, M, L, Xl] {
            let bar = crate::shared::widget::scale::with(size, || bottom_size(screen.width, 5.0).1);
            for anchor in ANCHORS {
                let at = anchor_at(anchor, screen, bar, inset);
                let r = Rectangle::new(at, bar);
                assert!(
                    r.x >= GAP && r.y >= GAP && r.x + r.width <= screen.width - GAP,
                    "{size:?} {anchor:?}: {r:?}"
                );
                if matches!(
                    anchor,
                    BarAnchor::Bottom | BarAnchor::BottomLeft | BarAnchor::BottomRight
                ) {
                    assert_eq!(
                        screen.height - inset - (r.y + r.height),
                        BOTTOM_GAP,
                        "{size:?}"
                    );
                }
                // a bar let go on an anchor snaps back to it
                assert_eq!(nearest(at, screen, bar, inset), anchor, "{size:?}");
            }
        }
    }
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

    fn sel(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(w, h))
    }

    #[test]
    fn the_bar_docks_at_anchors_above_the_taskbar() {
        let (field, size) = bottom_size(1920.0, 3.0);
        assert_eq!(field, FIELD);
        // default: centred, BOTTOM_GAP above the work area (a 48 px taskbar)
        let at = anchor_at(BarAnchor::Bottom, SCREEN, size, 48.0);
        assert_eq!(at.x, (1920.0 - size.width) / 2.0);
        assert_eq!(at.y + size.height, 1080.0 - 48.0 - BOTTOM_GAP);
        for a in ANCHORS {
            let r = Rectangle::new(anchor_at(a, SCREEN, size, 48.0), size);
            assert!(r.x >= GAP && r.x + r.width <= 1920.0 - GAP, "{a:?}");
            assert!(
                r.y >= GAP && r.y + r.height <= 1080.0 - 48.0,
                "{a:?} in the work area"
            );
        }
        // let go anywhere: the nearest anchor
        let near = |x, y| nearest(Point::new(x, y), SCREEN, size, 48.0);
        assert_eq!(near(700.0, 900.0), BarAnchor::Bottom);
        assert_eq!(near(800.0, 200.0), BarAnchor::Top);
        assert_eq!(near(10.0, 700.0), BarAnchor::BottomLeft);
        assert_eq!(near(1500.0, 1000.0), BarAnchor::BottomRight);
        assert_eq!(near(10.0, 100.0), BarAnchor::TopLeft);
        assert_eq!(near(1500.0, 50.0), BarAnchor::TopRight);
        // a selection where the bar is: the nearest free anchor; none in the way: home
        let home = Rectangle::new(anchor_at(BarAnchor::Bottom, SCREEN, size, 48.0), size);
        let under = Rectangle::new(
            Point::new(home.center_x() - 50.0, home.y - 30.0),
            Size::new(100.0, 60.0),
        );
        let moved = free(BarAnchor::Bottom, &[under], SCREEN, size, 48.0);
        assert_ne!(moved, BarAnchor::Bottom);
        let r = Rectangle::new(anchor_at(moved, SCREEN, size, 48.0), size);
        assert!(!r.intersects(&under));
        assert_eq!(
            free(BarAnchor::Bottom, &[], SCREEN, size, 48.0),
            BarAnchor::Bottom
        );
        // the whole screen selected: nowhere free, it stays
        let all = Rectangle::with_size(SCREEN);
        assert_eq!(
            free(BarAnchor::Top, &[all], SCREEN, size, 48.0),
            BarAnchor::Top
        );
        // a narrow screen: the field gives up width, the buttons keep theirs
        let (field, s) = bottom_size(760.0, 3.0);
        assert!(
            field < FIELD && s.width <= 760.0 - 2.0 * GAP,
            "{field} {s:?}"
        );
    }

    #[test]
    fn tab_order_is_the_designs_and_skips_dimmed_pills() {
        let all =
            crate::features::settings::labs::bar(&crate::features::settings::labs::Labs::all_on());
        let order = |selected| stops(selected, &all);
        let b = Stop::Button;
        assert_eq!(
            order(false),
            [
                Stop::Logo,
                Stop::Field,
                Stop::Include,
                Stop::Badge,
                b(BarButton::Translate),
                b(BarButton::Live),
                b(BarButton::Song),
                b(BarButton::Edit),
                Stop::Close,
            ]
        );
        assert_eq!(
            order(true)[4..7],
            [
                b(BarButton::Search),
                b(BarButton::CopyText),
                b(BarButton::Translate),
            ]
        );
        // forward and back wrap; with no focus yet, first / last
        let s = order(false);
        assert_eq!(tab(&s, None, false), Some(Stop::Logo));
        assert_eq!(tab(&s, None, true), Some(Stop::Close));
        assert_eq!(tab(&s, Some(Stop::Close), false), Some(Stop::Logo));
        assert_eq!(tab(&s, Some(Stop::Logo), true), Some(Stop::Close));
        // a stop that is gone (a pill dimmed meanwhile) starts over
        assert_eq!(tab(&s, Some(b(BarButton::Search)), false), Some(Stop::Logo));
    }

    #[test]
    fn a_held_bar_eases_to_the_pointer_by_the_clock() {
        use std::time::Duration;
        let (at, to) = (Point::new(0.0, 0.0), Point::new(100.0, -40.0));
        let ms = |n| Duration::from_millis(n);
        // most of the way in one frame, never past it, there by FOLLOW
        let one = follow(at, to, ms(16));
        assert!(
            one.x > 50.0 && one.x < 100.0 && one.y < -20.0 && one.y > -40.0,
            "{one:?}"
        );
        let mut p = at;
        for _ in 0..3 {
            p = follow(p, to, ms(16));
            assert!(p.x <= to.x && p.y >= to.y, "{p:?}");
        }
        assert!(p.distance(to) < 0.06 * at.distance(to), "{p:?}");
        // a late frame catches up as far as the frames it stood for
        let two = follow(follow(at, to, ms(16)), to, ms(16));
        assert!(follow(at, to, ms(32)).distance(two) < 0.01);
        // close enough: there, so the frame clock stops
        assert_eq!(follow(to + iced::Vector::new(0.3, 0.0), to, ms(16)), to);
    }

    #[test]
    fn key_hints_read_like_shortcuts() {
        let key = |ctrl, letter| Key { ctrl, letter };
        assert_eq!(key_hint(key(true, 's')), "Ctrl+S");
        assert_eq!(key_hint(key(false, 'a')), "A");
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
}
