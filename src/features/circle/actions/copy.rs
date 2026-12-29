//! Copy: the crop to the clipboard as an image only, scaled for AI chats
//! (`snip.max_edge`). Text is copied only by selecting it (or Copy text).
use std::borrow::Cow;
use std::sync::Mutex;

use super::{Action, Key};
use crate::shared::app_language::{S, Said};
use crate::shared::picture::Crop;

pub const ACTION: Action = Action {
    id: "copy",
    label: S::c_copy,
    key: Key {
        ctrl: true,
        letter: 'c',
    },
    icon: '\u{e0a2}', // lucide "copy"
    run: super::Run::Finish(run),
};

/// On Linux the copied image lives only as long as this process holds the
/// clipboard, so one stays open for the app's life. Copies run off the UI
/// thread (encoding a big capture takes a while), one at a time.
static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

/// The one copy path: the picture alone. No text rides along (a browser or chat
/// would paste the text instead of the image); text is copied only by `text`.
fn run(crop: Crop) -> Result<String, String> {
    let max_edge = crate::shared::config::current().snip.max_edge;
    let shown = crate::shared::picture::fit_long_edge(crop, max_edge);
    #[cfg(test)]
    copied::set_image((shown.width, shown.height));
    with_clipboard(|clipboard| {
        clipboard.set_image(arboard::ImageData {
            width: shown.width as usize,
            height: shown.height as usize,
            bytes: Cow::Owned(shown.rgba),
        })
    })
    .map(|()| COPIED_PILL.into())
}

/// What the user reads when the clipboard says no (its own error, e.g. "X11 server
/// connection timed out", goes to the log only).
pub const COPY_FAILED: Said = Said(S::pill_copy_failed);

/// The confirmation pill's text, for the image and for text alike.
pub const COPIED_PILL: Said = Said(S::pill_copied);

/// Puts `text` on the clipboard (Copy text); `Err` is `COPY_FAILED`.
pub fn text(text: String) -> Result<(), String> {
    #[cfg(test)]
    copied::set_text(text.clone());
    with_clipboard(|clipboard| clipboard.set_text(text))
}

/// Puts a table on the clipboard: `html` (a sheet pastes it as cells) with `plain`
/// (tab-separated) beside it; `Err` is `COPY_FAILED`.
pub fn table(html: String, plain: String) -> Result<(), String> {
    #[cfg(test)]
    copied::set_text(plain.clone());
    with_clipboard(|clipboard| clipboard.set().html(html, Some(plain)))
}

/// Puts `files` on the clipboard as a file list (a recording: Explorer, the file managers and chat
/// apps paste the file itself); `Err` is `COPY_FAILED`.
pub fn files(files: &[std::path::PathBuf]) -> Result<(), String> {
    with_clipboard(|clipboard| clipboard.set().file_list(files))
}

/// The clipboard's text, if it holds any (Ctrl+V in the Snip editor).
pub fn read_text() -> Option<String> {
    #[cfg(test)]
    return copied::pasted();
    #[cfg(not(test))]
    return read_with(|c| c.get_text().ok());
}

/// Runs `read` on the shared clipboard handle (opened on first use).
#[cfg(not(test))]
fn read_with<T>(read: impl FnOnce(&mut arboard::Clipboard) -> Option<T>) -> Option<T> {
    let mut slot = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
    let clipboard = match &mut *slot {
        Some(clipboard) => clipboard,
        None => slot.insert(arboard::Clipboard::new().ok()?),
    };
    read(clipboard)
}

/// The clipboard's picture, if it holds one (Ctrl+V in OpenCircle Studio).
pub fn read_image() -> Option<Crop> {
    #[cfg(test)]
    return copied::pasted_picture().and_then(with_pixels); // never the machine's clipboard
    #[cfg(not(test))]
    read_with(|c| {
        let picture = c.get_image().ok()?;
        with_pixels(Crop {
            width: u32::try_from(picture.width).ok()?,
            height: u32::try_from(picture.height).ok()?,
            rgba: picture.bytes.into_owned(),
        })
    })
}

/// The pictures on the clipboard, for a paste into the AI chat: the copied
/// picture, or else the copied files (not opened here: the caller takes what it
/// has room for). Neither while it holds text (a copied range of cells holds
/// both, and it is the words that are meant).
pub fn read_pictures() -> (Option<Crop>, Vec<std::path::PathBuf>) {
    if read_text().is_some_and(|t| !t.is_empty()) {
        return (None, Vec::new());
    }
    if let Some(picture) = read_image() {
        return (Some(picture), Vec::new());
    }
    #[cfg(test)]
    return (None, Vec::new());
    #[cfg(not(test))]
    (
        None,
        read_with(|c| c.get().file_list().ok()).unwrap_or_default(),
    )
}

