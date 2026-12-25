//! Onboarding's tests: the flow, Finish, and every step as drawn.
use std::path::PathBuf;

use iced::{Point, Size};

use super::*;
use crate::features::settings::{self, KeyMessage, PRESETS, tests::tmp};
use crate::features::translate::screens::language_picker as picker;
use crate::shared::config::{Config, Provider, Theme};
use crate::shared::kit::testing::shot;
use crate::shared::secrets::{MemoryStore, Secret};
use crate::shared::theme;

/// `update` with the keyring calls run at once (the shell runs them on a thread).
fn update(state: &mut State, message: Message) -> Outcome {
    let out = super::update(state, message);
    for job in state.take_key_jobs() {
        let k = job.run();
        super::update(state, Message::Settings(settings::Message::ApiKey(k)));
    }
    out
}

/// A Settings row's message.
fn row(state: &mut State, message: settings::Message) {
    update(state, Message::Settings(message));
}

/// A fake key, built at run time (no key-shaped literal in the source).
fn fake_key() -> String {
    ["FAKE", "9876543210"].join("-")
}

fn state(path: Option<PathBuf>) -> State {
    State::new(Config::default(), path, Box::new(MemoryStore::default()))
}

fn next(s: &mut State, times: usize) {
    for _ in 0..times {
        update(s, Message::Next);
    }
}

fn texts(s: &State) -> Vec<String> {
    shot::texts(view(s))
}

/// F6-1: "Try it" comes right after Welcome; F6-2: a row ticks "Tried" when
/// its own key is pressed (not before the step, not another key), and the
/// global shortcuts are held off only on that step; F6-3: Welcome no longer
/// asks the Snap choice.
#[test]
fn f6_try_it_ticks_the_pressed_keys() {
    use crate::features::settings::Chord;
    let key = |ctrl: bool, alt: bool, shift: bool, k: &str| {
        Message::Pressed(Chord {
            ctrl,
            alt,
            shift,
            logo: false,
            key: k.into(),
        })
    };
    let mut s = state(None);
    assert_eq!(STEPS[2].id, Step::Try, "right after Welcome");
    assert!(!s.trying());
    update(&mut s, key(true, false, true, "Space"));
    assert!(!s.tried(0), "not before the step");
    next(&mut s, 1);
    assert!(
        !texts(&s).iter().any(|t| t == "Selection"),
        "Welcome keeps only Keep up to date: {:?}",
        texts(&s)
    );
    next(&mut s, 1);
    assert_eq!(s.step(), Step::Try);
    assert!(s.trying());
    assert!(texts(&s).iter().any(|t| t == "Press it to try"));
    update(&mut s, key(false, true, false, "KeyA")); // Alt+A = Snip
    assert_eq!((s.tried(0), s.tried(1), s.tried(2)), (false, true, false));
    update(&mut s, key(false, false, false, "KeyA"));
    update(&mut s, key(true, false, true, "Space")); // Ctrl+Shift+Space
    update(&mut s, key(false, true, true, "KeyT")); // Alt+Shift+T
    assert_eq!((s.tried(0), s.tried(1), s.tried(2)), (true, true, true));
    assert!(texts(&s).iter().any(|t| t == "Tried"));
    next(&mut s, 1);
    assert!(!s.trying(), "the shortcuts work again");
}

/// Back is off on the first step (a click does nothing), Next stops at Done,
/// a pill of the track jumps to its step.
#[test]
fn the_browser_is_preselected_and_steps_stay_in_range() {
    let mut s = state(None);
    assert_eq!(s.config().ai.provider, Provider::Browser);
    let back = shot::click(
        view(&s),
        WINDOW_SIZE,
        Point::new(50.0, WINDOW_SIZE.height - 30.0),
    );
    assert!(back.is_empty(), "Back is off on step 1: {back:?}");
    update(&mut s, Message::Back);
    assert_eq!(s.step(), Step::Language, "your language comes first");
    next(&mut s, 9);
    assert_eq!(s.step(), Step::Done);
    assert!(texts(&s).iter().any(|t| t == "Finish"));
    update(&mut s, Message::Back);
    assert_eq!(s.step(), Step::Look);
    let back = shot::click(
        view(&s),
        WINDOW_SIZE,
        Point::new(50.0, WINDOW_SIZE.height - 30.0),
    );
    assert!(matches!(back[..], [Message::Back]), "{back:?}");
    // the track: "1. Language" … "6. Done", each a jump
    let t = texts(&s);
    for label in [
        "1. Language",
        "2. Welcome",
        "3. Try it",
        "4. Connect AI",
        "5. Look",
        "6. Done",
    ] {
        assert!(t.iter().any(|x| x == label), "{label}: {t:?}");
    }
    let pill = shot::click(view(&s), WINDOW_SIZE, Point::new(100.0, 64.0));
    assert!(
        matches!(pill[..], [Message::Go(Step::Language)]),
        "{pill:?}"
    );
}

