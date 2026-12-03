//! R-18 / R-15: the ONE export menu of the trim view and the result widget: which rows it has
//! where, which are off and why, how each one's file is named and written. The look is
//! `screens::export_menu`; the writing is `platform::encode`.
use std::path::Path;
use std::time::Duration;

use crate::shared::platform::encode::{Export, gif_clip};

/// What a row of the menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// Today's Save (the trim view's "Save trimmed", the result widget's Save).
    Mp4,
    NoSound,
    Gif,
    SoundOnly,
    /// A frame-exact re-encoded cut (the trim view, once a handle has moved).
    Exact,
}

/// Where the menu is opened from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The trim view; `moved`: a handle is not at its end.
    Trim {
        moved: bool,
    },
    ResultWidget,
}

/// One row: its item and whether it can be picked (the GIF row's reason when off is its tooltip).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub item: Item,
    pub enabled: bool,
}

/// The rows of the menu of a recording `len` long (the part that is kept). An audio recording has
/// no menu (it keeps its own Save).
/// While another save runs (`busy`) every row is off.
pub fn rows(place: Place, audio_only: bool, len: Duration, busy: bool) -> Vec<Row> {
    if audio_only {
        return Vec::new();
    }
    let on = |item| Row {
        item,
        enabled: true,
    };
    let mut rows = vec![
        Row {
            item: Item::Mp4,
            // the trim view's Save stays off until a handle has moved
            enabled: !matches!(place, Place::Trim { moved: false }),
        },
        on(Item::NoSound),
        Row {
            item: Item::Gif,
            enabled: !gif_too_long(len),
        },
        on(Item::SoundOnly),
    ];
    if place == (Place::Trim { moved: true }) {
        rows.push(on(Item::Exact));
    }
    if busy {
        rows.iter_mut().for_each(|r| r.enabled = false);
    }
    rows
}

/// A GIF of this length is not offered.
pub fn gif_too_long(len: Duration) -> bool {
    len > gif_clip::MAX_LEN
}

/// The menu's one-line warning: a GIF of this length is large (and still offered).
pub fn gif_warns(len: Duration) -> bool {
    len > gif_clip::WARN_AFTER && !gif_too_long(len)
}

impl Item {
    /// How the row is written when it is one of the stream exports (`None`: Save / Exact cut).
    pub fn export(self) -> Option<Export> {
        match self {
            Item::NoSound => Some(Export::NoSound),
            Item::Gif => Some(Export::Gif),
            Item::SoundOnly => Some(Export::SoundOnly),
            Item::Mp4 | Item::Exact => None,
        }
    }

    /// The name's end before the extension.
    fn suffix(self) -> &'static str {
        match self {
            Item::NoSound => "-no-sound",
            Item::SoundOnly => "-sound",
            _ => "",
        }
    }

    /// The extension of the file written from a recording whose own is `from`: the sound alone
    /// is `.m4a` (Windows, AAC) / `.ogg` (Linux, Opus), a GIF `.gif`, the rest keep it.
    pub fn extension(self, from: &str) -> String {
        match self {
            Item::SoundOnly if cfg!(windows) => "m4a".into(),
            Item::SoundOnly => "ogg".into(),
            Item::Gif => "gif".into(),
            _ => from.into(),
        }
    }
}

