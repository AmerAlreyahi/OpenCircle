//! Windows' own OCR (Windows.Media.Ocr, unpackaged): reads a whole 1080p screen
//! in ~0.1-0.3 s in the app's process, no download, nothing leaves the PC. It
//! reads only the languages installed in Windows: `language` is the one it
//! uses (the first of the user's languages with a recognizer), `None` when
//! there is none (logged once; PP-OCR reads instead, `super::route`). Linux:
//! never there.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{OcrError, TextBlock};

/// A gap between two words wider than this many line heights splits a line:
/// two columns side by side are two lines (as PP-OCR's detector finds them),
/// so a drag keeps to its column (`features::text_reading::app::word::Picked`).
const COLUMN_GAP: f32 = 2.5;

/// A word Windows read: its text and box (x, y, w, h; frame px).
pub type Word = (String, [f32; 4]);

/// Windows' lines (each its words, in order) as our lines, in reading order:
/// one `TextBlock` per line (per column: `COLUMN_GAP`), its box around its
/// words, its words joined by a space (none between two CJK characters,
/// which Windows returns one per word).
pub fn blocks(lines: Vec<Vec<Word>>) -> Vec<TextBlock> {
    split(lines, false)
}

/// `blocks` for Windows' Arabic recognizer: it returns each line's words in
/// visual order (left to right on the screen) with their own letters in
/// logical order. A line that is mostly Arabic reads right to left: its
/// words are put in logical order (`logical`), and the pieces of one row
/// right to left (R-15: the English words and digits Windows reads inside
/// Arabic lines come out in the right place).
pub fn blocks_rtl(lines: Vec<Vec<Word>>) -> Vec<TextBlock> {
    split(lines, true)
}

fn split(lines: Vec<Vec<Word>>, rtl: bool) -> Vec<TextBlock> {
    let mut out = Vec::new();
    for mut words in lines {
        if rtl {
            words.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
        }
        let mut run: Vec<Word> = Vec::new();
        for word in words {
            let gap = run.last().map(|(_, b)| word.1[0] - (b[0] + b[2]));
            let tall = run.iter().map(|(_, b)| b[3]).fold(word.1[3], f32::max);
            if gap.is_some_and(|g| g > COLUMN_GAP * tall) {
                out.push(block(std::mem::take(&mut run), rtl));
            }
            run.push(word);
        }
        if !run.is_empty() {
            out.push(block(run, rtl));
        }
    }
    out.retain(|b| !b.text.trim().is_empty());
    // (a right-to-left row is ordered by `Screen::lines`, row by row)
    super::reading_order(out, false)
}

/// A word with Arabic letters.
fn arabic(word: &str) -> bool {
    word.chars().any(super::app::word::rtl_char)
}

/// Words in visual order (left to right) put in logical order for a line
/// that reads right to left: the words reversed, but a run of words that
/// are not Arabic (English names, numbers) keeps its own left-to-right
/// order. A line with fewer Arabic than other letter words stays as it is.
fn logical(words: Vec<Word>) -> Vec<Word> {
    let letters = |w: &Word| w.0.chars().any(char::is_alphabetic);
    let (ar, all) = (
        words.iter().filter(|w| arabic(&w.0)).count(),
        words.iter().filter(|w| letters(w)).count(),
    );
    if ar == 0 || ar * 2 < all {
        return words;
    }
    let mut runs: Vec<Vec<Word>> = Vec::new();
    for w in words {
        let join = !arabic(&w.0) && runs.last().is_some_and(|r| !arabic(&r[0].0));
        match (join, runs.last_mut()) {
            (true, Some(r)) => r.push(w),
            _ => runs.push(vec![w]),
        }
    }
    runs.into_iter().rev().flatten().collect()
}

fn block(words: Vec<Word>, rtl: bool) -> TextBlock {
    let words = if rtl { logical(words) } else { words };
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    let mut text = String::new();
    let mut read = Vec::new();
    for (word, [x, y, w, h]) in words {
        let joined = |a: Option<char>, b: Option<char>| a.is_some_and(cjk) && b.is_some_and(cjk);
        if !text.is_empty() && !joined(text.chars().last(), word.chars().next()) {
            text.push(' ');
        }
        let word = comma(word.trim());
        text.push_str(&word);
        read.push((word.into_owned(), x, x + w));
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + w), y1.max(y + h));
    }
    TextBlock {
        text,
        bounds: [x0, y0, x1 - x0, y1 - y0],
        // Windows gives no confidence; what it returns it stands by.
        confidence: 1.0,
        // (Windows' own word boxes: Select-text puts its boxes on them)
        words: read,
    }
}

/// Windows OCR reads a comma after a word in small text as a "7" glued to it
/// ("spaces7 where", "However7 all", "cacti7[2]": every such "7" on the 7
/// matrix pages, Edge on the Win10 VM, was a comma; MT kept it as a footnote
/// number, "families7"). A 7 after three or more letters, the last lower
/// case, at the word's end or before a footnote mark, is a comma.
// ponytail: "Win7"-like names lose their 7; none seen on real pages.
fn comma(word: &str) -> std::borrow::Cow<'_, str> {
    let start = word.find(char::is_alphanumeric).unwrap_or(0);
    let cut = (word[start..].find(|c: char| !c.is_alphabetic())).map_or(word.len(), |i| start + i);
    let (letters, rest) = (&word[start..cut], &word[cut..]);
    let after = rest.strip_prefix('7');
    if letters.chars().count() >= 3
        && letters.chars().last().is_some_and(char::is_lowercase)
        && after.is_some_and(|r| r.is_empty() || r.starts_with('['))
    {
        format!("{},{}", &word[..cut], &rest[1..]).into()
    } else {
        word.into()
    }
}

