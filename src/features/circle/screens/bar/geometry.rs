//! The overlay's bottom bar geometry (the one action hub, `view`): its size
//! and its docking spots (anchors) inside the work area: bottom centre
//! (default), top centre, bottom left, bottom right. A drag ends at the
//! nearest one; a selection under it sends it to the nearest free one. Also
//! placing small things beside a selection, and the Tab order.
use iced::{Point, Rectangle, Size};

use crate::features::circle::actions::{Key, search_in_browser};
use crate::features::settings::labs::BarButton;
use crate::features::{text_reading::text, translate};
use crate::shared::app_language::{self, Lang, tr};
use crate::shared::config::BarAnchor;
use crate::shared::kit::glass::gap;
use crate::shared::kit::scale::len;
use crate::shared::kit::tokens::{Role, size, space, widget_e};
use crate::shared::kit::{field, grip, text as kit_text};
use crate::shared::widget::{dock, scale};

/// Between a bar or chip and the selection, and the minimum distance to screen edges; and
/// where Snip's toolbar docks beside an area (`widget::dock::beside`).
pub(crate) use crate::shared::widget::spot::GAP;

/// The bar (the design's search bar, solid): its gap to the work area's edges
/// (above the taskbar), its top spot's distance from the top (clear of the
/// hint pill), its padding (the design's 6 px inside its 1 px edge), the
/// space between its controls and between its pills, its grip's width, its AI
/// field's width with the focus ring, its three pills' least widths (Search in
/// browser, Copy text, Translate: a language with longer words gets wider pills,
/// `pills_wide`), and a pill's width with its icon alone (narrow screens).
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
/// The room kept at each end of a labelled pill (not in English: its `PILLS` are the design's).
const PILL_SIDE: f32 = 12.0;
/// The icon buttons after the pills.
pub(crate) const BUBBLE: f32 = size::ICON_BUTTON;
/// The bar's height (the design's `.bar`): its 42 px groups centred in it.
pub(crate) const HEIGHT: f32 = 56.0;
/// The Snip toolbar's: 34 px buttons in 3 px segments (52 px, the design's `.stb`).
pub(crate) const SNIP_HEIGHT: f32 = BUBBLE + 2.0 * widget_e::ROOM + 2.0 * widget_e::TRAY_PAD_Y;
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
    let seg = 2.0 * len(widget_e::ROOM);
    let pills = seg + pills.iter().sum::<f32>() + 2.0 * len(PILL_GAP);
    let icons = seg + bubbles * len(BUBBLE) + len(widget_e::QUIET_X) + bubbles * len(PILL_GAP);
    2.0 * len(PAD) + len(HANDLE) + 3.0 * gap(len(SPACING)) + pills + icons
}

/// The pills' widths when labelled, at the Widget size: `PILLS`, or as wide as the language's
/// words on one line need.
fn pills_wide() -> [f32; 3] {
    if app_language::current() == Lang::En {
        return PILLS.map(len);
    }
    let words = [
        search_in_browser::ACTION.label,
        text::ACTION.label,
        translate::action::ACTION.label,
    ];
    std::array::from_fn(|i| len(PILLS[i]).max(pill_need(tr(words[i]))))
}

/// A labelled pill's glyph, gap and words with its side room.
fn pill_need(words: &str) -> f32 {
    let drawn = kit_text::width(
        words,
        kit_text::size(Role::BAR_PILL),
        kit_text::font(Role::BAR_PILL),
    );
    (len(size::ICON_SMALL) + len(space::GAP) + drawn + 2.0 * len(PILL_SIDE)).ceil()
}

/// The pills' widths on a screen `width` wide: labelled (`pills_wide`), or icons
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
    dock::nearest_anchor(&ANCHORS, at, |a| anchor_at(a, screen, size, inset)).unwrap_or_default()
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
    dock::free_anchor(chosen, &ANCHORS, blocked, size, |a| {
        anchor_at(a, screen, size, inset)
    })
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

    const SCREEN: Size = Size::new(1920.0, 1080.0);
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

    /// Every language's words sit on one line with the pills' side room, never narrower than
    /// `PILLS`; English keeps exactly `PILLS` (its words on one line in them); the bar still
    /// fits 1280 wide at XL (or shows icons).
    #[test]
    fn f04_the_pills_fit_their_words_in_every_language() {
        let bad = crate::shared::kit::testing::every_language(|| {
            let mut bad = Vec::new();
            use crate::shared::config::WidgetSize::{L, M, S, Xl};
            for size in [S, M, L, Xl] {
                crate::shared::widget::scale::with(size, || {
                    let widths = pill_widths(1280.0, 3.0);
                    let words = [
                        search_in_browser::ACTION.label,
                        text::ACTION.label,
                        translate::action::ACTION.label,
                    ];
                    for i in 0..3 {
                        let (w, base) = (widths[i], len(PILLS[i]));
                        let english = app_language::current() == Lang::En;
                        let side = if english { len(PILL_SIDE) * 2.0 } else { 0.0 };
                        if w < base || w < pill_need(tr(words[i])) - side {
                            bad.push(format!("{size:?}: {} in {w}", tr(words[i])));
                        }
                        if english && w != base {
                            bad.push(format!("{size:?}: English pill {w}, not {base}"));
                        }
                    }
                    if bottom_size(1280.0, 3.0).1.width > 1280.0 - 2.0 * GAP {
                        bad.push(format!("{size:?}: wider than the screen"));
                    }
                });
            }
            bad
        });
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
