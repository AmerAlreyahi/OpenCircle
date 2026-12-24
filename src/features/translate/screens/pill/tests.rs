//! Translate in place: its sessions, partials, cards and picker pill.
use super::glossary::GlossaryMsg;
use super::*;
use crate::features::text_reading;
use iced::widget::container as c;

fn block(text: &str, tr: &str, bounds: [f32; 4]) -> Translation {
    Translation {
        bounds,
        original: text.into(),
        translation: tr.into(),
    }
}

fn frame(w: u32, h: u32) -> image::Handle {
    image::Handle::from_rgba(w, h, vec![7u8; (w * h * 4) as usize])
}

fn shown(blocks: Vec<Translation>) -> Msg {
    Msg::Done(Ok(Shown {
        image: frame(4, 4),
        blocks,
        offer: None,
        outdated: Box::default(),
        failed: 0,
        local: false,
    }))
}

fn es_ar() -> &'static Pair {
    crate::features::translate::mt::route("es", "ar").unwrap()[0]
}

/// A page translated with a Spanish line kept (es-ar not here): the pill
/// offers its pair quietly; Get forgets the kept line's cached "as it was",
/// downloads the pair and translates again.
#[test]
fn kept_lines_are_offered_without_holding_the_page() {
    let mut s = session(true);
    let line = "Esta hoja tiene un pasado oscuro.".to_string();
    s.cache.put(&line, "ar", String::new());
    let offer = Offer::new((es_ar(), vec![line.clone()]), "es", "ar");
    assert_eq!(
        (offer.found.as_str(), offer.get.as_str()),
        ("Spanish text found", "Get Spanish → Arabic")
    );
    let _ = s.update(Msg::Done(Ok(Shown {
        image: frame(4, 4),
        blocks: vec![block("Quit", "خروج", [10.0, 10.0, 50.0, 20.0])],
        offer: Some(Box::new(offer)),
        outdated: Box::default(),
        failed: 0,
        local: false,
    })));
    assert!(s.image().is_some(), "the page is shown at once");
    let _ = s.update(Msg::GetHeld);
    assert!(matches!(&s.phase, Phase::Downloading(_)));
    assert!(s.offline.is_some_and(|p| std::ptr::eq(p, es_ar())));
    assert_eq!(s.cache.get(&line, "ar"), None, "translated again");
}

/// Full screen leaves the taskbar out (its clock was translated on the Win10
/// VM); a selection is read as it is.
#[test]
fn full_screen_leaves_the_taskbar_out() {
    let cache = Arc::new(Cache::new(8));
    let (s, _) = Session::start(
        frame(200, 100),
        [0, 0, 200, 100],
        1.0,
        cache.clone(),
        false,
        12,
    );
    assert_eq!((s.area, s.full()), ([0, 0, 200, 88], true));
    let (s, _) = Session::start(frame(200, 100), [0, 50, 200, 100], 1.0, cache, false, 12);
    assert_eq!((s.area, s.full()), ([0, 50, 200, 100], false));
}

/// A session as `start` leaves it, without a thread.
fn session(models: bool) -> Session {
    Session {
        frame: frame(200, 100),
        area: [0, 0, 200, 100],
        whole: true,
        only: None,
        phase: if models {
            Phase::Translating
        } else {
            Phase::Consent(None)
        },
        original: false,
        card: None,
        cache: Arc::new(Cache::new(8)),
        work: None,
        offline: None,
        picker: Picker::new("auto", "ar", false),
        scale: 1.0,
        partial: None,
        readers: None,
        glossary: glossary::Menu::default(),
        tag: None,
        snip_keys: String::new(),
        updating: None,
        update_work: None,
        update_paused: false,
        details: false,
    }
}

/// A page read as noise (no reader for its script here): the readers for
/// other scripts are offered with the download card, and fetched on yes.
#[test]
fn a_page_read_as_noise_offers_the_other_readers() {
    let mut s = session(true);
    let _ = s.update(Msg::Readers(0, String::new()));
    assert!(matches!(&s.phase, Phase::Translating), "nothing to fetch");
    let _ = s.update(Msg::Readers(32_000_000, "Cyrillic".into()));
    assert!(matches!(&s.phase, Phase::Consent(None)));
    assert_eq!(s.readers, Some((32_000_000, "Cyrillic".into())));
    // the picker's next language asks for its own models, not these
    let source = s.picker.source.clone();
    let _ = s.begin(crate::features::text_reading::models::installed(
        crate::features::text_reading::models::recognizer_for(&source),
    ));
    assert_eq!(s.readers, None);
}

/// #163: after the readers download, the next card asks for the pair's
/// models; its Download must not run the finished readers download again.
#[test]
fn the_model_card_after_the_readers_fetches_the_models() {
    let mut s = session(true);
    let _ = s.update(Msg::Readers(32_000_000, "Arabic".into()));
    s.phase = Phase::Translating;
    let pair = crate::features::translate::mt::PAIRS.first().unwrap();
    let _ = s.update(Msg::Offline(pair, 90_000_000));
    assert!(matches!(&s.phase, Phase::Consent(Some(_))));
    assert_eq!(s.readers, None);
}

/// A redraw of part of the screen (a hovered button, the progress bar)
/// leaves the rest as it was. Before: the card's shadow was drawn whole,
/// outside the redrawn part too (tiny-skia doesn't clip shadows), so it
/// piled up into a black block over the download prompt (VMs, 1125x575
/// and 1280x800).
/// Ubuntu gate: "auto" on a French page into German first asked for en-de
/// (a guessed English page), then for the pair the page needed. Only a set
/// source is asked for before the screen is read.
#[test]
fn auto_asks_only_for_what_the_page_needs() {
    assert!(asked_first("auto", "de").is_none());
    assert!(asked_first("auto", "ar").is_none());
    let fr = asked_first("fr", "de").unwrap();
    assert_eq!((fr.source, fr.target), ("fr", "de"));
}

#[test]
fn a_partial_redraw_leaves_the_rest_of_the_download_prompt() {
    let mut s = session(false);
    s.phase = Phase::Consent(Some((
        crate::features::translate::mt::pair("en", "ar").unwrap(),
        160_000_000,
    )));
    for (w, h) in [(1280.0, 800.0), (1125.0, 575.0)] {
        let size = Size::new(w, h);
        let at = card::place(size, None, None);
        // the Download button's row
        let damage = Rectangle::new(Point::new(at.x + 20.0, 150.0), Size::new(140.0, 60.0));
        let (first, again) = crate::shared::kit::testing::shot::render_twice(
            s.view(size, at, false),
            w as u32,
            h as u32,
            damage,
        );
        let outside = |i: usize| {
            let p = Point::new((i % w as usize) as f32, (i / w as usize) as f32);
            !damage.expand(1.0).contains(p)
        };
        let changed = (first.chunks(4).zip(again.chunks(4)).enumerate())
            .filter(|&(i, (a, b))| a != b && outside(i))
            .count();
        assert_eq!(changed, 0, "{w}x{h}: {changed} pixels changed outside");
    }
}

/// A problem (no offline model, an AI error, already in the target) is one
/// soft line under the language pill with "Set up AI" when that helps: no
/// card, and the pill stays exactly where it was (owner, 2026-11-04; before:
/// a big card at the right and the pill jumped left).
#[test]
fn a_problem_is_a_note_under_the_pill_that_never_moves() {
    let size = Size::new(1280.0, 720.0);
    let at = card::place(size, None, None);
    let mut s = session(true);
    let _ = s.update(shown(Vec::new()));
    let calm = crate::shared::kit::testing::shot::render(s.view(size, at, false), 1280, 720);
    let why =
        crate::features::translate::mt::unavailable(crate::features::translate::lang::AUTO, "tr");
    for (message, setup) in [
        (format!("T{}.", &why[1..]), true),
        ("Already in English".into(), false),
    ] {
        s.phase = Phase::Failed(problem(message, setup));
        let texts = crate::shared::kit::testing::shot::texts(s.view(size, at, false)).join(" | ");
        let px = crate::shared::kit::testing::shot::render(s.view(size, at, false), 1280, 720);
        // the pill's band (`PILL_TOP` down, `PILL` tall) is unchanged
        // (but for the Snip button's own state: dimmed with nothing translated)
        let pill = view::pill_at(Rectangle::with_size(size));
        let (rows, cols) = (
            (view::PILL_TOP + picker::PILL.height) as usize,
            // (the Original, Snip, glossary and x buttons, which never change)
            (pill.x + picker::PILL.width) as usize - 155,
        );
        for y in 0..rows {
            let at = y * 1280 * 4;
            assert!(
                px[at..at + cols * 4] == calm[at..at + cols * 4],
                "the pill moved: {texts}"
            );
        }
        assert!(!texts.contains("Close"), "a card: {texts}");
        assert_eq!(texts.contains("Set up AI"), setup, "{texts}");
        if setup {
            assert!(
                texts.contains("There is no local model into Turkish yet |"),
                "{texts}"
            );
            assert!(!texts.contains("Settings >"), "one line: {texts}");
        }
    }
}

