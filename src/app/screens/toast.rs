//! The toast window's content (`Windows::toast`): the kit's pill, as big as
//! its window (`size`), with the window's corners.
use iced::Element;

use crate::shared::kit::toast::toast;
pub use crate::shared::kit::toast::{Tone, size};
use crate::shared::kit::tokens::radius;

/// The corners the window is cut to (`platform::windows::floating`).
pub const RADIUS: f32 = radius::WINDOW;

/// `text` on the pill, corners of `radius` (`shape::radius(RADIUS)`: square
/// where windows can't be cut).
pub fn view<'a, Message: 'a>(text: &'a str, tone: Tone, radius: f32) -> Element<'a, Message> {
    toast(text, tone, radius)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::kit::testing::golden;

    /// Each tone, Latin and Arabic, Sapphire and Daylight, at 1x and 2x.
    #[test]
    fn every_toast_matches_its_golden_image() {
        golden::each_theme(|theme, failed| {
            for (tone, name, latin, arabic) in [
                (Tone::Ok, "ok", "Copied", "تم النسخ"),
                (
                    Tone::Error,
                    "error",
                    "Couldn't save the picture",
                    "تعذّر حفظ الصورة",
                ),
                (
                    Tone::Neutral,
                    "neutral",
                    "OpenCircle is running in the tray. Press Ctrl+Shift+Space.",
                    "يعمل OpenCircle في شريط المهام. اضغط Ctrl+Shift+Space.",
                ),
            ] {
                for (script, s) in [("latin", latin), ("arabic", arabic)] {
                    let file = format!("toast-{name}-{script}-{}", theme.id);
                    failed.extend(golden::check(
                        "screens",
                        &file,
                        size(s),
                        &[1.0, 2.0],
                        || view::<()>(s, tone, RADIUS),
                    ));
                }
            }
        });
    }

    /// The table's words, mirrored: the dot at the right of the line.
    #[test]
    fn every_toast_mirrors_in_arabic() {
        golden::each_theme(|theme, failed| {
            let _ar = crate::shared::kit::testing::arabic();
            for (tone, name, text) in [
                (Tone::Ok, "ok", crate::t!(pill_copied).to_string()),
                (Tone::Error, "error", crate::t!(pill_cant_copy).to_string()),
                (
                    Tone::Neutral,
                    "neutral",
                    crate::shared::app_language::fmt(
                        crate::shared::app_language::S::pill_tray,
                        &[&"Ctrl+Shift+Space"],
                    ),
                ),
            ] {
                let file = format!("toast-{name}-rtl-{}", theme.id);
                failed.extend(golden::check(
                    "screens",
                    &file,
                    size(&text),
                    &[1.0, 2.0],
                    || view::<()>(&text, tone, RADIUS),
                ));
            }
        });
    }

    /// W02-14: the toast (and the Copied pill) follows the Widget size: its window is 32 / 36 / 40 /
    /// 47 high with its line, and the pill at S and XL matches its golden images (light, English
    /// and Arabic).
    #[test]
    fn w02_14_the_toast_follows_the_widget_size() {
        use crate::shared::config::WidgetSize::{L, M, S, Xl};
        use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
        use crate::shared::widget::scale;
        let at = |size, s: &str| scale::with(size, || crate::shared::kit::toast::size(s));
        for (size, h) in [(S, 32.0), (M, 36.0), (L, 40.0), (Xl, 47.0)] {
            assert_eq!(at(size, "Copied").height, h, "{size:?}");
        }
        assert!(at(S, "Copied").width < at(M, "Copied").width);
        assert!(at(Xl, "Copied").width > at(L, "Copied").width);
        themes::set(&DAYLIGHT);
        let mut failed = Vec::new();
        for (rtl, text) in [(false, "Copied"), (true, "تم النسخ")] {
            let _ar = rtl.then(crate::shared::kit::testing::arabic);
            for (size, tag) in [(S, "s"), (Xl, "xl")] {
                let file = format!(
                    "w02-toast-ok-{tag}{}-daylight",
                    if rtl { "-ar" } else { "" }
                );
                failed.extend(golden::check(
                    "screens",
                    &file,
                    at(size, text),
                    &[1.0],
                    || {
                        scale::view(size, || {
                            view::<()>(
                                text,
                                Tone::Ok,
                                scale::with(size, || crate::shared::kit::scale::half(RADIUS)),
                            )
                        })
                    },
                ));
            }
        }
        themes::set(&SAPPHIRE);
        assert!(failed.is_empty(), "{failed:#?}");
    }
}