/// The file name of `item` for a save stamped `stamp` (`OpenCircle-2026-10-26_19-37-28`) of the
/// recording `src`: `<stamp>-no-sound.mp4`, `<stamp>-sound.ogg`, `<stamp>.gif`.
pub fn file_name(stamp: &str, item: Item, src: &Path) -> String {
    let from = src
        .extension()
        .map_or("mp4".into(), |e| e.to_string_lossy());
    format!("{stamp}{}.{}", item.suffix(), item.extension(&from))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(rows: &[Row]) -> Vec<Item> {
        rows.iter().map(|r| r.item).collect()
    }

    /// R-18: the menu's items per place: the result widget has the four saves; the trim view the
    /// same, plus "Exact cut" once a handle moved, and its MP4 save stays off until then; an
    /// audio recording has no menu.
    #[test]
    fn r18_the_menu_items_per_context() {
        let len = Duration::from_secs(10);
        let widget = rows(Place::ResultWidget, false, len, false);
        assert_eq!(
            items(&widget),
            [Item::Mp4, Item::NoSound, Item::Gif, Item::SoundOnly]
        );
        assert!(widget.iter().all(|r| r.enabled));

        let still = rows(Place::Trim { moved: false }, false, len, false);
        assert_eq!(
            items(&still),
            items(&widget),
            "no exact cut before a handle moves"
        );
        assert!(!still[0].enabled, "Save stays off until a handle has moved");
        assert!(still[1..].iter().all(|r| r.enabled));

        let moved = rows(Place::Trim { moved: true }, false, len, false);
        assert_eq!(
            items(&moved),
            [
                Item::Mp4,
                Item::NoSound,
                Item::Gif,
                Item::SoundOnly,
                Item::Exact
            ]
        );
        assert!(moved.iter().all(|r| r.enabled));

        for place in [
            Place::ResultWidget,
            Place::Trim { moved: false },
            Place::Trim { moved: true },
        ] {
            assert!(
                rows(place, true, len, false).is_empty(),
                "{place:?}: audio has no menu"
            );
        }
    }

    /// R-18: the GIF row is off above 60 s (still on at 60 s); the long-clip warning is above
    /// 15 s only, and not once the GIF is off.
    #[test]
    fn r18_gif_is_off_above_a_minute_and_warns_above_fifteen_seconds() {
        let gif = |s: u64, ms: u64| {
            rows(
                Place::ResultWidget,
                false,
                Duration::from_millis(s * 1000 + ms),
                false,
            )
            .iter()
            .find(|r| r.item == Item::Gif)
            .map(|r| r.enabled)
        };
        assert_eq!(gif(60, 0), Some(true));
        assert_eq!(gif(60, 1), Some(false));
        let warn = |s: u64, ms: u64| gif_warns(Duration::from_millis(s * 1000 + ms));
        assert!(!warn(15, 0));
        assert!(warn(15, 1));
        assert!(warn(60, 0));
        assert!(!warn(60, 1), "an off GIF has its reason, not the warning");
    }

    /// R-18: while another save runs every row is off (the widget says why).
    #[test]
    fn r18_every_row_is_off_while_another_save_runs() {
        let len = Duration::from_secs(10);
        for place in [Place::ResultWidget, Place::Trim { moved: true }] {
            let busy = rows(place, false, len, true);
            assert!(
                !busy.is_empty() && busy.iter().all(|r| !r.enabled),
                "{place:?}"
            );
        }
    }

    /// R-18: the names: `-no-sound` keeps the container, `-sound` is the sound's own file,
    /// a GIF is `.gif`.
    #[test]
    fn r18_file_names_carry_their_suffix() {
        let src = Path::new("/tmp/rec-1.mp4");
        let stamp = "OpenCircle-2026-12-03_10-00-00";
        assert_eq!(
            file_name(stamp, Item::NoSound, src),
            format!("{stamp}-no-sound.mp4")
        );
        assert_eq!(file_name(stamp, Item::Gif, src), format!("{stamp}.gif"));
        assert_eq!(file_name(stamp, Item::Mp4, src), format!("{stamp}.mp4"));
        let sound = if cfg!(windows) { "m4a" } else { "ogg" };
        assert_eq!(
            file_name(stamp, Item::SoundOnly, src),
            format!("{stamp}-sound.{sound}")
        );
        assert_eq!(
            file_name(stamp, Item::NoSound, Path::new("a.webm")),
            format!("{stamp}-no-sound.webm")
        );
    }

    /// R-18: which rows write through which export.
    #[test]
    fn r18_the_stream_exports_map_to_their_writers() {
        assert_eq!(Item::NoSound.export(), Some(Export::NoSound));
        assert_eq!(Item::SoundOnly.export(), Some(Export::SoundOnly));
        assert_eq!(Item::Gif.export(), Some(Export::Gif));
        assert_eq!(Item::Mp4.export(), None);
        assert_eq!(Item::Exact.export(), None);
    }
}