#[test]
fn wayland_adds_the_screenshot_step_and_asks_once_at_a_time() {
    let mut s = state(None);
    next(&mut s, 3);
    assert_eq!(s.step(), Step::Ai, "no Screenshots step off Wayland");
    let mut s = state(None).on_wayland(true);
    next(&mut s, 3);
    assert_eq!(s.step(), Step::Screenshots);
    assert!(texts(&s).iter().any(|t| t == "4. Screenshots"));

    // Allow sends one request; a second click while it is out sends none.
    assert_eq!(update(&mut s, Message::Allow), Outcome::AskScreenshot);
    assert_eq!(s.access, Access::Asking);
    assert_eq!(update(&mut s, Message::Allow), Outcome::None);
    assert!(texts(&s).iter().any(|t| t.contains("Waiting")));
    // Refused: said so, and Allow works again.
    update(
        &mut s,
        Message::Allowed(Err(crate::shared::platform::capture::CaptureError::from(
            "no portal".to_string(),
        ))),
    );
    let t = texts(&s);
    assert!(
        t.iter().any(|t| t.contains("Not allowed (no portal)")),
        "{t:?}"
    );
    #[cfg(target_os = "linux")]
    {
        let refused = crate::shared::platform::capture::CaptureError::Refused(
            "refused by the desktop".into(),
        );
        update(&mut s, Message::Allowed(Err(refused)));
        let t = texts(&s);
        assert!(
            t.iter().any(|t| t.starts_with("Your desktop said no")),
            "{t:?}"
        );
    }
    assert_eq!(update(&mut s, Message::Allow), Outcome::AskScreenshot);
    update(&mut s, Message::Allowed(Ok(())));
    assert_eq!(s.access, Access::Allowed);
    assert!(texts(&s).iter().any(|t| t == "Allowed"));
    // Next goes on whatever the answer.
    next(&mut s, 1);
    assert_eq!(s.step(), Step::Ai);
    // The prompt after a refused capture uses the same control.
    let mut access = Access::Unasked;
    assert_eq!(ask(&mut access, Message::Allow), Outcome::AskScreenshot);
    let t = shot::texts(prompt_view(&access));
    assert!(t.iter().any(|t| t.contains("needs screenshot permission")));
    let px = shot::save(
        "onboarding-prompt",
        prompt_view(&Access::Unasked),
        PROMPT_SIZE,
    );
    assert!(!px.is_empty());
}

/// Finish writes what the rows picked: Claude with a key (the key stays out
/// of the file), a light theme card.
#[test]
fn finish_writes_the_picked_config() {
    let path = tmp("onboarding-claude");
    let mut s = state(Some(path.clone()));
    next(&mut s, 3);
    row(&mut s, settings::Message::Provider(Provider::Anthropic));
    row(
        &mut s,
        settings::Message::ApiKey(KeyMessage::Input(Secret::new(fake_key()))),
    );
    row(&mut s, settings::Message::ApiKey(KeyMessage::Save));
    next(&mut s, 1);
    assert_eq!(s.step(), Step::Look);
    row(&mut s, settings::Message::ThemeCard("frost"));
    next(&mut s, 1);
    assert_eq!(s.step(), Step::Done);
    let Outcome::Finished(_, cfg) = update(&mut s, Message::Finish) else {
        panic!("{:?}", s.error)
    };
    let (back, warnings) = Config::load_from(&path);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(back, cfg);
    assert_eq!(back.ai.provider, Provider::Anthropic);
    assert_eq!(
        back.ai.model,
        crate::features::ask_ai::DEFAULT_ANTHROPIC_MODEL
    );
    assert_eq!(
        (back.theme, back.appearance.light.as_str()),
        (Theme::Light, "frost")
    );
    assert_eq!(back.update.auto, Some(true), "the switch is pre-set on");
    assert!(back.general.autostart, "pre-set on");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("FAKE"), "the key stays out of the file");
    theme::apply(Theme::Dark);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// L12: Finish writes only what onboarding changed, on the file as it is now: a hint seen