/// Chinese and Japanese characters (and full-width forms): written without
/// spaces. Hangul is not: Korean has spaces between words.
fn cjk(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x30FF | 0x3400..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
}

#[cfg(windows)]
type Engine = windows::Media::Ocr::OcrEngine;
#[cfg(not(windows))]
type Engine = ();

/// The language Windows OCR reads, asked once (`None`: no recognizer).
static LANGUAGE: OnceLock<Option<String>> = OnceLock::new();
/// The engine while it is used, and when it last was (`IDLE`).
static ENGINE: Mutex<Option<(Engine, Instant)>> = Mutex::new(None);
/// The Arabic recognizer (ar-SA) beside it, kept the same way: made by the first Arabic read,
/// freed by the same idle rule (a screen's second read no longer makes it again).
static ARABIC_ENGINE: Mutex<Option<(Engine, Instant)>> = Mutex::new(None);
/// The engine is freed after this long unused (the warm helper's rule), so
/// its memory doesn't stay with an idle app. It is made again in a few ms.
const IDLE: Duration = match cfg!(test) {
    true => Duration::from_millis(300), // (tests)
    false => Duration::from_secs(60),
};
/// A thread waits to free it.
static FREEING: AtomicBool = AtomicBool::new(false);

/// The language Windows OCR reads (a BCP-47 tag such as "en-US"), or `None`
/// when none of the user's Windows languages has a recognizer installed
/// (#63: logged once). The first call makes the engine (off the UI thread).
pub fn language() -> Option<&'static str> {
    let tag = LANGUAGE.get_or_init(|| {
        let made = imp::make();
        match &made {
            Some((_, tag)) => crate::log!("[opencircle] Windows OCR reads {tag}"),
            None if cfg!(windows) => crate::log!(
                "[opencircle] Windows OCR has no recognizer for your Windows languages: \
                 the text reader (PP-OCR) reads instead"
            ),
            None => {}
        }
        let tag = made.as_ref().map(|(_, tag)| tag.clone());
        let first_arabic = tag.as_deref().is_some_and(|t| t.starts_with("ar"));
        let beside = tag.is_some() && !first_arabic && imp::make_arabic().is_some();
        let _ = ARABIC_BESIDE.set(beside);
        if let Some((engine, _)) = made {
            *lock() = Some((engine, Instant::now()));
            free_when_idle();
        }
        tag
    });
    tag.as_deref()
}

fn lock() -> std::sync::MutexGuard<'static, Option<(Engine, Instant)>> {
    ENGINE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Frees the engine once it was unused for `IDLE` (one thread at a time).
fn free_when_idle() {
    if FREEING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        loop {
            // each slot is swept under its own lock, never holding one while taking the other
            // (how long until the first still-warm one goes idle)
            let wait = [
                (&ENGINE, "Windows OCR"),
                (&ARABIC_ENGINE, "Windows OCR (Arabic)"),
            ]
            .into_iter()
            .filter_map(|(slot, name)| sweep(slot, name))
            .min();
            match wait {
                Some(wait) => std::thread::sleep(wait),
                None if stop_sweeping() => return,
                None => {}
            }
        }
    });
}

/// The sweeping thread has nothing left to wait for: it hands the job back (`FREEING` false).
/// An engine set after its sweep and before that store would never be freed, so it looks
/// again and carries on (false) when one is held and no other thread has taken over.
fn stop_sweeping() -> bool {
    FREEING.store(false, Ordering::SeqCst);
    let held = [&ENGINE, &ARABIC_ENGINE]
        .into_iter()
        .any(|s| s.lock().unwrap_or_else(|e| e.into_inner()).is_some());
    !held || FREEING.swap(true, Ordering::SeqCst)
}

/// Frees `slot` when it was unused for `IDLE`; else how long until it is.
fn sweep(slot: &Mutex<Option<(Engine, Instant)>>, name: &str) -> Option<Duration> {
    let mut slot = slot.lock().unwrap_or_else(|e| e.into_inner());
    match slot.as_ref().map(|(_, used)| used.elapsed()) {
        Some(age) if age < IDLE => Some(IDLE - age),
        Some(_) => {
            *slot = None;
            crate::log!("[opencircle] {name} freed (unused for 60 s)");
            None
        }
        None => None,
    }
}