/// The picture, unless it has no pixels (an empty clipboard image is "no picture": the
/// Studio's pill says so, and nothing draws on a zero-size canvas).
fn with_pixels(crop: Crop) -> Option<Crop> {
    (crop.width > 0 && crop.height > 0).then_some(crop)
}

fn with_clipboard(
    set: impl FnOnce(&mut arboard::Clipboard) -> Result<(), arboard::Error>,
) -> Result<(), String> {
    // Tests never touch the machine's clipboard (on WSL it is the Windows one).
    if cfg!(test) {
        return Ok(());
    }
    let mut slot = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
    let opened = match &mut *slot {
        Some(clipboard) => Ok(clipboard),
        None => arboard::Clipboard::new().map(|c| slot.insert(c)),
    };
    opened.and_then(set).map_err(failed)
}

/// The clipboard's error, logged; the user gets `COPY_FAILED`.
fn failed(e: arboard::Error) -> String {
    crate::log!("copy failed: {e}");
    COPY_FAILED.to_string()
}

/// L8: a zero-size clipboard picture is no picture.
#[test]
fn an_empty_clipboard_picture_is_none() {
    for (width, height) in [(0, 0), (1, 0), (0, 1)] {
        copied::set_paste_picture(Crop {
            width,
            height,
            rgba: Vec::new(),
        });
        assert!(read_image().is_none(), "{width}x{height}");
    }
    copied::set_paste_picture(Crop {
        width: 1,
        height: 1,
        rgba: vec![0; 4],
    });
    assert!(read_image().is_some());
}

/// L-02: a paste takes the clipboard's picture only while it holds no text.
#[test]
fn l02_a_pasted_picture_only_without_text() {
    let picture = || Crop {
        width: 1,
        height: 1,
        rgba: vec![0; 4],
    };
    copied::set_paste("cells");
    copied::set_paste_picture(picture());
    assert!(read_pictures().0.is_none(), "the words are meant");
    assert!(read_pictures().0.is_some());
}

#[test]
fn a_clipboard_error_reads_plainly() {
    // #172: GNOME Wayland without XWayland showed arboard's own words
    let raw = "X11 server connection timed out because it was unreachable";
    let e = arboard::Error::Unknown {
        description: raw.into(),
    };
    assert_eq!(failed(e), COPY_FAILED.to_string());
}

/// Tests: what was put on the clipboard, per test (its thread's name; the
/// UI's background threads carry it, `app::background`).
#[cfg(test)]
pub mod copied {
    use std::collections::HashMap;
    use std::sync::Mutex;

    type Last<T> = Mutex<Option<HashMap<String, T>>>;
    static TEXT: Last<String> = Mutex::new(None);
    static IMAGE: Last<(u32, u32)> = Mutex::new(None);

    fn me() -> String {
        std::thread::current()
            .name()
            .unwrap_or_default()
            .to_string()
    }

    fn put<T>(last: &Last<T>, value: T) {
        let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
        last.get_or_insert_default().insert(me(), value);
    }

    fn take<T>(last: &Last<T>) -> Option<T> {
        let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
        last.as_mut()?.remove(&me())
    }

    static PASTE: Last<String> = Mutex::new(None);

    /// What `read_text` gives this test (the clipboard's text).
    pub fn set_paste(text: &str) {
        put(&PASTE, text.to_string());
    }

    pub(super) fn pasted() -> Option<String> {
        take(&PASTE)
    }

    static PASTE_PICTURE: Last<crate::shared::picture::Crop> = Mutex::new(None);

    /// What `read_image` gives this test (the clipboard's picture).
    pub fn set_paste_picture(crop: crate::shared::picture::Crop) {
        put(&PASTE_PICTURE, crop);
    }

    pub(super) fn pasted_picture() -> Option<crate::shared::picture::Crop> {
        take(&PASTE_PICTURE)
    }

    pub(super) fn set_text(text: String) {
        put(&TEXT, text);
    }

    pub(super) fn set_image(size: (u32, u32)) {
        put(&IMAGE, size);
    }

    /// The last text this test copied (and forgets it).
    pub fn text() -> Option<String> {
        take(&TEXT)
    }

    /// The size of the last image this test copied (and forgets it).
    pub fn image() -> Option<(u32, u32)> {
        take(&IMAGE)
    }
}
