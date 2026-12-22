//! One-shot full-screen translate: OCR -> lines -> [`group_blocks`] -> skip
//! what needs no translation -> ONE translate call, AI or offline (cache
//! first) -> [`render`] into a copy of the frame. Live mode (`live.rs`)
//! reuses [`translate_blocks`] and the [`Cache`].

use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::accents;
pub use super::lang::is_rtl;
use super::lang::{self, Script};
#[cfg(test)]
use super::render;
use super::{Block, Drawn, Fonts, Line, MARKUP, Tweak, group_blocks, render_in, split_fields};
use crate::features::ask_ai::{self, AiError};
use crate::features::text_reading::{self, OcrError, TextBlock};
use crate::features::translate::mt;
use crate::shared::config::{AiConfig, TextReader};
use crate::shared::secrets::Secret;

/// OCR and translation, behind a trait so tests inject fakes. [`Real`] is the app's.
pub trait Deps {
    /// Text lines of an RGBA image, in reading order.
    fn recognize(&self, rgba: &[u8], width: u32, height: u32) -> Result<Vec<TextBlock>, OcrError>;
    /// ONE call: exactly `texts.len()` translations, in order, with
    /// [`MARKUP`] spans (the offline engine never marks any).
    fn translate(&self, texts: &[String], target: &str) -> Result<Vec<String>, AiError>;
    /// About how many sentences the first `translate` call gets when the
    /// results are shown as they come (one-shot; each next call twice as
    /// many); MAX = all in one call.
    fn batch(&self) -> usize {
        usize::MAX
    }
    /// More than 1: calls of this many equal parts (`batch` sentences each)
    /// run at once and are drawn as they come back, and a part that fails
    /// leaves only its own blocks as they were. 1: one call after the other,
    /// each twice the last, the first error fails the whole.
    fn parallel(&self) -> usize {
        1
    }
    /// Where the text lines are, as fast as can be (live translate's
    /// discovery, several times a second): the lines, and whether they were
    /// read as `recognize` reads them (their texts can be used as they are).
    fn detect(
        &self,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> Result<(Vec<TextBlock>, bool), OcrError> {
        self.recognize(rgba, width, height).map(|l| (l, true))
    }
    /// Gets translation into `target` ready while the text is read.
    fn warm(&self, _target: &str) {}
    /// All the text read, before the first `translate` call: "auto" guesses
    /// its language once from all of it (a batch of short headings alone
    /// has no common words to tell Spanish from English).
    fn read(&self, _texts: &[&str]) {}
}

/// OCR by Windows OCR where it reads the source (`system_reads`), else in
/// the helper process (the recognizer for `source`); translation by the
/// user's AI provider, or offline (`crate::features::translate::mt`, also in the helper).
pub struct Real {
    /// `translate.source`: "auto" or a language code.
    pub source: String,
    pub via: Via,
    /// The monitor's scale (Windows OCR reads small text better doubled).
    pub scale: f32,
    /// One-shot Translate (not Live): a model load that fails is tried again.
    pub one_shot: bool,
    /// Offline: the pair a translation needed whose models are missing (the
    /// UI then asks to download it).
    missing: Mutex<Option<&'static mt::Pair>>,
    /// "auto": the language `read` guessed from all the text (`None` = guess
    /// from each call's lines), and every language the page's blocks are
    /// sure of (`lang::sure`): a Spanish subtitle in an English player.
    guessed: Mutex<(Option<&'static str>, Vec<&'static str>)>,
    /// "auto": lines certainly in another language of the page's script
    /// whose pair isn't downloaded (`lang::certain`), left as they are while
    /// the rest is translated, and the first pair they need (offered, never
    /// waited for).
    held: Mutex<Option<(&'static mt::Pair, Vec<String>)>>,
    /// "auto": the page read as noise and readers for other scripts are
    /// missing: the UI offers them (`text_reading::models::other_scripts_files`).
    readers: std::sync::atomic::AtomicBool,
    /// Offline: the pairs this translation used (`outdated`).
    used: Mutex<Vec<&'static mt::Pair>>,
    /// The target `warm` was given (a page read twice warms its pair again,
    /// from the first read's language).
    target: Mutex<Option<String>>,
    /// Online: some text was translated on this PC instead (the pill says so).
    fell_back: std::sync::atomic::AtomicBool,
}

/// The other scripts' readers are offered once per run (declined: the next
/// page is read with what is here).
static READERS_ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub enum Via {
    Ai {
        ai: AiConfig,
        key: Option<Secret>,
    },
    /// No key, nothing leaves the PC. The pair follows the source and the
    /// target; its models may still be missing (`Real::missing`).
    Offline,
    /// Labs: Google's free web translator (`super::online`), the text only;
    /// when it fails, `Offline` translates (`Real::fell_back`).
    Online,
}

impl Real {
    pub fn new(source: &str, via: Via) -> Real {
        Real {
            source: source.into(),
            via,
            scale: 1.0,
            one_shot: false,
            missing: Mutex::new(None),
            guessed: Mutex::default(),
            held: Mutex::default(),
            readers: Default::default(),
            used: Mutex::default(),
            target: Mutex::default(),
            fell_back: Default::default(),
        }
    }

    /// Offline: `source` -> `target`'s first model, if it is on disk: the
    /// helper (kept warm) loads it while the screen is read (on its own
    /// thread: `text_reading::worker::Mt`).
    fn to_warm(&self, source: &str, target: &str) -> Option<&'static mt::Pair> {
        let pair = mt::route(source, target).map(|r| r[0])?;
        let warm = self.offline() && pair.missing_bytes() == 0;
        warm.then(|| {
            text_reading::keep_warm();
            pair
        })
    }

    /// Windows OCR reads this source (`system_reads`; asks Windows once).
    fn system(&self) -> bool {
        let reader = crate::shared::config::current().selection.text_reader;
        system_reads(reader, text_reading::system::language(), &self.source)
    }

    pub fn offline(&self) -> bool {
        matches!(self.via, Via::Offline)
    }

    /// The pair whose download a failed offline translation needs.
    pub fn missing(&self) -> Option<&'static mt::Pair> {
        *self.missing.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The pair the page's `held` lines need, and those lines (as sent:
    /// their cached "kept as is" must be forgotten before they're
    /// translated again).
    pub fn held(&self) -> Option<(&'static mt::Pair, Vec<String>)> {
        self.held.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The pairs this translation used whose decoder is still the older v1
    /// one: the Translate use updates them (`mt::update`).
    pub fn outdated(&self) -> Vec<&'static mt::Pair> {
        let used = self.used.lock().unwrap_or_else(|e| e.into_inner());
        used.iter().copied().filter(|p| p.outdated()).collect()
    }