/// The download question and its progress are short cards:
/// as tall as their text and buttons, on any screen down to 1125x575 (a
/// narrow one too), every text and button inside the window, nothing
/// painted outside the card but its shadow. Before: a full-height slab
/// of empty dark panel with a few lines at its top (the "black block").
#[test]
fn the_prompts_are_short_cards_on_small_screens() {
    let mut s = session(false);
    let phases = [
        ("consent", Phase::Consent(None)),
        (
            "offline consent",
            Phase::Consent(Some((
                crate::features::translate::mt::pair("en", "ar").unwrap(),
                160_000_000,
            ))),
        ),
        ("downloading", Phase::Downloading(0.4)),
    ];
    let backdrop = iced::Color::from_rgb8(240, 240, 240);
    for (name, phase) in phases {
        s.phase = phase;
        for (w, h) in [
            (1125.0, 575.0),
            (1280.0, 800.0),
            (1920.0, 1080.0),
            (700.0, 500.0),
            (600.0, 1000.0),
        ] {
            let size = Size::new(w, h);
            let at = card::place(size, None, None);
            let lost =
                crate::shared::kit::testing::shot::out_of_reach(s.view(size, at, false), size);
            assert!(lost.is_empty(), "{name} at {w}x{h}: out of reach {lost:?}");
            let view =
                c(s.view(size, at, false)).style(move |_| c::Style::default().background(backdrop));
            let px = crate::shared::kit::testing::shot::save(
                &format!("prompt-{}-{w}x{h}", name.replace(' ', "-")),
                view.into(),
                size,
            );
            // the card floats clear of the corner and the pill
            let pill = Rectangle::new(view::pill_at(Rectangle::with_size(size)), picker::PILL);
            let p = crate::features::text_reading::screens::model_download::float_at(size, pill);
            let cw = crate::features::text_reading::screens::model_download::WIDTH.min(w - 64.0);
            let at = Rectangle::new(p, Size::new(cw, h - p.y));
            let at_px = |x: f32, y: f32| &px[((y as usize * w as usize) + x as usize) * 4..][..3];
            let dark = |p: &[u8]| p.iter().all(|&v| v < 100);
            // the card's rows: dark panel at a point right of its middle
            // near its left edge: the download card is narrower than the spot
            let x = at.x + 10.0;
            let rows: Vec<f32> = (0..h as usize)
                .map(|y| y as f32)
                .filter(|&y| y >= at.y && dark(at_px(x, y)))
                .collect();
            assert!(!rows.is_empty(), "{name} at {w}x{h}: no card");
            let (top, bottom) = (rows[0], rows[rows.len() - 1]);
            assert!(
                bottom - top < 330.0 && bottom - top < 0.7 * h,
                "{name} at {w}x{h}: a slab {}px tall",
                bottom - top
            );
            // ink down to its last quarter at least: no big empty panel
            let panel = at_px(x, top + 40.0).to_vec();
            let last = (top as usize..=bottom as usize - 6)
                .filter(|&y| {
                    (at.x as usize + 24..(at.x + at.width) as usize - 24)
                        .any(|px_x| at_px(px_x as f32, y as f32) != &panel[..])
                })
                .max()
                .unwrap();
            assert!(
                bottom - last as f32 <= 80.0,
                "{name} at {w}x{h}: {}px of empty panel under the content",
                bottom - last as f32
            );
            // nothing outside the card, 14 px for its shadow, but the backdrop
            let b = backdrop.into_rgba8();
            for (qx, qy) in [(at.x - 20.0, top + 30.0), (x, bottom + 20.0)] {
                if qx >= 0.0 && qy < h {
                    assert_eq!(at_px(qx, qy), &b[..3], "{name} at {w}x{h}: ({qx}, {qy})");
                }
            }
        }
    }
}

#[test]
fn translating_then_shown() {
    let mut s = session(true);
    assert!(s.full());
    assert!(matches!(&s.phase, Phase::Translating));
    assert!(s.image().is_none(), "the original until it is ready");
    let _ = s.update(shown(vec![block("Quit", "خروج", [10.0, 10.0, 50.0, 20.0])]));
    assert!(matches!(&s.phase, Phase::Shown(_)));
    let translated = s.image().cloned().unwrap();
    // a late result changes nothing
    let _ = s.update(Msg::Done(Err(problem("late".into(), false))));
    assert_eq!(s.image(), Some(&translated));
}

/// #27: what is translated so far shows while the rest is translated;
/// an error afterwards goes back to the original.
#[test]
fn parts_show_while_translating() {
    let mut s = session(true);
    let part = Part {
        image: frame(2, 2),
        area: [1, 1, 3, 3],
    };
    let _ = s.update(Msg::Partial(part.clone()));
    assert!(
        s.image().is_none(),
        "the frame stays; the part goes over it"
    );
    assert_eq!(s.part(), Some((&part.image, [1, 1, 3, 3])));
    let _ = s.update(Msg::Done(Err(problem("helper stopped".into(), false))));
    assert!(s.part().is_none(), "failed: the original");
    let _ = s.update(Msg::Partial(part));
    assert!(s.part().is_none(), "a late part changes nothing");
}

#[test]
fn errors_keep_the_original_frame() {
    for p in [
        problem("AI is not set up yet: no API key is saved.".into(), true),
        problem(
            "The AI provider has a problem right now (HTTP 503).".into(),
            false,
        ),
    ] {
        let mut s = session(true);
        let _ = s.update(Msg::Done(Err(p.clone())));
        assert!(matches!(&s.phase, Phase::Failed(f) if *f == p));
        assert!(s.image().is_none(), "nothing painted");
        s.click(Point::new(20.0, 20.0));
        assert!(!s.has_card());
    }
}

#[test]
fn missing_models_ask_first() {
    let mut s = session(false);
    assert!(matches!(&s.phase, Phase::Consent(None)));
    // nothing runs before the user agrees
    let _ = s.update(shown(vec![]));
    assert!(matches!(&s.phase, Phase::Consent(None)));
    let _ = s.update(Msg::Progress(0.5));
    assert!(matches!(&s.phase, Phase::Consent(None)));
    let _ = s.update(Msg::Offline(en_ar(), 1));
    assert!(
        matches!(&s.phase, Phase::Consent(None)),
        "only while translating"
    );
}

fn en_ar() -> &'static Pair {
    crate::features::translate::mt::pair("en", "ar").unwrap()
}

#[test]
fn offline_models_are_asked_for_with_their_size() {
    // the thread found translation will be offline, without its models
    let mut s = session(true);
    let _ = s.update(Msg::Offline(en_ar(), 117_600_822));
    assert!(matches!(&s.phase, Phase::Consent(Some((_, 117_600_822)))));
    assert!(s.work.is_none(), "the thread is done");
    let texts = crate::shared::kit::testing::shot::texts(s.view(
        Size::new(1920.0, 1080.0),
        card::place(Size::new(1920.0, 1080.0), None, None),
        false,
    ));
    assert!(
        texts
            .iter()
            .any(|t| t == "Local translation · 118 MB · from Hugging Face"),
        "{texts:?}"
    );
    for button in ["Download", "Use an AI provider instead", "Not now"] {
        assert!(texts.iter().any(|t| t == button), "{button}: {texts:?}");
    }
    // Download: that pair is the one fetched
    s.offline = Some(en_ar());
    s.phase = Phase::Downloading(0.3);
    let texts = crate::shared::kit::testing::shot::texts(s.view(
        Size::new(1920.0, 1080.0),
        card::place(Size::new(1920.0, 1080.0), None, None),
        false,
    ));
    assert!(texts.iter().any(|t| t == "Downloading local translation"));
}

/// A download that failed says why on the download card and offers Try
/// again, which fetches the same models (not a translate error card).
#[test]
fn a_failed_download_offers_try_again() {
    let mut s = session(true);
    s.offline = Some(en_ar());
    s.phase = Phase::Downloading(0.3);
    let _ = s.update(Msg::DownloadFailed("No internet connection.".into()));
    assert!(
        matches!(&s.phase, Phase::DownloadFailed(_)),
        "{:?}",
        s.phase
    );
    let size = Size::new(1920.0, 1080.0);
    let texts = crate::shared::kit::testing::shot::texts(s.view(
        size,
        card::place(size, None, None),
        false,
    ));
    for want in ["Download could not finish", "Try again", "Show details"] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    assert!(
        !texts.iter().any(|t| t == "No internet connection."),
        "folded: {texts:?}"
    );
    // Show details opens what the system said
    let _ = s.update(Msg::ErrorDetails);
    let open = crate::shared::kit::testing::shot::texts(s.view(
        size,
        card::place(size, None, None),
        false,
    ));
    assert!(
        open.iter().any(|t| t == "No internet connection."),
        "{open:?}"
    );
    let _ = s.update(Msg::Download);
    assert!(matches!(s.phase, Phase::Downloading(_)));
    assert!(
        s.offline.is_some_and(|p| std::ptr::eq(p, en_ar())),
        "the same pair again"
    );
}

/// Light theme over a dark frame: the consent and the download progress
/// are opaque panels (`panel_solid`), their text the theme's; before,
/// the see-through glass turned dark there and hid the label.
#[test]
fn notes_are_opaque_in_the_light_theme() {
    use iced::widget::container as c;
    crate::shared::theme::set_light(true);
    let (text, solid) = (
        crate::shared::kit::themes::c().text,
        crate::shared::kit::themes::c().track,
    );
    let mut s = session(false);
    for phase in [Phase::Consent(None), Phase::Downloading(0.5)] {
        s.phase = phase;
        let dark = c(s.view(
            Size::new(720.0, 300.0),
            card::place(Size::new(720.0, 300.0), None, None),
            false,
        ))
        .style(|_| c::Style::default().background(iced::Color::from_rgb8(10, 12, 30)));
        let px = crate::shared::kit::testing::shot::render(dark.into(), 720, 300);
        let at = |x: usize, y: usize| &px[(y * 720 + x) * 4..][..3];
        let want = solid.into_rgba8();
        // the card floats (top right, or under the pill when narrow): look for
        // its solid body wherever it is, not at one fixed pixel
        let _ = at;
        let body = px.chunks(4).filter(|p| p[..3] == want[..3]).count();
        assert!(body > 20_000, "the panel is solid ({body} px of it)");
        // and the label is drawn in the theme's text colour
        let ink = text.into_rgba8();
        let near = |p: &[u8]| p.iter().zip(&ink).all(|(a, b)| a.abs_diff(*b) < 40);
        assert!(px.chunks(4).any(near), "a visible label");
    }
    crate::shared::theme::set_light(false);
}