/// The languages in `wanted` (BCP-47 tags) that no tag in `installed` covers.
/// Compared by base language ("en-GB" is read by an "en-US" recognizer), each
/// reported once, lower case (#63).
pub fn missing(installed: &[String], wanted: &[String]) -> Vec<String> {
    let base = |t: &str| {
        t.split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    let have: Vec<String> = installed.iter().map(|t| base(t)).collect();
    let mut out: Vec<String> = Vec::new();
    for w in wanted.iter().map(|t| base(t)) {
        if !w.is_empty() && !have.contains(&w) && !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

/// Which of one screen's `lines` Windows OCR read well, as words of its
/// `language` (a tag): the second reader leaves them alone. A Latin-script
/// language: real words (`lang::real_lines`: #169, English Windows OCR read
/// Arabic as "awgall n", "oscluall", which passed `plain` on 47 % of an
/// Arabic page's lines). Another script: `plain`, as before.
pub fn read_well(lines: &[&str], language: Option<&str>) -> Vec<bool> {
    use crate::features::translate::lang;
    let base = language.and_then(|t| t.split(['-', '_']).next());
    match base.and_then(lang::find).map(|l| l.script) {
        Some(lang::Script::Latin) => lang::real_lines(lines),
        _ => lines.iter().map(|t| plain(t)).collect(),
    }
}

/// The lines (boxes: x, y, w, h) the second reader leaves alone: those
/// `well` read, except a line that shares its row with one not read well. A
/// mixed Arabic and English line comes out of Windows' English OCR as an
/// English piece (read well) beside noise (the Arabic part): the second reader
/// reads the whole row as one line (R-15; pieces per line 1.23 -> 1.00 on the
/// W109 Word page). A row of English lines only is never touched.
pub fn known_boxes(lines: &[[f32; 4]], well: &[bool]) -> Vec<[f32; 4]> {
    let same_row = |a: &[f32; 4], b: &[f32; 4]| {
        let overlap = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
        overlap > 0.5 * a[3].min(b[3])
    };
    let noise: Vec<&[f32; 4]> = (lines.iter().zip(well))
        .filter(|(_, w)| !**w)
        .map(|(l, _)| l)
        .collect();
    (lines.iter().zip(well))
        .filter(|(l, w)| **w && !noise.iter().any(|n| same_row(l, n)))
        .map(|(l, _)| *l)
        .collect()
}

/// A line read cleanly: a run of two Latin letters or digits, and mostly
/// letters, digits and everyday punctuation. Another script read as Latin
/// comes out as noise ("i1J .l1").
// ponytail: a character-share heuristic; Windows OCR gives no confidence.
fn plain(text: &str) -> bool {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    let fine = |c: &&char| c.is_alphanumeric() || ".,:;!?'\"()-/&%@#+".contains(**c);
    let run = text
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w.chars().count() >= 2);
    run && chars.iter().filter(fine).count() * 10 >= chars.len() * 8
}

/// What Windows OCR can read (the recognizers installed in Windows) and the
/// Windows display language (its first profile language). Empty / `None`
/// elsewhere. Quick, but not free: ask when Settings opens, never while capturing.
pub fn windows_languages() -> (Vec<String>, Option<String>) {
    imp::languages()
}

/// `language`, if it is known yet (never blocks): `None` = not asked yet.
pub fn known() -> Option<Option<&'static str>> {
    #[cfg(test)]
    return LANGUAGE_HERE.get().or(Some(None)); // never this PC's Windows OCR
    #[cfg(not(test))]
    only_on_windows(LANGUAGE.get().map(Option::as_deref))
}

/// Off Windows there is no Windows OCR to ask: "none", so nothing tries it
/// (#143: Linux logged a failed Windows read at every opening).
fn only_on_windows(asked: Option<Option<&str>>) -> Option<Option<&str>> {
    if cfg!(windows) { asked } else { Some(None) }
}

#[cfg(test)]
thread_local! {
    /// Tests: what `known` says (else: no Windows OCR).
    pub static LANGUAGE_HERE: std::cell::Cell<Option<Option<&'static str>>> =
        const { std::cell::Cell::new(None) };
}

/// The longest side Windows OCR takes (`OcrEngine::MaxImageDimension`).
const MAX_SIDE: u32 = 10_000;

/// The reads of a `width` x `height` frame drawn at `scale`, as how many
/// times bigger Windows OCR sees it: first as it is (~0.08 s for 1080p on the
/// VM: text selectable right away), then, under 150 %, doubled (~0.24 s),
/// which replaces it: at 1x Windows misses short words in small text (it read
/// Wikipedia's 14 px body text as "needed to trained"). Text at 150 % and up
/// is big enough as it is.
pub fn passes(scale: f32, width: u32, height: u32) -> &'static [u32] {
    if scale < 1.5 && width.max(height) * 2 <= MAX_SIDE {
        &[1, 2]
    } else {
        &[1]
    }
}