    /// Online: the engine didn't answer and some text was translated on this PC.
    pub fn fell_back(&self) -> bool {
        self.fell_back.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The page read as noise; readers for other scripts would read it.
    pub fn wants_readers(&self) -> bool {
        self.readers.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The set source, or ("auto") the page's language (`read`), else the
    /// one the script and words of `texts` suggest.
    fn source(&self, texts: &[String]) -> &str {
        match self.source.as_str() {
            lang::AUTO => match self.guessed.lock().unwrap_or_else(|e| e.into_inner()).0 {
                Some(page) => page,
                None => lang::guess(texts.iter().map(String::as_str)).unwrap_or("en"),
            },
            s => s,
        }
    }

    /// The offline models for `texts` into `target` (`mt::route`), with the
    /// texts (indices) each route takes. "auto" judges each text by its own
    /// words where they are clear (`lang::sure`), else by the page's
    /// language: an English player around a Spanish subtitle no longer
    /// outvotes it. Texts already in `target` take no route (left as they
    /// are). Err = no way offline, or nothing on the page is in another
    /// language (the message offers AI; nothing is sent anywhere).
    #[allow(clippy::type_complexity)]
    pub(super) fn routes(
        &self,
        texts: &[String],
        target: &str,
    ) -> Result<Vec<(Vec<&'static mt::Pair>, Vec<usize>)>, AiError> {
        let fallback = self.source(texts);
        let same = |s: &str| {
            lang::find(s)
                .zip(lang::find(target))
                .is_some_and(|(s, t)| s == t)
        };
        // On a page clearly in one language (most of the lines that tell), a
        // line's own language in the page's script (told by its words, which
        // can be wrong) only counts where its models are here, or the page
        // itself needs nothing: else it goes the page's way. A French line
        // taken for Spanish asked for es-de (112 MB) and the page waited on it.
        // Another script (an Arabic line) is sure: its pair is asked for.
        let (page, told) = self
            .guessed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        // (the lines, not the page's own guess; "most": 3/4 before, and on
        // the Windows VM Edge's own "Translate page from French?" card made a
        // French page with an Italian line 5 lines in 8: it waited on it-en)
        let lines = &told[page.is_some() as usize..];
        let clear = lines.iter().filter(|s| **s == fallback).count() * 2 > lines.len();
        let page_runs = clear && !same(fallback) && mt::route(fallback, target).is_some();
        let script = |s: &str| lang::find(s).map(|l| l.script);
        let mut own: Vec<(&str, bool)> = Vec::new();
        let mut usable = |s: &'static str| match own.iter().find(|(o, _)| *o == s) {
            Some((_, ok)) => *ok,
            None => {
                // (a language no model takes into `target` is only kept: it
                // failed the whole page with "no offline model")
                let routed = mt::route(s, target).is_some() || same(s);
                let ok = routed
                    && (!page_runs
                        || same(s)
                        || script(s) != script(fallback)
                        || mt::route(s, target)
                            .is_some_and(|r| r.iter().all(|p| p.missing_bytes() == 0)));
                own.push((s, ok));
                ok
            }
        };
        let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
        for (i, t) in texts.iter().enumerate() {
            let s = match self.source.as_str() {
                lang::AUTO => match lang::sure(t) {
                    Some(s) if usable(s) => s,
                    // certainly another language (a Spanish subtitle on an
                    // English page into Arabic, es-ar not here): never
                    // translated as the page's language (nonsense); kept
                    // as it is, its pair offered (one pair: a line of a
                    // third language, or one no model takes, is only kept)
                    Some(s) if s != fallback && lang::certain(t) == Some(s) => {
                        if let Some(pair) = mt::next(s, target) {
                            let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
                            let (first, lines) = held.get_or_insert((pair, Vec::new()));
                            if std::ptr::eq(*first, pair) {
                                lines.push(t.clone());
                            }
                        }
                        continue;
                    }
                    _ => fallback,
                },
                _ => fallback,
            };
            if same(s) {
                continue;
            }
            match groups.iter_mut().find(|(g, _)| *g == s) {
                Some((_, idx)) => idx.push(i),
                None => groups.push((s, vec![i])),
            }
        }
        if groups.is_empty() && told.iter().all(|s| same(s)) {
            return Err(no_route(fallback, target));
        }
        (groups.into_iter())
            .map(|(s, idx)| {
                let route = mt::route(s, target).ok_or_else(|| no_route(s, target))?;
                Ok((route, idx))
            })
            .collect()
    }

    /// `texts` into `target`, one call; `markup` = extra AI instructions.
    /// Offline, `[[...]]` accent spans can't be placed (no word alignment):
    /// a line drawn wholly in a highlight colour keeps it (that is its own
    /// colour), a highlighted name inside a line is drawn in the line's colour.
    pub fn lines(
        &self,
        texts: &[String],
        target: &str,
        markup: &str,
    ) -> Result<Vec<String>, AiError> {
        let (ai, key) = match &self.via {
            Via::Ai { ai, key } => (ai, key),
            Via::Online => return self.online(texts, target),
            Via::Offline => return self.on_device(texts, target),
        };
        // the per-game glossary's terms of this batch (guided, never forced)
        let mine = super::glossary::store::current().unwrap_or_default();
        let terms = mine.ai_terms(texts, target);
        let markup = &[markup, terms.as_str()]
            .iter()
            .filter(|s| !s.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("\n");
        match ask_ai::translate_lines(ai, key.as_ref(), texts, &self.source, target, markup) {
            // A reply that isn't the array (a chatty model): on-device instead
            // of an error card, when a model exists for these lines.
            Err(AiError::BadResponse(why)) if self.routes(texts, target).is_ok() => {
                crate::log!("[opencircle] AI translation unusable ({why}); on-device instead");
                self.on_device(texts, target)
            }
            done => {
                if let Ok(out) = &done {
                    let missed: usize = (texts.iter().zip(out))
                        .map(|(t, o)| mine.missed(t, o, target).len())
                        .sum();
                    if missed > 0 {
                        crate::log!(
                            "[opencircle] the AI left {missed} glossary term(s) as it chose"
                        );
                    }
                }
                done
            }
        }
    }

    /// Online, else (it failed, or rests after a refusal) on this PC.
    // ponytail: no glossary online (the endpoint takes no instructions); the
    // fallback's offline path still applies it.
    fn online(&self, texts: &[String], target: &str) -> Result<Vec<String>, AiError> {
        match super::online::translate(texts, &self.source, target) {
            Ok(out) => Ok(out),
            Err(why) => {
                crate::log!("[opencircle] online translation failed ({why}); on this PC instead");
                (self.fell_back).store(true, std::sync::atomic::Ordering::Relaxed);
                self.on_device(texts, target)
            }
        }
    }

    /// `texts` into `target` with the on-device model(s): through English
    /// when there is no direct one.
    fn on_device(&self, texts: &[String], target: &str) -> Result<Vec<String>, AiError> {
        let one_shot = self.one_shot;
        self.on_device_with(texts, target, move |t, pair| {
            // (Live never waits to load a model again)
            let got = match one_shot {
                true => mt::translate_retrying(t, pair),
                false => mt::translate(t, pair),
            };
            got.map_err(|e| local_error(pair, e))
        })
    }

    /// `on_device` with `run` = one model over some texts (the helper in the
    /// app; in process in the real-page tests).
    pub(super) fn on_device_with(
        &self,
        texts: &[String],
        target: &str,
        run: impl Fn(&[String], &'static mt::Pair) -> Result<Vec<String>, AiError>,
    ) -> Result<Vec<String>, AiError> {
        // menu words in their menu sense first (`glossed`); the rest to the models
        let mut out: Vec<String> = texts.to_vec();
        let mut rest = Vec::new();
        let mine = super::glossary::store::current();
        for (i, t) in texts.iter().enumerate() {
            // the user's glossary comes before the menu table and the model
            if let Some(w) = mine.as_ref().and_then(|g| g.whole(t, target)) {
                out[i] = w;
                continue;
            }
            match glossed(t, target) {
                Some(g) => out[i] = g,
                None => rest.push(i),
            }
        }
        if rest.is_empty() {
            return Ok(out);
        }
        let texts: Vec<String> = rest.iter().map(|&i| texts[i].clone()).collect();
        let texts = &texts[..];
        let routes = self.routes(texts, target)?;
        let mut pairs = routes.iter().flat_map(|(r, _)| r);
        if let Some(pair) = pairs.find(|p| p.missing_bytes() > 0) {
            *self.missing.lock().unwrap_or_else(|e| e.into_inner()) = Some(pair);
            return Err(AiError::NotDownloaded {
                source: pair.source,
                target: pair.target,
            });
        }
        text_reading::keep_warm();
        {
            let mut used = self.used.lock().unwrap_or_else(|e| e.into_inner());
            for p in routes.iter().flat_map(|(r, _)| r) {
                if !used.iter().any(|u| std::ptr::eq(*u, *p)) {
                    used.push(p);
                }
            }
        }
        // a text in no route is in the target already: echoed, not redrawn
        for (route, idx) in routes {
            let part: Vec<String> = idx.iter().map(|&i| texts[i].clone()).collect();
            let idx = idx.into_iter().map(|i| rest[i]);
            let part = by_sentence(&part, |src| through(src, &route, target, &run))?;
            for (i, t) in idx.into_iter().zip(part) {
                out[i] = t;
            }
        }
        Ok(out)
    }
}

/// Sentences through `route` (`whole`), their footnote marks, key hints and
/// counters kept out of the model and put back (`footnotes`, `shield`).
pub(super) fn through(
    src: &[String],
    route: &[&'static mt::Pair],
    target: &str,
    run: impl Fn(&[String], &'static mt::Pair) -> Result<Vec<String>, AiError>,
) -> Result<Vec<String>, AiError> {
    let mine = super::glossary::store::current().unwrap_or_default();
    through_with(&mine, src, route, target, run)
}

/// `through` with the glossary given.
pub(super) fn through_with(
    mine: &super::Glossary,
    src: &[String],
    route: &[&'static mt::Pair],
    target: &str,
    run: impl Fn(&[String], &'static mt::Pair) -> Result<Vec<String>, AiError>,
) -> Result<Vec<String>, AiError> {
    let (bodies, marks): (Vec<String>, Vec<String>) =
        src.iter().map(|s| footnotes(&unvowelled(s))).unzip();
    let (bodies, kept): (Vec<String>, Vec<_>) = bodies.iter().map(|s| shield(s)).unzip();
    // the user's glossary: each term is a number the model copies, put back
    // after (a lost number: that line again without, its terms fixed up);
    // before `names_kept` can touch a term, which it never sees as a name
    let applied: Vec<_> = bodies.iter().map(|b| mine.apply(b, target)).collect();
    let sent: Vec<String> = applied.iter().map(|a| a.text.clone()).collect();
    let mut out = whole(&sent, route, target, &run)?;
    let lost: Vec<usize> = (0..out.len())
        // (a line the guards gave up on, "made up" without its numbers, counts as lost)
        .filter(|&i| {
            !applied[i].is_empty()
                && (out[i] == sent[i] || super::glossary::restore(&out[i], &applied[i]).is_none())
        })
        .collect();
    if !lost.is_empty() {
        let plain: Vec<String> = lost.iter().map(|&i| bodies[i].clone()).collect();
        for (&i, p) in lost.iter().zip(whole(&plain, route, target, &run)?) {
            // (echoed: the source stays, as below)
            out[i] = match p == bodies[i] {
                true => sent[i].clone(),
                false => applied[i].fix(&p),
            };
        }
    }
    for i in 0..out.len() {
        if out[i] != sent[i] {
            out[i] =
                super::glossary::restore(&out[i], &applied[i]).unwrap_or_else(|| out[i].clone());
        }
    }
    let out = (out.iter().zip(&sent).zip(src).zip(&kept))
        // kept as it was: the source, its counters as they were
        .map(|(((t, b), s), k)| {
            if t == b {
                footnotes(s).0
            } else {
                unshield(t, k)
            }
        });
    Ok(out.zip(marks).map(|(t, m)| t + &m).collect())
}

/// `s` without Arabic vowel marks and tatweel: the offline models don't read
/// them (14 fully voweled lines: COMET 0.75 with, 0.86 without; plain text
/// 0.8526 / 0.8524), so the model never sees them.
fn unvowelled(s: &str) -> String {
    (s.chars())
        .filter(|c| !matches!(c, '\u{64B}'..='\u{652}' | '\u{670}' | '\u{640}'))
        .collect()
}

/// `src` (sentences) through the models of `route` in turn. Through
/// English, a phrase the first model gave back unchanged ("40 langues",
/// "Pothos, Epipremnum", noise) never goes on to the next, which makes
/// something up from words it doesn't know ("40 langues" -> "إيان غوس 40"); a
/// single plain word may be English already ("Text", "Chat": German and
/// French write them so) and goes on. An output that is the source again or
/// made up (`made_up`) keeps the original.
fn hops(
    src: &[String],
    route: &[&'static mt::Pair],
    target: &str,
    run: impl Fn(&[String], &'static mt::Pair) -> Result<Vec<String>, AiError>,
) -> Result<Vec<String>, AiError> {
    let mut t = src.to_vec();
    // Not in the source's script at all (Latin noise on an Arabic page): an
    // Arabic model makes words up from it ("LILI" -> "LOLI"); it stays as is.
    let script = lang::find(route[0].source).map_or(Script::Latin, |l| l.script);
    let foreign = |s: &str| {
        script != Script::Latin
            && s.chars().any(char::is_alphabetic)
            && !s.chars().any(|c| script.has(c))
    };
    let mut on: Vec<usize> = (0..t.len()).filter(|&i| !foreign(&src[i])).collect();
    for (k, pair) in route.iter().enumerate() {
        let sent: Vec<String> = on.iter().map(|&i| t[i].clone()).collect();
        if sent.is_empty() {
            break;
        }
        for (&i, r) in on.iter().zip(run(&sent, pair)?) {
            t[i] = in_digits(&t[i], &r, pair.target);
        }
        // (German writes every noun capitalised: its labels go as they are)
        if k == 0 && script == Script::Latin && pair.source != "de" {
            lowered(src, &mut t, &on, pair, &run)?;
        }
        let one_word = |s: &str| s.split_whitespace().count() == 1 && s.is_ascii();
        on.retain(|&i| !echo(&src[i], &t[i]) || one_word(&src[i]));
    }
    for (s, t) in src.iter().zip(&mut t) {
        *t = names_kept(s, &unquoted(s, t), route[0].source);
        if echo(s, t) || made_up(s, t, target) || spelled_out(s, t, target) {
            *t = s.clone();
        }
    }
    Ok(t)
}

/// A capitalised word of a short label the model kept as a name ("Dragon de
/// Givre" -> "Dragon of Givre", "Chevalier du Givre Éternel" -> "Knight of
/// the Eternal Givre"): the label is sent again with its words in lower case
/// ("givre" -> "frost"), and that is used when the word is gone, in Title
/// Case again where the source was. A real name stays in both ("le chevalier
/// Aldric"): the first answer is kept.
fn lowered(
    src: &[String],
    t: &mut [String],
    on: &[usize],
    pair: &'static mt::Pair,
    run: impl Fn(&[String], &'static mt::Pair) -> Result<Vec<String>, AiError>,
) -> Result<(), AiError> {
    let caps = |s: &str| -> Vec<String> {
        (s.split_whitespace().skip(1))
            .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()))
            .filter(|w| w.chars().count() >= 4 && w.starts_with(char::is_uppercase))
            .filter(|w| w.chars().any(char::is_lowercase))
            .map(str::to_lowercase)
            .collect()
    };
    // the word itself, or (into Arabic) written in Arabic letters
    let has = |out: &str, w: &str| {
        (out.split(|c: char| !c.is_alphabetic())).any(|o| {
            o.to_lowercase() == w
                || (o.chars().any(|c| Script::Arabic.has(c))
                    && consonants(w).len() >= 3
                    && consonants(o) == consonants(w))
        })
    };
    let again: Vec<usize> = (on.iter().copied())
        .filter(|&i| src[i].split_whitespace().count() <= 6)
        .filter(|&i| caps(&src[i]).iter().any(|w| has(&t[i], w)))
        .collect();
    if again.is_empty() {
        return Ok(());
    }
    let low = |s: &str| -> String {
        let mut words = s.split(' ');
        let first = words.next().unwrap_or_default().to_string();
        let rest = words.map(|w| match w.chars().any(char::is_lowercase) {
            true => w.to_lowercase(),
            false => w.to_string(), // "FPS", "UI"
        });
        std::iter::once(first)
            .chain(rest)
            .collect::<Vec<_>>()
            .join(" ")
    };
    let sent: Vec<String> = again.iter().map(|&i| low(&src[i])).collect();
    for (&i, r) in again.iter().zip(run(&sent, pair)?) {
        // fewer of them kept (a word English has too stays: "Dragon de
        // Givre" -> "frost dragon")
        let kept = |out: &str| caps(&src[i]).iter().filter(|w| has(out, w)).count();
        if kept(&r) >= kept(&t[i]) {
            continue;
        }
        // Title Case: every word of 4+ letters capitalised
        let title = (src[i].split_whitespace())
            .filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 4)
            .all(|w| w.starts_with(char::is_uppercase));
        t[i] = match title {
            true => (r.split(' '))
                .map(|w| match w.chars().count() >= 4 {
                    true => upper_first(w),
                    false => w.to_string(),
                })
                .collect::<Vec<_>>()
                .join(" "),
            false => upper_first(&r),
        };
    }
    Ok(())
}

/// Number words, 2 to 12, of the languages models write into (one row per
/// number; `/` = other forms).
const NUMBER_WORDS: [(&str, &str); 7] = [
    (
        "en",
        "two three four five six seven eight nine ten eleven twelve",
    ),
    (
        "fr",
        "deux trois quatre cinq six sept huit neuf dix onze douze",
    ),
    (
        "es",
        "dos tres cuatro cinco seis siete ocho nueve diez once doce",
    ),
    (
        "de",
        "zwei drei vier fünf sechs sieben acht neun zehn elf zwölf",
    ),
    (
        "it",
        "due tre quattro cinque sei sette otto nove dieci undici dodici",
    ),
    (
        "pt",
        "dois/duas três quatro cinco seis sete oito nove dez onze doze",
    ),
    (
        "ar",
        "اثنان/اثنين/اثنتين/اثنتان ثلاث/ثلاثة أربع/أربعة خمس/خمسة ست/ستة سبع/سبعة \
         ثماني/ثمانية/ثمان تسع/تسعة عشر/عشرة",
    ),
];

/// `out` (`src` translated into `target`) with a number of `src` the model
/// wrote as a word written in digits again (ru-en: "в течение 8 секунд" ->
/// "for eight seconds", ar-fr: "٣ نقاط" -> "Trois points"; a game's numbers
/// are kept as the screen has them, else `made_up` drops the whole line).
/// Only a number missing from `out`, whose word is in it once.
fn in_digits(src: &str, out: &str, target: &str) -> String {
    let Some((_, row)) = NUMBER_WORDS.iter().find(|(l, _)| *l == target) else {
        return out.to_string();
    };
    let have: Vec<String> = numbers(out).collect();
    let mut out = out.to_string();
    for n in numbers(src) {
        let Some(forms) = (n.parse::<usize>().ok())
            .filter(|k| (2..=12).contains(k) && !have.contains(&n))
            .and_then(|k| row.split_whitespace().nth(k - 2))
        else {
            continue;
        };
        // the word itself, any case, or (Arabic) after a joined "و", "ب",
        // "ل": where the number word starts in it
        let at = |w: &str| {
            let low = w.to_lowercase();
            (["", "و", "ب", "ل"].iter())
                .find(|p| (forms.split('/')).any(|f| low.strip_prefix(**p) == Some(f)))
                .map(|p| p.len())
        };
        let words: Vec<std::ops::Range<usize>> = (word_runs(&out).into_iter())
            .filter_map(|r| at(&out[r.clone()]).map(|p| r.start + p..r.end))
            .collect();
        if let [r] = &words[..] {
            out.replace_range(r.clone(), &n);
        }
    }
    out
}

/// Where the words (runs of letters) of `s` are.
fn word_runs(s: &str) -> Vec<std::ops::Range<usize>> {
    let mut runs = Vec::new();
    let mut start = None;
    for (i, c) in s.char_indices().chain([(s.len(), ' ')]) {
        match (c.is_alphabetic(), start) {
            (true, None) => start = Some(i),
            (false, Some(a)) => {
                runs.push(a..i);
                start = None;
            }
            _ => {}
        }
    }
    runs
}

/// Quotes and brackets the model added ("إنبعاث التنين في \"جيفر\"" for "Le
/// Réveil du Dragon de Givre"): a sign the source doesn't have is dropped.
fn unquoted(src: &str, out: &str) -> String {
    let added = |c: char| "\"“”«»„()".contains(c) && !src.contains(c);
    let t: String = out.chars().filter(|c| !added(*c)).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A name the model only wrote in the target's letters ("Lyra" -> "لايرا",
/// "Aldric" -> "ألدريك"): a short label of capitalised words whose
/// consonants are the output's. Names stay as they are (an erase over the
/// art behind a speaker's name left the old letters showing under the new).
// ponytail: Arabic letters only (the offline targets in another script are
// Arabic); a table per script for more.
pub(super) fn spelled_out(src: &str, out: &str, target: &str) -> bool {
    // (a speaker's name in quotes: "“Camille”")
    let words: Vec<&str> = (src.split_whitespace())
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .collect();
    let named = !words.is_empty()
        && words.len() <= 3
        && (words.iter())
            .all(|w| w.starts_with(char::is_uppercase) && w.chars().all(char::is_alphabetic));
    if !named || lang::find(target).map(|l| l.script) != Some(Script::Arabic) {
        return false;
    }
    let s = consonants(src);
    s.len() >= 2 && s == consonants(out)
}

/// `out` with the names of the sentence `src` (in `source`) as `src` writes
/// them: a capitalised word inside a sentence of small words ("A antiga
/// guardiã do farol, Irene, fala de uma") that the model wrote in Arabic
/// letters ("ايرين") or with an accent of its own ("d'Irène"). Not German
/// (its nouns are capitalised) nor a Title Case label.
fn names_kept(src: &str, out: &str, source: &str) -> String {
    let words: Vec<&str> = src.split_whitespace().collect();
    // (a word of 4 letters or more after the first in small letters)
    let sentence = (words.iter().skip(1))
        .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()))
        .any(|w| w.chars().count() >= 4 && w.starts_with(char::is_lowercase));
    // ponytail: lines of 16 words at most (a game's quest line, a label; a
    // web page's paragraph keeps the model's "جوبيتر"); a per-game name list
    // (the glossary) decides better
    let latin = lang::find(source).map(|l| l.script) == Some(Script::Latin);
    if source == "de" || !sentence || !latin || words.len() > 16 {
        return out.to_string();
    }
    let names: Vec<&str> = (1..words.len())
        .filter(|&i| !words[i - 1].ends_with(['.', '!', '?', ':']))
        .map(|i| words[i].trim_matches(|c: char| !c.is_alphabetic()))
        .filter(|w| {
            let mut c = w.chars();
            w.chars().count() >= 3
                && c.next().is_some_and(char::is_uppercase)
                && c.all(char::is_lowercase)
        })
        .collect();
    let plain = |w: &str| -> String { w.chars().map(lang::plain).collect() };
    let mut out = out.to_string();
    for name in names {
        let spelled = |w: &str| {
            let arabic = w.chars().all(|c| Script::Arabic.has(c));
            (w != name && plain(w) == plain(name))
                || (arabic && consonants(name).len() >= 2 && consonants(w) == consonants(name))
        };
        let runs: Vec<std::ops::Range<usize>> = (word_runs(&out).into_iter())
            .filter(|r| spelled(&out[r.clone()]))
            .collect();
        for r in runs.into_iter().rev() {
            out.replace_range(r, name);
        }
    }
    out
}

/// The consonants of a word as a name sounds, Latin or Arabic letters alike
/// ("Lyra" and "لايرا": l r; "Givre" and "جيفر": g f r), doubles once: how a
/// name written in another script is told.
fn consonants(text: &str) -> Vec<char> {
    let latin = |c: char| match lang::plain(c) {
        'c' | 'q' | 'k' => Some('k'),
        'j' | 'g' => Some('g'),
        'v' | 'f' => Some('f'),
        'p' | 'b' => Some('b'),
        'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'w' | 'h' => None,
        c if c.is_alphabetic() && Script::Latin.has(c) => Some(c),
        _ => None,
    };
    let arabic = |c: char| {
        const FROM: &str = "بتثجخدذرزسشصضطظغفقكلمنپگڤ";
        const TO: &str = "bttgkddrzsssdtzgfkklmnbgf";
        FROM.chars()
            .position(|f| f == c)
            .and_then(|i| TO.chars().nth(i))
    };
    let mut v: Vec<char> = (text.chars())
        .filter_map(|c| latin(c).or_else(|| arabic(c)))
        .collect();
    v.dedup();
    v
}

/// `hops`, and a long sentence it kept as it was (a stock phrase, a number
/// lost: fr-ar left half a Wikipedia paragraph in French) or cut short (under
/// half its length: Marian drops the last clauses of a long input) tried
/// again in two halves, cut at the comma nearest its middle; the halves are
/// used when both translate.
fn whole(
    src: &[String],
    route: &[&'static mt::Pair],
    target: &str,
    run: impl Fn(&[String], &'static mt::Pair) -> Result<Vec<String>, AiError>,
) -> Result<Vec<String>, AiError> {
    let mut out = hops(src, route, target, &run)?;
    let retry: Vec<(usize, [String; 2])> = (0..src.len())
        .filter(|&i| {
            let short = out[i].chars().count() * 2 < src[i].chars().count();
            (out[i] == src[i] || short) && src[i].split_whitespace().count() >= 12
        })
        .filter_map(|i| Some((i, cut(&src[i])?)))
        .collect();
    if retry.is_empty() {
        return Ok(out);
    }
    let flat: Vec<String> = retry.iter().flat_map(|(_, h)| h.clone()).collect();
    let got = hops(&flat, route, target, &run)?;
    for ((i, h), t) in retry.iter().zip(got.chunks(2)) {
        if t.iter().zip(h).all(|(t, s)| t != s) {
            out[*i] = t.join(" ");
        }
    }
    Ok(out)
}

/// Windows OCR (the user's Windows language, Latin) shown a page in another
/// script (Arabic) reads it as noise: "d-l.-lss '4.3.1>-0-11 a-LI.>I-LII".
/// True when under 60 % of what it read (of 10 tokens or more) are words:
/// letters only (an apostrophe or hyphen inside), lower case, Title or CAPS.
/// Measured on 7 real pages (Edge, Win10 VM): French, German, Spanish,
/// English pages 0.84-0.97; the Arabic Wikipedia page 0.32.
pub(super) fn misread(lines: &[TextBlock]) -> bool {
    let (tokens, words) = word_count(lines);
    tokens >= 10 && words * 10 < tokens * 6
}

/// Tokens (of 2+ letters or digits) in `lines`, and how many are words.
fn word_count(lines: &[TextBlock]) -> (usize, usize) {
    let word = |t: &str| {
        let t = t.trim_matches(|c: char| "([{\"'«».,:;!?)]}".contains(c));
        let parts: Vec<&str> = t.split(['\'', '’', '-']).collect();
        let letters: String = parts.concat();
        parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(char::is_alphabetic))
            && (letters.chars().all(char::is_lowercase)
                || letters.chars().all(char::is_uppercase)
                || letters.chars().skip(1).all(char::is_lowercase))
    };
    let tokens: Vec<&str> = (lines.iter())
        .flat_map(|l| l.text.split_whitespace())
        .filter(|w| w.chars().filter(|c| c.is_alphanumeric()).count() >= 2)
        .collect();
    (tokens.len(), tokens.iter().filter(|t| word(t)).count())
}

/// Of a `misread` page, the lines Windows OCR (reading `language`) read
/// well (`text_reading::system::read_well`: real words; #169, "all" and "lal" passed
/// as words) or an address (the browser's address bar: dropped, the tabs
/// above it were not known as chrome on an Arabic page on Windows), and
/// their boxes: the second reader leaves them alone.
pub(crate) fn words_read(
    lines: Vec<TextBlock>,
    language: Option<&str>,
) -> (Vec<TextBlock>, Vec<[f32; 4]>) {
    let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
    let well = text_reading::system::read_well(&texts, language);
    let keep: Vec<TextBlock> = (lines.into_iter().zip(well))
        .filter(|(l, well)| *well || address(&l.text))
        .map(|(l, _)| l)
        .collect();
    let known = keep.iter().map(|l| l.bounds).collect();
    (keep, known)
}

/// Two reads of one page as one, in reading order: by rows (8 px bands of
/// the line's middle), left to right in a row.
// ponytail: fixed bands; a line straddling two may sort a row early.
pub(crate) fn merged(mut a: Vec<TextBlock>, b: Vec<TextBlock>) -> Vec<TextBlock> {
    a.extend(b);
    let key = |l: &TextBlock| {
        (
            ((l.bounds[1] + l.bounds[3] / 2.0) / 8.0) as i32,
            l.bounds[0],
        )
    };
    a.sort_by(|p, q| {
        let ((pr, px), (qr, qx)) = (key(p), key(q));
        pr.cmp(&qr).then(px.total_cmp(&qx))
    });
    a
}

/// A screen with at most this many lines read by Windows OCR (a game's HUD,
/// menu or banner, not a page of text) is read by PP-OCR too (`reread`):
/// Windows OCR misses serif or glowing game text ("Aplicar", "Restablecer"
/// on a settings menu; Win10 VM) and garbles some ("[kVJQuestgebiét{mzéigeni"
/// for "[V] Questgebiet anzeigen"). The three game screens: 8-17 lines.
pub(super) const SPARSE: usize = 40;

/// A sparse read (`SPARSE`) of a GAME's screen gets PP-OCR's second read; a
/// plain page or app doesn't (3-4 s on the Win10 VM for nothing, W94): the
/// glossary's one decision (`glossary::screen`), asked on this read's lines.
pub(super) fn reread_wanted(lines: &[TextBlock], width: u32, height: u32) -> bool {
    lines.len() <= SPARSE && {
        let seen: Vec<Line> = (lines.iter().cloned())
            .map(|b| to_line(b, width, height))
            .collect();
        super::glossary::screen::frame_is_game(has_address_bar(&seen, height))
    }
}

/// Windows OCR's read of a sparse screen with PP-OCR's (`pp`, the same
/// frame): a garbled line (`garbled`), an accent Windows OCR dropped
/// ("Limite" for "Límite") or an icon it read as a letter ("O Invocation
/// d'Événement") takes PP-OCR's line in its place; text only PP-OCR read
/// (surely, >= 0.8) is added. The rest stays Windows OCR's (it reads a star
/// "4*" where PP-OCR drops it).
pub(super) fn reread(win: Vec<TextBlock>, pp: Vec<TextBlock>) -> Vec<TextBlock> {
    let overlap = |a: &[f32; 4], b: &[f32; 4]| {
        let ox = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
        let oy = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
        // (Windows OCR's boxes of a serif menu sat ~20 px above PP-OCR's:
        // "• Atacar" and "Atacar" were both kept, and both drawn)
        ox > 0.5 * a[2].min(b[2]) && oy > 0.3 * a[3].min(b[3])
    };
    let key = |t: &str| -> String {
        (t.chars().filter(|c| c.is_alphanumeric()))
            .map(lang::plain)
            .collect()
    };
    let accents = |t: &str| {
        let bare = |c: &char| lang::plain(*c) == c.to_lowercase().next().unwrap_or(*c);
        t.chars().filter(|c| !bare(c)).count()
    };
    let sure = |p: &TextBlock| p.confidence >= 0.8;
    let mut used = vec![false; pp.len()];
    let mut out = Vec::new();
    for w in win {
        let mine: Vec<usize> = (0..pp.len())
            .filter(|&i| overlap(&w.bounds, &pp[i].bounds))
            .collect();
        // its line in PP-OCR's read: the longest sure one over it (an icon
        // beside it may be read on its own: "10l")
        let best = (mine.iter().copied())
            .filter(|&i| sure(&pp[i]))
            .max_by_key(|&i| key(&pp[i].text).chars().count());
        let better = best.filter(|&i| {
            let p = &pp[i];
            let (kw, kp) = (key(&w.text), key(&p.text));
            // the icon before or after the text, read as one letter
            let icon = kw.chars().count() == kp.chars().count() + 1
                && (kw.ends_with(&kp) || kw.starts_with(&kp));
            // a different reading PP-OCR is quite sure of, the line's most:
            // Windows OCR misread game fonts without a sign of it ("Sammter
            // der Sterne", "G61em", "Meil/eur tour", "0:49.172" for
            // "0:49.112"; the corpus, Win10 VM); the same letters stay
            // Windows OCR's (its "4*" star)
            let surer =
                kw != kp && p.confidence >= 0.9 && kp.chars().count() * 5 >= kw.chars().count() * 4;
            garbled(&w.text) || icon || surer || (kw == kp && accents(&p.text) > accents(&w.text))
        });
        mine.iter().for_each(|&i| used[i] = true);
        out.push(better.map_or(w, |i| pp[i].clone()));
    }
    let new = (pp.into_iter().zip(used)).filter(|(p, used)| !used && sure(p));
    merged(out, new.map(|(p, _)| p).collect())
}

/// A line Windows OCR garbled: a sign no word has inside a word ("$", "{"),
/// a letter none of the Latin languages here writes ("å" for "á":
/// "Gråficos"), a digit between letters ("Sincronizaci6n"), or a capital
/// after a small letter inside a word ("kVJQuestgebiét").
pub(super) fn garbled(text: &str) -> bool {
    text.split_whitespace().any(|w| {
        let c: Vec<char> = w.chars().collect();
        let inner = |i: usize| i > 0 && i + 1 < c.len();
        let letter = |i: usize| c[i].is_alphabetic();
        let word = c.iter().any(|c| c.is_alphabetic());
        (0..c.len()).any(|i| {
            (word && "$€{}\\~^<>_".contains(c[i]))
                || "åÅøØ".contains(c[i])
                || (inner(i) && c[i].is_ascii_digit() && letter(i - 1) && letter(i + 1))
                || (inner(i) && c[i].is_uppercase() && c[i - 1].is_lowercase() && letter(i + 1))
        })
    })
}

/// `out` is `src` again (case, spaces and punctuation aside).
fn echo(src: &str, out: &str) -> bool {
    let key = |s: &str| -> String {
        (s.chars().filter(|c| c.is_alphanumeric()))
            .flat_map(char::to_lowercase)
            .collect()
    };
    key(src) == key(out)
}

/// An offline output that isn't a translation of `src` (Marian makes things
/// up from what it can't read): a loop ("- - - - -", "Ül-jjjjjjjjj"), far
/// longer than the source, a short label grown into a sentence, most of a
/// long sentence lost, a label's number lost or made up, letters of another
/// script than the target's, a symbol the source didn't have.
fn made_up(src: &str, out: &str, target: &str) -> bool {
    let words = |s: &str| s.split_whitespace().count();
    let repeats = |s: &str| {
        let chars: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
        // syllables joined by hyphens count as words: ar-en on the Win10 VM,
        // "The sun of the yahoo-hoo-hoo-hoo-hoo-hoo!"
        let tokens: Vec<&str> = (s.split(|c: char| c.is_whitespace() || c == '-'))
            .map(|t| t.trim_matches(|c: char| !c.is_alphanumeric()))
            .filter(|t| !t.is_empty())
            .collect();
        let run = |n: usize, same: &dyn Fn(usize) -> bool| {
            (1..n).fold((1, 1), |(best, cur), i| {
                let cur = if same(i) { cur + 1 } else { 1 };
                (best.max(cur), cur)
            })
        };
        let (c, _) = run(chars.len(), &|i| chars[i] == chars[i - 1]);
        let (t, _) = run(tokens.len(), &|i| tokens[i] == tokens[i - 1]);
        (c, t)
    };
    let ((sc, st), (oc, ot)) = (repeats(src), repeats(out));
    // a word that is one syllable over and over ("hoohoohoo", "lalalala")
    // the source didn't have
    let chant = |w: &str| {
        let c: Vec<char> = w.chars().flat_map(char::to_lowercase).collect();
        (2..=4).any(|n| {
            c.len() >= 3 * n && c.len().is_multiple_of(n) && (n..c.len()).all(|i| c[i] == c[i - n])
        })
    };
    let chanted = (out.split(|c: char| !c.is_alphabetic()))
        .any(|w| chant(w) && !src.split(|c: char| !c.is_alphabetic()).any(chant));
    let looped = (oc >= 6 && oc > sc + 2) || (ot >= 4 && ot > st + 1) || chanted;
    let (sn, on) = (src.chars().count(), out.chars().count());
    let long = on > 3 * sn + 15 || (words(src) <= 3 && words(out) > 2 * words(src) + 2);
    // numbers: Arabic-Indic digits are the same numbers
    let digits = |s: &str| -> String {
        s.chars()
            .map(|c| match c {
                '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
                '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
                c if c.is_ascii_digit() => c,
                _ => ' ',
            })
            .collect()
    };
    let (sd, od) = (digits(src), digits(out));
    // a number of its own ("40", "1:47", "(1894)"), not digits in a word
    // OCR mangled ("tech07" for "techo")
    let numbers = (src.split_whitespace())
        .filter(|w| !w.chars().any(char::is_alphabetic))
        .flat_map(|w| {
            digits(w)
                .split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>()
        });
    // in a sentence numbers move between digits and words ("deux cents" ->
    // "200"): they judge labels and short phrases only
    let label = words(src) <= 12;
    let number_lost = label && numbers.into_iter().any(|n| !od.contains(&n));
    let number_new = label && od.split_whitespace().any(|n| !sd.contains(n));
    // most of a sentence gone: Marian cut it short, or gave a stock phrase
    // instead (fr-ar: "( انظر الفقرة في مستهل المقالة . )" for 22 words; fr-es:
    // "Usted Elige un" for "Vous lisez un « article de qualité » labellisé en 2021");
    // by words and letters: German menus are short in words ("Faire un don
    // Créer un compte Se connecter" -> "Spenden Registrieren Einloggen")
    let lost = words(src) >= 6 && words(out) * 5 < words(src) * 2 && on * 5 < sn * 2;
    let script = lang::find(target).map_or(Script::Latin, |l| l.script);
    let letters: Vec<char> = out.chars().filter(|c| c.is_alphabetic()).collect();
    let foreign = match script {
        // into a Latin language: no letters of a script the source didn't have
        Script::Latin => letters
            .iter()
            .any(|c| !Script::Latin.has(*c) && !src.contains(*c)),
        // (a word kept from the source is no other script: "حد FPS" for
        // "Límite de FPS")
        s => {
            let kept = (out.split_whitespace())
                .filter(|w| src.split_whitespace().any(|v| v == *w))
                .flat_map(|w| w.chars().filter(|c| c.is_alphabetic()))
                .count();
            let own = letters.iter().filter(|c| s.has(**c)).count();
            (own == 0 && !letters.is_empty()) || own * 2 < letters.len() - kept
        }
    };
    // a symbol the source didn't have: "247 langues •v" -> "247 لغة □ ت"
    let common = |c: char| {
        c.is_alphanumeric()
            || c.is_whitespace()
            || c.is_ascii_punctuation()
            || Script::Arabic.has(c)
            || "«»“”‘’„–—…·•".contains(c)
    };
    let symbol = out.chars().any(|c| !common(c) && !src.contains(c));
    // letters strewn as words ("سن ه ه س س ب ن ن ..." from Latin noise)
    let strewn = |s: &str| {
        let t: Vec<&str> = s.split_whitespace().collect();
        let one = t
            .iter()
            .filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() == 1);
        (one.count(), t.len())
    };
    let ((so, _), (oo, ot)) = (strewn(src), strewn(out));
    let strewn = oo >= 4 && oo * 5 >= ot * 2 && oo > so + 2;
    looped || long || lost || number_lost || number_new || foreign || symbol || strewn
}

/// Windows OCR reads the text (#62: a screen in ~0.1-0.3 s, in this
/// process) where `reader` routes to it for its language `tag`
/// (`text_reading::route`: not right-to-left) and `source` is that language or
/// "auto"; else PP-OCR. One-shot and live translate alike (#56, #107).
fn system_reads(reader: TextReader, tag: Option<&str>, source: &str) -> bool {
    let base = |t: &str| {
        t.split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_lowercase()
    };
    text_reading::route(reader, Some(tag)) == text_reading::Source::System
        && (source == lang::AUTO || tag.is_some_and(|t| base(t) == base(source)))
}

impl Real {
    /// "auto": the pair from `source` (the language of Windows OCR's words)
    /// loads while PP-OCR reads the page again (2 cores: a French game
    /// screen's pair loaded after its 4 s read); asked before that read, so
    /// the helper gets it first.
    // ponytail: a page Windows OCR read as noise warms nothing (any of the
    // other scripts' readers may read it); the helper's last winning reader
    // could name it if that cold load ever matters.
    fn warm_before_read(&self, source: Option<&str>) {
        let target = self
            .target
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let (lang::AUTO, Some(target), Some(source)) = (self.source.as_str(), target, source)
            && let Some(pair) = self.to_warm(source, &target)
        {
            Self::send_warm(pair, mt::translate);
        }
    }

    /// The warm-up request, sent here on the calling thread (the pipeline's
    /// own worker, never the UI's) and not on a spawned one: the helper
    /// answers a warm-up at once, so it holds this request before OCR's and
    /// the load overlaps the read. A failure only means a cold first call.
    fn send_warm<R>(pair: &'static mt::Pair, send: impl FnOnce(&[String], &'static mt::Pair) -> R) {
        let _ = send(&[], pair);
    }

    /// Windows OCR's `lines` of a page in another language with their lost
    /// accents back (`accents`; the downloaded pair's tokenizer is the word
    /// list, no pair = as read).
    fn accented(&self, lines: Vec<TextBlock>) -> Vec<TextBlock> {
        let auto = self.source == lang::AUTO;
        let tag = text_reading::system::language();
        accents::restore(lines, auto, tag, |page| {
            let target = self
                .target
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let target = target.as_deref().unwrap_or("en");
            let route = mt::route(page, target).or_else(|| mt::route(page, "en"))?;
            let words = route[0].tokenizer()?;
            Some(Box::new(move |w: &str| {
                let (score, pieces) = words.split(w);
                (score, pieces.into_iter().map(String::from).collect())
            }))
        })
    }

    /// `recognize` without the check for noise.
    fn read_page(&self, rgba: &[u8], width: u32, height: u32) -> Result<Vec<TextBlock>, OcrError> {
        if self.system() {
            let k = *text_reading::system::passes(self.scale, width, height)
                .last()
                .unwrap_or(&1);
            match text_reading::system::recognize(rgba, width, height, k) {
                Ok(lines) if self.source == lang::AUTO && misread(&lines) => {
                    // another script: what it read as words stays (the
                    // address bar, Latin UI), the rest is read again in the
                    // script that suits it (main mode's second reader)
                    crate::log!("[opencircle] Windows OCR read no words: the second reader reads");
                    let (keep, known) = words_read(lines, text_reading::system::language());
                    match text_reading::recognize_except(rgba, width, height, &known, false) {
                        Ok(other) if !other.is_empty() => return Ok(merged(keep, other)),
                        Ok(_) => {
                            crate::log!("[opencircle] no other script read; PP-OCR reads")
                        }
                        Err(e) => {
                            crate::log!("[opencircle] second reader failed ({e}); PP-OCR reads")
                        }
                    }
                }
                // a game's screen: PP-OCR reads it too (no PP-OCR here: as read)
                Ok(lines) if reread_wanted(&lines, width, height) => {
                    self.warm_before_read(lang::guess(lines.iter().map(|l| l.text.as_str())));
                    return Ok(
                        match text_reading::recognize_as(rgba, width, height, &self.source) {
                            Ok(pp) => reread(lines, pp),
                            Err(e) => {
                                crate::log!("[opencircle] no second read of a sparse screen ({e})");
                                lines
                            }
                        },
                    );
                }
                Ok(lines) => return Ok(self.accented(lines)),
                Err(e) => {
                    crate::log!("[opencircle] Windows OCR failed ({e}); PP-OCR reads")
                }
            }
        }
        text_reading::recognize_as(rgba, width, height, &self.source)
    }
}

/// A read that is mostly noise: a page in a script none of the installed
/// readers reads (Arabic or Russian Wikipedia read by PP-OCR's Latin reader:
/// "ConHe4Hag cuctema", "aill agarall"): of 10 lines or more, a quarter read
/// unsurely (confidence < 0.7), and a quarter of the tokens aren't words or
/// under 1 word in 8 is a common word (`lang::common`). Measured (Edge on
/// Win10 1024x768, Firefox on Ubuntu 1920x1440; Latin and English readers
/// only): Arabic pages 43-51 % unsure, 8-9 % common; Russian 39 %, 5 %;
/// French 6 %, 28 %; Windows OCR's reads are all sure.
// ponytail: ratios; the reader's own quality (lines read of the boxes found)
// is the upgrade if a stylised game font ever trips it.
pub(super) fn unreadable(lines: &[TextBlock]) -> bool {
    let unsure = lines.iter().filter(|l| l.confidence < 0.7).count();
    let (tokens, words) = word_count(lines);
    let (all, common) = lang::common(lines.iter().map(|l| l.text.as_str()));
    // noise is Latin letters: a page the Arabic reader read well has no
    // common Latin words either (Ubuntu: the readers were offered over it)
    let letters = lines
        .iter()
        .flat_map(|l| l.text.chars())
        .filter(|c| c.is_alphabetic());
    let (n, latin) = letters.fold((0, 0), |(n, l), c| {
        (n + 1, l + Script::Latin.has(c) as usize)
    });
    // (or: under 1 line in 5 with letters reads as words, `lang::real_lines`,
    // and few common words: the Arabic page at 1280x800 on KDE Wayland was
    // read surely enough to pass the quarter unsure (W18); its reads at both
    // sizes have 1 real line of 20-23, the corpus' Latin battle 6-7 of 21-25)
    let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
    let judged: Vec<bool> = (texts.iter().zip(lang::real_lines(&texts)))
        .filter(|(t, _)| t.chars().any(char::is_alphabetic))
        .map(|(_, r)| r)
        .collect();
    let real = judged.iter().filter(|r| **r).count();
    lines.len() >= 10
        && latin * 2 > n
        && ((unsure * 4 >= lines.len() && (words * 4 < tokens * 3 || common * 8 < all))
            || (real * 5 < judged.len() && common * 8 < all))
}

impl Deps for Real {
    /// Windows OCR alone where it reads the source (~70 ms for a 720p screen
    /// on the VM, against ~1 s with PP-OCR's second read of a game's sparse
    /// screen), and its lines count as read: live translate uses them as they
    /// are. (Read again, each region's crop went through `recognize`, whose
    /// PP-OCR second read took 100-260 ms per crop on the Windows VM and up to
    /// 1.3 s while the game took the CPU, one batch at a time: the slow tail
    /// of "text shown -> drawn". Speed before accuracy in live mode.)
    fn detect(
        &self,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> Result<(Vec<TextBlock>, bool), OcrError> {
        if self.system() {
            let k = *text_reading::system::passes(self.scale, width, height)
                .last()
                .unwrap_or(&1);
            if let Ok(lines) = text_reading::system::recognize(rgba, width, height, k) {
                return Ok((lines, true));
            }
        }
        self.recognize(rgba, width, height).map(|l| (l, true))
    }

    /// "auto": a page read as noise while readers for other scripts are
    /// missing stops here (nothing is drawn); the UI offers them, once.
    fn recognize(&self, rgba: &[u8], width: u32, height: u32) -> Result<Vec<TextBlock>, OcrError> {
        use std::sync::atomic::Ordering::Relaxed;
        let lines = self.read_page(rgba, width, height)?;
        if self.source == lang::AUTO
            && unreadable(&lines)
            && !text_reading::models::other_scripts_files().is_empty()
            && !READERS_ASKED.swap(true, Relaxed)
        {
            crate::log!("[opencircle] the page read as noise: readers for other scripts offered");
            self.readers.store(true, Relaxed);
            return Err(OcrError::Missing("the text reader for this script".into()));
        }
        Ok(lines)
    }

    fn translate(&self, texts: &[String], target: &str) -> Result<Vec<String>, AiError> {
        self.lines(texts, target, MARKUP)
    }

    fn read(&self, texts: &[&str]) {
        if self.source == lang::AUTO {
            let page = lang::guess(texts.iter().copied());
            let sure = texts.iter().filter_map(|t| lang::sure(t));
            *self.guessed.lock().unwrap_or_else(|e| e.into_inner()) =
                (page, page.into_iter().chain(sure).collect());
        }
    }

    /// Offline: the top lines first, quickly (a cloud model gets one call: a
    /// round trip each).
    fn batch(&self) -> usize {
        match self.via {
            Via::Offline | Via::Online => FIRST,
            Via::Ai { .. } => AI_BATCH,
        }
    }

    /// A cloud model: small parts, a few in flight (a call is a round trip
    /// of seconds; one call for the whole page showed nothing until its end).
    fn parallel(&self) -> usize {
        match self.via {
            // (online: one request at a time, politely)
            Via::Offline | Via::Online => 1,
            Via::Ai { .. } => AI_IN_FLIGHT,
        }
    }

    /// Offline: loads the likely first model (English for "auto") in the
    /// helper, which stays warm, while the screen is read.
    fn warm(&self, target: &str) {
        *self.target.lock().unwrap_or_else(|e| e.into_inner()) = Some(target.into());
        if let Some(pair) = self.to_warm(self.source(&[]), target) {
            Self::send_warm(pair, mt::translate);
        }
    }
}

/// The one pair worth warming when the right-click menu opens on `text`
/// (W120): the selection's language (the configured source, else the
/// detected one) -> the main `target`, only when translation is on the device
/// (`offline`), the languages differ and the pair is on disk (`installed`;
/// never a download). `None` = warm nothing.
pub(crate) fn menu_pair(
    text: &str,
    source: &str,
    target: &str,
    offline: bool,
    installed: impl Fn(&'static mt::Pair) -> bool,
) -> Option<&'static mt::Pair> {
    if !offline {
        return None;
    }
    let source = match source {
        lang::AUTO => lang::guess([text])?,
        s => s,
    };
    if lang::find(source)?.code == lang::find(target)?.code {
        return None;
    }
    let pair = mt::route(source, target)?[0];
    installed(pair).then_some(pair)
}

/// The menu opened on `text`: starts `menu_pair`'s warm-up on its own thread
/// (the request waits for the helper to start; the UI never does). A failure
/// only means a cold first translate.
pub(crate) fn warm_for_menu(text: &str, source: &str, target: &str, offline: bool) {
    let pair = menu_pair(text, source, target, offline, |p| p.missing_bytes() == 0);
    if let Some(pair) = pair {
        text_reading::keep_warm();
        std::thread::spawn(move || Real::send_warm(pair, mt::translate));
    }
}

/// Offline MT (Marian) drops or merges sentences of a long input and cuts it
/// at 200 tokens: each text is split into sentences, all of them go in one
/// call, and each text's translations are joined back, so every text gets
/// exactly its own translation, whole.
pub(crate) fn by_sentence(
    texts: &[String],
    translate: impl FnOnce(&[String]) -> Result<Vec<String>, AiError>,
) -> Result<Vec<String>, AiError> {
    let parts: Vec<Vec<String>> = texts.iter().map(|t| sentences(t)).collect();
    let flat: Vec<String> = parts.iter().flatten().cloned().collect();
    let out = translate(&flat)?;
    if out.len() != flat.len() {
        return Err(AiError::BadResponse(format!(
            "expected {} translated sentences, got {}",
            flat.len(),
            out.len()
        )));
    }
    let mut out = out.into_iter();
    Ok(parts
        .iter()
        .map(|p| out.by_ref().take(p.len()).collect::<Vec<_>>().join(" "))
        .collect())
}

/// Sentence ends: `.`, `!`, `?` or `؟` (and a citation mark after it, "planets.[12]",
/// OCR's "Sedna.1131" for "[13]"), then a space and a capital, a letter of a
/// script without case (Arabic, Hebrew: MT dropped every sentence of an
/// Arabic paragraph after the first), a digit, a quote or a bracket; not
/// after an initial or a short abbreviation ("T. Goldsmith", "U.S. Patent",
/// "Dr. Who": a fragment comes back as noise).
/// A sentence longer than [`LONG`] words is cut at its middle comma: Marian
/// translates only the start of a long input (a Wikipedia paragraph whose
/// stops all had citations came back as its first sentence; the rest of the
/// erased paragraph stayed blank).
fn sentences(t: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, _) in t.match_indices(' ') {
        let next = t[i + 1..].chars().next();
        let starts = |n: char| {
            n.is_uppercase()
                || n.is_ascii_digit()
                || ('\u{660}'..='\u{669}').contains(&n)
                || (n.is_alphabetic() && !n.is_lowercase())
                || "\"'(“".contains(n)
        };
        if !next.is_some_and(starts) {
            continue;
        }
        let word = t[start..i].rsplit(' ').next().unwrap_or_default();
        let Some(end) = word.rfind(['.', '!', '?', '؟']) else {
            continue;
        };
        let stop = word[end..].chars().next().map_or(1, char::len_utf8);
        let (body, tail) = (&word[..end], &word[end + stop..]);
        let cite = tail.is_empty()
            || (tail.len() <= 6
                && (tail.starts_with('[') || tail.bytes().all(|b| b.is_ascii_digit())));
        let short =
            word[end..].starts_with('.') && (body.chars().count() <= 2 || body.contains('.'));
        if cite && !short {
            out.push(t[start..i].trim().to_string());
            start = i + 1;
        }
    }
    out.extend(
        Some(t[start..].trim())
            .filter(|r| !r.is_empty())
            .map(String::from),
    );
    out.into_iter().flat_map(|s| halves(&s)).collect()
}

/// `s` without its footnote marks ("cacti,[2]", "French original[c]", OCR's
/// "conditions.[5" and "indoors[ ]"), and the marks: the model never reads
/// them (it garbled them, or a lost "[5" made the whole line look made up
/// and stay English); they are put back after the translation. A mark is
/// `[`, up to 3 digits, lower-case letters or spaces, then `]` or the word's
/// end; "[edit]" and IPA ("[la sug da") are text.
fn footnotes(s: &str) -> (String, String) {
    let (mut body, mut marks) = (String::new(), String::new());
    let mut rest = s;
    while let Some(i) = rest.find('[') {
        let inner = rest[i + 1..]
            .find(|c: char| !(c.is_ascii_digit() || c.is_ascii_lowercase() || c == ' '))
            .unwrap_or(rest.len() - i - 1);
        let tail = &rest[i + 1 + inner..];
        let closed = tail.starts_with(']');
        let ends = tail.is_empty() || tail.starts_with(char::is_whitespace);
        let filled = !rest[i + 1..i + 1 + inner].trim().is_empty();
        if inner <= 3 && (closed || (ends && filled)) {
            let end = i + 1 + inner + usize::from(closed);
            body.push_str(&rest[..i]);
            marks.push_str(&rest[i..end]);
            rest = &rest[end..];
        } else {
            body.push_str(&rest[..=i]);
            rest = &rest[i + 1..];
        }
    }
    if marks.is_empty() {
        return (s.to_string(), marks);
    }
    body.push_str(rest);
    (body.split_whitespace().collect::<Vec<_>>().join(" "), marks)
}

/// Units a game writes right after a number ("450m", "21ms").
const UNITS: &[&str] = &[
    "m", "km", "cm", "mm", "ms", "s", "h", "min", "hp", "mp", "xp", "fps", "kg", "g", "k",
];

/// A game's counter in `word` (brackets and punctuation around it aside):
/// "×10", "4★", "450m"; its number and the counter as written.
fn counter(word: &str) -> Option<(String, String)> {
    let w = word.trim_matches(|c: char| "()[],.;:!?".contains(c));
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let n = match w.strip_prefix('×') {
        Some(n) if digits(n) => n,
        _ => {
            let k = w.find(|c: char| !c.is_ascii_digit())?;
            let (n, rest) = w.split_at(k);
            let unit = UNITS.contains(&rest.to_lowercase().as_str());
            match digits(n) && (matches!(rest, "★" | "☆") || unit) {
                true => n,
                false => return None,
            }
        }
    };
    Some((n.to_string(), w.to_string()))
}

/// Offline, a menu word in its menu sense (`glossary`: "Controles" ->
/// "Controls", not "Checks"), with its counters ("Invoquer ×10" -> "Summon
/// ×10"); the target's own word comes back as it is. `None` = for the model.
fn glossed(text: &str, target: &str) -> Option<String> {
    let label: Vec<&str> = text.split(' ').filter(|w| counter(w).is_none()).collect();
    let g = super::glossary::lookup(&label.join(" "), target)?;
    let mut first = true;
    let words = text.split(' ').filter_map(|w| match counter(w) {
        Some(_) => Some(w),
        None => std::mem::take(&mut first).then_some(g),
    });
    Some(words.collect::<Vec<_>>().join(" "))
}

/// What `shield` took out of a sentence: the key hint it starts with
/// ("[V]") and its counters (number, counter as written).
#[derive(Default)]
struct Shielded {
    hint: String,
    counters: Vec<(String, String)>,
}

/// A key hint a line starts with ("[V] Questgebiet anzeigen", "[E]",
/// "[Space]"): its length with the brackets.
pub(super) fn key_hint(s: &str) -> Option<usize> {
    let k = s.find(']')?;
    (s.starts_with('[') && (2..=8).contains(&k) && s[1..k].starts_with(char::is_uppercase))
        .then_some(k + 1)
}

/// Offline MT changes a game's counters ("Invoquer ×10" -> "اضغط x 10",
/// "4★" dropped, "21ms" -> "21 مترا") and moves a key hint ("[V]
/// Questgebiet anzeigen" -> "اعرض [V] منطقة البحث"): a counter is sent as its
/// bare number (a number the model keeps), a leading key hint not at all,
/// and both are put back after (`unshield`). A counter whose number shows
/// elsewhere in the sentence too is sent as it is.
fn shield(s: &str) -> (String, Shielded) {
    let mut kept = Shielded::default();
    let body = match key_hint(s) {
        Some(k) if !s[k..].trim().is_empty() => {
            kept.hint = s[..k].to_string();
            s[k..].trim_start()
        }
        _ => s,
    };
    // a number in groups of three ("3 482", "1 200 XP") is one counter: the
    // model wrote "- 3.482" for "-3 482"
    // and so is a number with its unit after a space ("1 200 XP", "500 HP":
    // pt-en-ar dropped the "XP")
    let mut words: Vec<String> = Vec::new();
    for w in body.split(' ') {
        let group = w.len() == 3 && w.bytes().all(|b| b.is_ascii_digit());
        let unit = w.len() >= 2 && UNITS.contains(&w.to_lowercase().as_str());
        let number = |p: &str| {
            let d = p.trim_start_matches(['-', '+']).replace(' ', "");
            !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())
        };
        match words.last_mut() {
            Some(p) if unit && number(p) => {
                p.push(' ');
                p.push_str(w);
            }
            Some(p)
                if group
                    && p.rsplit(' ').next().is_some_and(|q| {
                        let d = q.trim_start_matches(['-', '+']);
                        (1..=3).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit())
                    }) =>
            {
                p.push(' ');
                p.push_str(w);
            }
            _ => words.push(w.to_string()),
        }
    }
    let mut out = Vec::new();
    for w in &words {
        let grouped = w.contains(' ').then(|| {
            let c = w.trim_start_matches(['-', '+']).to_string();
            (c.chars().filter(char::is_ascii_digit).collect(), c)
        });
        match grouped.or_else(|| counter(w)) {
            Some((n, c))
                if numbers(&words.join(" ").replace(&c, &n))
                    .filter(|m| *m == n)
                    .count()
                    == 1 =>
            {
                out.push(w.replacen(&c, &n, 1));
                kept.counters.push((n, c));
            }
            _ => out.push(w.to_string()),
        }
    }
    (out.join(" "), kept)
}

/// The standalone numbers of `s` (Arabic-Indic digits as ASCII), in order.
fn numbers(s: &str) -> impl Iterator<Item = String> + '_ {
    let ascii = |c: char| match c {
        '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
        '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
        c => c,
    };
    s.split(move |c: char| !ascii(c).is_ascii_digit())
        .filter(|n| !n.is_empty())
        .map(move |n| n.chars().map(ascii).collect())
}

/// What `shield` took out put back in `out`: the key hint first, each
/// counter where its number is (once), with what the model wrote around it
/// ("x 10", "10 *", "١٠") replaced by the counter. A number the model lost
/// stays lost (`made_up` judges the output).
fn unshield(out: &str, kept: &Shielded) -> String {
    let mut out = out.to_string();
    for (n, c) in &kept.counters {
        let found: Vec<std::ops::Range<usize>> = {
            let ascii = |c: char| match c {
                '\u{0660}'..='\u{0669}' | '\u{06F0}'..='\u{06F9}' => '0',
                c => c,
            };
            let mut runs = Vec::new();
            let mut start = None;
            for (i, ch) in out.char_indices().chain([(out.len(), ' ')]) {
                match (ascii(ch).is_ascii_digit(), start) {
                    (true, None) => start = Some(i),
                    (false, Some(s)) => {
                        runs.push(s..i);
                        start = None;
                    }
                    _ => {}
                }
            }
            runs.into_iter()
                .filter(|r| numbers(&out[r.clone()]).next().as_deref() == Some(n))
                .collect()
        };
        let [r] = &found[..] else { continue };
        let (mut a, mut b) = (r.start, r.end);
        // a sign the model kept or moved next to it: "x 10", "×10", "10★"
        let before = out[..a].trim_end_matches(' ');
        if before.ends_with(['x', 'X', '×']) && c.starts_with('×') {
            a = before.len() - before.chars().last().map_or(0, char::len_utf8);
        }
        let after = &out[b..];
        let sign = after.trim_start_matches(' ');
        if sign.starts_with(['★', '☆', '*']) && c.ends_with(['★', '☆']) {
            b = out.len() - sign.len() + sign.chars().next().map_or(0, char::len_utf8);
        }
        out.replace_range(a..b, c);
    }
    match kept.hint.is_empty() {
        true => out,
        false => format!("{} {out}", kept.hint),
    }
}

/// Words in one offline MT input at most (its 200-token cut is ~130 words;
/// it starts dropping clauses well before that).
const LONG: usize = 45;

/// `s` cut at the comma (or semicolon, colon) nearest its middle until each
/// part has at most [`LONG`] words; a part without one stays whole.
fn halves(s: &str) -> Vec<String> {
    if s.split(' ').count() <= LONG {
        return vec![s.to_string()];
    }
    match cut(s) {
        Some(h) => h.iter().flat_map(|p| halves(p)).collect(),
        None => vec![s.to_string()],
    }
}

/// `s` cut at the comma (or semicolon, colon; else before a bracket)
/// nearest its middle, each part 3 words or more ("... du centre
/// galactique," has its only comma at the end).
fn cut(s: &str) -> Option<[String; 2]> {
    let mid = s.len() / 2;
    let after = (s
        .match_indices([',', ';', ':', '،', '؛'])
        .map(|(i, c)| i + c.len()))
    .filter(|&i| s[i..].starts_with(' '));
    let before = s.match_indices(" (").map(|(i, _)| i);
    let parts = |i: usize| [s[..i].trim().to_string(), s[i..].trim().to_string()];
    let fair = |p: &[String; 2]| p.iter().all(|p| p.split_whitespace().count() >= 3);
    let best = |at: &mut dyn Iterator<Item = usize>| {
        at.filter(|&i| fair(&parts(i)))
            .min_by_key(|&i| i.abs_diff(mid))
    };
    let i = best(&mut after.into_iter()).or_else(|| best(&mut before.into_iter()))?;
    Some(parts(i))
}

#[derive(Debug)]
pub enum Error {
    Ocr(OcrError),
    Ai(AiError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Ocr(e) => e.fmt(f),
            Error::Ai(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

/// Wall time per stage (goal: total < 1.5 s on a cloud model).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Timings {
    pub ocr: Duration,
    /// Zero when every text came from the cache.
    pub translate: Duration,
    pub render: Duration,
    /// One-shot: when the first translated blocks were ready to show
    /// (`translate_progressively`); zero when nothing was shown early.
    pub first: Duration,
    pub total: Duration,
}

/// One text block on screen, for "click a block -> explanation".
#[derive(Debug, Clone, PartialEq)]
pub struct Translation {
    /// x, y, w, h in frame pixels.
    pub bounds: [f32; 4],
    pub original: String,
    /// Without `[[ ]]`; "" = left as it was (numbers, already in the target
    /// language, or the model returned it unchanged).
    pub translation: String,
}

pub struct Translated {
    /// The frame with every translated block erased and redrawn.
    pub rgba: Vec<u8>,
    pub blocks: Vec<Translation>,
    pub timings: Timings,
    /// Blocks redrawn, and left as they were (busy background, no room).
    pub drawn: Drawn,
    /// Parallel parts only: how many parts failed while the others were
    /// drawn (each logged); their blocks stay as they were (#90: Retry).
    pub failed: usize,
}

/// Translates every text block of an RGBA frame in place. An OCR or AI
/// error returns before anything is drawn (never a half-translated frame).
/// What an offline model's failure says (W116): a model that isn't there
/// stays `Offline` (download it, or set up AI); one that is there but did
/// not load or run is `LocalFailed`. Cheap: the one-shot card checks the
/// files' sha256 itself (Live never does).
pub(crate) fn local_error(pair: &'static mt::Pair, e: OcrError) -> AiError {
    match e {
        OcrError::Missing(_) => AiError::Offline(e.to_string()),
        e => AiError::LocalFailed {
            why: e.detail(),
            pair: (pair.source, pair.target),
        },
    }
}

/// No offline route from `source` into `target`: "already in" when they are
/// the same language (a quiet note), else why not (offers AI).
fn no_route(source: &str, target: &str) -> AiError {
    match (lang::find(source), lang::find(target)) {
        (Some(s), Some(t)) if s.code == t.code => AiError::AlreadyIn(t.code),
        (s, Some(t)) => AiError::NoModel {
            source: s.map_or(lang::AUTO, |s| s.code),
            target: t.code,
        },
        _ => AiError::Offline(mt::unavailable(source, target)),
    }
}

#[cfg(test)]
pub fn translate_frame(
    rgba: &[u8],
    width: u32,
    height: u32,
    target: &str,
    cache: &Cache,
    deps: &(impl Deps + Sync),
) -> Result<Translated, Error> {
    translate_progressively(rgba, width, height, target, cache, deps, |_| {})
}

/// Offline, the first call's sentences: a release-notes page's top 8 came
/// back in ~0.3 s (4 cores). Each next call gets twice as many: every
/// decoding step costs about the same for 1 line or 32 (`mt::BATCH`), so a
/// call per 8 made the page 1.7x slower, doubling 1.1x.
const FIRST: usize = 8;

/// An AI provider's parts: this many sentences each (#90: a free 550B model
/// took 19.7 s for the whole screen and showed it at once), [`AI_IN_FLIGHT`]
/// at a time.
const AI_BATCH: usize = 6;
const AI_IN_FLIGHT: usize = 3;

/// A partial frame is shown at most this often (each is a whole render):
/// the first one at once, then as the rest comes in, then the whole page.
const SHOW_EVERY: Duration = Duration::from_millis(300);

/// `translate_frame`, showing progress (#27): the blocks are translated top
/// of the screen first, [`Deps::batch`] sentences, then twice as many per
/// call, and `shown` gets
/// the frame with what is translated so far (the first part at once, then at
/// most every [`SHOW_EVERY`]), each drawn from the original as the whole page
/// will be, so nothing moves when the rest arrives. A partial frame is drawn
/// on its own thread while the next call runs (the calls wait on the helper
/// or the network), so only the whole page's render adds to the total; a
/// drawer behind skips to the newest part. An error after a partial frame
/// still fails the whole (the caller goes back to the original).
#[cfg(test)]
pub fn translate_progressively(
    rgba: &[u8],
    width: u32,
    height: u32,
    target: &str,
    cache: &Cache,
    deps: &(impl Deps + Sync),
    shown: impl FnMut(&Translated) + Send,
) -> Result<Translated, Error> {
    translate_until(
        rgba,
        width,
        height,
        target,
        cache,
        deps,
        None,
        shown,
        || false,
    )
}

/// `translate_progressively`; `stop() == true` (the overlay closed) starts no
/// more calls and drops the answers that are still on their way. `read`: the lines are
/// already known (the words the user selected, in this frame's pixels): nothing is
/// read, only those lines are translated and drawn back (W112).
#[allow(clippy::too_many_arguments)]
pub fn translate_until(
    rgba: &[u8],
    width: u32,
    height: u32,
    target: &str,
    cache: &Cache,
    deps: &(impl Deps + Sync),
    read: Option<Vec<TextBlock>>,
    mut shown: impl FnMut(&Translated) + Send,
    stop: impl Fn() -> bool + Sync,
) -> Result<Translated, Error> {
    let start = Instant::now();
    check_frame(rgba, width, height)?;
    deps.warm(target);
    let known = read.is_some();
    let found = match read {
        Some(lines) => lines,
        None => deps.recognize(rgba, width, height).map_err(Error::Ocr)?,
    };
    let lines: Vec<Line> = (found.into_iter())
        .filter(|b| known || !cut_off(b, (width, height)))
        .map(|b| to_line(b, width, height))
        .collect();
    // (words the user selected are translated as they are: no field split, no chrome rules)
    let lines = match known {
        true => lines,
        false => split_fields(rgba, width as usize, height as usize, &lines),
    };
    let lines: Vec<Line> = (lines.into_iter())
        .filter(|l| known || !os_watermark(l, (width, height)))
        .collect();
    let ocr = start.elapsed();
    // the glossary applies on a game screen only: decided on what the frame shows
    super::glossary::screen::saw_frame(has_address_bar(&lines, height));
    let blocks = match known {
        true => group_known(&lines),
        false => group_blocks(&without_chrome(lines, height)),
    };
    // repeated names become suggestions (a game screen's, counted in the background)
    super::glossary::suggest::observe(
        (blocks.iter())
            .flat_map(|b| b.lines.iter().map(|l| l.text.clone()))
            .collect(),
    );
    deps.read(&blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>());
    let mut tr = vec![String::new(); blocks.len()];
    let mut timings = Timings {
        ocr,
        ..Timings::default()
    };
    let parts = parts(&blocks, deps.batch(), deps.parallel() > 1);
    let (to_draw, todo) = std::sync::mpsc::channel::<Vec<String>>();
    let (next, halt) = (AtomicUsize::new(0), AtomicBool::new(false));
    let drawn = std::thread::scope(|s| {
        let blocks = &blocks;
        let drawer = s.spawn(move || {
            let mut t = Timings::default();
            // every update is a whole fresh draw of what is translated so far; only the font set
            // (and its warm cache) is shared by the updates and the final frame
            let mut fonts = Fonts::new();
            while let Ok(mut tr) = todo.recv() {
                // behind: only the newest part is worth drawing
                while let Ok(newer) = todo.try_recv() {
                    tr = newer;
                }
                // (selected words: lines drawn in their own spans, a few blocks)
                let partial = draw_in(
                    &mut fonts,
                    rgba,
                    (width, height),
                    target,
                    blocks,
                    &tr,
                    &mut t,
                    known,
                );
                if t.first.is_zero() {
                    t.first = start.elapsed();
                }
                shown(&partial);
            }
            (t, fonts)
        });
        let mut last_shown = None::<Instant>;
        let workers = deps.parallel().clamp(1, parts.len().max(1));
        let (done_tx, done) =
            std::sync::mpsc::channel::<(usize, Duration, Result<Vec<String>, AiError>)>();
        let (parts, stop) = (&parts, &stop);
        for _ in 0..workers {
            let done_tx = done_tx.clone();
            let (next, halt) = (&next, &halt);
            s.spawn(move || {
                loop {
                    let k = next.fetch_add(1, Relaxed);
                    if k >= parts.len() || halt.load(Relaxed) || stop() {
                        break;
                    }
                    let t = Instant::now();
                    let chunk: Vec<Block> = parts[k].iter().map(|&i| blocks[i].clone()).collect();
                    let out = translate_blocks(&chunk, target, cache, deps);
                    if done_tx.send((k, t.elapsed(), out)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(done_tx);
        let (mut failed, mut ok, mut missed) = (None::<AiError>, 0, 0);
        let mut translated = Ok(());
        // in the order the answers arrive (`parts` is top first, a few in flight)
        for (k, took, out) in done {
            if stop() {
                halt.store(true, Relaxed);
                break;
            }
            let out = match out {
                Ok(out) => out,
                // one part of several in flight: its blocks stay as they were
                Err(e) if workers > 1 => {
                    crate::log!("[opencircle] one part of the translation failed: {e}");
                    failed.get_or_insert(e);
                    missed += 1;
                    continue;
                }
                Err(e) => {
                    halt.store(true, Relaxed);
                    translated = Err(Error::Ai(e));
                    break;
                }
            };
            ok += 1;
            timings.translate += took;
            for (&i, t) in parts[k].iter().zip(out) {
                tr[i] = t;
            }
            let last = ok + usize::from(failed.is_some()) >= parts.len();
            if last || last_shown.is_some_and(|at| at.elapsed() < SHOW_EVERY) {
                continue;
            }
            last_shown = Some(Instant::now());
            let _ = to_draw.send(tr.clone());
        }
        // every part failed: nothing to show, the error card as before
        if translated.is_ok()
            && ok == 0
            && let Some(e) = failed.take()
        {
            translated = Err(Error::Ai(e));
        }
        let translated = translated.map(|()| missed);
        drop(to_draw);
        let drawn = drawer.join().expect("the partial frames' drawer");
        translated.map(|failed| (drawn, failed))
    })?;
    let ((drawn, mut fonts), failed) = drawn;
    timings.render = drawn.render;
    timings.first = drawn.first;
    // the final frame: the same whole draw as every update, with everything translated
    let mut out = draw_in(
        &mut fonts,
        rgba,
        (width, height),
        target,
        &blocks,
        &tr,
        &mut timings,
        known,
    );
    timings.total = start.elapsed();
    out.timings = timings;
    out.failed = failed;
    Ok(out)
}

/// The selected words' lines (reading order) as blocks: consecutive lines go on while the gap
/// between them is under one line height, whatever their x (a selection may start mid-line).
fn group_known(lines: &[Line]) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    for l in lines {
        let goes_on = out.last().and_then(|b| b.lines.last()).is_some_and(|p| {
            let gap = l.bounds[1] - (p.bounds[1] + p.bounds[3]);
            gap < p.bounds[3].max(l.bounds[3]) && l.bounds[1] >= p.bounds[1]
        });
        match (goes_on, out.last_mut()) {
            (true, Some(b)) => {
                b.lines.push(l.clone());
                b.text = format!("{} {}", b.text, l.text);
                let [x0, y0] = [b.bounds[0].min(l.bounds[0]), b.bounds[1].min(l.bounds[1])];
                let x1 = (b.bounds[0] + b.bounds[2]).max(l.bounds[0] + l.bounds[2]);
                let y1 = (b.bounds[1] + b.bounds[3]).max(l.bounds[1] + l.bounds[3]);
                b.bounds = [x0, y0, x1 - x0, y1 - y0];
            }
            _ => out.push(Block {
                lines: vec![l.clone()],
                text: l.text.clone(),
                bounds: l.bounds,
            }),
        }
    }
    out
}

/// Each line of each block as a block of its own, its share of the block's translation (the
/// words go to the lines in proportion to their widths: a line holds what its span can).
fn lines_of(blocks: &[Block], tr: &[String]) -> (Vec<Block>, Vec<String>) {
    let (mut out, mut words) = (Vec::new(), Vec::new());
    for (b, t) in blocks.iter().zip(tr) {
        let widths: Vec<f32> = b.lines.iter().map(|l| l.bounds[2]).collect();
        let pieces = match t.trim().is_empty() {
            true => vec![String::new(); b.lines.len()],
            false => split_words(t, &widths),
        };
        for (l, piece) in b.lines.iter().zip(pieces) {
            // a translated block erases EVERY selected span, even one whose share is empty (an
            // invisible mark is drawn there), so no line keeps its original text
            let piece = match piece.is_empty() && !t.trim().is_empty() {
                true => "\u{200B}".to_string(),
                false => piece,
            };
            out.push(Block {
                lines: vec![l.clone()],
                text: l.text.clone(),
                bounds: l.bounds,
            });
            words.push(piece);
        }
    }
    (out, words)
}

/// `text` dealt to `widths.len()` lines, each its share by its width. Words are never cut; a text
/// that writes without spaces (Chinese, Japanese, Thai) or has fewer words than lines is dealt by
/// characters (a mark stays with its letter).
fn split_words(text: &str, widths: &[f32]) -> Vec<String> {
    let all: Vec<&str> = text.split_whitespace().collect();
    if all.len() < widths.len() || text.chars().any(unspaced) {
        return split_chars(text, widths);
    }
    let chars: usize = all.iter().map(|w| w.chars().count() + 1).sum();
    let total: f32 = widths.iter().sum::<f32>().max(1.0);
    let (mut out, mut at, mut used, mut share) = (Vec::new(), 0, 0, 0.0);
    for (k, w) in widths.iter().enumerate() {
        share += w / total;
        let upto = (share * chars as f32).round() as usize;
        let mut line = Vec::new();
        while at < all.len() && (k + 1 == widths.len() || line.is_empty() || used < upto) {
            used += all[at].chars().count() + 1;
            line.push(all[at]);
            at += 1;
        }
        out.push(line.join(" "));
    }
    out
}

/// A letter of a script written without spaces between words (kana, Han, Thai).
fn unspaced(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{0E00}'..='\u{0E7F}')
}

/// A mark that goes with the letter before it (accents, Thai vowels and tones, Arabic points).
// ponytail: a few ranges, not full grapheme segmentation; add unicode-segmentation if a script needs it.
fn mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036F}' | '\u{064B}'..='\u{065F}' | '\u{0E31}'
        | '\u{0E34}'..='\u{0E3A}' | '\u{0E47}'..='\u{0E4E}' | '\u{3099}' | '\u{309A}')
}

/// `text`'s characters (letters with their marks) dealt to the lines in proportion to their
/// widths; every line gets at least one while there are enough.
fn split_chars(text: &str, widths: &[f32]) -> Vec<String> {
    let mut units: Vec<String> = Vec::new();
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        match (mark(c), units.last_mut()) {
            (true, Some(last)) => last.push(c),
            _ => units.push(c.to_string()),
        }
    }
    let (n, lines) = (units.len(), widths.len());
    let total: f32 = widths.iter().sum::<f32>().max(1.0);
    let (mut out, mut from, mut share) = (Vec::new(), 0, 0.0);
    for (k, w) in widths.iter().enumerate() {
        share += w / total;
        let left = lines - k - 1;
        let to = match left {
            0 => n,
            _ => ((share * n as f32).round() as usize)
                .max((from + 1).min(n))
                .min(n.saturating_sub(left).max(from)),
        };
        out.push(units[from..to].concat());
        from = to;
    }
    out
}

/// The original frame with `tr` (one per block, "" = as it was) drawn in, on fonts of its own.
#[cfg(test)]
pub(super) fn draw(
    rgba: &[u8],
    dims: (u32, u32),
    target: &str,
    blocks: &[Block],
    tr: &[String],
    timings: &mut Timings,
    per_line: bool,
) -> Translated {
    let mut fonts = Fonts::new();
    draw_in(
        &mut fonts, rgba, dims, target, blocks, tr, timings, per_line,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_in(
    fonts: &mut Fonts,
    rgba: &[u8],
    (width, height): (u32, u32),
    target: &str,
    blocks: &[Block],
    tr: &[String],
    timings: &mut Timings,
    per_line: bool,
) -> Translated {
    let t = Instant::now();
    let mut out = rgba.to_vec();
    // selected words: each line is drawn in its own span, never over the words beside it
    let lined = per_line.then(|| lines_of(blocks, tr));
    let (drawing, words) = match &lined {
        Some((b, t)) => (b.as_slice(), t.as_slice()),
        None => (blocks, tr),
    };
    let drawn = render_in(
        fonts,
        &mut out,
        width,
        height,
        drawing,
        words,
        is_rtl(target),
        Tweak {
            // one selected word: one block, one line, one word
            selected_word: per_line
                && matches!(blocks, [b] if b.lines.len() == 1
                    && b.text.split_whitespace().count() == 1),
            ..Tweak::default()
        },
    );
    timings.render += t.elapsed();
    Translated {
        rgba: out,
        blocks: translations(blocks, tr),
        // (the ink boxes stay: one per block, where its text was drawn)
        drawn: Drawn {
            rooms: Vec::new(),
            ..drawn
        },
        timings: *timings,
        failed: 0,
    }
}

/// The blocks (indices) in the order they are translated: top of the
/// screen first, in parts of about `batch`, `2 batch`, `4 batch`...
/// sentences (a block is never cut).
fn parts(blocks: &[Block], batch: usize, fixed: bool) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..blocks.len()).collect();
    order.sort_by(|&a, &b| blocks[a].bounds[1].total_cmp(&blocks[b].bounds[1]));
    let mut out: Vec<Vec<usize>> = Vec::new();
    let (mut n, mut size) = (0, batch);
    for i in order {
        if out.is_empty() || n >= size {
            if !out.is_empty() && !fixed {
                size = size.saturating_mul(2);
            }
            out.push(Vec::new());
            n = 0;
        }
        n += sentences(&blocks[i].text).len();
        out.last_mut().expect("just pushed").push(i);
    }
    // each part in reading order (what an AI gets as context)
    out.iter_mut().for_each(|p| p.sort_unstable());
    out
}

pub(crate) fn check_frame(rgba: &[u8], width: u32, height: u32) -> Result<(), Error> {
    if width == 0 || height == 0 || rgba.len() as u64 != width as u64 * height as u64 * 4 {
        return Err(Error::Ocr(OcrError::BadImage(format!(
            "{width}x{height} RGBA needs {} bytes, got {}",
            width as u64 * height as u64 * 4,
            rgba.len()
        ))));
    }
    Ok(())
}

/// A line an edge of the frame cuts through (a page scrolled halfway past
/// it, a panel beside the window's edge; its OCR box within 3 px of the
/// edge): OCR read part of it and the erase finds no background beyond it,
/// so it is left as it is.
pub(crate) fn cut_off(b: &TextBlock, (width, height): (u32, u32)) -> bool {
    let [x, y, w, h] = b.bounds;
    y <= 3.0 || y + h >= height as f32 - 3.0 || x <= 3.0 || x + w >= width as f32 - 3.0
}

/// An address bar's text: `code`, or mostly a path (Edge writes "File"
/// before a local file's: "File C:/oc/trn/ar.html").
fn address(t: &str) -> bool {
    let letters = |w: &str| w.chars().filter(|c| c.is_alphabetic()).count();
    let path: usize = (t.split_whitespace().filter(|w| code_like(w)).map(letters)).sum();
    code(t) || path * 2 > letters(t)
}

/// The lines of a browser's own chrome left out (never translated, never
/// redrawn): the tab strip above its address bar and the rest of the address
/// row. The address bar is the topmost address line (`code`, or mostly a
/// path) in the top quarter of the frame; the tabs are the row of lines
/// right above it, within 2.2 of its heights (Firefox on Ubuntu 0.7, Edge
/// on Windows 1.5; the desktop's clock above Firefox's tabs, 1.6-1.8, is a
/// row higher and stays). Before, tab titles were translated and, read
/// with the tab's icon and close button, garbled ("système wSolar").
// ponytail: the bookmarks bar is left to the page's rules: right under the
// address row a page's own header looks the same (Wikipedia's logo, search).
pub(super) fn without_chrome(lines: Vec<Line>, height: u32) -> Vec<Line> {
    let mid = |l: &Line| l.bounds[1] + l.bounds[3] / 2.0;
    let bars = address_bars(&lines, height);
    let chrome = |l: &Line| {
        let m = mid(l);
        bars.iter().any(|&(top, h, tabs)| {
            (m > top - 2.2 * h && m < top && m > tabs - 0.6 * l.bounds[3])
                || (m >= top && m < top + h)
        })
    };
    let (kept, left): (Vec<Line>, Vec<Line>) = lines.into_iter().partition(|l| !chrome(l));
    if left.len() > 1 {
        crate::log!(
            "[opencircle] translate: {} lines of the browser's tabs and address row left as they are",
            left.len()
        );
    }
    kept
}

/// The frame shows a browser's address bar (`address_bars`): not a game's
/// screen (`glossary::screen`).
pub(super) fn has_address_bar(lines: &[Line], height: u32) -> bool {
    !address_bars(lines, height).is_empty()
}

/// Per address line (a window title behind may read as one too): its top,
/// its height and the lowest row of the band of lines above it (the tabs).
fn address_bars(lines: &[Line], height: u32) -> Vec<(f32, f32, f32)> {
    let mid = |l: &Line| l.bounds[1] + l.bounds[3] / 2.0;
    (lines.iter())
        .filter(|l| l.bounds[1] < height as f32 / 4.0 && address(&l.text))
        .map(|b| {
            let [_, top, _, h] = b.bounds;
            let above = |l: &&Line| mid(l) > top - 2.2 * h && mid(l) < top;
            let tabs = (lines.iter().filter(above))
                .map(mid)
                .fold(f32::MIN, f32::max);
            (top, h, tabs)
        })
        .collect()
}

/// The OS's activation watermark ("Activate Windows" / "Go to Settings to
/// activate Windows.", in the Windows language): in the frame's bottom-right
/// corner, drawn by the system over every window, no text of the page. Left
/// out like the browser's chrome (never translated, never redrawn); #31.
// ponytail: the Windows watermark only, in its main languages; a table per
// OS message if others (test mode, evaluation copy) are ever reported.
fn os_watermark(l: &Line, (width, height): (u32, u32)) -> bool {
    const TEXTS: &[&str] = &[
        "activate windows",
        "go to settings to activate windows",
        "activer windows",
        "accédez aux paramètres pour activer windows",
        "windows aktivieren",
        "activar windows",
        "ativar o windows",
        "تنشيط windows",
        "windows الانتقال إلى الإعدادات لتنشيط",
    ];
    let [x, y, w, h] = l.bounds;
    let corner = x + w / 2.0 > 0.55 * width as f32 && y + h / 2.0 > 0.6 * height as f32;
    let text = l.text.trim().trim_end_matches('.').to_lowercase();
    corner && TEXTS.iter().any(|t| text.starts_with(t))
}

/// An OCR box hugs the ink; `render`'s erase wants the line's box (it reads
/// the background just inside the edge), so pad it like a layout line box:
/// 15% of the height above and below, 10% left and right, inside the frame.
pub(crate) fn to_line(b: TextBlock, width: u32, height: u32) -> Line {
    let [x, y, w, h] = b.bounds;
    let (x0, y0) = ((x - 0.1 * h).max(0.0), (y - 0.15 * h).max(0.0));
    let x1 = (x + w + 0.1 * h).min(width as f32);
    let y1 = (y + h + 0.15 * h).min(height as f32);
    Line {
        bounds: [x0, y0, x1 - x0, y1 - y0],
        text: game_read(&b.text),
    }
}

/// A game's counters as OCR misreads them, put right: Windows OCR reads a
/// star as "*" ("objet 4* ou") and a multiplier as letters ("Invoquer xl",
/// "Invoquer XIO" for "×1", "×10"; the model then said "Invoking XIO").
/// A multiplier is x or × then digits, with l I | read for 1 and O o for 0:
/// a lower-case x or ×, a real digit, or two marks or more ("XL", a Roman
/// "XI" and the word "Xo" stay).
pub(super) fn game_read(text: &str) -> String {
    let words: Vec<String> = (text.split(' '))
        .enumerate()
        .map(|(i, w)| {
            // a level's "3" read by the Cyrillic reader as "З" ("УРОВЕНЬ З"):
            // never a word after the first (Ukrainian "з" is, in lower case)
            if w == "З" && i > 0 {
                return "3".to_string();
            }
            let mut c = w.chars();
            let digits: String = c.clone().skip(1).collect();
            match c.next() {
                Some(x @ ('x' | 'X' | '×')) if !digits.is_empty() => {
                    let read: String = (digits.chars())
                        .map(|d| match d {
                            'l' | 'I' | '|' => '1',
                            'O' | 'o' => '0',
                            d => d,
                        })
                        .collect();
                    let sure = x != 'X'
                        || digits.chars().any(|d| d.is_ascii_digit())
                        || digits.chars().count() >= 2 && digits.ends_with(['O', 'o']);
                    let number = read.chars().all(|d| d.is_ascii_digit()) && !read.starts_with('0');
                    match number && sure {
                        true => format!("×{read}"),
                        false => w.to_string(),
                    }
                }
                // a key hint's "]" read as I or l ("[VI Questgebiet", PP-OCR at 1080p)
                Some('[') if w.chars().count() == 3 && w.ends_with(['I', 'l', '|']) => {
                    match w.chars().nth(1).is_some_and(|k| k.is_ascii_uppercase()) {
                        true => format!("{}]", &w[..2]),
                        false => w.to_string(),
                    }
                }
                _ => match w.strip_suffix('*') {
                    Some(n) if !n.is_empty() && n.chars().all(|d| d.is_ascii_digit()) => {
                        format!("{n}★")
                    }
                    _ => w.to_string(),
                },
            }
        })
        .collect();
    words.join(" ")
}

pub(crate) fn translations(blocks: &[Block], tr: &[String]) -> Vec<Translation> {
    blocks
        .iter()
        .zip(tr)
        .map(|(b, t)| Translation {
            bounds: b.bounds,
            original: b.text.clone(),
            translation: unmarked(t),
        })
        .collect()
}

/// One translation per block ("" = keep the original): cache first, then
/// ONE call for the rest (each distinct text once, in reading order). A
/// block of short items ("[ modifier | modifier le code ]", [`items`]) is
/// translated item by item and put back together with its brackets and
/// bars, so each link label reads the same wherever it shows.
pub(crate) fn translate_blocks(
    blocks: &[Block],
    target: &str,
    cache: &Cache,
    deps: &impl Deps,
) -> Result<Vec<String>, AiError> {
    let latin = matches!(
        lang::find(target).map(|l| l.script),
        Some(Script::Latin) | None
    );
    // per block: its pieces, each (text, Some(what is sent) | None = kept)
    let pieces: Vec<Vec<(String, Option<String>)>> = (blocks.iter())
        .map(|b| match needs_translation(&b.text, target) {
            false => Vec::new(),
            true => (items(&normalise(&b.text)).into_iter())
                .map(|(p, text)| {
                    let key = (text && needs_translation(&p, target)).then(|| sent(&p));
                    (p, key)
                })
                .collect(),
        })
        .collect();
    // editing a term only makes the lines that hold it new (`Glossary::stamp`)
    let mine = super::glossary::store::current().unwrap_or_default();
    let cached = |k: &str| match mine.stamp(k, target) {
        s if s.is_empty() => target.to_string(),
        s => format!("{target}\u{1}{s}"),
    };
    let mut found: HashMap<&str, String> = HashMap::new();
    let mut todo: Vec<String> = Vec::new();
    for k in pieces.iter().flatten().filter_map(|(_, k)| k.as_ref()) {
        if found.contains_key(k.as_str()) || todo.contains(k) {
            continue;
        }
        match cache.get(k, &cached(k)) {
            Some(t) => {
                found.insert(k, t);
            }
            None => todo.push(k.clone()),
        }
    }
    if !todo.is_empty() {
        let out = deps.translate(&todo, target)?;
        if out.len() != todo.len() {
            return Err(AiError::BadResponse(format!(
                "expected {} translated lines, got {}",
                todo.len(),
                out.len()
            )));
        }
        for (k, t) in todo.iter().zip(out) {
            // the model echoing the source (a name, noise) = nothing to redraw
            let t = if normalise(&unmarked(&t)).to_lowercase() == k.to_lowercase() {
                String::new()
            } else {
                t
            };
            cache.put(k, &cached(k), t.clone());
            found.insert(k, t);
        }
    }
    Ok(pieces
        .iter()
        .map(|p| {
            let mut any = false;
            let whole: String = (p.iter())
                .map(|(text, k)| match k.as_ref().map(|k| &found[k.as_str()]) {
                    Some(t) if !t.is_empty() => {
                        any = true;
                        // sent capitalised or in sentence case (`sent`):
                        // back to its own case
                        match () {
                            _ if capitals(text) => t.to_uppercase(),
                            _ if latin && text.starts_with(char::is_lowercase) => lower_first(t),
                            _ => t.clone(),
                        }
                    }
                    _ => text.clone(),
                })
                .collect();
            if any { whole } else { String::new() }
        })
        .collect())
}

/// What is sent for a piece: a short label in lower case ("modifier", a
/// link) as a label starts ("Modifier"): alone, MT reads a lower-case word
/// as a fragment ("modifier" -> "amend", "Modifier" -> "Edit"); a game's
/// capitals in sentence case (ru-en: "СБРОСИТЬ" -> "FUEL", "ПЛАЗМЕННЫЙ ЩИТ"
/// -> "PLAYING SHEAD"), drawn in capitals again.
fn sent(piece: &str) -> String {
    match () {
        _ if capitals(piece) => upper_first(&piece.to_lowercase()),
        _ if piece.split(' ').count() <= 3 && piece.starts_with(char::is_lowercase) => {
            upper_first(piece)
        }
        _ => piece.to_string(),
    }
}

/// Written in capitals: every letter, and a word of 4 letters or more (not
/// "FPS", "UP!").
fn capitals(text: &str) -> bool {
    let long = (text.split(|c: char| !c.is_alphabetic())).any(|w| w.chars().count() >= 4);
    let mut letters = text.chars().filter(|c| c.is_alphabetic()).peekable();
    long && letters.peek().is_some() && letters.all(char::is_uppercase)
}

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_lowercase().chain(c).collect())
        .unwrap_or_default()
}

/// A line of short items: `[`, `]` and `|` (with their spaces) cut it into
/// pieces, (piece, true) for text and (piece, false) for the cuts, in order;
/// joined they are the line. OCR reads a bar between two link labels as a
/// capital "I" ("[ modifier I modifier le code ]"): inside brackets a lone
/// "I" or "l" is that bar. A line without a bar, or with a longer piece
/// (more than 5 words: a paragraph with citations), is one piece.
fn items(text: &str) -> Vec<(String, bool)> {
    if !text.contains(['[', ']', '|']) {
        return vec![(text.to_string(), true)];
    }
    // the bars OCR read as letters, inside brackets only (English "I" stays)
    let mut depth = 0;
    let words: Vec<&str> = (text.split(' '))
        .map(|w| {
            let bar = depth > 0 && matches!(w, "I" | "l");
            depth += w.matches('[').count() as i32 - w.matches(']').count() as i32;
            if bar { "|" } else { w }
        })
        .collect();
    let text = words.join(" ");
    // only a row of short items: a paragraph's citations ("planets.[12]")
    // keep its sentences whole
    let short = (text.split(['[', ']', '|'])).all(|p| p.split_whitespace().count() <= 5);
    if !text.contains('|') || !short {
        return vec![(text, true)];
    }
    let mut out: Vec<(String, bool)> = Vec::new();
    let cut = |out: &mut Vec<(String, bool)>, c: &str| match out.last_mut() {
        Some((p, false)) => p.push_str(c),
        _ if !c.is_empty() => out.push((c.to_string(), false)),
        _ => {}
    };
    let mut rest = text.as_str();
    loop {
        let k = rest.find(['[', ']', '|']).unwrap_or(rest.len());
        let seg = &rest[..k];
        let body = seg.trim();
        if body.is_empty() {
            cut(&mut out, seg);
        } else {
            let lead = seg.len() - seg.trim_start().len();
            cut(&mut out, &seg[..lead]);
            out.push((body.to_string(), true));
            cut(&mut out, &seg[lead + body.len()..]);
        }
        if k == rest.len() {
            return out;
        }
        cut(&mut out, &rest[k..k + 1]);
        rest = &rest[k + 1..];
    }
}

/// False for numbers/punctuation only, for lone Latin letters (an icon read
/// as "X" or "C": no word, and MT makes "tenth" of it), for addresses and
/// code (`code_like`: a browser's address bar, a file name, an e-mail: left
/// exactly as they are), and for text already in the target's script (Latin
/// targets can't be told from English: the model decides).
pub(super) fn needs_translation(text: &str, target: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    let word =
        (text.split(|c: char| !c.is_alphabetic())).any(|w| w.chars().count() > 1 || !w.is_ascii());
    // a game's counters and badges only: "21ms", "Lv. 80", "×10" (an
    // abbreviation's full stop before a number), a badge "UP!" (fr-ar made it
    // "يو يو", drawn over a glow the erase can't take; "OK" is a word)
    // and a stat's short name beside its numbers ("PV 1 240/1 500": es-ar
    // made it "ق ع ٢٤٠/١ ٥٠٠")
    let alone = text.split_whitespace().count() == 1;
    let numbered = text.chars().any(|c| c.is_ascii_digit());
    let caps = |w: &str| (1..=3).contains(&w.len()) && w.chars().all(|c| c.is_ascii_uppercase());
    let counters = (text.split_whitespace()).all(|w| {
        let badge = w.strip_suffix('!').filter(|b| b.len() <= 3);
        counter(w).is_some()
            || !w.chars().any(char::is_alphabetic)
            || (w.ends_with('.') && w.chars().count() <= 4)
            || (alone && badge.is_some_and(caps))
            || (numbered && caps(w))
    });
    match lang::find(target).map(|l| l.script) {
        _ if !word || counters || code(text) || misshapen(text) || icon_read(text) => false,
        Some(Script::Latin) | None => true,
        Some(script) => letters.iter().filter(|c| script.has(**c)).count() * 2 < letters.len(),
    }
}

/// A line of another script with a lone Latin letter at its start or end:
/// an icon read as a letter (ar.wikipedia's radio buttons, PP-OCR on the
/// Win10 VM: "O صغير", "Oداكن"; the title's ⊙: "الشُمْسO"). Translated, the
/// button became a word ("Small O") drawn over it; the line stays as it is.
fn icon_read(text: &str) -> bool {
    let t = text.trim_matches(|c: char| !c.is_alphabetic());
    let latin = |c: char| Script::Latin.has(c);
    let lone = |mut s: Box<dyn Iterator<Item = char> + '_>| {
        s.next().is_some_and(latin) && !s.next().is_some_and(latin)
    };
    let (n, l) = (t.chars().filter(|c| c.is_alphabetic()))
        .fold((0, 0), |(n, l), c| (n + 1, l + latin(c) as usize));
    l * 2 < n && (lone(Box::new(t.chars())) || lone(Box::new(t.chars().rev())))
}

/// Another script read as Latin letters (a Russian line by the Latin
/// reader, Ubuntu: "CnH ce BKn CN n Be He6eb Ten, BaLL Bpr Hero."): of 3+
/// words, a third are misshapen, a capital after the first letter mixed
/// with small ones ("BKn", "BaLL") or a digit between letters ("He6eb").
/// Translated, it came back as gibberish; it is kept as it is.
// ponytail: a camelCase name or two in a line of words passes; a line of
// only such names ("iPhone McDonald's JavaScript") is kept, as names are.
fn misshapen(text: &str) -> bool {
    let words: Vec<&str> = (text.split_whitespace())
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| w.chars().any(char::is_alphabetic))
        .collect();
    let odd = |w: &str| {
        let c: Vec<char> = w.chars().collect();
        let inner_cap =
            c[1..].iter().any(|c| c.is_uppercase()) && c.iter().any(|c| c.is_lowercase());
        let inner_digit = (1..c.len().saturating_sub(1))
            .any(|i| c[i].is_ascii_digit() && c[i - 1].is_alphabetic() && c[i + 1].is_alphabetic());
        inner_cap || inner_digit
    };
    let n = words.iter().filter(|w| odd(w)).count();
    words.len() >= 3 && n >= 2 && n * 3 >= words.len()
}

/// An address or code line (`code_like`): its letters are >= 80 % in such
/// tokens, or it starts with an address (a domain, "www.", "://"), as a
/// browser's address bar does however OCR reads the rest of it: PP-OCR's
/// "fr.wikipedia.org /wiki/Système solaire" has a gap, and icons in front
/// (Windows OCR's "C' I https://..."; up to two characters) are skipped.
pub(crate) fn code(text: &str) -> bool {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let in_code: usize = (text.split_whitespace())
        .filter(|w| code_like(w))
        .map(|w| w.chars().filter(|c| c.is_alphabetic()).count())
        .sum();
    let first = text.split_whitespace().find(|w| w.chars().count() > 2);
    let address = first.is_some_and(|w| {
        let host = w.split('/').next().unwrap_or_default();
        code_like(w) && (w.contains("://") || w.starts_with("www.") || host.contains('.'))
    });
    letters > 0 && (address || in_code * 5 >= letters * 4)
}

/// A web address, a path, an e-mail address, a file name or an identifier:
/// "fr.wikipedia.org/wiki/Plante_d%27intérieur", "C:\Users", "a@b.org",
/// "photo.jpg", "snake_case". Not a word with a full stop ("etc.", "U.S.",
/// "e.g.") or a percentage ("50%").
pub(crate) fn code_like(word: &str) -> bool {
    let w = word.trim_matches(|c: char| "()[]<>\"'«»“”,;".contains(c));
    let w = w.trim_end_matches(['.', ':', '!', '?']);
    let n = w.chars().count();
    if n < 4 {
        return false;
    }
    let inner = &w[w.chars().next().map_or(0, char::len_utf8)..];
    let inner = inner.strip_suffix(|_: char| true).unwrap_or(inner);
    let domain = || {
        let parts: Vec<&str> = w.split('.').collect();
        let (first, last) = (parts[0], parts[parts.len() - 1]);
        parts.len() > 1
            && parts.iter().all(|p| !p.is_empty())
            && first.chars().count() >= 2
            && (2..=5).contains(&last.len())
            && last
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    };
    w.contains("://")
        || w.starts_with("www.")
        || (w.contains('@') && w.contains('.'))
        || inner.contains(['/', '\\', '_', '%', '=', '#'])
        || domain()
}

fn normalise(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn unmarked(t: &str) -> String {
    t.replace("[[", "").replace("]]", "")
}

type Gen = HashMap<(String, String), String>;

/// Translations by (normalised source text, target), shared by one-shot and
/// live mode (one per app, e.g. in an `Arc`). Thread-safe.
// ponytail: two generations instead of a true LRU: when the current one
// fills, it becomes the old one and the previous old one is dropped; a hit in
// the old one moves back. At most 2 x `cap` entries, O(1), std only.
pub struct Cache {
    cap: usize,
    gens: Mutex<[Gen; 2]>,
}

impl Cache {
    pub fn new(cap: usize) -> Self {
        Cache {
            cap: cap.max(1),
            gens: Mutex::default(),
        }
    }

    pub fn get(&self, text: &str, target: &str) -> Option<String> {
        let key = (normalise(text), target.to_string());
        let mut g = self.gens.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = g[0].get(&key) {
            return Some(t.clone());
        }
        let t = g[1].remove(&key)?;
        self.insert(&mut g, key, t.clone());
        Some(t)
    }

    /// Drops `text`'s translation (lines kept as they were until their
    /// pair was downloaded).
    pub fn forget(&self, text: &str, target: &str) {
        let key = (normalise(text), target.to_string());
        let mut g = self.gens.lock().unwrap_or_else(|e| e.into_inner());
        g.iter_mut().for_each(|g| drop(g.remove(&key)));
    }

    pub fn put(&self, text: &str, target: &str, translation: String) {
        let mut g = self.gens.lock().unwrap_or_else(|e| e.into_inner());
        self.insert(&mut g, (normalise(text), target.to_string()), translation);
    }

    fn insert(&self, g: &mut [Gen; 2], key: (String, String), t: String) {
        if g[0].len() >= self.cap && !g[0].contains_key(&key) {
            g[1] = std::mem::take(&mut g[0]);
        }
        g[0].insert(key, t);
    }
}

#[cfg(test)]
pub(crate) mod tests;