/// The "Translating…" pill holds the picker; a new language translates
/// again (here: its recognizer is missing, so it asks first). PNGs via
/// the headless renderer (`OPENCIRCLE_RENDER_DIR=<dir>`).
#[test]
fn the_pill_picks_languages_and_translates_again() {
    use crate::features::translate::screens::language_picker::{Msg as P, Side};
    let mut s = session(true);
    let size = Size::new(720.0, 420.0);
    let texts = crate::shared::kit::testing::shot::texts(s.view(
        size,
        card::place(size, None, None),
        false,
    ));
    for t in ["Detect", "Arabic", "Translating…"] {
        assert!(texts.iter().any(|x| x == t), "{t}: {texts:?}");
    }
    crate::shared::kit::testing::shot::save(
        "translate-pill",
        s.view(size, card::place(size, None, None), false),
        size,
    );
    let _ = s.update(Msg::Picker(P::Open(Side::Target)));
    crate::shared::kit::testing::shot::save(
        "translate-pill-picker",
        s.view(size, card::place(size, None, None), false),
        size,
    );
    let texts = crate::shared::kit::testing::shot::texts(s.view(
        size,
        card::place(size, None, None),
        false,
    ));
    assert!(texts.iter().any(|t| t == "English"), "{texts:?}");
    // the same target again: nothing restarts
    let _ = s.update(Msg::Picker(P::Pick("ar".into())));
    assert!(matches!(s.phase, Phase::Translating));
    // a shown translation keeps the pill; a new target starts over
    let _ = s.update(shown(vec![block("Quit", "خروج", [10.0, 10.0, 50.0, 20.0])]));
    let texts = crate::shared::kit::testing::shot::texts(s.view(
        size,
        card::place(size, None, None),
        false,
    ));
    assert!(texts.iter().any(|t| t == "Arabic") && !texts.iter().any(|t| t == "Translating…"));
    let _ = s.update(Msg::Picker(P::Open(Side::Source)));
    let _ = s.update(Msg::Picker(P::Query("kyr".into())));
    assert!(!s.picker.update(P::First), "nothing matches: no change");
    let _ = s.update(Msg::Picker(P::Query("".into())));
    // a source whose recognizer is (in this sandbox) missing: ask first
    let _ = s.update(Msg::Picker(P::Pick("zh".into())));
    assert_eq!(s.picker.label(), "ZH → AR");
    let ready = models::installed(models::recognizer_for("zh"));
    assert!(ready || matches!(s.phase, Phase::Consent(_)));
    assert!(s.image().is_none(), "the old translation is gone");
}
/// OCR finds one line at (20, 10) of what it is given; AI answers or fails.
struct Fake(Result<&'static str, AiError>);
impl Deps for Fake {
    fn recognize(
        &self,
        _: &[u8],
        _: u32,
        _: u32,
    ) -> Result<Vec<text_reading::TextBlock>, text_reading::OcrError> {
        Ok(vec![text_reading::TextBlock {
            text: "Quit".into(),
            bounds: [20.0, 10.0, 40.0, 20.0],
            confidence: 0.9,
            words: Vec::new(),
        }])
    }
    fn translate(&self, texts: &[String], _: &str) -> Result<Vec<String>, AiError> {
        let answer = self.0.clone()?;
        Ok(texts.iter().map(|_| answer.to_string()).collect())
    }
}

fn pixels(h: &image::Handle) -> &[u8] {
    match h {
        image::Handle::Rgba { pixels, .. } => pixels,
        _ => unreachable!(),
    }
}

#[test]
fn the_result_is_pasted_in_place_or_nothing_is() {
    // "glyphs" where OCR finds "Quit": (20, 10) of the area
    let mut px = vec![7u8; 200 * 100 * 4];
    for y in 64..76 {
        for x in (120..160).step_by(3) {
            px[(y * 200 + x) * 4..][..3].copy_from_slice(&[230; 3]);
        }
    }
    let original = image::Handle::from_rgba(200, 100, px);
    let cache = Cache::new(8);
    let area = [100, 50, 200, 100];
    let ok = |a: Result<&'static str, AiError>| Ok((Fake(a), "ar".to_string()));

    // no key: the steps' first line, Settings offered
    let no_key: Result<(Fake, String), String> =
        Err("AI is not set up yet: no API key is saved.\n\n1. ...".into());
    let e = translate(&original, area, &cache, &no_key, |_| {}, || false).unwrap_err();
    let first = "AI is not set up yet: no API key is saved.";
    assert_eq!(e, problem(first.into(), true));
    // the provider fails: an error, nothing painted; a rejected key: Settings
    let e = translate(
        &original,
        area,
        &cache,
        &ok(Err(AiError::Server(503, String::new()))),
        |_| {},
        || false,
    )
    .unwrap_err();
    assert!(
        !e.setup && e.message.ends_with("is busy right now"),
        "{e:?}"
    );
    let e = translate(
        &original,
        area,
        &cache,
        &ok(Err(AiError::Auth(401, String::new()))),
        |_| {},
        || false,
    )
    .unwrap_err();
    assert!(e.setup);

    let shown = translate(&original, area, &cache, &ok(Ok("خروج")), |_| {}, || false).unwrap();
    // blocks in frame pixels: OCR saw the crop, offset by the area's corner
    let b = &shown.blocks[0];
    assert_eq!(
        (b.original.as_str(), b.translation.as_str()),
        ("Quit", "خروج")
    );
    assert!((b.bounds[0] - 118.0).abs() < 0.01 && (b.bounds[1] - 57.0).abs() < 0.01);
    // only the area changed
    let (before, after) = (pixels(&original), pixels(&shown.image));
    assert_eq!(before.len(), after.len());
    let changed: Vec<usize> = (0..before.len() / 4)
        .filter(|i| before[i * 4..i * 4 + 4] != after[i * 4..i * 4 + 4])
        .collect();
    assert!(!changed.is_empty());
    let inside = |i: &usize| i % 200 >= 100 && i / 200 >= 50;
    assert!(changed.iter().all(inside), "only inside the area");
}

/// Two lines far apart, one sentence per call: the first part is shown
/// before the second is translated.
struct Two;
impl Deps for Two {
    fn recognize(
        &self,
        _: &[u8],
        _: u32,
        _: u32,
    ) -> Result<Vec<text_reading::TextBlock>, text_reading::OcrError> {
        Ok(["Quit", "Play"]
            .into_iter()
            .zip([10.0, 100.0])
            .map(|(text, y)| text_reading::TextBlock {
                text: text.into(),
                bounds: [20.0, y, 40.0, 20.0],
                confidence: 0.9,
                words: Vec::new(),
            })
            .collect())
    }
    fn translate(&self, texts: &[String], _: &str) -> Result<Vec<String>, AiError> {
        Ok(texts.iter().map(|_| "خروج".to_string()).collect())
    }
    fn batch(&self) -> usize {
        1
    }
}

/// Audit 12: a partial is just the translated area (never a copy of the whole
/// frame), and it is the same picture the full render has there.
#[test]
fn a_partial_is_the_area_only_and_matches_the_full_render() {
    let (w, h) = (300u32, 200u32);
    let px: Vec<u8> = (0..w * h * 4).map(|i| (i % 251) as u8).collect();
    let original = image::Handle::from_rgba(w, h, px);
    let area = [100, 50, 300, 200];
    let (cw, ch) = (area[2] - area[0], area[3] - area[1]);
    let mut parts = Vec::new();
    let deps: Result<(Two, String), String> = Ok((Two, "ar".into()));
    let done = translate(
        &original,
        area,
        &Cache::new(8),
        &deps,
        |p| parts.push(p),
        || false,
    )
    .unwrap();
    assert_eq!(parts.len(), 1, "the first line is shown before the second");
    let part = &parts[0];
    assert_eq!(part.area, area);
    let (frame_len, part_len) = (pixels(&original).len(), pixels(&part.image).len());
    assert_eq!(part_len, (cw * ch * 4) as usize);
    assert!(part_len < frame_len, "not a frame-sized picture");
    // the part is the full render's crop where only the first line differs
    // (the rows above the second line)
    let full = pixels(&done.image);
    let row = (cw * 4) as usize;
    for y in 0..90usize {
        let at = ((area[1] as usize + y) * w as usize + area[0] as usize) * 4;
        assert_eq!(
            pixels(&part.image)[y * row..(y + 1) * row],
            full[at..at + row],
            "row {y}"
        );
    }
    // and the second line is not drawn yet in the part
    let at = ((area[1] as usize + 100) * w as usize + area[0] as usize) * 4;
    assert_ne!(
        pixels(&part.image)[100 * row..110 * row],
        full[at..at + 10 * row]
    );
}

#[test]
fn clicks_hit_translated_blocks_only() {
    let blocks = vec![
        block("Inventory", "المخزون", [0.0, 0.0, 100.0, 40.0]),
        block("100 / 250", "", [0.0, 50.0, 100.0, 20.0]),
        block("Potion", "جرعة", [10.0, 5.0, 30.0, 10.0]), // inside the first
    ];
    assert_eq!(hit(&blocks, Point::new(80.0, 30.0)), Some(0));
    assert_eq!(hit(&blocks, Point::new(20.0, 10.0)), Some(2), "smallest");
    assert_eq!(hit(&blocks, Point::new(20.0, 60.0)), None, "not translated");
    assert_eq!(hit(&blocks, Point::new(150.0, 10.0)), None);
    assert_eq!(hit(&blocks, Point::new(100.0, 10.0)), None, "end exclusive");

    let mut s = session(true);
    let _ = s.update(shown(blocks));
    s.click(Point::new(80.0, 30.0));
    let (crop, chat) = s.take_chat().unwrap();
    assert_eq!(
        (crop.width, crop.height),
        (108, 48),
        "block + context, clipped"
    );
    assert!(chat.turns.is_empty(), "nothing is sent before Explain");
    s.click(Point::new(80.0, 30.0));
    // the word card is the shared floating card, the pill beside it
    let size = Size::new(1280.0, 720.0);
    let view = s.view(size, card::place(size, None, None), false);
    let texts = crate::shared::kit::testing::shot::texts(view);
    for t in ["المخزون · Inventory", "Inventory", "المخزون", "Explain"] {
        assert!(texts.iter().any(|x| x == t), "{t}: {texts:?}");
    }
    let view = s.view(size, card::place(size, None, None), false);
    crate::shared::kit::testing::shot::save("translate-word-card", view, size);
    s.click(Point::new(150.0, 90.0));
    assert!(!s.has_card(), "a click elsewhere closes the card");
}

#[test]
fn explain_streams_into_the_card() {
    let mut s = session(true);
    let _ = s.update(shown(vec![block(
        "Sunstone",
        "حجر الشمس",
        [0.0, 0.0, 50.0, 20.0],
    )]));
    s.click(Point::new(5.0, 5.0));
    let card = s.card.as_mut().unwrap();
    // what Explain starts (without the thread)
    card.chat
        .ask(&explain_question(&card.block, "ar"), &[])
        .unwrap();
    let _ = s.update(Msg::Delta("حجر ".into()));
    let _ = s.update(Msg::Delta("نادر".into()));
    let _ = s.update(Msg::Explained(Ok(())));
    let card = s.card.as_ref().unwrap();
    assert_eq!(card.chat.status, Status::Done);
    assert_eq!(card.chat.turns[0].answer, "حجر نادر");
    assert!(card.chat.turns[0].question.contains("\"Sunstone\""));
    // explained already: a second Explain sends nothing
    assert!(s.explain().units() == 0);
}

/// What the AI answers with the chat's Markdown-allowing system prompt.
const EXPLANATION: &str = "**Inventory** means the *stock* of goods.\n\n- in a shop: items on shelves\n- in a game: your `bag`\n\nSee [the docs](https://example.com/inventory).";

/// Streams `answer` into the open word card, as Explain's thread does.
/// A page with a word tapped and explained.
pub(crate) fn word_card() -> Session {
    let mut word = session(true);
    let blocks = vec![block("Inventory", "المخزون", [0.0, 0.0, 100.0, 40.0])];
    let _ = word.update(shown(blocks));
    word.click(Point::new(50.0, 20.0));
    explained(&mut word, EXPLANATION);
    word
}

fn explained(s: &mut Session, answer: &str) {
    let card = s.card.as_mut().unwrap();
    card.chat
        .ask(&explain_question(&card.block, "ar"), &[])
        .unwrap();
    for piece in answer.as_bytes().chunks(7) {
        let _ = s.update(Msg::Delta(String::from_utf8_lossy(piece).into()));
    }
    let _ = s.update(Msg::Explained(Ok(())));
}

/// The explanation is Markdown, shown as formatted text: no `**`, `-` or
/// backticks on the card, and a link acts only on a click.
#[test]
fn the_explanation_is_shown_as_markdown() {
    let mut s = session(true);
    let _ = s.update(shown(vec![block(
        "Inventory",
        "المخزون",
        [0.0, 0.0, 100.0, 40.0],
    )]));
    s.click(Point::new(50.0, 20.0));
    explained(&mut s, EXPLANATION);
    // parsed: a paragraph, a list (its markers are drawn), a paragraph
    let items = s.card.as_ref().unwrap().answer.items();
    assert_eq!(items.len(), 3, "{items:?}");
    assert!(matches!(
        items[1],
        iced::widget::markdown::Item::List { .. }
    ));
    let size = Size::new(1280.0, 720.0);
    let texts = crate::shared::kit::testing::shot::texts(s.view(
        size,
        card::place(size, None, None),
        false,
    ));
    assert!(!texts.join(" ").contains("**"), "raw Markdown: {texts:?}");
}

#[test]
fn paste_puts_the_area_back_in_place() {
    let mut f = vec![0u8; 4 * 3 * 4];
    paste(&mut f, 4, [1, 1, 3, 3], &[9u8; 2 * 2 * 4]);
    let px = |x: usize, y: usize| f[(y * 4 + x) * 4];
    assert_eq!((px(0, 0), px(1, 1), px(2, 2), px(3, 2)), (0, 9, 9, 0));
}

/// v063 P3-5: a whole-screen translation is the result itself (no copy of the screen);
/// a part of the screen still lands in a copy of it.
#[test]
fn p3_5_a_whole_screen_result_is_not_copied() {
    let screen = vec![1u8; 4 * 3 * 4];
    let result = vec![9u8; 4 * 3 * 4];
    let at = result.as_ptr();
    let out = whole(&screen, 4, [0, 0, 4, 3], result);
    assert_eq!(out.as_ptr(), at);
    assert!(out.iter().all(|&b| b == 9));
    let part = whole(&screen, 4, [1, 1, 3, 3], vec![9u8; 2 * 2 * 4]);
    assert_eq!((part[0], part[5 * 4]), (1, 9));
}

/// The offer for `source`-`target` on `screen`, and what is wrong with its two texts (one
/// line each, inside the screen).
fn f04_offer(source: &str, target: &str, screen: Size) -> (Session, Vec<String>) {
    use crate::shared::kit::testing::shot;
    let mut s = session(true);
    let offer = Offer::new((es_ar(), Vec::new()), source, target);
    let words = [offer.found.clone(), offer.get.clone()];
    let mut msg = shown(Vec::new());
    if let Msg::Done(Ok(shown)) = &mut msg {
        shown.offer = Some(Box::new(offer));
    }
    let _ = s.update(msg);
    let at = card::place(screen, None, None);
    let spots = shot::texts_at(s.view(screen, at, false), screen);
    let line = crate::shared::kit::scale::len(24.0);
    let short = crate::t!(md_download);
    let get = spots.iter().find(|(_, t)| *t == words[1] || t == short);
    let found = spots.iter().find(|(_, t)| *t == words[0]);
    let mut bad = Vec::new();
    for spot in [found, get] {
        let fits = spot
            .is_some_and(|(r, _)| r.height <= line && r.x >= 0.0 && r.x + r.width <= screen.width);
        if !fits {
            let p = crate::shared::kit::scale::percent();
            bad.push(format!(
                "{p}% {source}-{target} {}: {spot:?} {words:?}",
                screen.width
            ));
        }
    }
    (s, bad)
}

/// F-04: the offer's Get stands on one line in a tag as wide as its words, inside a 1280 px
/// screen, in every language and Widget size (the short word where the long one doesn't fit);
/// the pill's groups have one height.
#[test]
fn f04_the_offer_stands_on_one_line_in_every_language() {
    use crate::shared::config::WidgetSize::{L, M, S, Xl};
    use crate::shared::kit::testing::shot;
    let screen = Size::new(1280.0, 720.0);
    let bad = crate::shared::kit::testing::every_language(|| {
        let mut bad = Vec::new();
        for size in [S, M, L, Xl] {
            crate::shared::widget::scale::with(size, || {
                for source in ["en", "es", "fr", "de", "pt", "ru", "ja", "zh", "ar"] {
                    for target in ["ar", "es", "fr", "de", "pt"] {
                        let (s, wrong) = f04_offer(source, target, screen);
                        bad.extend(wrong);
                        let at = card::place(screen, None, None);
                        let case = format!("{size:?} {source}-{target}");
                        let groups = shot::containers(
                            s.view(screen, at, false),
                            screen,
                            crate::shared::kit::surface::GROUP,
                        );
                        if groups.len() != 2 || groups[0].height != groups[1].height {
                            bad.push(format!("{case}: groups {groups:?}"));
                        }
                    }
                }
            });
        }
        bad
    });
    // every px of screen width: the edge, where the words only just fit
    let mut edge = Vec::new();
    for size in [M, L] {
        crate::shared::widget::scale::with(size, || {
            for source in ["fr", "ar"] {
                for target in ["ar", "es", "fr", "de", "pt"] {
                    for width in 1150..1450 {
                        let screen = Size::new(width as f32, 720.0);
                        edge.extend(f04_offer(source, target, screen).1);
                    }
                }
            }
        });
    }
    let bad = [bad, edge].concat();
    assert!(
        bad.is_empty(),
        "{} {:#?}",
        bad.len(),
        &bad[..bad.len().min(30)]
    );
}

/// Every translate state over the frame in Sapphire and Daylight: the
/// download questions and progress, the pill while translating, an error, the
/// pill with the target list open, and the word card (Arabic translation).
#[test]
fn every_translate_state_matches_its_golden_image() {
    use crate::shared::kit::testing::golden;
    const SCREEN: Size = Size::new(960.0, 600.0);
    // (as the app places it: the card starts under the pill where they meet)
    let at = view::clear_of_pill(card::place(SCREEN, None, None), SCREEN);
    let make = |name: &str| {
        let mut s = session(true);
        match name {
            "consent" => s.phase = Phase::Consent(None),
            "offline" => s.phase = Phase::Consent(Some((en_ar(), 117_600_822))),
            "downloading" => s.phase = Phase::Downloading(0.4),
            "failed" => s.phase = Phase::Failed(problem("No AI provider is set up.".into(), true)),
            "word-explained" => {
                let blocks = vec![block("Inventory", "المخزون", [0.0, 0.0, 100.0, 40.0])];
                let _ = s.update(shown(blocks));
                s.click(Point::new(50.0, 20.0));
                explained(&mut s, EXPLANATION);
            }
            "readers" => {
                s.phase = {
                    s.readers = Some((32_686_000, "Arabic, Cyrillic, Chinese and Japanese".into()));
                    Phase::Consent(None)
                }
            }
            "offer" => {
                let mut shown = shown(Vec::new());
                if let Msg::Done(Ok(s)) = &mut shown {
                    s.offer = Some(Box::new(Offer::new((es_ar(), Vec::new()), "es", "ar")));
                }
                let _ = s.update(shown);
            }
            "word" => {
                let blocks = vec![block("Inventory", "المخزون", [0.0, 0.0, 100.0, 40.0])];
                let _ = s.update(shown(blocks));
                s.click(Point::new(50.0, 20.0));
            }
            "glossary" => {
                let _ = s.update(shown(Vec::new()));
                s.glossary =
                    glossary::Menu::sample(&["Ashen Tides", "Ruined Sky"], "ashen-tides", true);
            }
            "word-names" => {
                let blocks = vec![block(
                    "Kaelith: We must reach Vyrnhold before nightfall, the tide is rising.",
                    "كايليث: علينا أن نبلغ فيرن قبل حلول الليل.",
                    [0.0, 0.0, 100.0, 40.0],
                )];
                let _ = s.update(shown(blocks));
                s.click(Point::new(50.0, 20.0));
            }
            "word-add" => {
                let blocks = vec![block(
                    "Bring the Vyrnhold key",
                    "أحضر المفتاح",
                    [0.0, 0.0, 100.0, 40.0],
                )];
                let _ = s.update(shown(blocks));
                s.glossary =
                    glossary::Menu::sample(&["Ashen Tides", "Ruined Sky"], "ashen-tides", false);
                s.click(Point::new(50.0, 20.0));
                let _ = s.update(Msg::AddStart);
            }
            _ => {} // translating
        }
        s
    };
    let names = [
        "consent",
        "offline",
        "downloading",
        "translating",
        "failed",
        "offer",
        "readers",
        "word",
        "word-explained",
        "glossary",
        "word-add",
        "word-names",
    ];
    golden::each_theme(|theme, failed| {
        for name in names {
            let s = make(name);
            let file = format!("translate-{name}-{}", theme.id);
            // (a wide screen for the Arabic offer: its tag is longer than the room
            // a 720 px screen leaves beside the pill)
            let (size, at) = match name == "offer-ar" {
                true => (
                    Size::new(1100.0, 120.0),
                    card::place(Size::new(1100.0, 120.0), None, None),
                ),
                false => (SCREEN, at),
            };
            failed.extend(golden::check("screens", &file, size, &[1.0], || {
                s.view(size, at, false)
            }));
        }
    });
}

/// Over the frozen screen, with glass on: a prompt and the word card are glass as the pill
/// is; the page never shows sharp through either (G-02).
#[test]
fn no_card_lets_the_page_through_on_glass() {
    use crate::shared::kit::glass::{self, Backdrop, Pieces};
    use crate::shared::kit::testing::golden;
    const SCREEN: Size = Size::new(960.0, 600.0);
    let at = view::clear_of_pill(card::place(SCREEN, None, None), SCREEN);
    // (hard black and white stripes: a card with nothing under its text would show them)
    let stripes: Vec<u8> = (0..600u32)
        .flat_map(|y| std::iter::repeat_n([if y / 6 % 2 == 0 { 0 } else { 255 }; 3], 960))
        .flat_map(|[r, g, b]| [r, g, b, 255])
        .collect();
    let page = image::Handle::from_rgba(960, 600, stripes);
    golden::each_theme(|theme, failed| {
        glass::set(Some(Pieces::Groups));
        let mut asks = session(true);
        asks.phase = Phase::Consent(Some((en_ar(), 117_600_822)));
        let word = word_card();
        for (name, s) in [("consent", &asks), ("word", &word)] {
            let view = || -> iced::Element<'_, Msg> {
                let under = Backdrop {
                    window: iced::window::Id::unique(),
                    pictures: vec![(page.clone(), Rectangle::with_size(SCREEN))],
                    scale: 1.0,
                    dim: 0.0,
                    clear: None,
                    glow: None,
                };
                let shown = iced::widget::image(page.clone());
                let over = glass::build(|| iced::widget::stack![shown, s.view(SCREEN, at, false)]);
                glass::behind(under, over.into())
            };
            let file = format!("glass-card-{name}-{}", theme.id);
            failed.extend(golden::check("screens", &file, SCREEN, &[1.0], view));
        }
        glass::set(None);
    });
}