/// An RGBA image as Windows OCR reads it: grey (8 bits: a quarter of the
/// memory of colour; it reads grey anyway), each pixel `k` x `k` times.
fn grey(rgba: &[u8], width: u32, k: u32) -> Vec<u8> {
    let (k, width) = (k as usize, width as usize);
    let mut out = Vec::with_capacity(rgba.len() / 4 * k * k);
    for row in rgba.chunks_exact(width * 4) {
        let start = out.len();
        for &[r, g, b, _] in row.as_chunks::<4>().0 {
            let y = (77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8;
            out.extend(std::iter::repeat_n(y as u8, k));
        }
        for _ in 1..k {
            out.extend_from_within(start..);
        }
    }
    out
}

/// Reads the text lines in an RGBA image (frame px), seen `k` times bigger
/// (`passes`), in reading order. Blocking: call off the UI thread.
pub fn recognize(rgba: &[u8], width: u32, height: u32, k: u32) -> Result<Vec<TextBlock>, OcrError> {
    super::check_image(rgba, width, height)?;
    language().ok_or_else(|| {
        OcrError::Engine("Windows OCR has no recognizer for your languages".into())
    })?;
    let _gently = imp::below_normal(); // the overlay's frames come first
    let start = Instant::now();
    let image = grey(rgba, width, k);
    let (w, h) = (width * k, height * k);
    let mut engine = lock();
    if engine.is_none() {
        *engine = imp::make().map(|(e, _)| (e, Instant::now())); // freed when idle
    }
    let Some((made, used)) = engine.as_mut() else {
        return Err(OcrError::Engine("Windows OCR didn't start".into()));
    };
    let read = imp::read(made, &image, w, h);
    *used = Instant::now();
    drop(engine);
    free_when_idle();
    let mut lines = read?;
    let n = lines.len();
    for (_, b) in lines.iter_mut().flatten() {
        *b = b.map(|v| v / k as f32);
    }
    let out = match language().is_some_and(|t| t.starts_with("ar")) {
        true => blocks_rtl(lines),
        false => blocks(lines),
    };
    crate::log!(
        "[opencircle] windows ocr {width}x{height} (x{k}): {n} lines in {} ms",
        start.elapsed().as_millis()
    );
    Ok(out)
}

/// Windows has an Arabic recognizer beside the one it reads the first
/// language with (an English-first PC with Arabic added): it reads the
/// Arabic lines instead of PP-OCR (`recognize_arabic`). Known once
/// `language` was asked; `false` before.
static ARABIC_BESIDE: OnceLock<bool> = OnceLock::new();

pub fn arabic_beside() -> bool {
    ARABIC_BESIDE.get().copied().unwrap_or(false)
}

/// `recognize` with Windows' Arabic recognizer (ar-SA): the lines of an
/// image, words put in logical order (`blocks_rtl`). Its own engine, kept
/// like `ENGINE` (made once, freed when idle).
pub fn recognize_arabic(
    rgba: &[u8],
    width: u32,
    height: u32,
    k: u32,
) -> Result<Vec<TextBlock>, OcrError> {
    super::check_image(rgba, width, height)?;
    let _gently = imp::below_normal();
    let start = Instant::now();
    let image = grey(rgba, width, k);
    let mut slot = ARABIC_ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_none() {
        *slot = imp::make_arabic().map(|e| (e, Instant::now()));
    }
    let Some((engine, used)) = slot.as_mut() else {
        return Err(OcrError::Engine("Windows has no Arabic recognizer".into()));
    };
    let read = imp::read(engine, &image, width * k, height * k);
    *used = Instant::now();
    drop(slot);
    free_when_idle();
    let mut lines = read?;
    for (_, b) in lines.iter_mut().flatten() {
        *b = b.map(|v| v / k as f32);
    }
    crate::log!(
        "[opencircle] windows ocr (Arabic) {width}x{height} (x{k}): {} lines in {} ms",
        lines.len(),
        start.elapsed().as_millis()
    );
    Ok(blocks_rtl(lines))
}

#[cfg(windows)]
mod imp {
    use super::{OcrError, Word};
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    use windows::Win32::System::Com::CoIncrementMTAUsage;

    /// WinRT for the whole process, for good: the engine (`ENGINE`) and the
    /// `windows` crate's cached `OcrEngine` statics outlive the thread that
    /// made them (made on one read's thread, used by the next, freed by
    /// `free_when_idle`'s), so the apartment must outlive them all. A thread's
    /// own `CoInitializeEx` ended with the thread: once the last such thread
    /// was gone COM unloaded the OCR DLLs, and the next read crashed in
    /// `MaxImageDimension` (0xc0000005; CI's tests, VM). Every thread not in
    /// an apartment of its own is then in this multithreaded one.
    fn com() {
        static MTA: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        MTA.get_or_init(|| {
            // SAFETY: no pointers; the cookie is kept (never decremented).
            if let Err(e) = unsafe { CoIncrementMTAUsage() } {
                crate::log!("[opencircle] Windows OCR: no apartment: {e}");
            }
        });
    }

    /// This thread at below-normal priority until the guard drops.
    pub(super) fn below_normal() -> impl Drop {
        use windows::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY,
            THREAD_PRIORITY_BELOW_NORMAL,
        };
        struct Restore(i32);
        impl Drop for Restore {
            fn drop(&mut self) {
                // SAFETY: the pseudo handle of this thread.
                let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(self.0)) };
            }
        }
        // SAFETY: as above.
        let before = unsafe { GetThreadPriority(GetCurrentThread()) };
        // SAFETY: as above.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
        Restore(before)
    }

    pub(super) fn make() -> Option<(OcrEngine, String)> {
        com();
        let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
        let tag = engine.RecognizerLanguage().and_then(|l| l.LanguageTag());
        let tag = tag.map(|t| t.to_string()).unwrap_or_default();
        Some((engine, tag))
    }

    /// The Arabic recognizer (ar-SA), if Windows has it.
    pub(super) fn make_arabic() -> Option<OcrEngine> {
        use windows::Globalization::Language;
        use windows::core::HSTRING;
        com();
        let language = Language::CreateLanguage(&HSTRING::from("ar-SA")).ok()?;
        OcrEngine::TryCreateFromLanguage(&language).ok()
    }

    /// Installed recognizers' tags, and the first profile language's.
    pub(super) fn languages() -> (Vec<String>, Option<String>) {
        use windows::System::UserProfile::GlobalizationPreferences;
        let installed = OcrEngine::AvailableRecognizerLanguages()
            .map(|v| v.into_iter().filter_map(|l| l.LanguageTag().ok()))
            .map(|tags| tags.map(|t| t.to_string()).collect())
            .unwrap_or_default();
        let first = GlobalizationPreferences::Languages()
            .ok()
            .and_then(|v| v.into_iter().next())
            .map(|t| t.to_string());
        (installed, first)
    }

    fn err(e: windows::core::Error) -> OcrError {
        OcrError::Engine(format!("Windows OCR: {e}"))
    }

    pub(super) fn read(
        engine: &OcrEngine,
        grey: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Vec<Vec<Word>>, OcrError> {
        com();
        let max = OcrEngine::MaxImageDimension().map_err(err)?;
        if width.max(height) > max {
            return Err(OcrError::BadImage(format!("over {max} px")));
        }
        let writer = DataWriter::new().map_err(err)?;
        writer.WriteBytes(grey).map_err(err)?;
        let buffer = writer.DetachBuffer().map_err(err)?;
        let (w, h) = (width as i32, height as i32);
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Gray8, w, h)
            .map_err(err)?;
        let result = engine.RecognizeAsync(&bitmap).map_err(err)?.join();
        let mut lines = Vec::new();
        for line in result.and_then(|r| r.Lines()).map_err(err)? {
            let mut words = Vec::new();
            for word in line.Words().map_err(err)? {
                let r = word.BoundingRect().map_err(err)?;
                let text = word.Text().map_err(err)?.to_string();
                words.push((text, [r.X, r.Y, r.Width, r.Height]));
            }
            lines.push(words);
        }
        Ok(lines)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{OcrError, Word};

    pub(super) fn make() -> Option<((), String)> {
        None
    }

    pub(super) fn below_normal() -> impl Sized {}

    pub(super) fn make_arabic() -> Option<()> {
        None
    }

    pub(super) fn languages() -> (Vec<String>, Option<String>) {
        (Vec::new(), None)
    }

    pub(super) fn read(_: &(), _: &[u8], _: u32, _: u32) -> Result<Vec<Vec<Word>>, OcrError> {
        unreachable!("no engine is made on this OS")
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(windows))]
    /// The engine slots are process-wide: the tests that use them take turns.
    static SLOTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// W110: a line keeps Windows' own word boxes (their left and right x).
    #[test]
    fn a_line_keeps_the_word_boxes_windows_gave() {
        let line = vec![
            ("Fabrikam,".to_string(), [10.0, 5.0, 60.0, 20.0]),
            ("VPN".to_string(), [80.0, 5.0, 30.0, 20.0]),
        ];
        let blocks = super::blocks(vec![line]);
        assert_eq!(blocks.len(), 1);
        assert_eq!(
            blocks[0].words,
            [
                ("Fabrikam,".into(), 10.0, 70.0),
                ("VPN".into(), 80.0, 110.0)
            ]
        );
    }

    /// R-15: Windows' Arabic recognizer gives a line's words left to right on
    /// the screen; the line is read right to left, an English run keeps its
    /// own order ("Contoso Identity 2026.3" inside Arabic).
    #[test]
    fn arabic_words_come_out_in_logical_order_with_english_runs_kept() {
        let w = |t: &str, x: f32| (t.to_string(), [x, 5.0, 30.0, 20.0]);
        // on screen, left to right: 4 3 | Contoso Identity 2026.3 | 2 1
        let line = vec![
            w("رابع", 10.0),
            w("ثالث", 50.0),
            w("Contoso", 90.0),
            w("Identity", 130.0),
            w("2026.3", 170.0),
            w("ثان", 210.0),
            w("أول", 250.0),
        ];
        let got = super::blocks_rtl(vec![line.clone()]);
        assert_eq!(got.len(), 1, "one line");
        assert_eq!(got[0].text, "أول ثان Contoso Identity 2026.3 ثالث رابع");
        // the word boxes stay where the words are
        assert!(got[0].words.contains(&("Contoso".into(), 90.0, 120.0)));
        // an English line stays as it is
        let en = vec![w("Main", 10.0), w("page", 50.0)];
        assert_eq!(super::blocks_rtl(vec![en.clone()])[0].text, "Main page");
        assert_eq!(
            super::blocks(vec![line])[0].text.split(' ').next(),
            Some("رابع")
        );
    }

    /// The VM pass (R-15), by hand on Windows with Windows' Arabic recognizer
    /// installed: `R15=<dir with the W109 pages> opencircle --ignored
    /// r15_windows_arabic`. Prints each page's lines as JSON for scoring.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn r15_windows_arabic_reads_the_w109_pages() {
        let dir = std::path::PathBuf::from(std::env::var("R15").unwrap());
        for name in [
            "word-ar-1080",
            "word-ar-s150",
            "browser-ar-1080",
            "chat-ar-1080",
        ] {
            let img = image::open(dir.join(format!("{name}.png")))
                .unwrap()
                .to_rgba8();
            let (w, h) = img.dimensions();
            let k = *super::passes(if name.contains("s150") { 1.5 } else { 1.0 }, w, h)
                .last()
                .unwrap();
            let start = Instant::now();
            let lines = super::recognize_arabic(img.as_raw(), w, h, k).unwrap();
            let ms = start.elapsed().as_millis();
            let out: Vec<_> = lines
                .iter()
                .map(|l| serde_json::json!([l.text, l.bounds]))
                .collect();
            println!("R15VM {name} {ms} {}", serde_json::to_string(&out).unwrap());
        }
    }

    /// R-15: an English piece on a row with noise is not known (the second
    /// reader reads the whole row); a row of English lines is untouched.
    #[test]
    fn an_english_piece_beside_noise_is_not_known() {
        let piece = [350.0, 8.0, 120.0, 24.0];
        let noise = [100.0, 10.0, 240.0, 20.0];
        let other_row = [350.0, 100.0, 120.0, 24.0];
        let known = super::known_boxes(&[piece, noise, other_row], &[true, false, true]);
        assert_eq!(known, [other_row]);
        let english = [piece, other_row];
        assert_eq!(super::known_boxes(&english, &[true, true]), english);
    }

    #[test]
    fn noise_is_not_plain() {
        assert!(super::plain("Activate Windows"));
        assert!(super::plain("Go to Settings, now!"));
        assert!(!super::plain("i ^ ~|"));
        assert!(!super::plain("» ¦ ¬ |"));
    }

    /// #169: English Windows OCR's reading of an Arabic page counts as
    /// read only where it is real words; an English or French page stays
    /// Windows OCR's whole (the second reader then has nothing to do).
    #[test]
    fn only_real_words_count_as_read() {
        let well = |lines: &[&str]| super::read_well(lines, Some("en-US"));
        let english = [
            "The Free Encyclopedia",
            "Main page",
            "Recent changes",
            "Talk",
            "History",
            "A lighthouse is a tower or other structure that sends out light",
            "Up to 40 km",
            "15 s",
            "2026",
        ];
        assert!(well(&english).iter().all(|w| *w), "{:?}", well(&english));
        let french = [
            "Modifications récentes",
            "Un phare est une tour ou une autre construction qui émet une lumière",
            "Jusqu'à 40 km",
            "Bateau-phare",
        ];
        assert!(well(&french).iter().all(|w| *w));
        // the English stand-in's (and Windows OCR's) reading of Arabic lines
        let arabic = [
            "awgall n",
            "l allo",
            "oscluall",
            "Jic l li lo",
            "dall logleo",
            "Kuli",
            "la",
            "acgugall",
            "1",
            "%",
            "ais alog",
            "gugall",
            "uluall",
            "Lis hay la",
            "u Je Lals e",
            "Talk",
        ];
        let got = well(&arabic);
        let passed: Vec<&&str> = arabic
            .iter()
            .zip(&got)
            .filter(|(_, w)| **w)
            .map(|(t, _)| t)
            .collect();
        assert!(passed.len() <= 2, "noise read as words: {passed:?}");
        // another script's Windows OCR: `plain`, as before
        assert_eq!(
            super::read_well(&["Новая игра", "i ^ ~|"], Some("ru-RU")),
            [true, false]
        );
    }

    /// #169: real Windows OCR (en-US, Win10 VM, the doubled read the app
    /// makes) of the corpus' Arabic article in Edge, with Edge's "Translate
    /// page" bubble: only the bubble's English lines count as read.
    #[test]
    fn real_windows_ocr_noise_on_arabic_is_not_read_well() {
        let windows_ocr = [
            "Translate page from Arabic?",
            "Translate to",
            "English",
            "Translate",
            "*Jsß.Lo",
            "pJl WS-i-?",
            "Not now",
            "Ss.e.ö Ol.?-.ij",
            "e.i..ll",
            "& JIJ OlÄ.j",
            "0.0",
            ". Y-Lö>-i-ll 0.04-0.231 Jili>b. li±j öJlpJb .eJlæll ljLåiil 0.0 0>1.0-11 cu-II I-en-i-is lei-a-bs cp-II 0-0 js-$ ö9ÄJl",
            "-IL. 0-0 1-e-Ö4JÄ-i öli±i9 .ä-uJlJJ19 J-osJl CI-L,DJI ülcl-„u b-ü)l ulJi19 0.0 6-1.1 )99-GJl J-lÄ-i9 äkögll Vill ae-Li-aJl 631.0 69+-11",
            ".öJlxJ ,ß-wJl VD-II Jug-II 1+1! a-LB-i",
            "tot-II",
            "ZIJ-II r",
            "*.B-il",
            "OJ! ü-Las ej pl-a-Ils jb.>Jl Thi-il e-ll-i-s .diilp a-o.e-o J! leicl)j &lÄLil , p.-dl 0.319-11 Uls-Å-ipJl ö9ÄJl OJ! Qlsl-ü-ö-ll Ublsßl",
            ".Op.-dl öJbjJl & Y-c L!SJSi9 Js-Li-h-.o!",
            ".pæJl 09-11 61-1>-11 0-0 1+6.1 ,o.bJlzos oxo-II Isjl-&ü-il Jlji .wilLJ19 VI-iSJ19 Jl-?ill 0-0 01.59 öclß9 cu-i>Jls cliLl 'I-oi coli.AJl GINI ÜS}ÄJI",
            "'—.Å-bÄ-fs",
            ",vJLéJl leio öpj JS épj ljloj 89--2.0.11 a-i-i-is .äJJi9-o ö)lp J-b OJ! cli>.-i9 Q! y.iJ19 Biinll Jlb-oill GIs-LuJill &-bl-i-Jl WI 90ii",
            ". NJ-OILI baj JJ —-2.11 JS-WI Bj .cl-aJb VIJI k!hNl Jl-oill I.e.g-ö J).i-f vüJl GI-?JI leio 41.11 0.c öhöJl",
            ".æb9i Jiji a-i-04-ö 'IJI cp-Lö>.ill Olé-i-Ils 09-0>-11 ocu-ö>.ilb .l.æ-ö Q! y-Las-II üyj.-ll &-l-b4S t.-i.Dl OJ! 0.0 09-1 cp.æ>-i-ll",
            ".BcLi Up-ho-II cp-II Jib Olc 0>1.0-11 cloJl Y-i-i s.-u-uy-w!l ,o.uS-aJb hé.ÄJls N-hÄiJ19 a-I-Jl WS—II y-L>-i-ll 0-0",
            "(OE JYL) ülJLJI ZIJ!",
            "u lÄ-o",
            "I-iz J.,AJI",
            "I-iB 131-0",
            "013 Oly.æ.i-j",
            "k.>-LÄl",
            "-i.e.-GE-uJl",
            "IS-ulJi",
            "IS-ulJi",
            "b'so.",
            "J.UI",
            "&IGJI",
            "JLJI",
        ];
        let well = super::read_well(&windows_ocr, Some("en-US"));
        let read: Vec<&str> = (windows_ocr.iter().zip(&well))
            .filter(|(_, w)| **w)
            .map(|(t, _)| *t)
            .collect();
        assert_eq!(
            read,
            [
                "Translate page from Arabic?",
                "Translate to",
                "English",
                "Translate",
                "Not now"
            ]
        );
    }

    #[test]
    fn windows_ocr_is_never_tried_off_windows() {
        let want = if cfg!(windows) { None } else { Some(None) };
        assert_eq!(super::only_on_windows(None), want);
    }

    #[test]
    fn missing_recognizers_are_found_by_base_language() {
        let s = |v: &[&str]| v.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        let have = s(&["en-US", "fr-FR"]);
        assert!(super::missing(&have, &s(&["en-GB", "fr"])).is_empty());
        assert_eq!(
            super::missing(&have, &s(&["ja", "en", "ja-JP", "AR-sa"])),
            ["ja", "ar"]
        );
        assert_eq!(super::missing(&[], &s(&["en-US"])), ["en"]);
        assert!(super::missing(&have, &[]).is_empty());
    }

    use super::*;

    fn w(text: &str, x: f32, y: f32, width: f32) -> Word {
        (text.into(), [x, y, width, 20.0])
    }

    /// Windows' words become our lines: one box around a line's words, the
    /// words joined by a space, a column apart split, CJK without spaces,
    /// in reading order (a line Windows lists later but higher comes first).
    #[test]
    fn windows_words_map_to_our_lines() {
        let got = blocks(vec![
            vec![w("Second", 10.0, 50.0, 60.0), w("line", 76.0, 51.0, 40.0)],
            vec![
                w("The", 10.0, 10.0, 30.0),
                w("first", 46.0, 12.0, 40.0),
                // 300 px on: the next column (more than 2.5 line heights)
                w("Side", 386.0, 10.0, 40.0),
                w("note", 432.0, 10.0, 40.0),
            ],
            vec![w("日", 10.0, 90.0, 20.0), w("本語", 30.0, 90.0, 40.0)],
            vec![w("  ", 10.0, 130.0, 10.0)],
            vec![],
        ]);
        let texts: Vec<&str> = got.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(texts, ["The first", "Side note", "Second line", "日本語"]);
        assert_eq!(got[0].bounds, [10.0, 10.0, 76.0, 22.0], "around its words");
        assert_eq!(got[1].bounds, [386.0, 10.0, 86.0, 20.0]);
        assert_eq!(got[2].bounds, [10.0, 50.0, 106.0, 21.0]);
        assert!(got.iter().all(|b| b.confidence == 1.0));
        // Korean keeps its spaces
        let ko = blocks(vec![vec![
            w("안녕", 0.0, 0.0, 30.0),
            w("하세요", 36.0, 0.0, 40.0),
        ]]);
        assert_eq!(ko[0].text, "안녕 하세요");
    }

    /// Windows OCR's "7" for a comma (matrix pages) is a comma again; real
    /// numbers, short words and OCR's "tech07" stay as they are.
    #[test]
    fn a_seven_glued_to_a_word_is_a_comma() {
        let line = |words: &[&str]| {
            let words = (words.iter().enumerate())
                .map(|(i, t)| w(t, i as f32 * 60.0, 0.0, 50.0))
                .collect();
            blocks(vec![words])[0].text.clone()
        };
        assert_eq!(
            line(&["various", "indoor", "spaces7", "where", "However7", "all"]),
            "various indoor spaces, where However, all"
        );
        assert_eq!(line(&["(levé7", "cacti7[2]"]), "(levé, cacti,[2]");
        for same in ["A7", "is7", "MP7", "tech07", "spaces77", "1987", "x7y"] {
            assert_eq!(line(&[same]), same);
        }
    }

    /// Small text (under 150 %) is read doubled, unless that is too big for
    /// Windows; each pixel becomes k x k grey ones, rows in order.
    #[test]
    fn small_text_is_read_doubled_in_grey() {
        assert_eq!(passes(1.0, 1920, 1080), [1, 2], "fast first, then doubled");
        assert_eq!(passes(1.25, 3840, 2160), [1, 2]);
        assert_eq!(passes(1.5, 2880, 1620), [1]);
        assert_eq!(passes(1.75, 1920, 1080), [1]);
        assert_eq!(
            passes(1.0, 5120, 1440),
            [1],
            "10240 px is over Windows' limit"
        );
        // 2 x 1: white, then pure red, green and blue weigh in as luma
        let rgba = [255, 255, 255, 255, 255, 0, 0, 255];
        assert_eq!(grey(&rgba, 2, 1), [255, 76]);
        assert_eq!(grey(&rgba, 2, 2), [255, 255, 76, 76, 255, 255, 76, 76]);
        let column = [0, 150, 0, 255, 0, 0, 255, 255]; // 1 x 2
        assert_eq!(grey(&column, 1, 2), [87, 87, 87, 87, 28, 28, 28, 28]);
    }

    /// The engine is freed once unused for `IDLE` (60 s; 300 ms in tests),
    /// not while it is used. Linux: a stand-in engine in `ENGINE`.
    #[test]
    #[cfg(not(windows))]
    fn the_engine_is_freed_once_unused_for_a_while() {
        let _one = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
        *lock() = Some(((), Instant::now()));
        // v063 P3-2: the Arabic recognizer is kept beside it and freed by the same rule
        *ARABIC_ENGINE.lock().unwrap() = Some(((), Instant::now()));
        free_when_idle();
        let poll = |mut done: Box<dyn FnMut() -> bool>| {
            let deadline = Instant::now() + Duration::from_secs(20);
            while !done() {
                assert!(Instant::now() < deadline, "not freed in time");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        // the Arabic one, never used again, goes while the used engine stays
        poll(Box::new(|| {
            assert!(lock().is_some(), "in use: kept");
            lock().as_mut().unwrap().1 = Instant::now(); // used again
            ARABIC_ENGINE.lock().unwrap().is_none()
        }));
        // then the main one once it is left alone too, and the thread ends
        poll(Box::new(|| lock().is_none()));
        poll(Box::new(|| !FREEING.load(Ordering::SeqCst)));
    }

    /// v063 P3-2: an engine set right as the sweeping thread ends (after its sweep, before it
    /// hands the job back) is not forgotten: the thread keeps going instead of stopping.
    #[test]
    #[cfg(not(windows))]
    fn p3_2_an_engine_set_as_the_thread_ends_is_still_swept() {
        let _one = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
        *lock() = None;
        *ARABIC_ENGINE.lock().unwrap() = None;
        // the thread is running (`FREEING`), its sweep found nothing, and a read has just set one
        FREEING.store(true, Ordering::SeqCst);
        *ARABIC_ENGINE.lock().unwrap() = Some(((), Instant::now()));
        assert!(!stop_sweeping(), "must keep sweeping");
        assert!(FREEING.load(Ordering::SeqCst), "and still own the job");
        // and the real thread then frees it, polled with a deadline
        *ARABIC_ENGINE.lock().unwrap() = None;
        assert!(stop_sweeping(), "nothing held: stop");
        assert!(!FREEING.load(Ordering::SeqCst));
        *lock() = Some(((), Instant::now()));
        free_when_idle();
        let deadline = Instant::now() + Duration::from_secs(20);
        while lock().is_some() || FREEING.load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline, "not freed in time");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Off Windows (and in tests) there is no Windows OCR: PP-OCR reads.
    #[test]
    #[cfg(not(windows))]
    fn there_is_no_windows_ocr_elsewhere() {
        assert_eq!(language(), None);
        assert!(matches!(
            recognize(&[0; 16], 2, 2, 1),
            Err(OcrError::Engine(_))
        ));
    }

    /// The real Windows OCR on the test fixture (two lines of text), if this
    /// Windows has a recognizer for its languages (windows-latest: en-US).
    #[test]
    #[cfg(windows)]
    fn windows_ocr_reads_the_fixture() {
        let Some(tag) = language() else {
            println!("SKIPPED: this Windows has no OCR recognizer for its languages");
            return;
        };
        let fixture = crate::shared::platform::capture::decode_png(std::io::Cursor::new(
            include_bytes!("fixture.png"),
        ))
        .unwrap();
        let began = Instant::now();
        let got = recognize(&fixture.rgba, fixture.width, fixture.height, 2).unwrap();
        // Latency budget (#59) on a developer machine. A shared CI runner can be 3x
        // slower (4.4 s seen), so there the time is only logged, not asserted.
        let took = began.elapsed();
        println!("Windows OCR took {took:?}");
        if std::env::var_os("CI").is_none() {
            assert!(took < Duration::from_millis(1500), "OCR took {took:?}");
        }
        let texts: Vec<&str> = got.iter().map(|b| b.text.as_str()).collect();
        println!("Windows OCR ({tag}): {got:?}");
        if !tag.starts_with("en") {
            return; // another language's recognizer: the words may differ
        }
        assert_eq!(texts, ["Hello OpenCircle", "Read 42 words here"]);
        for b in &got {
            let [x, y, w, h] = b.bounds;
            assert!(x >= 0.0 && y >= 0.0 && w > 0.0 && h > 0.0, "{b:?}");
            assert!(
                x + w <= fixture.width as f32 && y + h <= fixture.height as f32,
                "{b:?}"
            );
        }
    }

    /// The engine outlives the threads that use it: reads overlap, each on a
    /// thread that then ends, the engine is freed by yet another (as
    /// `free_when_idle` does) and made again. Before: COM ended with the last
    /// reading thread and the next free or read of the kept engine crashed the
    /// process (CI, 0xc0000005).
    #[test]
    #[cfg(windows)]
    fn the_engine_outlives_the_threads_that_read() {
        if std::thread::spawn(language).join().unwrap().is_none() {
            println!("SKIPPED: this Windows has no OCR recognizer for its languages");
            return;
        }
        let fixture = crate::shared::platform::capture::decode_png(std::io::Cursor::new(
            include_bytes!("fixture.png"),
        ))
        .unwrap();
        let (rgba, w, h) = (
            std::sync::Arc::new(fixture.rgba),
            fixture.width,
            fixture.height,
        );
        for _ in 0..4 {
            let reads: Vec<_> = (1..=3)
                .map(|k| {
                    let rgba = rgba.clone();
                    std::thread::spawn(move || recognize(&rgba, w, h, k).map(|b| b.len()))
                })
                .collect();
            for read in reads {
                assert!(read.join().unwrap().unwrap() > 0, "read");
            }
            std::thread::sleep(Duration::from_millis(100)); // the readers are gone
            std::thread::spawn(|| drop(lock().take())).join().unwrap();
        }
    }

    /// v063 P3-2: the Arabic recognizer is made once and the next read uses the same one
    /// (it was made, and thrown away, for every read). Skipped without ar-SA installed.
    #[test]
    #[cfg(windows)]
    fn p3_2_the_arabic_engine_is_made_once() {
        use windows::core::Interface;
        if std::thread::spawn(imp::make_arabic)
            .join()
            .unwrap()
            .is_none()
        {
            println!("SKIPPED: this Windows has no Arabic OCR recognizer");
            return;
        }
        let fixture = crate::shared::platform::capture::decode_png(std::io::Cursor::new(
            include_bytes!("fixture.png"),
        ))
        .unwrap();
        let engine = || (ARABIC_ENGINE.lock().unwrap().as_ref()).map(|(e, _)| e.as_raw() as usize);
        let t = Instant::now();
        recognize_arabic(&fixture.rgba, fixture.width, fixture.height, 1).unwrap();
        let first = (engine(), t.elapsed());
        let t = Instant::now();
        recognize_arabic(&fixture.rgba, fixture.width, fixture.height, 1).unwrap();
        let second = (engine(), t.elapsed());
        println!(
            "PERF Arabic read: first {:?} second {:?}",
            first.1, second.1
        );
        assert!(first.0.is_some() && first.0 == second.0, "made again");
    }
}
