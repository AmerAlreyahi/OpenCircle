//! R-18: the ONE export menu (kit floating menu, the look of the Snip area menu), opened from the
//! Save area of the trim view and of the result widget. Its rows come from
//! `record::export_menu::rows`; it only draws them.
use std::time::Duration;

use iced::Element;

use crate::features::snip::record::export_menu::{Item, Row, gif_warns};
use crate::shared::kit::option_list::{floating_item_when, floating_menu_width, foot};
use crate::shared::kit::tokens::widget_e;
use crate::shared::kit::tooltip::cut;
use crate::t;

/// The menu's width.
const WIDTH: f32 = widget_e::MENU_W;

/// The words of a row.
fn label(item: Item) -> &'static str {
    match item {
        Item::Mp4 => t!(export_mp4),
        Item::NoSound => t!(export_no_sound),
        Item::Gif => t!(export_gif),
        Item::SoundOnly => t!(export_sound_only),
        Item::Exact => t!(export_exact),
    }
}

/// `rows` as a menu; a pick sends `pick(item)`. An off row does not answer; the GIF's says why
/// (a clip over a minute) as its tooltip; a GIF that is allowed but large has the warning line.
pub fn view<'a, M: Clone + 'a>(
    rows: &[Row],
    len: Duration,
    busy: bool,
    pick: impl Fn(Item) -> M,
) -> Element<'a, M> {
    let mut items: Vec<Element<'a, M>> = rows
        .iter()
        .map(|r| {
            let words = label(r.item);
            let row = floating_item_when(words, None, false, r.enabled.then(|| pick(r.item)));
            match (r.item, r.enabled) {
                // another save runs: every row says so
                (_, false) if busy => cut(row, t!(export_busy).to_string()),
                (Item::Gif, false) => cut(row, t!(export_gif_too_long).to_string()),
                _ => row,
            }
        })
        .collect();
    if gif_warns(len) {
        items.push(foot(t!(export_gif_long)));
    }
    floating_menu_width(WIDTH, items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::snip::record::export_menu::{Place, rows};
    use crate::shared::kit::testing::{every_language, shot};

    /// L-01: the Save / export menu, with the long-GIF warning, is readable in every language.
    #[test]
    fn l01_the_export_menu_is_readable_in_every_language() {
        let len = Duration::from_secs(45);
        let bad = every_language(|| {
            let rows = rows(Place::Trim { moved: true }, false, len, false);
            let size = iced::Size::new(WIDTH, 260.0);
            shot::unreadable(|| view(&rows, len, false, |_| ()), size)
        });
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