/// The name suggestions (planning #180): the dot with the count on the glossary
/// button, and the list with each name's three answers, then the field of
/// "Translate as…", in English and Arabic, both themes.
#[test]
fn name_suggestions_match_their_golden_image() {
    use crate::shared::kit::testing::golden;
    const SCREEN: Size = Size::new(960.0, 560.0);
    let at = view::clear_of_pill(card::place(SCREEN, None, None), SCREEN);
    let make = |ask: bool| {
        let mut s = session(true);
        let _ = s.update(shown(Vec::new()));
        let ask = ask.then_some(("Kaelith", "كايليث"));
        s.glossary = glossary::Menu::sample(&["Ashen Tides", "Ruined Sky"], "ashen-tides", true)
            .with_names(&["Kaelith", "Vyrnhold", "Emberglass"], ask);
        s
    };
    golden::each_theme(|theme, failed| {
        for (name, ask) in [
            ("suggest", false),
            ("ask", true),
            ("suggest-ar", false),
            ("ask-ar", true),
        ] {
            let _ar = name
                .ends_with("-ar")
                .then(crate::shared::kit::testing::arabic);
            let s = make(ask);
            let file = format!("translate-names-{name}-{}", theme.id);
            failed.extend(golden::check("screens", &file, SCREEN, &[1.0], || {
                s.view(SCREEN, at, false)
            }));
        }
    });
}