/// while it was open stays, and the pending flag of the first run is cleared.
#[test]
fn finish_keeps_what_was_written_meanwhile_and_ends_the_first_run() {
    let path = tmp("onboarding-meanwhile");
    let mut pending = Config::default();
    pending.general.onboarding_pending = true;
    let mut s = State::new(
        pending.clone(),
        Some(path.clone()),
        Box::new(MemoryStore::default()),
    );
    // a background write while onboarding is open (the first run's flag, then a hint)
    crate::shared::config::update_at(Some(&path), |c| {
        c.general.onboarding_pending = true;
        c.general.ctrl_hint_seen = true;
    })
    .unwrap();
    assert!(!pending.onboarded(true), "still the first run");
    next(&mut s, 3);
    row(&mut s, settings::Message::Provider(Provider::Anthropic));
    next(&mut s, 2);
    let Outcome::Finished(_, cfg) = update(&mut s, Message::Finish) else {
        panic!("{:?}", s.error)
    };
    let (back, _) = Config::load_from(&path);
    assert_eq!(back, cfg);
    assert!(
        back.general.ctrl_hint_seen,
        "the hint written meanwhile stays"
    );
    assert!(!back.general.onboarding_pending);
    assert!(back.onboarded(true));
    assert_eq!(back.ai.provider, Provider::Anthropic);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Your language comes first, the OS language preselected (English in tests:
/// `config::os_language`); a pick from the list (search, Enter) is the
/// translate target and the app language, Finish writes it, and the list stays.
#[test]
fn your_language_comes_first_and_the_pick_lands_in_the_config() {
    assert_eq!(STEPS[0].id, Step::Language);
    let path = tmp("onboarding-language");
    let mut s = state(Some(path.clone()));
    assert_eq!(s.step(), Step::Language);
    assert_eq!(s.config().translate.target, "en", "the OS language");
    assert_eq!(s.config().general.language, "en", "shown = kept");
    let t = texts(&s);
    assert!(t.iter().any(|t| t == "Your language"), "{t:?}");
    assert!(
        t.iter().any(|t| t == "Suggested"),
        "the list is open: {t:?}"
    );
    let pick = |s: &mut State, m| update(s, Message::Language(m));
    pick(&mut s, picker::Msg::Query("fren".into()));
    pick(&mut s, picker::Msg::First);
    assert_eq!(s.config().translate.target, "fr");
    assert_eq!(s.config().general.language, "fr");
    // (L-01: the app speaks French from here)
    assert_eq!(
        crate::shared::app_language::current(),
        crate::shared::app_language::Lang::Fr
    );
    assert!(s.picker.is_open(), "the list stays");
    // Tab (the source list elsewhere) changes nothing here
    pick(&mut s, picker::Msg::Key(picker::Nav::Tab));
    assert!(s.picker.is_open() && s.picker.picks().contains(&"fr".to_string()));
    let t = texts(&s);
    assert!(
        t.iter()
            .any(|t| t.contains("anglais → français") && t.contains("Mo")),
        "the model the first translation downloads: {t:?}"
    );
    let Outcome::Finished(_, cfg) = update(&mut s, Message::Finish) else {
        panic!("{:?}", s.error)
    };
    let (back, _) = Config::load_from(&path);
    assert_eq!(back, cfg);
    assert_eq!(
        (
            back.translate.target.as_str(),
            back.general.language.as_str()
        ),
        ("fr", "fr")
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// The two languages (owner, 2026-12-25): "Translate into" follows "Your language" until it is
/// picked by itself; from then on each has its own.
#[test]
fn translate_into_is_a_language_of_its_own() {
    let mut s = state(None);
    let pick = |s: &mut State, code: &str| {
        update(s, Message::Language(picker::Msg::Pick(code.into())));
    };
    let both = |s: &State| {
        let c = s.config();
        (c.general.language.clone(), c.translate.target.clone())
    };
    pick(&mut s, "de");
    assert_eq!(both(&s), ("de".into(), "de".into()));
    update(&mut s, Message::Into(true));
    assert!(s.picker.is_open() && s.picker.target == "de");
    pick(&mut s, "ja");
    assert_eq!(both(&s), ("de".into(), "ja".into()));
    update(&mut s, Message::Into(false));
    assert_eq!(s.picker.target, "de", "its own again");
    pick(&mut s, "en");
    assert_eq!(both(&s), ("en".into(), "ja".into()), "left alone");
    let t = texts(&s);
    assert!(t.iter().any(|t| t == "Translate into"), "{t:?}");
    assert!(t.iter().any(|t| t == "日本語"), "{t:?}");
    // a press on its card
    let press = shot::click(view(&s), WINDOW_SIZE, Point::new(120.0, 240.0));
    assert!(matches!(press[..], [Message::Into(true)]), "{press:?}");
}

/// A config that already has a target keeps it: preselected, and written back
/// as it was when the user just goes on.
#[test]
fn a_stored_target_is_preselected_and_kept() {
    let mut base = Config::default();
    base.translate.target = "ar".into();
    let mut s = State::new(base, None, Box::new(MemoryStore::default()));
    assert_eq!(s.picker.target, "ar");
    next(&mut s, 9);
    assert_eq!(s.config().translate.target, "ar");
}

/// What the note says per target: the model and its size, English's own
/// case, and a language with no local model (AI).
#[test]
fn the_note_names_the_model_the_first_translation_downloads() {
    use super::steps::language::model_note;
    assert!(model_note("ar").starts_with("Your first translation downloads English → Arabic"));
    assert!(model_note("en").contains("into English"));
    assert!(
        model_note("tr").contains("choose AI"),
        "{}",
        model_note("tr")
    );
}

/// The last step shows Settings' Start-with-the-OS row (pre-set on) and the
/// shortcut really set; the first step Settings' Keep up to date row.
#[test]
fn the_switches_are_settings_rows_and_kept() {
    let mut s = state(None);
    next(&mut s, 1);
    assert!(texts(&s).iter().any(|t| t == "Keep OpenCircle up to date"));
    row(&mut s, settings::Message::AutoUpdate(false));
    assert_eq!(s.config().update.auto, Some(false));
    next(&mut s, 4);
    assert_eq!(s.step(), Step::Done);
    let t = texts(&s);
    assert!(
        t.iter()
            .any(|t| t == crate::shared::app_language::tr(settings::START_LABEL)),
        "{t:?}"
    );
    let keys = settings::key_labels(&s.config().shortcut).join("+");
    assert!(t.iter().any(|t| t.contains(&keys)), "{keys}: {t:?}");
    row(&mut s, settings::Message::Autostart(false));
    assert!(!s.config().general.autostart);
}

/// A local preset needs no key; Skip puts the AI settings back as loaded.
#[test]
fn a_local_preset_and_skip() {
    let path = tmp("onboarding-ollama");
    let mut s = state(Some(path.clone()));
    next(&mut s, 3);
    row(
        &mut s,
        settings::Message::Provider(Provider::OpenaiCompatible),
    );
    let local = PRESETS.iter().find(|p| p.local).copied().unwrap();
    row(&mut s, settings::Message::Preset(local));
    assert!(
        texts(&s)
            .iter()
            .any(|t| t == "Not needed for a server on this PC")
    );
    let Outcome::Finished(_, cfg) = update(&mut s, Message::Finish) else {
        panic!("{:?}", s.error)
    };
    assert_eq!(cfg.ai.provider, Provider::OpenaiCompatible);
    assert_eq!(cfg.ai.base_url, local.base_url);
    assert!(!cfg.ai.model.is_empty());
    // Skip: the AI settings as they were, on to the next step
    let mut s = state(Some(path.clone()));
    next(&mut s, 3);
    row(&mut s, settings::Message::Provider(Provider::Anthropic));
    update(&mut s, Message::Skip);
    assert_eq!(s.step(), Step::Look);
    assert_eq!(s.config().ai, Config::default().ai);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// A server of your own with no URL yet can't be written: Finish says why.
#[test]
fn finish_names_what_to_fix_and_an_unwritable_path() {
    let mut s = state(None);
    row(
        &mut s,
        settings::Message::Provider(Provider::OpenaiCompatible),
    );
    assert_eq!(update(&mut s, Message::Finish), Outcome::None);
    assert!(s.error.as_deref().unwrap().starts_with("Fix this first"));
    assert!(texts(&s).iter().any(|t| t.starts_with("Fix this first")));

    let dir = tmp("onboarding-blocked");
    std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
    std::fs::write(&dir, "a file where a folder should be").unwrap();
    let mut s = state(Some(dir.join("config.toml")));
    assert_eq!(update(&mut s, Message::Finish), Outcome::None);
    assert!(s.error.as_deref().unwrap().contains("Could not save"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn the_key_never_shows_up() {
    let mut s = state(None).on_wayland(true);
    let typing = settings::Message::ApiKey(KeyMessage::Input(Secret::new(fake_key())));
    assert!(!format!("{typing:?}").contains("FAKE"));
    row(&mut s, settings::Message::Provider(Provider::Anthropic));
    row(&mut s, typing);
    row(&mut s, settings::Message::ApiKey(KeyMessage::Save));
    s.step = Step::Ai;
    assert!(texts(&s).iter().any(|t| t == settings::KEY_MASK));
    for page in STEPS {
        s.step = page.id;
        let t = texts(&s);
        assert!(
            !t.iter().any(|t| t.contains("FAKE")),
            "{:?}: {t:?}",
            page.id
        );
    }
    assert!(!format!("{s:?}").contains("FAKE"));
}

/// The window has the design's fixed size: every step's page fits its body
/// (nothing scrolls, nothing is cut), the tallest AI step too.
#[test]
fn every_step_fits_the_fixed_window() {
    use crate::shared::kit::testing::shot::out_of_reach;
    let mut s = state(None).on_wayland(true);
    row(
        &mut s,
        settings::Message::Provider(Provider::OpenaiCompatible),
    );
    // the tallest: a Custom server's URL row too
    row(&mut s, settings::Message::Preset(settings::CUSTOM));
    for page in STEPS {
        s.step = page.id;
        let lost = out_of_reach((page.view)(&s), BODY);
        assert!(lost.is_empty(), "{:?}: out of reach {lost:?}", page.id);
        let lost = out_of_reach(view(&s), WINDOW_SIZE);
        assert!(lost.is_empty(), "{:?}: out of reach {lost:?}", page.id);
    }
}

/// The step's body: the window less its header, rim, padding, the track,
/// the footer and the gaps between them (the design's 680x525 window).
const BODY: Size = Size::new(638.0, 355.0);

#[test]
fn every_control_has_its_own_label() {
    use crate::shared::kit::tooltip::TIPS;
    use crate::shared::kit::tooltip::tests_support::assert_tips_add_something;
    let mut s = state(None).on_wayland(true);
    row(
        &mut s,
        settings::Message::Provider(Provider::OpenaiCompatible),
    );
    for page in STEPS {
        s.step = page.id;
        TIPS.with(|t| t.borrow_mut().clear());
        let _ = shot::render(view(&s), 680, 525);
        assert_tips_add_something(&format!("onboarding {:?}", page.id));
        let mut tips = TIPS.with(|t| t.borrow().clone());
        let n = tips.len();
        tips.sort();
        tips.dedup();
        assert_eq!(tips.len(), n, "{:?}: {tips:?}", page.id);
    }
}

/// Every step as drawn, in Sapphire and Daylight (the AI step with a key of
/// your own; the Screenshots step as Wayland shows it).
#[test]
fn every_step_matches_its_golden_image() {
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
    let mut failed = Vec::new();
    for t in [&SAPPHIRE, &DAYLIGHT] {
        for page in STEPS {
            let mut s = state(None).on_wayland(page.id == Step::Screenshots);
            s.step = page.id;
            if page.id == Step::Ai {
                row(&mut s, settings::Message::Provider(Provider::Anthropic));
            }
            themes::set(t);
            let name = format!(
                "onboarding-{}-{}",
                crate::shared::app_language::bare(page.label)
                    .to_lowercase()
                    .replace(' ', "-"),
                t.id
            );
            failed.extend(golden::check("screens", &name, WINDOW_SIZE, &[1.0], || {
                view(&s)
            }));
            // the Windows contact sheet (`OPENCIRCLE_RENDER_DIR`, Segoe UI)
            let _ = shot::save(&name, view(&s), WINDOW_SIZE);
        }
    }
    themes::set(&SAPPHIRE);
    theme::apply(Theme::Dark);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Picking Arabic in the Language step turns onboarding Arabic at once
/// (right to left), and every step as drawn in Arabic, in Sapphire and
/// Daylight (ARABIC_UI_SPEC.md; the English goldens above stay as they were).
#[test]
fn every_step_in_arabic_matches_its_golden_image() {
    use crate::shared::app_language::{self, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
    let mut failed = Vec::new();
    for t in [&SAPPHIRE, &DAYLIGHT] {
        for page in STEPS {
            let mut s = state(None).on_wayland(page.id == Step::Screenshots);
            app_language::set(Lang::En);
            update(&mut s, Message::Language(picker::Msg::Pick("ar".into())));
            assert_eq!(app_language::current(), Lang::Ar, "the pick speaks at once");
            assert_eq!(s.config().general.language, "ar");
            s.step = page.id;
            if page.id == Step::Ai {
                row(&mut s, settings::Message::Provider(Provider::Anthropic));
            }
            themes::set(t);
            let slug = (STEPS.iter().position(|p| p.id == page.id)).unwrap();
            let name = format!("onboarding-{slug}-ar-{}", t.id);
            failed.extend(golden::check("screens", &name, WINDOW_SIZE, &[1.0], || {
                view(&s)
            }));
            let _ = shot::save(&name, view(&s), WINDOW_SIZE);
        }
    }
    themes::set(&SAPPHIRE);
    app_language::set(Lang::En);
    theme::apply(Theme::Dark);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// L-01: every step, in every language, shows all its words: nothing drawn past
/// its box, out of the window or cut with "…".
#[test]
fn l01_every_step_is_readable_in_every_language() {
    use crate::shared::app_language::{self, Lang};
    let bad = crate::shared::kit::testing::every_language(|| {
        let lang = app_language::current();
        let mut bad = Vec::new();
        for wayland in [false, true] {
            for page in STEPS {
                let mut s = state(None).on_wayland(wayland);
                app_language::set(Lang::En);
                update(
                    &mut s,
                    Message::Language(picker::Msg::Pick(lang.code().into())),
                );
                s.step = page.id;
                let found = shot::unreadable(|| view(&s), WINDOW_SIZE);
                bad.extend(found.into_iter().map(|f| format!("{:?}: {f}", page.id)));
            }
        }
        bad
    });
    theme::apply(Theme::Dark);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// W108 (owner round 3): the step tabs fit one line each in every language, on Linux's
/// Wayland step list too (no wrapped "4. ربط الذكاء الاصطناعي"). Uses the kit's own layout.
#[test]
fn the_step_tabs_fit_on_one_line_in_every_language() {
    use crate::shared::app_language::{self, Lang};
    for lang in Lang::ALL {
        app_language::set(lang);
        for wayland in [false, true] {
            let s = state(None).on_wayland(wayland);
            let labels = s.tab_labels();
            let (widths, fits) =
                crate::shared::kit::segmented::spread_layout(flow::tabs_width(), &labels);
            assert!(fits, "{lang:?} wayland {wayland}: {labels:?}");
            // the pills fill the track, the longest label has the widest pill
            let longest = (0..labels.len())
                .max_by_key(|&i| labels[i].chars().count())
                .unwrap();
            let widest = (0..widths.len())
                .max_by(|&a, &b| widths[a].total_cmp(&widths[b]))
                .unwrap();
            assert_eq!(longest, widest, "{labels:?} {widths:?}");
        }
    }
    app_language::set(Lang::En);
}

/// Too little room: every pill shrinks alike and the answer says it does not fit.
#[test]
fn tabs_that_do_not_fit_say_so_and_shrink_alike() {
    let (w, fits) = crate::shared::kit::segmented::spread_layout(
        120.0,
        // one label clearly longer in any font (Windows measures with another font than Linux)
        &["1. Go", "2. A much longer label than the first"],
    );
    assert!(!fits);
    assert!(w[0] < w[1] && w.iter().sum::<f32>() < 120.0, "{w:?}");
}

/// L-01: the Language and Shortcuts steps as drawn in each new language, in Sapphire.
#[test]
fn l01_the_onboarding_steps_match_their_golden_images_in_the_new_languages() {
    use crate::shared::app_language::{self, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes::{self, SAPPHIRE};
    let mut failed = Vec::new();
    themes::set(&SAPPHIRE);
    for lang in [Lang::Es, Lang::Fr, Lang::De, Lang::Pt] {
        for step in [Step::Language, Step::Screenshots] {
            let mut s = state(None);
            app_language::set(Lang::En);
            update(
                &mut s,
                Message::Language(picker::Msg::Pick(lang.code().into())),
            );
            s.step = step;
            let slug = format!("onboarding-{step:?}-{}", lang.code()).to_lowercase();
            failed.extend(golden::check("screens", &slug, WINDOW_SIZE, &[1.0], || {
                view(&s)
            }));
        }
    }
    app_language::set(Lang::En);
    theme::apply(Theme::Dark);
    assert!(failed.is_empty(), "{failed:#?}");
}
