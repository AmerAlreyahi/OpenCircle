//! W-02, the widget size: Settings > General "Widget size" S / M / L / XL (`config::WidgetSize`)
//! is one factor for every floating widget. A `sized` widget (`Behaviours::sized`) builds its
//! view and works out its window size inside `sized`, and every length, radius and text size
//! it draws is read through `kit::scale` (`len`, `half`), so the window and the view agree.
//! The per-monitor scale stays iced's own (logical px in, the monitor's scale on top); M is
//! 1.00, which leaves every value exactly as it was. Settings, Studio and the overlay itself
//! are built outside it and never change.
use iced::Element;

use crate::shared::config::{self, WidgetSize};
use crate::shared::kit::scale;

/// What `size` multiplies by, in percent (S 0.85, M 1.00, L 1.15, XL 1.30).
pub fn percent(size: WidgetSize) -> u32 {
    match size {
        WidgetSize::S => 85,
        WidgetSize::M => 100,
        WidgetSize::L => 115,
        WidgetSize::Xl => 130,
    }
}

/// `build` at the size Settings chose (inside a scope already open: as it is).
pub fn sized<T>(build: impl FnOnce() -> T) -> T {
    match scale::open() {
        true => build(),
        false => with(config::widget_size(), build),
    }
}

/// `element` (built by `sized` or `with`) drawn at the factor it was built with: for a part that
/// is built apart from its window (the Snip toolbar's pieces in the overlay).
pub fn drawn<'a, M: 'a>(element: Element<'a, M>) -> Element<'a, M> {
    let p = match scale::open() {
        true => scale::percent(),
        false => percent(config::widget_size()),
    };
    match p == 100 {
        true => element,
        false => scale::drawn(p, element),
    }
}

/// `build` at `size`, whatever Settings chose (tests, the contact sheet).
pub fn with<T>(size: WidgetSize, build: impl FnOnce() -> T) -> T {
    scale::scoped(percent(size), build)
}

/// A widget's view built at the size Settings chose and drawn at it too (style closures read
/// the factor when iced draws): what a `sized` widget's window shows.
pub fn sized_view<'a, M: 'a>(build: impl FnOnce() -> Element<'a, M>) -> Element<'a, M> {
    match scale::open() {
        true => build(),
        false => view(config::widget_size(), build),
    }
}

/// `sized_view` at `size`, whatever Settings chose (tests, the contact sheet).
pub fn view<'a, M: 'a>(size: WidgetSize, build: impl FnOnce() -> Element<'a, M>) -> Element<'a, M> {
    let p = percent(size);
    let built = scale::scoped(p, build);
    match p == 100 {
        true => built,
        false => scale::drawn(p, built),
    }
}

/// `view` drawn at its own factor even at M: for a widget inside its window's scope that must
/// be smaller than the chosen size (the tray menu on a low screen).
pub fn always<'a, M: 'a>(
    size: WidgetSize,
    build: impl FnOnce() -> Element<'a, M>,
) -> Element<'a, M> {
    let p = percent(size);
    scale::drawn(p, scale::scoped(p, build))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::config::Config;
    use crate::shared::kit::tokens::{Role, radius, size, space, widget_e};

    /// The design's token table (SPEC B): the M column's source token, then S, M, L, XL.
    fn table() -> Vec<(&'static str, f32, bool, [f32; 4])> {
        vec![
            ("icon glyph", size::ICON, false, [14.0, 16.0, 18.0, 21.0]),
            (
                "icon button",
                size::ICON_BUTTON,
                false,
                [29.0, 34.0, 39.0, 44.0],
            ),
            (
                "pill height",
                widget_e::PILL_H,
                false,
                [31.0, 36.0, 41.0, 47.0],
            ),
            (
                "tray pad",
                widget_e::TRAY_PAD_X,
                false,
                [5.0, 6.0, 7.0, 8.0],
            ),
            ("room", widget_e::ROOM, false, [3.0, 3.0, 3.0, 4.0]),
            (
                "segment gap",
                widget_e::SEGMENT_GAP,
                false,
                [2.0, 2.0, 2.0, 3.0],
            ),
            ("group gap", space::GAP, false, [5.0, 6.0, 7.0, 8.0]),
            ("bar height", 52.0, false, [44.0, 52.0, 60.0, 68.0]),
            ("translate pill", 48.0, false, [41.0, 48.0, 55.0, 62.0]),
            ("main bar", 56.0, false, [48.0, 56.0, 64.0, 73.0]),
            (
                "radius control",
                radius::CONTROL,
                true,
                [7.5, 9.0, 10.5, 11.5],
            ),
            ("radius segment", 11.0, true, [9.5, 11.0, 12.5, 14.5]),
            ("radius tray", 16.0, true, [13.5, 16.0, 18.5, 21.0]),
            ("radius card", radius::CARD, true, [10.0, 12.0, 14.0, 15.5]),
            (
                "text bar pill",
                Role::BAR_PILL.size,
                true,
                [10.0, 11.5, 13.0, 15.0],
            ),
            (
                "text control",
                Role::CONTROL.size,
                true,
                [10.0, 12.0, 14.0, 15.5],
            ),
            ("text timer", 14.0, true, [12.0, 14.0, 16.0, 18.0]),
            ("text meta", Role::META.size, true, [9.5, 11.0, 12.5, 14.5]),
            (
                "steps thumb w",
                widget_e::STRIP_THUMB_W,
                false,
                [80.0, 94.0, 108.0, 122.0],
            ),
            (
                "steps thumb h",
                widget_e::STRIP_THUMB_H,
                false,
                [54.0, 64.0, 74.0, 83.0],
            ),
            ("steps strip w", 112.0, false, [95.0, 112.0, 129.0, 146.0]),
            ("result thumb w", 380.0, false, [323.0, 380.0, 437.0, 494.0]),
        ]
    }

    /// W02-3: every token of the design's table comes out at its S / M / L / XL value.
    #[test]
    fn w02_3_the_token_table_per_size() {
        for (name, m, half, want) in table() {
            for (i, size) in WidgetSize::ALL.into_iter().enumerate() {
                let got = with(size, || match half {
                    true => scale::half(m),
                    false => scale::len(m),
                });
                assert_eq!(got, want[i], "{name} at {size:?}");
            }
        }
    }

    /// W02-4: at M every value is today's (also the ones that are not whole px).
    #[test]
    fn w02_4_m_is_todays_value() {
        with(WidgetSize::M, || {
            for x in [7.5, 11.5, 12.5, 33.3, 610.0] {
                assert_eq!((scale::len(x), scale::half(x)), (x, x));
            }
        });
        assert_eq!(percent(WidgetSize::M), 100);
    }

    /// W02-5: `sized` follows the config's choice and leaves a scope that is open alone.
    #[test]
    fn w02_5_sized_follows_the_setting() {
        let mut c = Config::default();
        c.general.widget_size = WidgetSize::Xl;
        config::with_test_config(c, || {
            assert_eq!(sized(|| scale::len(34.0)), 44.0);
            assert_eq!(with(WidgetSize::S, || sized(|| scale::len(34.0))), 29.0);
        });
        assert_eq!(scale::len(34.0), 34.0, "outside every scope");
    }
}