/// The first accepted name of a game with no glossary creates its glossary: named
/// after the window and listed in "Use for windows named" (Windows, X11), or with
/// the default name where no title is known (Wayland); the name is saved as a
/// term, and the dot showed before any glossary existed.
#[test]
fn the_first_accepted_name_creates_the_games_glossary() {
    use crate::features::translate::glossary::{store, suggest};
    for title in [Some("Ashen Tides"), None] {
        let dir = std::env::temp_dir().join(format!(
            "oc-first-{}-{}",
            std::process::id(),
            title.is_some()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let key = suggest::game_key("", title);
        let g = crate::features::translate::Glossary::default();
        for n in 0..3 {
            let lines = vec![format!(
                "We must reach Vyrnhold before the tide is rising, page {n}."
            )];
            suggest::observe_in(&dir, &key, &g, &lines);
        }
        assert_eq!(
            suggest::pending(&dir, &key, &g),
            ["Vyrnhold"],
            "the dot shows"
        );
        let form = glossary::AddForm {
            term: "Vyrnhold".into(),
            keep: true,
            always: String::new(),
            into: String::new(),
            name: title.unwrap_or_default().into(),
            window: title.map(str::to_string),
            picks: Vec::new(),
        };
        let (slug, name) = form.save(&dir, "ar").unwrap();
        suggest::adopt(&dir, &key, &slug);
        let made = store::load(&dir, &slug).unwrap();
        assert_eq!(made.terms.len(), 1);
        assert_eq!(made.terms[0].text, "Vyrnhold");
        match title {
            Some(t) => assert_eq!(
                (name.as_str(), made.windows.clone()),
                (t, vec![t.to_string()])
            ),
            None => assert!(made.windows.is_empty()),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Picking another language leaves no part of the old name on screen: each
/// change redrawn only where it differs, as the window does, equals the same
/// view drawn whole, at 100 % and 150 %.
#[test]
fn a_changed_language_leaves_no_ghost_text() {
    const CODES: [&str; 5] = ["ar", "en", "ja", "de", "zh-Hant"];
    let pickers: Vec<Picker> = (CODES.iter())
        .map(|code| Picker::new("auto", code, false))
        .collect();
    for scale in [1.0, 1.5] {
        let view = |i: usize| {
            (i <= 10).then(|| {
                let chips = pickers[i % pickers.len()].chips();
                c(chips).padding(20).into()
            })
        };
        let (window, fresh) =
            crate::shared::kit::testing::shot::redrawn(view, Size::new(320.0, 80.0), scale);
        let differ = window.iter().zip(&fresh).filter(|(a, b)| a != b).count();
        assert_eq!(differ, 0, "{differ} stale bytes at {scale}x");
    }
}

/// The language picker (design variant A, the canvas board "Translate ·
/// language picker") in every state, Sapphire and Daylight: closed with the
/// status tag beside the pill, the source list, the target list with the
/// keyboard's ring, filtering "po", a needs-AI row hovered (the hint at the
/// foot), a needs-AI language picked (the one-line note), an Arabic UI
/// (mirrored), and the found-language offer beside the pill.
#[test]
fn every_picker_state_matches_its_golden_image() {
    use crate::shared::kit::testing::golden;

    use crate::features::translate::screens::language_picker::{Msg as P, Nav, Side};
    const SCREEN: Size = Size::new(720.0, 440.0);
    let at = card::place(SCREEN, None, None);
    let make = |name: &str| {
        let mut s = session(true);
        s.picker = Picker::new("auto", "en", true);
        let _ = s.update(shown(Vec::new()));
        let mut p = |m: P| {
            let _ = s.picker.update(m);
        };
        match name {
            "p2-source" => p(P::Open(Side::Source)),
            "p3-target" => {
                p(P::Open(Side::Target));
                p(P::Key(Nav::Down));
                p(P::Key(Nav::Down));
            }
            "p4-filter" => {
                p(P::Open(Side::Target));
                p(P::Query("po".into()));
            }
            "p5-ai-hover" => {
                p(P::Open(Side::Target));
                p(P::Hover(Some(3)));
            }
            "p6-ai-picked" => {
                p(P::Open(Side::Target));
                p(P::Pick("tr".into()));
                let why = crate::features::translate::mt::unavailable(
                    crate::features::translate::lang::AUTO,
                    "tr",
                );
                s.phase = Phase::Failed(problem(format!("T{}.", &why[1..]), true));
            }
            "p7-target-ar" => {
                s.picker.target = "ar".into();
                let _ = s.picker.update(P::Open(Side::Target));
                let _ = s.picker.update(P::Key(Nav::Down));
                let _ = s.picker.update(P::Key(Nav::Down));
            }
            "offer" => {
                let mut shown = shown(Vec::new());
                if let Msg::Done(Ok(s)) = &mut shown {
                    s.offer = Some(Box::new(Offer::new((es_ar(), Vec::new()), "es", "ar")));
                }
                s.phase = Phase::Translating;
                let _ = s.update(shown);
            }
            // the model update's quiet tag (its v1 decoder being replaced)
            "update" => s.updating = Some((59_077_788, 0.42)),
            "update-paused" => s.update_paused = true,
            _ => s.phase = Phase::Translating, // p1: closed, a status beside the pill
        }
        s
    };
    golden::each_theme(|theme, failed| {
        for name in [
            "p1-closed",
            "p2-source",
            "p3-target",
            "p4-filter",
            "p5-ai-hover",
            "p6-ai-picked",
            "p7-target-ar",
            "offer",
            "p1-closed-ar",
            "offer-ar",
            "update",
            "update-paused",
            "update-ar",
        ] {
            let _ar = name
                .ends_with("-ar")
                .then(crate::shared::kit::testing::arabic);
            let s = make(if name == "p7-target-ar" {
                name
            } else {
                name.trim_end_matches("-ar")
            });

            let file = format!("picker-{name}-{}", theme.id);
            // (wide screens: the offers' "Get Spanish → Arabic" stands whole beside the pill
            // at 1280, the update tags at 1100)
            let wide = match name.starts_with("offer") {
                true => Some(Size::new(1280.0, 120.0)),
                false => name
                    .starts_with("update")
                    .then_some(Size::new(1100.0, 120.0)),
            };
            let (size, at) = match wide {
                Some(wide) => (wide, card::place(wide, None, None)),
                None => (SCREEN, at),
            };
            failed.extend(golden::check("screens", &file, size, &[1.0], || {
                s.view(size, at, false)
            }));
        }
    });
}

/// On narrow screens the word card's side slot reaches the pill: it moves
/// under it instead (the pill never moves), at every width.
#[test]
fn the_word_card_never_covers_the_pill() {
    for (w, h) in [
        (1920.0, 1080.0),
        (1280.0, 720.0),
        (1024.0, 768.0),
        (900.0, 600.0),
    ] {
        let screen = Size::new(w, h);
        let at = view::clear_of_pill(card::place(screen, None, None), screen);
        let pill = Rectangle::new(view::pill_at(Rectangle::with_size(screen)), picker::PILL);
        assert!(
            at.intersection(&pill).is_none(),
            "{w}x{h}: {at:?} vs {pill:?}"
        );
        assert!(at.y + at.height <= h && at.x >= 0.0, "{w}x{h}: {at:?}");
    }
    let screen = Size::new(1280.0, 720.0);
    let at = view::clear_of_pill(card::place(screen, None, None), screen);
    let mut s = session(true);
    let blocks = vec![block("Inventory", "المخزون", [600.0, 20.0, 100.0, 40.0])];
    let _ = s.update(shown(blocks));
    s.click(Point::new(650.0, 30.0));
    let view = s.view(screen, at, false);
    crate::shared::kit::testing::shot::save("translate-word-card-1280", view, screen);
}

/// Snip takes what the translation shows: the translated page, or the
/// original with the part done so far.
#[test]
fn seen_is_the_frame_as_the_translation_shows_it() {
    let mut s = session(true);
    assert!(s.seen().is_none(), "nothing translated yet");
    let image::Handle::Rgba { width, height, .. } = s.frame.clone() else {
        panic!("rgba frame")
    };
    s.phase = Phase::Translating;
    s.partial = Some(Part {
        image: image::Handle::from_rgba(1, 1, vec![200u8; 4]),
        area: [1, 1, 2, 2],
    });
    let Some(image::Handle::Rgba { pixels, .. }) = s.seen() else {
        panic!("the partial page")
    };
    let px = |x: u32, y: u32| ((y * width + x) * 4) as usize;
    assert_eq!(pixels[px(1, 1)], 200, "the translated part");
    assert_ne!(pixels[px(0, 0)], 200, "the rest as it was");
    assert_eq!(pixels.len(), (width * height * 4) as usize, "full size");
    let page = frame(4, 4);
    s.show(page.clone());
    assert_eq!(s.seen(), Some(page), "the translated page");
}

/// The pill has a Snip button after the chips, always there (the pill never
/// changes): dimmed until something translated is on screen, then a press
/// sends `Snip`. It looks as the kit makes it (the picker goldens show it in both themes).
#[test]
fn the_pill_has_a_snip_button_that_wakes_with_the_first_result() {
    use crate::shared::kit::testing::shot;
    let size = Size::new(1280.0, 200.0);
    let at = card::place(size, None, None);
    let mut s = session(true);
    s.snip_keys = "Alt+A".into();
    let pill = Rectangle::new(view::pill_at(Rectangle::with_size(size)), picker::PILL);
    // the button's centre: the pill's end, inside its padding
    let button = Point::new(
        pill.x + pill.width
            - 6.0
            - (3.0 * crate::shared::kit::tokens::size::ICON_BUTTON + 2.0 * picker::SPACING)
            + crate::shared::kit::tokens::size::ICON_BUTTON / 2.0,
        pill.y + pill.height / 2.0,
    );
    let press = |s: &Session| -> Vec<Msg> { shot::click(s.view(size, at, false), size, button) };
    assert!(press(&s).is_empty(), "nothing translated yet: dimmed");
    let before = shot::render(s.view(size, at, false), 1280, 200);
    let _ = s.update(shown(Vec::new()));
    let after = shot::render(s.view(size, at, false), 1280, 200);
    assert!(before != after, "the button wakes");
    assert!(matches!(press(&s)[..], [Msg::Snip]), "{:?}", press(&s));
}

/// C6: a quiet x ends the pill: a press sends `Close` (the overlay closes, as Esc does), also
/// before anything is translated; the pill's size is the same in every state.
#[test]
fn c6_the_pill_ends_with_a_quiet_x() {
    use crate::shared::kit::testing::shot;
    let size = Size::new(1280.0, 200.0);
    let at = card::place(size, None, None);
    let pill = Rectangle::new(view::pill_at(Rectangle::with_size(size)), picker::PILL);
    let icon = crate::shared::kit::tokens::size::ICON_BUTTON;
    let button = Point::new(
        pill.x + pill.width - 6.0 - icon / 2.0,
        pill.y + pill.height / 2.0,
    );
    let mut s = session(true);
    let press = |s: &Session| -> Vec<Msg> { shot::click(s.view(size, at, false), size, button) };
    assert!(matches!(press(&s)[..], [Msg::Close]), "{:?}", press(&s));
    let _ = s.update(shown(Vec::new()));
    assert!(matches!(press(&s)[..], [Msg::Close]), "{:?}", press(&s));
}

/// The glossary button after Snip (always there, so the pill never changes)
/// opens its list; a press on a row picks that glossary (translate again), a
/// second press on the button closes it, another list closes it.
#[test]
fn the_glossary_button_opens_its_list_and_a_pick_translates_again() {
    use crate::shared::kit::testing::shot;
    let size = Size::new(1280.0, 400.0);
    let at = card::place(size, None, None);
    let pill = Rectangle::new(view::pill_at(Rectangle::with_size(size)), picker::PILL);
    let button = Point::new(
        pill.x + pill.width
            - 6.0
            - (2.0 * crate::shared::kit::tokens::size::ICON_BUTTON + picker::SPACING)
            + crate::shared::kit::tokens::size::ICON_BUTTON / 2.0,
        pill.y + pill.height / 2.0,
    );
    let mut s = session(true);
    s.glossary = glossary::Menu::sample(&["Ashen Tides", "Other"], "", false);
    let sent = shot::click(s.view(size, at, false), size, button);
    assert!(
        matches!(&sent[..], [Msg::Glossary(GlossaryMsg::Toggle)]),
        "{sent:?}"
    );
    let _ = s.update(sent.into_iter().next().unwrap());
    assert!(s.glossary.is_open() && s.picker_open());
    let texts = shot::texts(s.view(size, at, false));
    for want in [
        "None",
        "Ashen Tides",
        "Other",
        "New glossary",
        "Edit glossaries…",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    // a language list closes it
    let _ = s.update(Msg::Picker(picker::Msg::Open(picker::Side::Target)));
    assert!(!s.glossary.is_open());
    let _ = s.update(Msg::Glossary(GlossaryMsg::Toggle));
    assert!(s.glossary.is_open() && !s.picker.is_open());
    // a pick: translates again (the phase restarts) and closes the list
    s.phase = Phase::Shown(Shown {
        image: frame(4, 4),
        blocks: Vec::new(),
        offer: None,
        outdated: Box::default(),
        failed: 0,
        local: false,
    });
    let _ = s.update(Msg::Glossary(GlossaryMsg::Pick("other".into())));
    assert!(!s.glossary.is_open());
    assert_eq!(s.glossary.active, "other");
    assert!(
        matches!(s.phase, Phase::Translating | Phase::Consent(_)),
        "translates again"
    );
    // the same pick again changes nothing
    s.phase = Phase::Failed(problem("x".into(), false));
    let _ = s.update(Msg::Glossary(GlossaryMsg::Pick("other".into())));
    assert!(matches!(s.phase, Phase::Failed(_)));
    // Esc and a tap on the screen close the list
    let _ = s.update(Msg::Glossary(GlossaryMsg::Toggle));
    assert!(s.picker_open());
    s.close_picker();
    assert!(!s.glossary.is_open());
}

/// The word card's Add to glossary: G / the button opens the form on the
/// capitalised name; Save writes the term into the glossary file (a new
/// glossary when none exists), kept as is or always as the typed word.
#[test]
fn the_word_card_adds_a_term_to_a_glossary() {
    use glossary::{AddForm, AddMsg, guess};
    assert_eq!(guess("Bring the Vyrnhold key"), "Vyrnhold");
    assert_eq!(guess("Go to Vyrnhold."), "Vyrnhold");
    assert_eq!(guess("Quit game"), "Quit game", "no name: the whole text");
    let mut s = session(true);
    let _ = s.update(shown(vec![block(
        "Bring the Vyrnhold key",
        "أحضر مفتاح",
        [0.0, 0.0, 100.0, 40.0],
    )]));
    s.click(Point::new(50.0, 20.0));
    assert!(s.has_card() && !s.adding());
    let _ = s.update(Msg::AddStart);
    assert!(s.adding() && s.picker_open(), "Esc closes the form first");
    let _ = s.update(Msg::Add(AddMsg::Term("Vyrnhold".into())));
    let _ = s.update(Msg::Add(AddMsg::Always("فيرنهولد".into())));
    let form = s.card.as_ref().unwrap().add.clone().unwrap();
    assert_eq!((form.term.as_str(), form.keep), ("Vyrnhold", false));
    s.close_picker();
    assert!(!s.adding() && s.has_card());
    // saving: a new glossary named for the window; the term fixed for Arabic
    let dir = std::env::temp_dir().join(format!("oc-card-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let new = AddForm {
        name: "Ashen Tides".into(),
        into: String::new(),
        ..form
    };
    let (slug, name) = new.save(&dir, "ar").unwrap();
    assert_eq!(
        (slug.as_str(), name.as_str()),
        ("ashen-tides", "Ashen Tides")
    );
    let g = crate::features::translate::glossary_store::load(&dir, &slug).unwrap();
    assert_eq!(g.terms.len(), 1);
    assert_eq!(
        g.terms[0].translations.get("ar").map(String::as_str),
        Some("فيرنهولد")
    );
    // again, kept as is, into that glossary: the term is replaced, not doubled
    let again = AddForm {
        keep: true,
        into: slug.clone(),
        term: "VYRNHOLD".into(),
        ..new
    };
    again.save(&dir, "ar").unwrap();
    let g = crate::features::translate::glossary_store::load(&dir, &slug).unwrap();
    assert_eq!(g.terms.len(), 1);
    assert!(g.terms[0].translations.is_empty(), "kept as is");
    assert!(again.save(&dir, "xx").is_ok(), "kept: no language needed");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The word card marks only names: capitalised words that don't start a
/// sentence ("We" after "Kaelith:" does).
#[test]
fn the_word_card_marks_names_not_sentence_starts() {
    let text = "Kaelith: We must reach Vyrnhold before nightfall. The Ash Warden waits";
    let words: Vec<&str> = text.split_whitespace().collect();
    let marked: Vec<&str> = (super::glossary::names(&words).iter().zip(&words))
        .filter(|(n, _)| **n)
        .map(|(_, w)| *w)
        .collect();
    assert_eq!(marked, ["Vyrnhold", "Ash", "Warden"]);
    assert_eq!(super::glossary::guess(text), "Vyrnhold");
}

/// Clicking a dotted name opens the form for THAT name, not the first one.
#[test]
fn a_clicked_name_is_the_forms_term() {
    let mut s = session(true);
    let _ = s.update(shown(vec![block(
        "Take the Vyrnhold key to Saltmarch.",
        "خذ المفتاح",
        [0.0, 0.0, 100.0, 40.0],
    )]));
    s.click(Point::new(50.0, 20.0));
    let _ = s.update(Msg::AddFor("Saltmarch".into()));
    let form = s.card.as_ref().unwrap().add.clone().unwrap();
    assert_eq!(form.term, "Saltmarch");
}

/// The glossary shows only on a game screen (owner, 2026-11-14): on a browser
/// page the word card's Add to glossary does nothing and no name is marked.
#[test]
fn off_a_game_screen_the_word_card_has_no_glossary() {
    use crate::features::translate::glossary::screen;
    let mut s = session(true);
    let _ = s.update(shown(vec![block(
        "Bring the Vyrnhold key",
        "أحضر مفتاح",
        [0.0, 0.0, 100.0, 40.0],
    )]));
    s.click(Point::new(50.0, 20.0));
    screen::saw_frame(true); // an address bar on the frame
    assert!(!screen::is_game());
    let _ = s.update(Msg::AddStart);
    assert!(!s.adding(), "no Add to glossary form off a game screen");
    let _ = s.update(Msg::AddFor("Vyrnhold".into()));
    assert!(!s.adding());
}

/// #90: parts an AI call lost leave the page shown with "N parts not
/// translated"; Retry translates again (the parts that came back are cached).
#[test]
fn lost_parts_offer_retry() {
    let mut s = session(true);
    let _ = s.update(Msg::Done(Ok(Shown {
        image: frame(4, 4),
        blocks: vec![block("Quit", "خروج", [10.0, 10.0, 50.0, 20.0])],
        offer: None,
        outdated: Box::default(),
        failed: 2,
        local: false,
    })));
    assert!(s.is_shown(), "the page is shown with what came back");
    let size = Size::new(1280.0, 720.0);
    let at = card::place(size, None, None);
    let texts = crate::shared::kit::testing::shot::texts(s.view(size, at, false)).join(" | ");
    assert!(
        texts.contains("2 parts not translated") && texts.contains("Retry"),
        "{texts}"
    );
    let _ = s.update(Msg::Retry);
    assert!(!s.is_shown(), "translating again");
}

/// F7 (#212): the pill's Original button, first of the three after the chips: dimmed until a
/// translation is shown; a press shows the original page, a second press the translation
/// again; a new translation starts on the translation.
#[test]
fn f7_the_original_button_toggles_the_page() {
    use crate::shared::kit::testing::shot;
    let size = Size::new(1280.0, 200.0);
    let at = card::place(size, None, None);
    let mut s = session(true);
    let pill = Rectangle::new(view::pill_at(Rectangle::with_size(size)), picker::PILL);
    let icon = crate::shared::kit::tokens::size::ICON_BUTTON;
    let button = Point::new(
        pill.x + pill.width - 6.0 - (4.0 * icon + 3.0 * picker::SPACING) + icon / 2.0,
        pill.y + pill.height / 2.0,
    );
    let press = |s: &Session| -> Vec<Msg> { shot::click(s.view(size, at, false), size, button) };
    assert!(press(&s).is_empty(), "nothing translated yet: dimmed");
    let _ = s.update(shown(Vec::new()));
    assert!(s.image().is_some(), "the translation shows");
    assert!(matches!(press(&s)[..], [Msg::Original]), "{:?}", press(&s));
    let _ = s.update(Msg::Original);
    assert!(s.image().is_none(), "the original page shows");
    let _ = s.update(Msg::Original);
    assert!(s.image().is_some(), "pressed again: the translation");
    let _ = s.update(Msg::Original);
    let _ = s.run(false);
    assert!(!s.original, "a new translation starts on the translation");
}

/// F7: while the Original button is on, Snip sees the original page (`seen`, so the session
/// stays to return to), and a tap on a block opens no word card.
#[test]
fn f7_original_on_snip_sees_the_original_and_taps_open_nothing() {
    let mut s = session(true);
    let _ = s.update(shown(vec![block("a", "b", [60.0, 20.0, 40.0, 20.0])]));
    let translated = s.seen();
    assert_ne!(translated, Some(s.frame.clone()), "the translated page");
    let _ = s.update(Msg::Original);
    assert_eq!(s.seen(), Some(s.frame.clone()), "the original frame");
    s.click(Point::new(80.0, 30.0));
    assert!(s.take_chat().is_none(), "no word card over the original");
    let _ = s.update(Msg::Original);
    assert_eq!(s.seen(), translated, "back to the translated page");
    s.click(Point::new(80.0, 30.0));
    assert!(s.take_chat().is_some(), "the word card again");
}

fn selected_words() -> Vec<crate::features::text_reading::TextBlock> {
    vec![crate::features::text_reading::TextBlock {
        text: "Bring the Sunstone".into(),
        bounds: [20.0, 20.0, 120.0, 20.0],
        confidence: 1.0,
        words: Vec::new(),
    }]
}

fn card_texts(s: &Session) -> Vec<String> {
    let size = Size::new(1920.0, 1080.0);
    crate::shared::kit::testing::shot::texts(s.view(size, card::place(size, None, None), false))
}

/// W112 review (replaces W106's download-card test): selected words translated in place with no
/// model on disk get the full-screen translate's download card, and stay selected-words mode.
#[test]
fn selected_words_without_the_model_get_the_download_card() {
    let (mut s, _) = Session::start_text(
        frame(200, 100),
        selected_words(),
        1.0,
        Arc::new(Cache::new(8)),
    )
    .expect("a session");
    assert!(s.text_only());
    let _ = s.update(Msg::Offline(en_ar(), 117_600_822));
    assert!(matches!(&s.phase, Phase::Consent(Some((_, 117_600_822)))));
    assert!(s.text_only(), "still the selected words");
    let texts = card_texts(&s);
    assert!(texts.iter().any(|t| t == "Download"), "{texts:?}");
}

/// W112 review (replaces W106's "already in" test): text already in the target language says so
/// quietly (the pill's one card), it is not a crash and not a drawn translation.
#[test]
fn selected_words_already_in_the_target_say_so() {
    let (mut s, _) = Session::start_text(
        frame(200, 100),
        selected_words(),
        1.0,
        Arc::new(Cache::new(8)),
    )
    .expect("a session");
    let note = "This text is already in English";
    let _ = s.update(Msg::Done(Err(problem(note.into(), false))));
    assert!(s.translated_text().is_none(), "nothing was drawn");
    assert!(card_texts(&s).iter().any(|t| t == note));
}

fn local_failed() -> Error {
    Error::Ai(AiError::LocalFailed {
        why: "Load model from C:\\Users\\x\\OptimaMT-en-es\\encoder_model_quantized.onnx failed:system error number 13"
            .into(),
        pair: ("en", "es"),
    })
}

// W116 AC-4: a local model that failed is a calm card: a plain headline with
// no raw path, the detail behind "Show details", and Try again (files fine) or
// Repair model (a file fails its sha256): never "Set up AI".
#[test]
fn ac4_a_failed_local_model_offers_try_again_or_repair_never_set_up_ai() {
    let size = Size::new(1280.0, 720.0);
    let at = card::place(size, None, None);
    for (damaged, want, redo) in [
        (false, "Try again", Redo::Again),
        (true, "Repair model", Redo::Repair("en", "es")),
    ] {
        let p = problem_with(&local_failed(), |_| damaged);
        assert_eq!(p.redo, Some(redo));
        assert!(!p.setup, "a local model problem is not an AI setup problem");
        assert!(!p.message.contains("text recognition"), "{}", p.message);
        assert!(
            p.message
                .starts_with("The translation model on this PC could not start. Load model"),
            "{}",
            p.message
        );
        let mut s = session(true);
        s.phase = Phase::Failed(p);
        let texts = crate::shared::kit::testing::shot::texts(s.view(size, at, false)).join(" | ");
        assert!(texts.contains(want), "{texts}");
        assert!(texts.contains("Show details"), "{texts}");
        assert!(!texts.contains("Set up AI"), "{texts}");
        assert!(!texts.contains("C:\\"), "no raw path while folded: {texts}");
        assert!(!texts.contains("Local translation failed"), "{texts}");
    }
    // the others keep today's card
    let missing = problem_with(&Error::Ai(AiError::Offline("x".into())), |_| true);
    assert!(missing.setup && missing.redo.is_none());
    // (Display is for logs: English, not the card's words)
    assert!(
        local_failed()
            .to_string()
            .starts_with("Local translation model failed")
    );
}

// W116 AC-5: Try again translates again from the failed card; a card without
// a local fix ignores the message.
#[test]
fn ac5_try_again_translates_again_from_the_failed_card() {
    let mut s = session(true);
    s.phase = Phase::Failed(problem_with(&local_failed(), |_| false));
    let _ = s.update(Msg::Redo);
    assert!(
        matches!(s.phase, Phase::Translating | Phase::Consent(_)),
        "{:?}",
        s.phase
    );
    let mut s = session(true);
    s.phase = Phase::Failed(problem("Already in English".into(), false));
    let _ = s.update(Msg::Redo);
    assert!(matches!(s.phase, Phase::Failed(_)));
}

/// English into English (1.0.2): one quiet line beside the pill, never the error card.
#[test]
fn already_in_the_target_is_a_quiet_line_not_an_error_card() {
    let mut s = session(true);
    let said = |s: &Session| {
        let size = Size::new(1280.0, 720.0);
        crate::shared::kit::testing::shot::texts(s.view(size, card::place(size, None, None), false))
    };
    s.phase = Phase::Failed(problem_of(&Error::Ai(AiError::AlreadyIn("en"))));
    let texts = said(&s);
    assert!(texts.iter().any(|t| t == "Already in English"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == t!(tp_failed)), "{texts:?}");
    // a real failure keeps its card
    s.phase = Phase::Failed(problem_with(&local_failed(), |_| false));
    let texts = said(&s);
    assert!(texts.iter().any(|t| t == t!(tp_failed)), "{texts:?}");
}

// W116 AC-7: Repair model checks and removes files on a thread (never in the
// update): the card shows the work at once, and only its end asks for the files again
// (the normal download card: nothing of en -> es is on the test PC).
#[test]
fn ac7_repair_model_works_in_the_background_then_asks_for_the_files() {
    let mut s = session(true);
    s.phase = Phase::Failed(problem_with(&local_failed(), |_| true));
    let task = s.update(Msg::Redo);
    assert!(
        matches!(s.phase, Phase::Translating) && s.work.is_some(),
        "working, not blocked: {:?}",
        s.phase
    );
    drop(task);
    // a late Repaired changes nothing outside that wait
    let mut other = session(true);
    other.phase = Phase::Failed(problem("x".into(), false));
    let _ = other.update(Msg::Repaired);
    assert!(matches!(other.phase, Phase::Failed(_)));
    let _ = s.update(Msg::Repaired);
    assert!(
        matches!(s.phase, Phase::Translating | Phase::Consent(_)),
        "asks for the files again (the download card) or translates: {:?}",
        s.phase
    );
}

/// R-18: one selected word translated in place (e.g. Arabic heading "القهوة" -> "Coffee" /
/// "The coffee" in a 46x45 box on a 640x160 page, or English "Coffee" -> "El café" / "Run" ->
/// "Ejecutar") is NEVER truncated with an ellipsis: it grows into free background space like
/// multi-word translate, and when boxed in by adjacent words it shrinks to show the whole word.
#[test]
fn r18_one_word_in_place_translate_never_truncates_with_ellipsis() {
    use crate::features::translate::pipeline::Deps;

    struct Fixed(String);
    impl Deps for Fixed {
        fn recognize(
            &self,
            _: &[u8],
            _: u32,
            _: u32,
        ) -> Result<Vec<text_reading::TextBlock>, text_reading::OcrError> {
            Ok(Vec::new())
        }
        fn translate(
            &self,
            texts: &[String],
            _: &str,
        ) -> Result<Vec<String>, crate::features::ask_ai::AiError> {
            Ok(vec![self.0.clone(); texts.len()])
        }
    }

    let make_page = |w: u32, h: u32, word: [u32; 4], neighbours: &[[u32; 4]]| -> image::Handle {
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        let mut fill = |[x, y, bw, bh]: [u32; 4]| {
            for py in y..(y + bh).min(h) {
                for px in x..(x + bw).min(w) {
                    let i = ((py * w + px) * 4) as usize;
                    rgba[i] = 20;
                    rgba[i + 1] = 20;
                    rgba[i + 2] = 20;
                }
            }
        };
        let [wx, wy, ww, wh] = word;
        fill([wx + 4, wy + 6, ww.saturating_sub(8), 4]);
        fill([wx + 4, wy + wh / 2, ww.saturating_sub(8), 4]);
        fill([wx + 4, wy + wh.saturating_sub(10), ww.saturating_sub(8), 4]);
        for n in neighbours {
            fill(*n);
        }
        image::Handle::from_rgba(w, h, rgba)
    };

    // Case 1: Arabic heading "القهوة" in a 46x45 box (the exact rel-w124 62x61 crop case) on an
    // open white page, translated into English "Coffee" and "The coffee".
    for translation in ["Coffee", "The coffee"] {
        let word = [300, 50, 46, 45];
        let img = make_page(640, 160, word, &[]);
        let lines = vec![text_reading::TextBlock {
            text: "القهوة".into(),
            bounds: [
                word[0] as f32,
                word[1] as f32,
                word[2] as f32,
                word[3] as f32,
            ],
            confidence: 1.0,
            words: Vec::new(),
        }];
        let (s, _) =
            Session::start_text(img.clone(), lines, 1.0, Arc::new(Cache::new(8))).expect("session");
        let deps = Ok((Fixed(translation.into()), "en".to_string()));
        let shown = translate_with(
            &img,
            s.area,
            &s.cache,
            &deps,
            s.only.clone(),
            |_| {},
            || false,
        )
        .expect("translated");
        let image::Handle::Rgba { width, pixels, .. } = &shown.image else {
            panic!("rgba");
        };
        let (mut min_x, mut max_x) = (u32::MAX, 0u32);
        for py in 35..115 {
            for px in 100..500 {
                let i = ((py * width + px) * 4) as usize;
                if pixels[i] < 200 {
                    min_x = min_x.min(px);
                    max_x = max_x.max(px);
                }
            }
        }
        assert!(min_x < max_x, "{translation}: nothing drawn");
        let ink_w = max_x - min_x + 1;
        assert!(
            ink_w > 54,
            "{translation}: drawn ink too narrow ({ink_w} px, x={min_x}..={max_x}) - truncated instead of growing into free space"
        );
    }

    // Case 2: English single word "Coffee" -> Spanish "El café" and "Run" -> "Ejecutar"
    // on open white background: must grow into free space and draw the whole translation.
    for (orig, tr) in [("Coffee", "El café"), ("Run", "Ejecutar")] {
        let word = [200, 50, 46, 36];
        let img = make_page(640, 160, word, &[]);
        let lines = vec![text_reading::TextBlock {
            text: orig.into(),
            bounds: [
                word[0] as f32,
                word[1] as f32,
                word[2] as f32,
                word[3] as f32,
            ],
            confidence: 1.0,
            words: Vec::new(),
        }];
        let (s, _) =
            Session::start_text(img.clone(), lines, 1.0, Arc::new(Cache::new(8))).expect("session");
        let deps = Ok((Fixed(tr.into()), "es".to_string()));
        let shown = translate_with(
            &img,
            s.area,
            &s.cache,
            &deps,
            s.only.clone(),
            |_| {},
            || false,
        )
        .expect("translated");
        let image::Handle::Rgba { width, pixels, .. } = &shown.image else {
            panic!("rgba");
        };
        let (mut min_x, mut max_x) = (u32::MAX, 0u32);
        for py in 35..105 {
            for px in 100..500 {
                let i = ((py * width + px) * 4) as usize;
                if pixels[i] < 200 {
                    min_x = min_x.min(px);
                    max_x = max_x.max(px);
                }
            }
        }
        assert!(min_x < max_x, "{orig} -> {tr}: nothing drawn");
        let ink_w = max_x - min_x + 1;
        assert!(
            ink_w > 54,
            "{orig} -> {tr}: drawn ink too narrow ({ink_w} px, x={min_x}..={max_x}) - truncated instead of growing into free space"
        );
    }

    // Case 3: Single selected word tightly boxed in by adjacent words on both left & right
    // (zero free space): must still draw the translation inside its box without overlapping
    // the neighbours and without failing or leaving it untranslated.
    let word = [200, 50, 46, 36];
    let left_word = [120, 50, 74, 36];
    let right_word = [252, 50, 90, 36];
    let img = make_page(640, 160, word, &[left_word, right_word]);
    let lines = vec![text_reading::TextBlock {
        text: "Run".into(),
        bounds: [
            word[0] as f32,
            word[1] as f32,
            word[2] as f32,
            word[3] as f32,
        ],
        confidence: 1.0,
        words: Vec::new(),
    }];
    let (sess, _) =
        Session::start_text(img.clone(), lines, 1.0, Arc::new(Cache::new(8))).expect("session");
    let deps = Ok((Fixed("Ejecutar".into()), "es".to_string()));
    let shown = translate_with(
        &img,
        sess.area,
        &sess.cache,
        &deps,
        sess.only.clone(),
        |_| {},
        || false,
    )
    .expect("boxed-in translated");
    assert_eq!(shown.blocks.len(), 1);
    assert_eq!(shown.blocks[0].translation, "Ejecutar");
}

#[test]
fn style_e_translate_pill_renders_two_tone_segments() {
    use crate::shared::kit::testing::shot;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
    let s = session(true);
    let size = Size::new(640.0, 120.0);
    let at = card::place(size, None, None);
    for theme in [&SAPPHIRE, &DAYLIGHT] {
        themes::set(theme);
        let px = shot::render(
            s.view(size, at, false),
            size.width as u32,
            size.height as u32,
        );
        assert!(
            shot::two_tone_column(
                &px,
                size.width as u32,
                size.height as u32,
                theme,
                crate::shared::kit::tokens::widget_e::PILL_TRAY_PAD,
            ),
            "{}: no track ring round a raised widget segment",
            theme.id
        );
    }
    themes::set(&SAPPHIRE);
}

/// L-01: a failed text reading says so plainly first, the engine's words after.
#[test]
fn l01_a_failed_text_reading_has_a_translated_first_sentence() {
    use crate::features::text_reading::OcrError;
    use crate::shared::app_language::{Lang, S, restore, set, snapshot, tr};
    let before = snapshot();
    let e = Error::Ocr(OcrError::Engine("boom".into()));
    for lang in Lang::ALL {
        set(lang);
        let said = problem_of(&e).message;
        assert!(said.starts_with(tr(S::tp_read_failed)), "{said}");
        assert!(said.ends_with(&format!(". {e}")), "{said}");
    }
    restore(before);
}
