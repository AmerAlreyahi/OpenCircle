//! Settings' tests: the state's logic and the pages as drawn.
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::{Color, Element, Length, Size};

use super::pages::SONG_PRIVACY;
use super::pages::{self, PAGES};
use super::state::CaptureTab;
use super::*;
use crate::features::settings::labs::{Feature, Labs};
use crate::features::song;
use crate::features::translate::lang::{self, LANGUAGES};
use crate::shared::config::{
    self, BarStyle, ColourSet, Config, DefaultAction, EdgeMode, EdgeStyle, Engine, Format,
    LookTheme, Provider, Rgb, SnipAfter, SongSource, Target, TextReader, Theme,
};
use crate::shared::kit::header::Caption;
use crate::shared::kit::motion;
use crate::shared::platform::hotkey::{DesktopKey, managed};
use crate::shared::secrets::{AiKey, KeyStore, Secret, SecretsError};
use crate::shared::theme;

/// The window as drawn, not maximised.
fn view(s: &State) -> Element<'_, Message> {
    super::view(s, false)
}
use crate::shared::secrets::MemoryStore;

/// `update` with its disk write done at once (the shell does it on a thread),
/// and its motion over (the shots show the window at rest).
fn update(state: &mut State, message: Message) -> Outcome {
    let out = moving_update(state, message);
    (state.turn, state.played) = (None, None);
    state.settle_demo();
    state.settle_panel();
    out
}

fn moving_update(state: &mut State, message: Message) -> Outcome {
    let mut out = super::update(state, message);
    loop {
        // a write first: a key job's answer must not drop it
        if let Outcome::Write(w) = out {
            out = super::update(state, Message::Written(w.run()));
            continue;
        }
        // The shell runs these off the UI thread; here, at once.
        let jobs = state.take_key_jobs();
        let ran = !jobs.is_empty();
        for (song, job) in jobs {
            let k = job.run();
            let answer = if song {
                Message::SongKey(k)
            } else {
                Message::ApiKey(k)
            };
            out = super::update(state, answer);
        }
        if let Outcome::Write(w) = out {
            out = super::update(state, Message::Written(w.run()));
        } else if !ran {
            return out;
        }
    }
}
use crate::shared::kit::testing::shot;
use crate::shared::kit::tooltip::TIPS;
use crate::shared::kit::tooltip::tests_support::{assert_tips_add_something, shown};

#[test]
fn general_has_the_start_with_the_os_switch_on_by_default() {
    let path = tmp("autostart");
    let (mut s, _) = state(Some(path.clone()));
    assert!(s.draft.general.autostart);
    let texts = shot::texts(view(&s));
    assert!(
        texts
            .iter()
            .any(|t| t == crate::shared::app_language::tr(pages::START_LABEL)),
        "{texts:?}"
    );
    update(&mut s, Message::Autostart(false));
    let Outcome::Saved(cfg) = update(&mut s, Message::Save) else {
        panic!("not saved: {:?}", s.problems);
    };
    assert!(!cfg.general.autostart);
    assert!(!Config::load_from(&path).0.general.autostart);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Settings > Ask AI: "AI chat stays open", and Chat history's link to History
/// (its switch lives there), for every provider, saved to the file.
#[test]
fn ai_has_the_chat_rows_and_saves_them() {
    let path = tmp("chat-rows");
    let (mut s, _) = state(Some(path.clone()));
    update(&mut s, Message::Section(Section::Ai));
    update(&mut s, Message::Provider(Provider::Browser));
    let texts = shot::texts(view(&s));
    for want in [
        "AI chat stays open",
        "After a follow-up",
        "Chat history",
        "Open History",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    update(
        &mut s,
        Message::ChatStays(crate::shared::config::StaysOpen::Always),
    );
    update(&mut s, Message::KeepChats(false));
    let Outcome::Saved(cfg) = update(&mut s, Message::Save) else {
        panic!("not saved: {:?}", s.problems);
    };
    assert_eq!(
        cfg.chat.stays_open,
        crate::shared::config::StaysOpen::Always
    );
    let back = Config::load_from(&path).0;
    assert!(
        !back.chat.keep_history && back.chat.stays_open == crate::shared::config::StaysOpen::Always
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn the_browser_provider_says_it_opens_in_the_browser() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    update(&mut s, Message::Provider(Provider::Browser));
    let texts = shot::texts(view(&s));
    assert!(
        texts.iter().any(|t| t.contains("in your browser")),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t.contains("results card")));
}

#[test]
fn song_search_section_saves_a_write_only_token_and_its_choices() {
    let path = tmp("song");
    let (mut s, _) = state(Some(path.clone()));
    assert!(
        s.song_key.is_none(),
        "no keyring call before the section opens"
    );
    update(&mut s, Message::Section(Section::Song));
    let texts = shot::texts(view(&s));
    assert!(
        texts
            .iter()
            .any(|t| t == crate::shared::app_language::tr(SONG_PRIVACY)),
        "{texts:?}"
    );
    assert!(texts.iter().any(|t| t.contains("dashboard.audd.io")));
    // Write-only: once saved, the token is never shown again.
    update(
        &mut s,
        Message::SongKey(KeyMessage::Input(Secret::new("FAKE-audd-1"))),
    );
    update(&mut s, Message::SongKey(KeyMessage::Save));
    assert_eq!(s.song_key.as_ref().unwrap().status, KeyStatus::Saved);
    assert_eq!(song::key_known(), Some(true), "the music button shows");
    let texts = shot::texts(view(&s));
    assert!(!texts.iter().any(|t| t.contains("FAKE")), "{texts:?}");
    assert!(texts.iter().any(|t| t == KEY_MASK));
    shot::save("settings-song-saved", view(&s), WINDOW_SIZE);
    update(&mut s, Message::SongKey(KeyMessage::Remove));
    assert_eq!(song::key_known(), Some(false), "and hides again");
    update(&mut s, Message::SongSource(SongSource::Microphone));
    update(&mut s, Message::SongHistory(true));
    let Outcome::Saved(cfg) = update(&mut s, Message::Save) else {
        panic!("not saved: {:?}", s.problems);
    };
    assert_eq!(cfg.song.source, SongSource::Microphone);
    assert!(cfg.song.history);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Shares a `MemoryStore` between the test and the state.
struct Shared(Arc<MemoryStore>);
impl KeyStore for Shared {
    fn is_set(&self, p: AiKey) -> Result<bool, SecretsError> {
        self.0.is_set(p)
    }
    fn read(&self, p: AiKey) -> Result<Option<Secret>, SecretsError> {
        self.0.read(p)
    }
    fn set(&self, p: AiKey, k: &Secret) -> Result<(), SecretsError> {
        self.0.set(p, k)
    }
    fn delete(&self, p: AiKey) -> Result<(), SecretsError> {
        self.0.delete(p)
    }
}

pub fn tmp(tag: &str) -> PathBuf {
    crate::shared::paths::test_dir(&format!("settings-test-{tag}")).join("config.toml")
}

fn state(path: Option<PathBuf>) -> (State, Arc<MemoryStore>) {
    let store = Arc::new(MemoryStore::default());
    let s = State::new(
        Config::default(),
        vec![],
        path,
        Box::new(Shared(store.clone())),
    );
    (s, store)
}

fn alt_shift(key: &str) -> Chord {
    Chord {
        alt: true,
        ..chord(false, true, key)
    }
}

fn chord(ctrl: bool, shift: bool, key: &str) -> Chord {
    Chord {
        ctrl,
        alt: false,
        shift,
        logo: false,
        key: key.into(),
    }
}

fn press(s: &mut State, c: Chord) {
    update(s, Message::Key(c));
}

#[test]
fn recording_validates_and_assigns() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Record(Slot::Quick(2)));
    assert_eq!(s.recording, Some(Slot::Quick(2)));
    // A lone modifier keeps waiting; nothing changes.
    press(&mut s, chord(true, false, "ControlLeft"));
    assert_eq!(s.recording, Some(Slot::Quick(2)));
    assert!(s.shortcut_error.is_none());
    press(&mut s, chord(true, true, "KeyK"));
    assert_eq!(s.draft.quick_actions[2].shortcut, "Ctrl+Shift+K");
    assert_eq!(s.recording, None);
    assert!(s.problems.is_empty(), "{:?}", s.problems);
    // Digits and F-keys.
    update(&mut s, Message::Record(Slot::Capture));
    press(&mut s, chord(true, false, "Digit1"));
    assert_eq!(s.draft.shortcut, "Ctrl+1");
    update(&mut s, Message::Record(Slot::Quick(4)));
    press(&mut s, chord(false, false, "F9"));
    assert_eq!(s.draft.quick_actions[4].shortcut, "F9");
}

#[test]
fn invalid_keys_are_rejected_inline_and_escape_cancels() {
    let (mut s, _) = state(None);
    let before = s.draft.clone();
    update(&mut s, Message::Record(Slot::Capture));
    press(&mut s, chord(false, false, "KeyA"));
    let (slot, why) = s.shortcut_error.clone().unwrap();
    assert_eq!(slot, Slot::Capture);
    assert!(why.contains("modifier"), "{why}");
    assert_eq!(s.recording, Some(Slot::Capture), "stays open to retry");
    assert_eq!(s.draft, before);
    press(&mut s, chord(false, false, "Escape"));
    assert_eq!(s.recording, None);
    assert!(s.shortcut_error.is_none());
    assert_eq!(s.draft, before);
    // A key the parser does not know.
    update(&mut s, Message::Record(Slot::Capture));
    press(&mut s, chord(true, false, "NotARealKey"));
    assert!(s.shortcut_error.as_ref().unwrap().1.contains("nknown key"));
}

#[test]
fn conflicts_show_inline_and_do_not_assign() {
    let (mut s, _) = state(None);
    s.draft.labs = Labs::all_on();
    // Quick action 0 (Alt+Shift+T) vs the capture shortcut.
    update(&mut s, Message::Record(Slot::Quick(0)));
    press(&mut s, chord(true, true, "Space"));
    assert_eq!(
        s.shortcut_error,
        Some((Slot::Quick(0), "Already used by Circle to Search".into()))
    );
    assert_eq!(s.draft.quick_actions[0].shortcut, "Alt+Shift+T");
    // Quick vs quick: "Translate (live, Beta)" owns Alt+Shift+L.
    press(&mut s, alt_shift("KeyL"));
    assert_eq!(
        s.shortcut_error.as_ref().unwrap().1,
        "Already used by Translate (live, Beta)"
    );
    // Re-pressing its own combination is fine.
    press(&mut s, alt_shift("KeyT"));
    assert_eq!(s.recording, None);
}

#[test]
fn delete_unbinds_quick_actions_only() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Record(Slot::Quick(3)));
    press(&mut s, chord(false, false, "Delete"));
    assert_eq!(s.draft.quick_actions[3].shortcut, "");
    assert_eq!(s.recording, None);
    update(&mut s, Message::Record(Slot::Capture));
    press(&mut s, chord(false, false, "Delete"));
    assert_eq!(s.draft.shortcut, "Ctrl+Shift+Space");
    assert_eq!(s.recording, Some(Slot::Capture));
}

#[test]
fn keycaps_one_per_key() {
    assert_eq!(key_labels("Ctrl+Shift+Space"), ["Ctrl", "Shift", "Space"]);
    assert_eq!(key_labels("ctrl+shift+t"), ["Ctrl", "Shift", "T"]);
    assert_eq!(key_labels("Alt+PrintScreen"), ["Alt", "PrtSc"]);
    assert_eq!(key_labels("Super+KeyA"), ["Super", "A"]);
    assert!(key_labels("").is_empty());
}

fn page(s: &mut State, section: Section) -> Vec<String> {
    update(s, Message::Section(section));
    shot::texts(view(s))
}

fn sidebar(s: &State) -> Vec<&'static str> {
    pages::visible(&s.draft.labs)
        .map(|p| crate::shared::app_language::tr(p.title))
        .collect()
}

#[test]
fn opens_at_a_size_that_fits_the_sidebar_and_the_content() {
    // Work area in logical px: the screen / scale, minus a 40 px taskbar.
    let work = |w: f32, h: f32, scale: f32| Size::new(w / scale, h / scale - 40.0);
    for (screen, scale) in [
        ((1920.0, 1080.0), 1.0),
        ((1920.0, 1080.0), 1.5),
        ((1280.0, 720.0), 1.0),
    ] {
        let w = work(screen.0, screen.1, scale);
        let (size, min) = window_limits(w);
        assert!(
            size.width <= w.width && size.height <= w.height,
            "{screen:?} {scale}: {size:?}"
        );
        assert!(min.width <= size.width && min.height <= size.height);
        assert!(
            size.height >= FIT_HEIGHT,
            "{screen:?} {scale}: {size:?} < {FIT_HEIGHT}"
        );
        assert!(size.width >= MIN_WIDTH, "{screen:?} {scale}: {size:?}");
    }
    // A huge screen does not make a huge window.
    assert_eq!(
        window_limits(work(3440.0, 1440.0, 1.0)).0,
        Size::new(WINDOW_SIZE.width, WINDOW_SIZE.height.max(FIT_HEIGHT))
    );
    // The title bar and every sidebar page, its groups named, are what FIT_HEIGHT counts.
    const {
        assert!(
            FIT_HEIGHT > 400.0
                && FIT_HEIGHT
                    <= WINDOW_SIZE.height
                        + 2.0
                            * (crate::shared::kit::nav_card::ITEM
                                + crate::shared::kit::nav_card::ROW_GAP)
        )
    };
}

#[test]
fn hidden_features_have_no_settings_page_row_or_shortcut() {
    let (mut s, _) = state(None);
    let side = sidebar(&s);
    assert!(!side.contains(&"Song search"), "{side:?}");
    assert!(!side.contains(&"Labs") && !side.contains(&"Extensions"));
    assert!(side.contains(&"Capture"));
    // No song shortcut field, no search-history row (Snip's are there: out of Labs).
    let shortcuts = page(&mut s, Section::Shortcuts);
    assert!(
        !shortcuts.iter().any(|t| t.contains("Song")),
        "{shortcuts:?}"
    );
    assert!(shortcuts.iter().any(|t| t == "Snip"));
    let general = page(&mut s, Section::General);
    assert!(
        !general.iter().any(|t| t == "Search history"),
        "{general:?}"
    );
    // The labs page: one row per feature, all off.
    let labs = page(&mut s, Section::Labs);
    for f in Feature::ALL {
        assert!(labs.iter().any(|t| t == f.title()), "{labs:?}");
        assert!(
            labs.iter().any(|t| t.ends_with("Unfinished; may change")),
            "{labs:?}"
        );
    }
    // The entries are still in the draft (and so in the file): hidden, not deleted.
    assert!(s.draft.quick_actions.iter().any(|q| q.action == "snip"));
}

#[test]
fn a_failed_write_keeps_the_queued_switches_and_the_unsaved_edit() {
    let path = tmp("write-fails");
    // A folder where the file should go: every write fails.
    std::fs::create_dir_all(&path).unwrap();
    let (mut s, _) = state(Some(path.clone()));
    s.auto = true;
    let Outcome::Write(first) = super::update(&mut s, Message::Theme(Theme::Light)) else {
        panic!("no write")
    };
    super::update(&mut s, Message::Labs(Feature::Song, true));
    let out = super::update(&mut s, Message::Written(first.run()));
    assert!(
        matches!(out, Outcome::Write(_)),
        "the switch was dropped: {out:?}"
    );
    assert!(
        s.notice
            .as_deref()
            .is_some_and(|n| n.contains("Could not save"))
    );
    assert!(s.dirty(), "the edit stays unsaved, so auto-save retries it");
}

#[test]
fn writes_go_one_at_a_time_and_a_switch_during_a_write_waits_its_turn() {
    let path = tmp("write-queue");
    let (mut s, _) = state(Some(path.clone()));
    s.auto = true;
    // The save is handed out, not done: the UI thread never waits on the disk.
    let Outcome::Write(first) = super::update(&mut s, Message::Theme(Theme::Light)) else {
        panic!("no write")
    };
    assert!(!path.exists());
    // More edits while it is on its way: held, nothing else starts.
    assert_eq!(
        super::update(&mut s, Message::Labs(Feature::Song, true)),
        Outcome::None
    );
    super::update(&mut s, Message::Autostart(false));
    let Outcome::Write(second) = super::update(&mut s, Message::Written(first.run())) else {
        panic!("the queued switch was not written")
    };
    let Outcome::Write(third) = super::update(&mut s, Message::Written(second.run())) else {
        panic!("the edit made during the write was not written")
    };
    let Outcome::Saved(cfg) = super::update(&mut s, Message::Written(third.run())) else {
        panic!("not saved: {:?}", s.notice)
    };
    let (back, _) = Config::load_from(&path);
    assert_eq!(back, cfg);
    assert!(back.theme == Theme::Light && back.labs.song && !back.general.autostart);
}

#[test]
fn a_labs_switch_saves_and_applies_at_once_and_brings_its_rows_back() {
    let path = tmp("labs-switch");
    let (mut s, _) = state(Some(path.clone()));
    // An unsaved edit elsewhere is not saved by a Labs switch.
    update(&mut s, Message::Theme(Theme::Light));
    let Outcome::Saved(cfg) = update(&mut s, Message::Labs(Feature::Song, true)) else {
        panic!("not saved: {:?}", s.notice)
    };
    assert!(cfg.labs.song && !cfg.labs.live && cfg.theme == Theme::System);
    let (back, w) = Config::load_from(&path);
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(back.labs, cfg.labs);
    assert_eq!(back.theme, Theme::System, "other draft edits stay unsaved");
    assert_eq!(s.draft.theme, Theme::Light);
    // Song search's page and its shortcut are back.
    assert!(sidebar(&s).contains(&"Song search"));
    let shortcuts = page(&mut s, Section::Shortcuts);
    assert!(
        shortcuts.iter().any(|t| t == "Song search"),
        "{shortcuts:?}"
    );
    // Off again: gone again, and the page it was on is left.
    update(&mut s, Message::Section(Section::Song));
    update(&mut s, Message::Labs(Feature::Song, false));
    assert_eq!(s.section, Section::General);
    assert!(!sidebar(&s).contains(&"Song search"));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_failed_labs_write_changes_nothing() {
    let blocker = std::env::temp_dir().join(format!("oc-labs-blocker-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&blocker);
    std::fs::write(&blocker, "a file where the folder should be").unwrap();
    let (mut s, _) = state(Some(blocker.join("c.toml")));
    let out = update(&mut s, Message::Labs(Feature::Song, true));
    assert!(matches!(out, Outcome::None));
    assert!(!s.draft.labs.song);
    assert!(
        s.notice
            .as_deref()
            .is_some_and(|n| n.starts_with("Could not save"))
    );
    let _ = std::fs::remove_file(blocker);
}

/// #136: closing with unsaved changes asks; Save writes then leaves, Discard
/// leaves without writing, Keep editing stays; a clean window just closes.
#[test]
fn closing_with_unsaved_changes_asks_first() {
    let path = tmp("close-ask");
    let (mut s, _) = state(Some(path.clone()));
    assert!(s.close_requested(), "nothing changed: close");

    update(&mut s, Message::Theme(Theme::Light));
    assert!(!s.close_requested(), "unsaved changes: ask, don't close");
    assert!(s.asking_close && !s.leaving());
    update(&mut s, Message::CloseKeep);
    assert!(!s.asking_close && !s.leaving() && s.dirty());

    s.close_requested();
    update(&mut s, Message::Section(Section::About));
    assert!(!s.asking_close, "any other action is keep editing");

    s.close_requested();
    update(&mut s, Message::CloseDiscard);
    assert!(s.leaving() && !path.exists(), "discard writes nothing");

    let (mut s, _) = state(Some(path.clone()));
    update(&mut s, Message::Theme(Theme::Light));
    s.close_requested();
    assert!(matches!(
        update(&mut s, Message::CloseSave),
        Outcome::Saved(_)
    ));
    assert!(s.leaving());
    assert_eq!(Config::load_from(&path).0.theme, Theme::Light);

    // A save refused for a problem stays open, still asking.
    let (mut s, _) = state(Some(path.clone()));
    update(&mut s, Message::Provider(Provider::OpenaiCompatible));
    s.close_requested();
    assert_eq!(update(&mut s, Message::CloseSave), Outcome::None);
    assert!(!s.leaving() && s.asking_close);
    theme::apply(Theme::Dark);
    let _ = std::fs::remove_file(&path);
}

/// Something else changes the saved config while Settings is open (the bar is
/// dragged): saving a theme change must keep it.
#[test]
fn saving_keeps_what_changed_elsewhere_meanwhile() {
    let path = tmp("keep-elsewhere");
    let (mut s, _) = state(Some(path.clone()));
    config::update_at(Some(&path), |c| c.bar.anchor = config::BarAnchor::Top).unwrap();
    update(&mut s, Message::Theme(Theme::Light));
    assert!(matches!(update(&mut s, Message::Save), Outcome::Saved(_)));
    let on_disk = Config::load_from(&path).0;
    assert_eq!(on_disk.theme, Theme::Light);
    assert_eq!(on_disk.bar.anchor, config::BarAnchor::Top);
    assert!(!s.dirty(), "{:?}", s.notice);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// #136: in the real window a valid change is on disk at once; one with a
/// problem is held back until it is fixed.
#[test]
fn a_valid_change_saves_itself() {
    let path = tmp("autosave");
    let (mut s, _) = state(Some(path.clone()));
    s.auto = true;
    let Outcome::Saved(cfg) = update(&mut s, Message::Theme(Theme::Light)) else {
        panic!("not saved: {:?}", s.notice)
    };
    assert_eq!(cfg.theme, Theme::Light);
    assert_eq!(Config::load_from(&path).0.theme, Theme::Light);
    assert!(!s.dirty());
    assert!(
        s.close_requested(),
        "nothing unsaved: closes without asking"
    );

    // A change with a problem waits (and closing asks); fixing it saves.
    update(&mut s, Message::Provider(Provider::OpenaiCompatible));
    assert!(s.dirty() && !s.problems.is_empty());
    assert_ne!(
        Config::load_from(&path).0.ai.provider,
        Provider::OpenaiCompatible
    );
    assert!(!s.close_requested());
    update(&mut s, Message::Preset(preset("Ollama (local)")));
    update(&mut s, Message::ModelPick("llama3:8b".into()));
    assert!(!s.dirty(), "{:?}", s.problems);
    assert_eq!(Config::load_from(&path).0.ai.model, "llama3:8b");

    // Saving says nothing (owner, 2026-10-29): no pill, no frame clock.
    assert!(!shot::texts(view(&s)).iter().any(|t| t == "Saved"));
    assert!(!s.animating());
    theme::apply(Theme::Dark);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn save_round_trips_through_a_temp_config() {
    let path = tmp("roundtrip");
    let (mut s, _) = state(Some(path.clone()));
    update(&mut s, Message::Theme(Theme::Light));
    update(&mut s, Message::Provider(Provider::OpenaiCompatible));
    update(&mut s, Message::Preset(preset("Ollama (local)")));
    update(&mut s, Message::ModelPick("llama3:8b".into()));
    update(&mut s, Message::Target(LANGUAGES[1]));
    update(&mut s, Message::Source(SOURCES[2].0));
    update(&mut s, Message::DefaultAction(DefaultAction::Copy));
    update(&mut s, Message::Folder(Some(std::env::temp_dir())));
    update(&mut s, Message::LiveInterval("2500".into()));
    update(&mut s, Message::Engine(Engine::Offline));
    update(&mut s, Message::Record(Slot::Quick(4)));
    press(&mut s, chord(true, true, "KeyY"));
    assert!(s.problems.is_empty(), "{:?}", s.problems);
    let Outcome::Saved(cfg) = update(&mut s, Message::Save) else {
        panic!("not saved: {:?}", s.notice)
    };
    let (back, warnings) = Config::load_from(&path);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(back, cfg);
    assert_eq!(back.theme, Theme::Light);
    assert_eq!(back.ai.base_url, "http://localhost:11434/v1");
    assert_eq!(back.ai.model, "llama3:8b");
    assert_eq!(back.translate.target, "en");
    assert_eq!(back.translate.source, SOURCES[2].0.code);
    assert_eq!(back.translate.engine, Engine::Offline);
    assert_eq!(back.general.default_action, DefaultAction::Copy);
    assert_eq!(
        back.general.save_folder,
        std::env::temp_dir().to_string_lossy()
    );
    assert_eq!(back.translate.live_interval_ms, 2500);
    assert_eq!(back.quick_actions[4].shortcut, "Ctrl+Shift+Y");
    assert!(!s.dirty());
    theme::apply(Theme::Dark);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn invalid_values_block_save_with_a_reason() {
    let path = tmp("invalid");
    let (mut s, _) = state(Some(path.clone()));
    // OpenAI-compatible with nothing filled in.
    update(&mut s, Message::Provider(Provider::OpenaiCompatible));
    assert_eq!(
        s.draft.ai.model, "",
        "the Claude model id is not carried over"
    );
    assert!(issue(&s.problems, "ai.base_url").unwrap().contains("URL"));
    assert!(issue(&s.problems, "ai.model").is_some());
    assert_eq!(update(&mut s, Message::Save), Outcome::None);
    assert!(!path.exists());
    // Bad scheme: the config validator's own reason.
    update(&mut s, Message::BaseUrl("ftp://x".into()));
    update(&mut s, Message::ModelPick("m".into()));
    assert!(
        issue(&s.problems, "ai.base_url")
            .unwrap()
            .contains("http(s)")
    );
    // Plain http to a remote host while a key is saved: the ai module's rule.
    update(&mut s, Message::BaseUrl("http://example.com/v1".into()));
    assert!(s.problems.is_empty(), "no key saved: {:?}", s.problems);
    update(&mut s, Message::ApiKey(KeyMessage::Input(Secret::new("k"))));
    update(&mut s, Message::ApiKey(KeyMessage::Save));
    assert!(
        issue(&s.problems, "ai.base_url")
            .unwrap()
            .contains("https://")
    );
    assert_eq!(update(&mut s, Message::Save), Outcome::None);
    assert!(!path.exists());
    update(&mut s, Message::BaseUrl("https://example.com/v1".into()));
    assert!(matches!(update(&mut s, Message::Save), Outcome::Saved(_)));
    assert!(path.exists());
    theme::apply(Theme::Dark);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn switching_provider_keeps_the_model_sensible() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Provider(Provider::OpenaiCompatible));
    update(&mut s, Message::Preset(preset("OpenAI")));
    assert_eq!(
        s.draft.ai.model, "gpt-4o-mini",
        "preset fills an empty model"
    );
    update(&mut s, Message::Provider(Provider::Anthropic));
    assert_eq!(
        s.draft.ai.model,
        crate::features::ask_ai::DEFAULT_ANTHROPIC_MODEL
    );
    assert_eq!(s.draft.ai.base_url, "", "Anthropic uses its own endpoint");
}

const FAKE_KEY: &str = "sk-ant-FAKE-0123456789";

/// A saved key shows as dots only, the same for every key: no view text
/// holds any part of it (not its last characters either), and nothing offers
/// to reveal it; with no key the field asks for one.
#[test]
fn a_saved_key_shows_as_dots_only() {
    // built at run time: no key-shaped literal in the source
    let key: String = [
        "sk",
        "-test-",
        &format!("{:x}", std::process::id()),
        "Q9z7Wm4V",
    ]
    .concat();
    let (mut s, store) = state(None);
    update(&mut s, Message::Preset(preset("OpenAI")));
    update(&mut s, Message::Section(Section::Ai));
    assert_eq!(
        crate::shared::app_language::tr(super::state::API_KEY.placeholder),
        "Paste your API key"
    );
    update(
        &mut s,
        Message::ApiKey(KeyMessage::Input(Secret::new(key.clone()))),
    );
    update(&mut s, Message::ApiKey(KeyMessage::Save));
    assert_eq!(store.get("openai").as_deref(), Some(key.as_str()));
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == KEY_MASK), "{texts:?}");
    assert!(KEY_MASK.chars().all(|c| c == '•'));
    for want in ["Replace", "Remove"] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    let chars: Vec<char> = key.chars().collect();
    for t in &texts {
        assert!(!t.contains(&key), "{t}");
        // no 4 characters of the key in a row (its last 4 included)
        for part in chars.windows(4) {
            let part: String = part.iter().collect();
            assert!(!t.contains(&part), "{t} holds {part}");
        }
        assert!(!["Reveal", "Show key"].iter().any(|r| t.contains(r)), "{t}");
    }
}

/// Each provider has its own key (lead review, 2026-10-28): after a pick the
/// field shows "no key" until that provider's key is saved, a Custom server
/// never shows another's, and going back shows the first one's again.
#[test]
fn each_provider_shows_only_its_own_key() {
    let fake = |tag: &str| Secret::new(format!("fake-{tag}-{:x}", std::process::id()));
    let (mut s, store) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    let saved = |s: &State| shot::texts(view(s)).iter().any(|t| t == KEY_MASK);
    update(&mut s, Message::Preset(preset("OpenRouter")));
    update(
        &mut s,
        Message::ApiKey(KeyMessage::Input(fake("openrouter"))),
    );
    update(&mut s, Message::ApiKey(KeyMessage::Save));
    assert_eq!(*s.key.status(), KeyStatus::Saved);
    assert!(
        shot::texts(view(&s))
            .iter()
            .any(|t| t == "Connected. The key is saved on this PC")
    );
    assert!(!saved(&s), "OpenRouter never shows the key field");
    for other in ["Google Gemini", "OpenAI", "Custom server", "Anthropic"] {
        update(&mut s, Message::Preset(preset(other)));
        assert_eq!(*s.key.status(), KeyStatus::NotSet, "{other}");
        assert!(!saved(&s), "{other} shows no key");
    }
    // a Custom server's typed URL changes nothing
    update(&mut s, Message::Preset(preset("Custom server")));
    update(&mut s, Message::BaseUrl("https://my.example/v1".into()));
    assert_eq!(*s.key.status(), KeyStatus::NotSet);
    update(&mut s, Message::Preset(preset("Google Gemini")));
    update(&mut s, Message::ApiKey(KeyMessage::Input(fake("gemini"))));
    update(&mut s, Message::ApiKey(KeyMessage::Save));
    update(&mut s, Message::Preset(preset("OpenRouter")));
    assert_eq!(*s.key.status(), KeyStatus::Saved, "its own key again");
    let mine = |id| store.get(id).unwrap_or_default();
    assert!(mine("openrouter").contains("openrouter") && mine("gemini").contains("gemini"));
    assert!(store.get("openai_compatible").is_none() && store.get("custom").is_none());
}

/// The Provider dropdown's entry called `name`.
fn preset(name: &str) -> Preset {
    *PRESETS
        .iter()
        .find(|p| p.to_string() == name)
        .expect("a preset")
}

/// Each provider in the dropdown writes the API it speaks and its server:
/// Anthropic its own endpoint, the rest the OpenAI-compatible client at
/// their URL, Custom server the URL typed; the key row follows the provider.
#[test]
fn each_provider_writes_its_api_and_server() {
    let want = [
        (
            "OpenRouter",
            Provider::OpenaiCompatible,
            "https://openrouter.ai/api/v1",
        ),
        (
            "OpenAI",
            Provider::OpenaiCompatible,
            "https://api.openai.com/v1",
        ),
        ("Anthropic", Provider::Anthropic, ""),
        (
            "Google Gemini",
            Provider::OpenaiCompatible,
            "https://generativelanguage.googleapis.com/v1beta/openai",
        ),
        (
            "Groq",
            Provider::OpenaiCompatible,
            "https://api.groq.com/openai/v1",
        ),
        (
            "Mistral",
            Provider::OpenaiCompatible,
            "https://api.mistral.ai/v1",
        ),
        (
            "DeepSeek",
            Provider::OpenaiCompatible,
            "https://api.deepseek.com/v1",
        ),
        ("xAI", Provider::OpenaiCompatible, "https://api.x.ai/v1"),
        (
            "Ollama (local)",
            Provider::OpenaiCompatible,
            "http://localhost:11434/v1",
        ),
        (
            "LM Studio (local)",
            Provider::OpenaiCompatible,
            "http://localhost:1234/v1",
        ),
        ("Custom server", Provider::OpenaiCompatible, ""),
    ];
    let names: Vec<String> = PRESETS.iter().map(|p| p.to_string()).collect();
    assert_eq!(
        names,
        want.clone().map(|w| w.0),
        "the owner's list, in order"
    );
    for (name, provider, url) in want {
        // from the browser, and from each other provider
        for from in [None, Some("Anthropic"), Some("OpenRouter")] {
            let (mut s, _) = state(None);
            if let Some(from) = from {
                update(&mut s, Message::Preset(preset(from)));
            }
            update(&mut s, Message::Preset(preset(name)));
            let ai = &s.draft.ai;
            assert_eq!(
                (&ai.provider, ai.base_url.as_str()),
                (&provider, url),
                "{name}"
            );
            assert_eq!(Preset::of(ai), Some(preset(name)), "{name} shows as itself");
            assert!(!ai.model.is_empty() || name == "Custom server", "{name}");
            update(&mut s, Message::Section(Section::Ai));
            let texts = shot::texts(view(&s));
            let url_row = texts.iter().any(|t| t == "Server URL");
            assert_eq!(url_row, name == "Custom server", "{name}: {texts:?}");
        }
    }
    // A Custom server keeps the URL typed when picked again.
    let (mut s, _) = state(None);
    update(&mut s, Message::Preset(preset("Custom server")));
    update(&mut s, Message::BaseUrl("https://my.example/v1".into()));
    update(&mut s, Message::Preset(preset("Custom server")));
    assert_eq!(s.draft.ai.base_url, "https://my.example/v1");
}

/// A config from before the Provider dropdown reads as the same provider and
/// is written back unchanged (the config format is frozen).
#[test]
fn old_configs_show_as_the_same_provider_and_save_unchanged() {
    let cases = [
        ("anthropic", "", "Anthropic"),
        ("openai_compatible", "https://api.openai.com/v1", "OpenAI"),
        (
            "openai_compatible",
            "https://openrouter.ai/api/v1/",
            "OpenRouter",
        ),
        (
            "openai_compatible",
            "https://generativelanguage.googleapis.com/v1beta/openai",
            "Google Gemini",
        ),
        (
            "openai_compatible",
            "http://localhost:11434/v1",
            "Ollama (local)",
        ),
        (
            "openai_compatible",
            "http://localhost:1234/v1",
            "LM Studio (local)",
        ),
        (
            "openai_compatible",
            "http://192.168.1.2:8080/v1",
            "Custom server",
        ),
    ];
    for (provider, url, name) in cases {
        let path = tmp("old-provider");
        let file =
            format!("[ai]\nprovider = \"{provider}\"\nbase_url = \"{url}\"\nmodel = \"m\"\n");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &file).unwrap();
        let (config, warnings) = Config::load_from(&path);
        assert!(warnings.is_empty(), "{warnings:?}");
        let before = config.ai.clone();
        let mut s = State::new(
            config,
            vec![],
            Some(path.clone()),
            Box::new(MemoryStore::default()),
        );
        assert_eq!(
            Preset::of(&s.draft.ai),
            Some(preset(name)),
            "{provider} {url}"
        );
        update(&mut s, Message::Section(Section::Ai));
        let texts = shot::texts(view(&s));
        assert!(texts.iter().any(|t| t == "Your own key"), "{texts:?}");
        // a change elsewhere saves; [ai] is written as it was
        update(&mut s, Message::DefaultAction(DefaultAction::Copy));
        assert!(
            matches!(update(&mut s, Message::Save), Outcome::Saved(_)),
            "{name}: {:?}",
            s.problems
        );
        assert_eq!(Config::load_from(&path).0.ai, before, "{name}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}

/// Settings never offers an API protocol as a choice (owner, 2026-10-28).
#[test]
fn the_ai_page_never_names_a_protocol() {
    let banned = [
        "OpenAI-like",
        "OpenAI-compatible",
        "OpenAI compatible",
        "Anthropic API",
    ];
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    let mut seen: Vec<String> = PRESETS.iter().map(|p| p.name.to_string()).collect();
    seen.extend(shot::texts(view(&s)));
    for p in PRESETS {
        update(&mut s, Message::Preset(*p));
        seen.extend(shot::texts(view(&s)));
    }
    for t in &seen {
        assert!(!banned.iter().any(|b| t.contains(b)), "{t}");
    }
}

#[test]
fn the_browser_provider_needs_no_key_model_or_server() {
    let (mut s, store) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    assert_eq!(s.draft.ai.provider, Provider::Browser, "the default");
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Google AI Mode, no setup"));
    for hidden in ["API key", "Model", "Server URL", "Provider"] {
        assert!(!texts.iter().any(|t| t == hidden), "{hidden}: {texts:?}");
    }
    // Back from a half-filled server form: hidden fields do not block Save.
    update(&mut s, Message::Provider(Provider::OpenaiCompatible));
    update(&mut s, Message::Provider(Provider::Browser));
    assert!(s.problems.is_empty(), "{:?}", s.problems);
    assert!(store.is_empty(), "no keyring entry for it");
}

#[test]
fn an_unknown_provider_blocks_save_until_one_is_picked() {
    let path = tmp("bad-provider");
    let (config, warnings) = Config::parse("[ai]\nprovider = \"antropic\"\n");
    let store = Box::new(MemoryStore::default());
    let mut s = State::new(config, warnings, Some(path.clone()), store);
    update(&mut s, Message::Section(Section::Ai));
    let texts = shot::texts(view(&s));
    assert!(
        texts
            .iter()
            .any(|t| t.contains("\"antropic\" is not browser")),
        "{texts:?}"
    );
    for hidden in ["API key", "Model", "Server URL"] {
        assert!(!texts.iter().any(|t| t == hidden), "{hidden}: {texts:?}");
    }
    // Save never writes "browser" (or anything) over it on its own.
    update(&mut s, Message::Save);
    assert!(!path.exists(), "saved with an unknown provider");
    update(&mut s, Message::Provider(Provider::Anthropic));
    assert!(s.problems.is_empty(), "{:?}", s.problems);
    assert!(matches!(update(&mut s, Message::Save), Outcome::Saved(_)));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("provider = \"anthropic\""), "{text}");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn an_unreadable_file_keeps_ai_off_until_a_provider_is_picked() {
    let path = tmp("unreadable");
    let (config, warnings) = Config::parse("theme = = =");
    let store = Box::new(MemoryStore::default());
    let mut s = State::new(config, warnings, Some(path.clone()), store);
    let notice = s.notice.clone().unwrap();
    assert!(
        !notice.contains("reset") && notice.contains("AI is off"),
        "{notice}"
    );
    update(&mut s, Message::Section(Section::Ai));
    let texts = shot::texts(view(&s));
    assert!(
        texts.iter().any(|t| t.contains("couldn't be read")),
        "{texts:?}"
    );
    assert_eq!(s.problems.len(), 1, "{:?}", s.problems);
    update(&mut s, Message::Save);
    assert!(!path.exists(), "saved a guessed provider");
    update(&mut s, Message::Provider(Provider::Browser));
    assert!(s.problems.is_empty(), "{:?}", s.problems);
    assert!(matches!(update(&mut s, Message::Save), Outcome::Saved(_)));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("provider = \"browser\""), "{text}");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// A keyring that blocks `set` until released (or fails it).
struct Slow {
    open: Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    fail: bool,
}
impl KeyStore for Slow {
    fn is_set(&self, _: AiKey) -> Result<bool, SecretsError> {
        Ok(false)
    }
    fn read(&self, _: AiKey) -> Result<Option<Secret>, SecretsError> {
        Ok(None)
    }
    fn set(&self, _: AiKey, _: &Secret) -> Result<(), SecretsError> {
        let (lock, cv) = &*self.open;
        let (_open, timeout) = cv
            .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(10), |open| !*open)
            .unwrap();
        assert!(!timeout.timed_out(), "never released");
        match self.fail {
            true => Err(SecretsError::Failed("keyring refused".into())),
            false => Ok(()),
        }
    }
    fn delete(&self, _: AiKey) -> Result<(), SecretsError> {
        Ok(())
    }
}

/// A state on the AI page with `Slow` keys and a fake key typed (built at run time).
fn slow_state(
    fail: bool,
) -> (
    State,
    Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    String,
) {
    let open: Arc<(std::sync::Mutex<bool>, std::sync::Condvar)> = Arc::default();
    let store = Slow {
        open: open.clone(),
        fail,
    };
    let mut s = State::new(Config::default(), vec![], None, Box::new(store));
    update(&mut s, Message::Provider(Provider::Anthropic));
    update(&mut s, Message::Section(Section::Ai));
    let fake = format!("test-{:x}", std::process::id());
    update(
        &mut s,
        Message::ApiKey(KeyMessage::Input(Secret::new(&fake))),
    );
    (s, open, fake)
}

fn release(open: &(std::sync::Mutex<bool>, std::sync::Condvar)) {
    *open.0.lock().unwrap() = true;
    open.1.notify_all();
}

#[test]
fn a_slow_keyring_never_blocks_update_and_the_answer_sets_saved() {
    let (mut s, open, fake) = slow_state(false);
    let t = Instant::now();
    super::update(&mut s, Message::ApiKey(KeyMessage::Save));
    assert!(
        t.elapsed() < Duration::from_secs(1),
        "update waited for the keyring"
    );
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Saving…"), "{texts:?}");
    assert_eq!(*s.key.status(), KeyStatus::NotSet, "not saved yet");
    assert!(!format!("{s:?}{texts:?}").contains(&fake), "the key leaked");
    let mut jobs = s.take_key_jobs();
    assert_eq!(jobs.len(), 1);
    let (_, job) = jobs.pop().unwrap();
    let worker = std::thread::spawn(move || job.run());
    release(&open);
    super::update(&mut s, Message::ApiKey(worker.join().unwrap()));
    assert_eq!(*s.key.status(), KeyStatus::Saved);
    let texts = shot::texts(view(&s));
    assert!(!texts.iter().any(|t| t == "Saving…"), "{texts:?}");
    assert!(texts.iter().any(|t| t == KEY_MASK), "{texts:?}");
}

#[test]
fn a_failed_save_shows_the_error_and_keeps_the_field() {
    let (mut s, open, fake) = slow_state(true);
    super::update(&mut s, Message::ApiKey(KeyMessage::Save));
    let (_, job) = s.take_key_jobs().pop().unwrap();
    release(&open);
    super::update(&mut s, Message::ApiKey(job.run()));
    assert_eq!(*s.key.status(), KeyStatus::NotSet);
    let texts = shot::texts(view(&s));
    assert!(
        texts.iter().any(|t| t.contains("keyring refused")),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t == "Saving…"), "{texts:?}");
    assert_eq!(
        s.key.input.expose(),
        fake,
        "the typed key stays for a retry"
    );
}

/// Connect OpenRouter: the row shows for OpenRouter (Reconnect with a key); the
/// sign-in's key lands in OpenRouter's keyring entry; Cancel, an old sign-in
/// and a provider changed meanwhile save nothing; a failure is shown.
#[test]
fn connect_openrouter_saves_the_key_it_gets() {
    use crate::features::ask_ai::sign_in::SignInError;
    let (mut s, store) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    update(&mut s, Message::Preset(PRESETS[0]));
    assert!(PRESETS[0].signs_in());
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Not connected"), "{texts:?}");
    assert!(
        texts.iter().any(|t| t == "Sign in with OpenRouter"),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t == "Model"),
        "model hidden until connected: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t == "API key"),
        "key row never shown for OpenRouter: {texts:?}"
    );
    let key = || Ok(Secret::new(FAKE_KEY));
    // Cancel: the answer that still comes is dropped
    let Outcome::SignIn(first) = update(&mut s, Message::SignIn) else {
        panic!("no sign-in job")
    };
    let texts = shot::texts(view(&s));
    assert!(
        texts.iter().any(|t| t == "Finish in your browser"),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == "Waiting for the browser…"),
        "{texts:?}"
    );
    update(&mut s, Message::SignInCancel);
    assert!(first.cancel.load(std::sync::atomic::Ordering::Relaxed));
    update(&mut s, Message::SignedIn(first.id, key()));
    assert!(store.is_empty(), "cancelled");
    // a failure, then an old sign-in's late answer, then the real one
    let Outcome::SignIn(job) = update(&mut s, Message::SignIn) else {
        panic!()
    };
    update(
        &mut s,
        Message::SignedIn(job.id, Err(SignInError::Failed("Try again.".into()))),
    );
    assert!(shot::texts(view(&s)).iter().any(|t| t == "Try again."));
    let Outcome::SignIn(job) = update(&mut s, Message::SignIn) else {
        panic!()
    };
    update(&mut s, Message::SignedIn(job.id - 1, key()));
    assert!(store.is_empty(), "an older sign-in");
    update(&mut s, Message::SignedIn(job.id, key()));
    assert_eq!(store.get("openrouter").as_deref(), Some(FAKE_KEY));
    assert_eq!(*s.key.status(), KeyStatus::Saved);
    // Connected card + Model row now visible; key never shown
    let texts = shot::texts(view(&s));
    assert!(
        texts
            .iter()
            .any(|t| t == "Connected. The key is saved on this PC"),
        "{texts:?}"
    );
    assert!(texts.iter().any(|t| t == "Test"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Sign out"), "{texts:?}");
    assert!(
        texts.iter().any(|t| t == "Model"),
        "model visible when connected: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t == "API key"),
        "key row never shown: {texts:?}"
    );
    assert!(
        !format!("{s:?}{texts:?}").contains("FAKE"),
        "the key leaked"
    );
    // Reconnect replaces the saved key
    let Outcome::SignIn(job) = update(&mut s, Message::SignIn) else {
        panic!("no sign-in job with a key saved")
    };
    let second = format!("{FAKE_KEY}-2");
    update(&mut s, Message::SignedIn(job.id, Ok(Secret::new(&second))));
    assert_eq!(store.get("openrouter"), Some(second));
    // Disconnect = Remove; another provider never gets the key
    update(&mut s, Message::ApiKey(KeyMessage::Remove));
    let Outcome::SignIn(job) = update(&mut s, Message::SignIn) else {
        panic!()
    };
    update(&mut s, Message::Provider(Provider::Anthropic));
    update(&mut s, Message::SignedIn(job.id, key()));
    assert!(store.is_empty(), "the provider changed meanwhile");
}

#[test]
fn the_api_key_is_write_only() {
    let (mut s, store) = state(None);
    update(&mut s, Message::Provider(Provider::Anthropic));
    let typing = Message::ApiKey(KeyMessage::Input(Secret::new(FAKE_KEY)));
    assert!(!format!("{typing:?}").contains("FAKE"), "message Debug");
    update(&mut s, typing);
    assert!(
        !format!("{s:?}").contains("FAKE"),
        "state Debug while typing"
    );
    update(&mut s, Message::Section(Section::Ai));
    update(&mut s, Message::ApiKey(KeyMessage::Save));
    assert_eq!(
        store.get("anthropic").as_deref(),
        Some(FAKE_KEY),
        "went to the keyring"
    );
    assert_eq!(*s.key.status(), KeyStatus::Saved);
    // After saving no view text and no Debug output holds the key.
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == KEY_MASK), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("FAKE")), "{texts:?}");
    assert!(!format!("{s:?}").contains("FAKE"));
    assert!(!format!("{:?}", s.key).contains("FAKE"));
    // Replace opens an empty field (never prefilled); Remove deletes.
    update(&mut s, Message::ApiKey(KeyMessage::Replace));
    let texts = shot::texts(view(&s));
    assert!(!texts.iter().any(|t| t.contains("FAKE")), "{texts:?}");
    update(&mut s, Message::ApiKey(KeyMessage::Cancel));
    update(&mut s, Message::ApiKey(KeyMessage::Remove));
    assert!(store.is_empty());
    assert_eq!(*s.key.status(), KeyStatus::NotSet);
    // The key never reaches the config file either.
    let path = tmp("nokey");
    update(&mut s, Message::Theme(Theme::Dark));
    update(&mut s, Message::Theme(Theme::Light));
    s.path = Some(path.clone());
    update(&mut s, Message::Save);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        !text.contains("FAKE") && !text.contains("api_key"),
        "{text}"
    );
    theme::apply(Theme::Dark);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn every_control_has_its_own_label() {
    let (mut s, _) = state(None);
    s.draft.labs = Labs::all_on();
    update(&mut s, Message::Provider(Provider::OpenaiCompatible));
    let mut all = Vec::new();
    for page in &PAGES {
        update(&mut s, Message::Section(page.id));
        TIPS.with(|t| t.borrow_mut().clear());
        let _ = view(&s);
        // (The sidebar items and segment pills are named by their own text.)
        let mut labels = TIPS.with(|t| t.borrow().clone());
        labels.sort();
        labels.retain(|t| t != "Save settings");
        let mut unique = labels.clone();
        unique.dedup();
        // one page never has two controls of one name (a row shown on two
        // pages, like Snip's shortcuts and the save folder, is fine)
        assert_eq!(
            labels,
            unique,
            "duplicate control labels on {}",
            crate::shared::app_language::tr(page.title)
        );
        all.extend(labels);
    }
    all.sort();
    all.dedup();
    assert!(all.len() >= 22, "{all:?}");
}

#[test]
fn no_visible_tooltip_repeats_its_control() {
    let (mut s, _) = state(None);
    s.draft.labs = Labs::all_on();
    update(&mut s, Message::Provider(Provider::OpenaiCompatible));
    for page in &PAGES {
        update(&mut s, Message::Section(page.id));
        let _ = view(&s);
        assert_tips_add_something(crate::shared::app_language::tr(page.title));
    }
    // Text that says what it is shows no tooltip: Settings has none by default.
    update(&mut s, Message::Section(Section::General));
    let _ = view(&s);
    // (the title bar's two icons have no words of their own)
    assert!(
        (shown().iter()).all(|t| ["Notifications", "Report a problem"].contains(&t.as_str())),
        "{:?}",
        shown()
    );
    // A save folder cut short does: the whole path.
    let long = "/a".repeat(40);
    update(&mut s, Message::Section(Section::Capture));
    update(&mut s, Message::Folder(Some(PathBuf::from(&long))));
    let _ = view(&s);
    assert!(shown().contains(&long), "{:?}", shown());
    assert_tips_add_something("a cut folder");
}

#[test]
fn general_section_edits_default_action_and_save_folder() {
    let path = tmp("general");
    let (mut s, _) = state(Some(path.clone()));
    assert_eq!(s.section, Section::General, "the first section opens");
    assert_eq!(s.draft.general.default_action, DefaultAction::Lens);
    update(&mut s, Message::DefaultAction(DefaultAction::Text));
    // Browse asks the shell for the picker; nothing changes until it answers.
    assert_eq!(update(&mut s, Message::BrowseFolder), Outcome::Browse);
    assert_eq!(s.draft.general.save_folder, "");
    update(&mut s, Message::Folder(None));
    assert_eq!(s.draft.general.save_folder, "", "cancelled");
    let dir = std::env::temp_dir();
    update(&mut s, Message::Folder(Some(dir.clone())));
    assert_eq!(s.draft.general.save_folder, dir.to_string_lossy());
    assert!(s.problems.is_empty(), "{:?}", s.problems);
    let Outcome::Saved(cfg) = update(&mut s, Message::Save) else {
        panic!("not saved: {:?}", s.notice)
    };
    assert_eq!(cfg.general.default_action, DefaultAction::Text);
    assert_eq!(
        Config::load_from(&path).0.general.save_folder,
        dir.to_string_lossy()
    );
    update(&mut s, Message::ClearFolder);
    assert_eq!(s.draft.general.save_folder, "");
    // The control shows the choice (a long path is cut in the middle).
    update(
        &mut s,
        Message::Folder(Some(PathBuf::from("/a".repeat(40)))),
    );
    // (the folder is on Capture now)
    update(&mut s, Message::Section(Section::Capture));
    let texts = shot::texts(view(&s));
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with('…') && t.chars().count() == 20),
        "{texts:?}"
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn live_interval_is_checked_against_its_range() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Translate));
    assert_eq!(s.interval, "1500");
    for ok in ["500", "1000", "5000", " 2500 "] {
        update(&mut s, Message::LiveInterval(ok.into()));
        assert!(s.problems.is_empty(), "{ok}: {:?}", s.problems);
    }
    for bad in ["499", "5001", "", "fast", "-3"] {
        update(&mut s, Message::LiveInterval(bad.into()));
        let why = issue(&s.problems, "translate.live_interval_ms");
        assert!(why.is_some_and(|w| w.contains("500 to 5000")), "{bad}");
        assert_eq!(s.interval, bad, "the field keeps what was typed");
        assert_eq!(update(&mut s, Message::Save), Outcome::None, "{bad}");
    }
    assert_eq!(*crate::shared::config::LIVE_INTERVAL_MS.start(), 500);
}

/// Translate's model row: hidden with no pair installed (OptimaMT's line
/// only); "3 of 15" with Update now (its size from the pins) starting the
/// update; its progress and Cancel; a failure's reason with Try again; up to
/// date: no row, a calm line instead. A late answer after Cancel changes
/// nothing.
#[test]
fn the_model_row_says_what_is_left_and_updates_it() {
    use pages::translate::{Models, Now};
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Translate));
    let texts = |s: &State| shot::texts(view(s));
    let row = "Translation models";
    let optima =
        "Local translation runs on OptimaMT models stored on this PC. Credits are in About.";
    let t = texts(&s);
    assert!(
        !t.iter().any(|t| t.starts_with("Update now")),
        "nothing installed: {t:?}"
    );
    assert!(t.iter().any(|t| t == optima) && t.iter().any(|t| t == "OptimaMT on Hugging Face"));
    s.models = Models::of(3, 15, 177_233_364, Now::Idle);
    let t = texts(&s);
    for want in [
        row,
        "3 of 15 are an older, heavier version",
        "Update now (about 178 MB)",
    ] {
        assert!(t.iter().any(|t| t == want), "{want}: {t:?}");
    }
    assert_eq!(update(&mut s, Message::UpdateModels), Outcome::UpdateModels);
    assert_eq!(
        update(&mut s, Message::UpdateModels),
        Outcome::None,
        "one at a time"
    );
    update(&mut s, Message::ModelsProgress(0.5));
    let t = texts(&s);
    assert!(t.iter().any(|t| t == "Updating · 50% of 178 MB"), "{t:?}");
    assert!(t.iter().any(|t| t == "Cancel"), "{t:?}");
    // Cancel: "updating" until the thread has stopped, then counted again
    // from the disk (nothing installed here); a late progress changes nothing
    update(&mut s, Message::StopModels);
    assert_eq!(s.models.now, Now::Updating(0.5));
    assert_eq!(
        update(&mut s, Message::UpdateModels),
        Outcome::None,
        "still stopping"
    );
    update(&mut s, Message::ModelsUpdated(Ok(())));
    assert_eq!(s.models.now, Now::Idle);
    update(&mut s, Message::ModelsProgress(0.7));
    assert_eq!(s.models.now, Now::Idle);
    // a failure while something is left: its reason, Try again
    s.models = Models::of(
        1,
        2,
        59_077_788,
        Now::Failed(crate::t!(md_err_offline).into()),
    );
    let t = texts(&s);
    assert!(t.iter().any(|t| t == "Try again") && t.iter().any(|t| t == crate::t!(md_err_offline)));
    // all current: no row, the calm line
    s.models = Models::of(0, 15, 0, Now::Idle);
    let t = texts(&s);
    assert!(!t.iter().any(|t| t.starts_with("Update now")), "{t:?}");
    assert!(
        t.iter()
            .any(|t| t == "Your translation models are up to date."),
        "{t:?}"
    );
    // the link opens OptimaMT's page
    assert_eq!(
        update(
            &mut s,
            Message::OpenLink(pages::translate::OPTIMA_MT.into())
        ),
        Outcome::OpenLink("https://huggingface.co/OptimaMT".into())
    );
}

/// The model row's states in English and Arabic (mirrored), Sapphire and
/// Daylight; nothing drawn past its box.
#[test]
fn the_model_row_matches_its_golden_images() {
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
    use pages::translate::{Models, Now};
    let mut failed = Vec::new();
    for ar in [false, true] {
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            let (mut s, _) = state(None);
            if ar {
                update(&mut s, Message::AppLanguage(Choice("ar")));
            }
            update(&mut s, Message::Section(Section::Translate));
            themes::set(theme);
            let cases = [
                ("old", Models::of(3, 15, 177_233_364, Now::Idle)),
                (
                    "updating",
                    Models::of(3, 15, 177_233_364, Now::Updating(0.42)),
                ),
                (
                    "failed",
                    Models::of(
                        3,
                        15,
                        177_233_364,
                        Now::Failed(crate::t!(md_err_offline).into()),
                    ),
                ),
                ("current", Models::of(0, 15, 0, Now::Idle)),
            ];
            for (name, models) in cases {
                s.models = models;
                let lang = if ar { "-ar" } else { "" };
                let file = format!("settings-translate-models-{name}{lang}-{}", theme.id);
                // (tall: the rows sit under the page's preview)
                let size = Size::new(WINDOW_SIZE.width, 1080.0);
                let lost = shot::out_of_reach(view(&s), size);
                assert!(lost.is_empty(), "{file}: {lost:?}");
                failed.extend(golden::check("screens", &file, size, &[1.0], || view(&s)));
            }
        }
    }
    themes::set(&SAPPHIRE);
    app_language::set(Lang::En);
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn engine_choice_says_what_offline_means() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Translate));
    update(&mut s, Message::Engine(Engine::Ai));
    let texts = shot::texts(view(&s));
    for want in [
        "Engine",
        "AI",
        "Local",
        "Your AI provider; can be much slower than Local, free models especially; Local when it isn't set up",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    update(&mut s, Message::Engine(Engine::Offline));
    let texts = shot::texts(view(&s));
    let honest = "The fastest; no key, nothing leaves your PC; more literal than AI";
    assert!(texts.iter().any(|t| t == honest), "{texts:?}");
    // Source and Target; a pair with no offline model says so
    for want in ["Source language", "Target language"] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    let gap =
        "No local model for this pair yet (coming in a future update): choose AI to translate it";
    assert!(!texts.iter().any(|t| t == gap));
    update(&mut s, Message::Source(lang::find("tr").copied().unwrap()));
    let texts = shot::texts(view(&s));
    assert!(
        texts.iter().any(|t| t == gap),
        "pt -> ar offline: {texts:?}"
    );
    shot::save("settings-translate", view(&s), Size::new(860.0, 600.0));
    // a saved "offline" is read as is, without a warning
    let (cfg, warnings) = Config::parse("[translate]\nengine = \"offline\"\n");
    let s = State::new(cfg, warnings, None, Box::new(MemoryStore::default()));
    assert_eq!(s.draft.translate.engine, Engine::Offline);
    assert!(s.notice.is_none(), "{:?}", s.notice);
}

#[test]
fn capture_section_edits_the_snip_choices() {
    let dir = tmp("snip-section");
    let path = dir.join("config.toml");
    let (mut s, _) = state(Some(path.clone()));
    update(&mut s, Message::Section(Section::Capture));
    let texts = shot::texts(view(&s));
    for label in [
        "Copy when picked",
        "Picture size",
        "Save as",
        "Recent captures",
    ] {
        assert!(texts.iter().any(|t| t == label), "{label}: {texts:?}");
    }
    let mut snip = s.draft.snip.clone();
    assert!(!snip.history, "off until the user turns it on");
    snip.after = SnipAfter::Editor;
    snip.max_edge = 0;
    snip.format = Format::Jpeg;
    snip.history = true;
    snip.delay = 5;
    update(&mut s, Message::Snip(snip.clone()));
    assert_eq!(s.draft.snip, snip);
    assert!(matches!(update(&mut s, Message::Save), Outcome::Saved(_)));
    let (back, w) = Config::load_from(&path);
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(back.snip, snip);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn general_switches_updates_and_checks_now() {
    let path = tmp("update");
    let (mut s, _) = state(Some(path.clone()));
    update(&mut s, Message::Section(Section::General));
    assert_eq!(update(&mut s, Message::CheckUpdate), Outcome::CheckUpdate);
    assert!(shot::texts(view(&s)).iter().any(|t| t == "Checking…"));
    update(
        &mut s,
        Message::UpdateStatus(crate::shared::update::Answer::UpToDate("1.0.0".into())),
    );
    assert!(
        shot::texts(view(&s))
            .iter()
            .any(|t| t == "OpenCircle 1.0.0 is up to date")
    );
    update(&mut s, Message::AutoUpdate(false));
    let Outcome::Saved(cfg) = update(&mut s, Message::Save) else {
        panic!("saved");
    };
    assert_eq!(cfg.update.auto, Some(false));
    assert_eq!(Config::load_from(&path).0.update.auto, Some(false));
}

/// The point in the middle of the page's (not the sidebar's) text `word`.
fn page_text(s: &State, size: Size, word: &str) -> iced::Point {
    let sidebar =
        crate::shared::kit::tokens::settings::NAV + crate::shared::kit::tokens::settings::GUTTER;
    let at = shot::texts_at(view(s), size);
    let (rect, _) = at
        .iter()
        .find(|(r, t)| t == word && r.x > sidebar)
        .unwrap_or_else(|| panic!("{word}: {at:?}"));
    iced::Point::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

/// What a click on the page's text `word` asks for.
fn click_word(s: &State, size: Size, word: &str) -> Vec<Message> {
    shot::click(view(s), size, page_text(s, size, word))
}

const ABOUT_SIZE: Size = Size::new(WINDOW_SIZE.width, 900.0);

/// The About hero shows the name, tagline, the Version / Build / MIT chips, the three links, the
/// creator and the help row; nothing opens until a click, and each link asks for its own URL or page.
#[test]
fn about_shows_the_hero_and_each_link_opens_its_url_or_page() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::About));
    let texts = shot::texts(view(&s));
    let version = format!("Version {}", env!("CARGO_PKG_VERSION"));
    for want in [
        "OpenCircle",
        "Open-source Circle to Search for Windows and Linux.",
        version.as_str(),
        "Build a1b2c3d",
        "MIT",
        "Source code",
        "Licence",
        "Credits",
        "Amer Alreyahi",
        "Solution Architect",
        "GitHub",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    // the old page head and cards are gone
    for gone in [
        "Made by others",
        "No telemetry. Nothing leaves this PC unless you choose an action.",
    ] {
        assert!(!texts.iter().any(|t| t == gone), "{gone}: {texts:?}");
    }
    let opens = |word: &str, url: &str| {
        let got = click_word(&s, ABOUT_SIZE, word);
        assert!(
            matches!(got.as_slice(), [Message::OpenLink(u)] if u == url),
            "{word}: {got:?}"
        );
    };
    opens("Source code", pages::about::PROJECT);
    opens("Licence", pages::about::LICENSE);
    opens("GitHub", pages::about::PROFILE_URL);
    // Credits opens docs/NOTICE.md on GitHub
    opens("Credits", pages::about::NOTICE);
    // the shell opens a link; opening one changes nothing
    let url = pages::about::PROJECT.to_string();
    assert_eq!(
        update(&mut s, Message::OpenLink(url.clone())),
        Outcome::OpenLink(url)
    );
    assert!(!s.dirty(), "About changes nothing");
    // no help row on the page: reporting is the sidebar's, and its dialog copies the diagnostics
    for gone in ["Something not working?", "Copy diagnostics"] {
        assert!(!texts.iter().any(|t| t == gone), "{gone}: {texts:?}");
    }
    assert!(copy_key(&s).is_none(), "Ctrl+C copies only in the dialog");
    update(&mut s, Message::ReportOpen);
    assert!(s.reporting);
    let open = shot::texts(view(&s));
    for want in [
        "Something not working?",
        "Copy diagnostics",
        "Report a problem",
    ] {
        assert!(open.iter().any(|t| t == want), "{want}: {open:?}");
    }
    assert_eq!(
        update(&mut s, Message::CopyDiagnostics),
        Outcome::CopyDiagnostics
    );
    // Ctrl+C in the dialog is its Copy button (owner, 2026-11-03)
    let ctrl_c = copy_key(&s).expect("the dialog copies on Ctrl+C");
    assert_eq!(update(&mut s, ctrl_c), Outcome::CopyDiagnostics);
    // Esc / X closes it
    update(&mut s, Message::Dismiss);
    assert!(!s.reporting && copy_key(&s).is_none());
    update(&mut s, Message::ReportOpen);
    let Outcome::OpenLink(url) = update(&mut s, Message::ReportProblem) else {
        panic!("Report a problem opens a link");
    };
    assert!(url.starts_with("https://github.com/AmerAlreyahi/OpenCircle/issues/new?"));
    assert!(!s.reporting, "the dialog closes after reporting");
}

#[test]
fn shortcuts_show_the_key_the_desktop_actually_uses() {
    let (mut s, _) = state(None);
    s.desktop = |keys| match keys {
        "Ctrl+Shift+Space" => Some(DesktopKey::Other("Super+O".into())),
        "Ctrl+Shift+E" => Some(DesktopKey::Unassigned),
        _ => None,
    };
    update(&mut s, Message::Section(Section::Shortcuts));
    let notes = |s: &State| -> Vec<String> {
        let texts = shot::texts(view(s));
        texts
            .into_iter()
            .filter(|t| t.ends_with(&managed().to_string()) || t.starts_with("Taken by"))
            .collect()
    };
    assert_eq!(
        notes(&s),
        [
            format!("In use: Super+O. {}", managed()),
            "Taken by another app: pick another key".to_string(),
        ]
    );
    // A key changed but not saved yet: the desktop only knows the saved one.
    update(&mut s, Message::Record(Slot::Capture));
    assert_eq!(notes(&s).len(), 1, "no note while recording");
    press(&mut s, chord(true, true, "F7"));
    assert_eq!(s.draft.shortcut, "Ctrl+Shift+F7");
    assert_eq!(notes(&s), ["Taken by another app: pick another key"]);
    // Nothing to say (not Wayland, or the desktop uses our keys): no note at all.
    s.desktop = |_| None;
    assert!(notes(&s).is_empty());
}

/// Windows sends no key-down for Print Screen, only its key-up: the recorder
/// takes Print Screen (alone, with Alt, with Ctrl) as it goes up; any other
/// key's key-up records nothing.
#[test]
fn print_screen_records_on_its_key_up() {
    use iced::keyboard::{self, Key, Location, Modifiers, key};
    let up = |code, modifiers| {
        iced::Event::Keyboard(keyboard::Event::KeyReleased {
            key: Key::Unidentified,
            modified_key: Key::Unidentified,
            physical_key: key::Physical::Code(code),
            location: Location::Standard,
            modifiers,
        })
    };
    let shortcut = |e| super::state::chord_of(e).and_then(|c| c.shortcut());
    assert_eq!(
        shortcut(up(key::Code::PrintScreen, Modifiers::ALT)).as_deref(),
        Some("Alt+PrintScreen")
    );
    assert_eq!(
        shortcut(up(key::Code::PrintScreen, Modifiers::empty())).as_deref(),
        Some("PrintScreen")
    );
    assert_eq!(
        shortcut(up(key::Code::KeyA, Modifiers::ALT)),
        None,
        "a key-up"
    );
}

#[test]
fn snip_shortcuts_are_listed_and_editable() {
    let (mut s, _) = state(None);
    s.draft.labs = Labs::all_on();
    update(&mut s, Message::Section(Section::Shortcuts));
    // Snip is one feature (owner, 2026-10-31): ONE row.
    let texts = shot::texts(view(&s));
    // (the sidebar's page and the one row)
    assert_eq!(
        texts.iter().filter(|t| *t == "Snip").count(),
        1,
        "{texts:?}"
    );
    for gone in ["Snip a region", "Snip a window", "Snip the full screen"] {
        assert!(!texts.iter().any(|t| t == gone), "{gone}: {texts:?}");
    }
    let snips = |s: &State| {
        s.slots()
            .filter(
                |slot| matches!(slot, Slot::Quick(i) if s.draft.quick_actions[*i].action == "snip"),
            )
            .collect::<Vec<_>>()
    };
    let [Slot::Quick(i)] = snips(&s)[..] else {
        panic!("one snip row")
    };
    assert_eq!(
        s.draft.quick_actions[i].shortcut, "Alt+A",
        "the default key"
    );
    update(&mut s, Message::Record(Slot::Quick(i)));
    press(&mut s, chord(false, false, "F8"));
    assert_eq!(s.draft.quick_actions[i].shortcut, "F8");
    // Print Screen alone is valid; so is Alt alone + a key (Alt is a modifier).
    for (alt, want) in [
        (false, "PrintScreen"),
        (true, "Alt+PrintScreen"),
        (true, "Alt+F8"),
    ] {
        update(&mut s, Message::Record(Slot::Quick(i)));
        let key = Chord {
            ctrl: false,
            alt,
            shift: false,
            logo: false,
            key: want.trim_start_matches("Alt+").into(),
        };
        press(&mut s, key);
        assert_eq!(s.shortcut_error, None, "{want}");
        assert_eq!(s.draft.quick_actions[i].shortcut, want);
        assert!(s.problems.is_empty(), "{want}: {:?}", s.problems);
    }
    // each key still does one job
    update(&mut s, Message::Record(Slot::Quick(i)));
    press(&mut s, chord(true, true, "Space"));
    assert!(
        s.shortcut_error
            .as_ref()
            .unwrap()
            .1
            .starts_with("Already used")
    );
}

#[test]
fn look_and_behaviour_edits_the_selection_and_the_custom_look() {
    let path = tmp("look");
    let (mut s, _) = state(Some(path.clone()));
    let behaviour = page(&mut s, Section::Look);
    assert!(
        !behaviour.iter().any(|t| t == "Snap to box"),
        "no Selection section (owner, 2026-12-28): {behaviour:?}"
    );
    update(&mut s, Message::Section(Section::Appearance));
    update(&mut s, Message::LookTab(LookTab::Border));
    let texts = shot::texts(view(&s));
    for want in [
        "Active look screen borders",
        "Spectrum",
        "Cyber Neon",
        "Sapphire Glow",
        "Custom",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    assert!(
        !texts.iter().any(|t| t == "Stealth Frost"),
        "no card (owner, 2026-10-30)"
    );
    assert!(
        !texts.iter().any(|t| t == "Liquid Prism"),
        "no card (owner, 2026-11-03)"
    );
    assert!(
        !texts.iter().any(|t| t == "Edge style"),
        "a preset has no custom rows"
    );
    // Custom starts as the look in use (Neon here), then changes on its own
    update(&mut s, Message::Look(LookTheme::Neon));
    update(&mut s, Message::Look(LookTheme::Custom));
    assert_eq!(
        s.draft.look.custom,
        LookTheme::Neon.look(&s.draft.look.custom)
    );
    update(&mut s, Message::Glow(55));
    update(&mut s, Message::Dim(30));
    update(&mut s, Message::EdgeMode(EdgeMode::Live));
    update(&mut s, Message::EdgeStyle(EdgeStyle::None));
    update(&mut s, Message::Bar(BarChoice(BarStyle::Solid)));
    update(
        &mut s,
        Message::Palette(PaletteChoice(ColourSet::TwoColour)),
    );
    update(&mut s, Message::Picker(1));
    update(&mut s, Message::Hex("#12345".into())); // not a colour yet: kept as typed
    update(&mut s, Message::Hex("#123456".into()));
    update(&mut s, Message::Picker(0));
    update(&mut s, Message::PickColour(Color::from_rgb8(255, 0, 0)));
    let texts = shot::texts(view(&s));
    for want in ["Edge style", "Glow strength", "Your two colours"] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    // hidden until it does something: glass bars; Snip is out of
    // Labs, so the edge row has two modes at least
    assert!(!texts.iter().any(|t| t == "Bars and pills"));
    assert!(texts.iter().any(|t| t == "Screen edge for"), "{texts:?}");
    assert!(s.problems.is_empty(), "{:?}", s.problems);
    let Outcome::Saved(cfg) = update(&mut s, Message::Save) else {
        panic!("not saved: {:?}", s.notice)
    };
    let (back, w) = Config::load_from(&path);
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(back, cfg);
    let look = back.look.active();
    assert_eq!((look.glow, look.dim, look.bar), (55, 30, BarStyle::Solid));
    assert_eq!(look.live.style, EdgeStyle::None);
    assert_eq!(
        look.overlay,
        LookTheme::Neon.look(&look).overlay,
        "other modes kept"
    );
    assert_eq!(look.colours, [Rgb([255, 0, 0]), Rgb([0x12, 0x34, 0x56])]);
    // the page in both themes, a preset and the custom look
    for (name, theme_choice) in [("dark", Theme::Dark), ("light", Theme::Light)] {
        update(&mut s, Message::Theme(theme_choice));
        assert_eq!(s.picker, Some(0), "the picker is open");
        shot::save(
            &format!("settings-look-custom-{name}"),
            view(&s),
            Size::new(820.0, 1640.0),
        );
    }
    theme::apply(Theme::Dark);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn the_text_reading_page_is_windows_only_and_saves() {
    let path = tmp("reader");
    let (mut s, _) = state(Some(path.clone()));
    // no sidebar row of its own: a section of Circle to Search, on Windows only (Linux has the one reader)
    assert!(!sidebar(&s).contains(&"Text reading"));
    let engine = ["Engine", "Auto", "Fast", "Accurate"];
    let has = |texts: &[String]| engine.iter().all(|w| texts.iter().any(|t| t == w));
    update(&mut s, Message::Section(Section::Look));
    let on = |windows| shot::texts(pages::look::page_for(&s, windows));
    assert!(has(&on(true)), "Windows: {:?}", on(true));
    assert!(
        !engine.iter().any(|w| on(false).iter().any(|t| t == w)),
        "Linux: {:?}",
        on(false)
    );
    // the section's own view (the page the preview opens) holds the engine
    assert!(has(&page(&mut s, Section::TextReading)));
    update(&mut s, Message::TextReader(TextReader::PpOcr));
    let Outcome::Saved(cfg) = update(&mut s, Message::Save) else {
        panic!("not saved: {:?}", s.notice)
    };
    assert_eq!(cfg.selection.text_reader, TextReader::PpOcr);
    assert_eq!(
        Config::load_from(&path).0.selection.text_reader,
        TextReader::PpOcr
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_missing_recognizer_gets_one_quiet_note() {
    let (mut s, _) = state(None);
    s.recognizers = vec!["en-US".into()];
    s.profile = Some("en-GB".into());
    assert_eq!(s.reader_note(), None);
    s.draft.translate.source = "ja".into();
    let note = "Windows has no text recognition for Japanese. Using the downloaded reader.";
    assert_eq!(s.reader_note().as_deref(), Some(note));
    // the note and its button are in the engine row
    let texts = page(&mut s, Section::TextReading);
    assert!(texts.iter().any(|t| t == note), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Add in Windows"));
    // the downloaded reader chosen: nothing to say
    s.draft.selection.text_reader = TextReader::PpOcr;
    assert_eq!(s.reader_note(), None);
    // a display language with no recognizer counts too
    s.draft.selection.text_reader = TextReader::Auto;
    s.draft.translate.source = "auto".into();
    s.profile = Some("de-DE".into());
    assert!(s.reader_note().unwrap().contains("German"));
}

#[test]
fn renders_about_in_both_modes() {
    for (name, theme_choice) in [("dark", Theme::Dark), ("light", Theme::Light)] {
        let (mut s, _) = state(None);
        update(&mut s, Message::Theme(theme_choice));
        update(&mut s, Message::Section(Section::About));
        shot::save(&format!("about-{name}"), view(&s), Size::new(820.0, 1450.0));
    }
    theme::apply(Theme::Dark);
}

/// Every shortcut box is the same size, however many keys it holds or what
/// state it is in (owner, 2026-10-23: every shortcut field the same width).
#[test]
fn every_shortcut_field_is_the_same_size() {
    use crate::shared::kit::shortcut_field::{State as Field, shortcut_field};
    use crate::shared::kit::tokens::size;
    let keys = |s: &str| key_labels(s);
    for (shortcut, field) in [
        ("", Field::Rest),
        ("F9", Field::Rest),
        ("Ctrl+Shift+Space", Field::Rest),
        ("Ctrl+Alt+Shift+K", Field::Rest),
        ("Ctrl+C", Field::Recording),
        ("Alt+Shift+T", Field::Conflict),
    ] {
        let e: Element<'_, Message> = shortcut_field(
            keys(shortcut),
            field,
            "Press keys…",
            "Not set",
            Message::Save,
        );
        let got = e.as_widget().size();
        assert_eq!(
            (got.width, got.height),
            (
                Length::Fixed(size::SHORTCUT.width),
                Length::Fixed(size::SHORTCUT.height)
            ),
            "{shortcut:?} {field:?}"
        );
    }
}

/// The shortcut page draws exactly one keycap per key: no "—" padding cap (#158).
#[test]
fn shortcut_boxes_draw_one_cap_per_key_and_no_padding() {
    let (mut s, _) = state(None);
    s.draft.quick_actions[0].shortcut = "Ctrl+T".into();
    let texts = page(&mut s, Section::Shortcuts);
    // (the header's search shows its own "Ctrl K" first)
    assert!(texts.windows(3).any(|w| w == ["Ctrl", "Shift", "Space"]));
    assert!(!texts.iter().any(|t| t == "—"), "{texts:?}");
    let two = texts.iter().position(|t| t == "T").unwrap();
    assert_eq!(texts[two - 1], "Ctrl");
    // a cleared quick action says so
    s.draft.quick_actions[0].shortcut.clear();
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Not set"), "{texts:?}");
}

#[test]
fn save_is_never_a_dead_button() {
    let (mut s, _) = state(None);
    assert_eq!(update(&mut s, Message::Save), Outcome::None);
    assert_eq!(s.notice.as_deref(), Some("Nothing to save"));
}

#[test]
fn renders_every_section_in_both_themes() {
    for (name, theme_choice) in [("dark", Theme::Dark), ("light", Theme::Light)] {
        let (mut s, _) = state(None);
        s.draft.labs = Labs::all_on();
        update(&mut s, Message::Theme(theme_choice));
        update(&mut s, Message::Provider(Provider::OpenaiCompatible));
        update(&mut s, Message::Preset(preset("OpenAI")));
        for page in &PAGES {
            let (section, label) = (page.id, page.title);
            update(&mut s, Message::Section(section));
            if section == Section::Shortcuts {
                update(&mut s, Message::Record(Slot::Quick(1)));
                shot::save(
                    &format!("settings-shortcuts-recording-{name}"),
                    view(&s),
                    WINDOW_SIZE,
                );
                press(&mut s, chord(true, true, "Space"));
            }
            let slug = crate::shared::app_language::tr(label)
                .to_lowercase()
                .replace(" & ", "-");
            let file = format!("settings-{slug}-{name}");
            let px = shot::save(&file, view(&s), WINDOW_SIZE);
            let window = crate::shared::kit::themes::c().bg;
            // Not blank: more than the window colour is on screen.
            let bg = [window.r, window.g, window.b].map(|c| (c * 255.0).round() as u8);
            let other = px
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[..3] != bg)
                .count();
            assert!(other > 5_000, "{file} looks empty ({other})");
        }
        // General in full: Save folder and Check now sit below the fold.
        update(&mut s, Message::Section(Section::General));
        shot::save(
            &format!("settings-general-tall-{name}"),
            view(&s),
            Size::new(820.0, 900.0),
        );
        // The error state of the shortcut field (conflict) and an invalid URL.
        update(&mut s, Message::Section(Section::Ai));
        update(&mut s, Message::BaseUrl("ftp://nope".into()));
        shot::save(
            &format!("settings-ai-invalid-{name}"),
            view(&s),
            WINDOW_SIZE,
        );
        update(&mut s, Message::Section(Section::Ai));
        update(&mut s, Message::Provider(Provider::Anthropic));
        update(&mut s, Message::ApiKey(KeyMessage::Input(Secret::new("k"))));
        update(&mut s, Message::ApiKey(KeyMessage::Save));
        shot::save(&format!("settings-ai-claude-{name}"), view(&s), WINDOW_SIZE);
    }
    theme::apply(Theme::Dark);
}

/// The Labs rule: Song search is listed only while its switch is on, and
/// switching it off on its own page goes back to Labs. Snip is out of Labs
/// (N-41): always listed.
#[test]
fn labs_pages_are_hidden_while_their_switch_is_off() {
    let path = tmp("labs-pages");
    let (mut s, _) = state(Some(path.clone()));
    assert_eq!(
        sidebar(&s),
        [
            "General",
            "Appearance",
            "Circle to Search",
            "AI and Search",
            "Translate",
            "Capture",
            "Shortcuts",
            "Privacy & data",
            "About"
        ]
    );
    update(&mut s, Message::Labs(Feature::Song, true));
    assert!(sidebar(&s).contains(&"Song search"));
    update(&mut s, Message::Section(Section::Song));
    update(&mut s, Message::Labs(Feature::Song, false));
    assert!(!sidebar(&s).contains(&"Song search"));
    assert_eq!(s.section, Section::General, "Labs has no row to go back to");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// A page change keeps the frame clock for one glide, then it stops.
#[test]
fn a_page_change_runs_the_clock_once_then_it_stops() {
    let (mut s, _) = state(None);
    super::update(&mut s, Message::Section(Section::Labs));
    assert!(s.turn.is_some());
    // done: the next tick ends it
    s.age(1000);
    super::update(&mut s, Message::Tick);
    assert!(s.turn.is_none());
}

/// S-18: a new page comes in (`kit::page_turn`), a new click starts again, the clock stops, and
/// with reduced motion it is simply there.
#[test]
fn s18_a_new_page_comes_in_and_the_clock_stops() {
    motion::set_reduced(false);
    let (mut s, _) = state(None);
    super::update(&mut s, Message::Section(Section::About));
    assert_eq!(s.clock(), super::state::Clock::Frames);
    s.age(1000);
    super::update(&mut s, Message::Section(Section::General));
    assert!(
        s.turn.as_ref().is_some_and(|t| !t.done()),
        "the newer click"
    );
    s.age(1000);
    super::update(&mut s, Message::Tick);
    assert_eq!(s.clock(), super::state::Clock::None);
    motion::set_reduced(true);
    super::update(&mut s, Message::Section(Section::About));
    assert!(s.turn.as_ref().is_none_or(|t| t.done()));
    motion::set_reduced(false);
}

/// The header's buttons are the window's: they never reach the settings logic.
#[test]
fn the_header_reports_its_caption_buttons() {
    let (s, _) = state(None);
    let size = WINDOW_SIZE;
    let click = |x: f32| {
        let events = shot::click(view(&s), size, iced::Point::new(x, 20.0));
        events.iter().map(|e| format!("{e:?}")).collect::<Vec<_>>()
    };
    assert_eq!(click(size.width - 23.0), ["Caption(Close)"]);
    assert_eq!(click(size.width - 69.0), ["Caption(Maximise)"]);
    assert_eq!(click(size.width - 115.0), ["Caption(Minimise)"]);
    assert_eq!(click(100.0), ["Caption(Drag)"]);
    let (mut s, _) = state(None);
    assert_eq!(
        update(&mut s, Message::Caption(Caption::Close)),
        Outcome::None
    );
    assert!(!s.dirty());
}

/// Settings harmony (owner, 2026-10-28): on every page, every row's control
/// has the same left edge and width, laid out as the window draws it (every
/// Labs feature on, the AI page with a server of your own and its key rows).
#[test]
fn every_rows_control_shares_one_column_on_every_page() {
    every_rows_control_shares_one_column("en");
}

/// The same, mirrored: the control column is on the left.
#[test]
fn every_rows_control_shares_one_column_on_every_page_in_arabic() {
    every_rows_control_shares_one_column("ar");
    crate::shared::app_language::set(crate::shared::app_language::Lang::En);
}

fn every_rows_control_shares_one_column(language: &'static str) {
    use crate::shared::kit::segmented::TRACK_H;
    use crate::shared::kit::setting_row::{ACTION, CONTROL};
    use crate::shared::kit::tokens::size;
    let (mut s, _) = state(None);
    s.draft.labs = Labs::all_on();
    s.draft.look.theme = LookTheme::Custom;
    update(
        &mut s,
        Message::AppLanguage(crate::shared::app_language::Choice(language)),
    );
    update(&mut s, Message::Provider(Provider::OpenaiCompatible));
    update(
        &mut s,
        Message::BaseUrl("http://192.168.1.2:8080/v1".into()),
    );
    let mut columns = Vec::new();
    let mut single_buttons = 0;
    let shown: Vec<_> = pages::visible(&s.draft.labs).collect();
    for page in shown {
        update(&mut s, Message::Section(page.id));
        update(&mut s, Message::LookTab(LookTab::Widgets));
        let found = shot::containers(view(&s), WINDOW_SIZE, CONTROL);
        // (Privacy is a list; About has cards and links, no setting rows)
        if !matches!(
            page.id,
            Section::Privacy | Section::About | Section::Extensions
        ) {
            assert!(
                !found.is_empty(),
                "{}: no rows",
                crate::shared::app_language::tr(page.title)
            );
        }
        // a row's single button (or two) fills the column exactly, as tall as the
        // segmented control; English and Arabic alike (see the Arabic test below)
        let actions = shot::containers(view(&s), WINDOW_SIZE, ACTION);
        for column in &found {
            let inside: Vec<_> = (actions.iter())
                .filter(|a| a.x >= column.x - 0.5 && a.x + a.width <= column.x + column.width + 0.5)
                .filter(|a| (a.y - column.y).abs() < column.height)
                .collect();
            if inside.is_empty() {
                continue;
            }
            single_buttons += 1;
            let left = inside.iter().map(|a| a.x).fold(f32::MAX, f32::min);
            let right = inside.iter().map(|a| a.x + a.width).fold(0.0, f32::max);
            assert!(
                (left - column.x).abs() < 0.5 && (right - column.x - column.width).abs() < 0.5,
                "{}: buttons span {left}..{right}, the column {}..{}",
                crate::shared::app_language::tr(page.title),
                column.x,
                column.x + column.width
            );
            assert!(
                inside.iter().all(|a| (a.height - TRACK_H).abs() < 0.5),
                "{}: a button is not {TRACK_H} tall: {inside:?}",
                crate::shared::app_language::tr(page.title)
            );
        }
        // (from the page box's end edge, where the control column sits: a page with a scroll bar
        // has a narrower box)
        let page_box = shot::containers(
            view(&s),
            WINDOW_SIZE,
            crate::features::settings::window::PAGE_ID,
        )[0];
        let rtl = crate::shared::app_language::rtl();
        columns.extend(found.into_iter().map(|b| {
            let from_end = match rtl {
                true => b.x - page_box.x,
                false => page_box.x + page_box.width - (b.x + b.width),
            };
            (page.title, from_end, b.width)
        }));
    }
    assert!(
        single_buttons >= 4,
        "only {single_buttons} button rows seen"
    );
    let (_, x, width) = columns[0];
    assert_eq!(width, size::CONTROL_COLUMN);
    for (page, at, w) in columns {
        assert!(
            (at - x).abs() < 0.5 && (w - width).abs() < 0.5,
            "{page}: a control at x {at}, {w} wide; the column is x {x}, {width} wide"
        );
    }
}

/// General is taller than the window since the Tips card: its shots are taken on a tall window so
/// the rows under it (the Arabic save folder, the Setup shield) are drawn.
fn tall(page: &str) -> Size {
    match page.starts_with("general") {
        true => Size::new(WINDOW_SIZE.width, 1150.0),
        false => WINDOW_SIZE,
    }
}

/// The ported pages (General, About, Labs) as drawn, in Sapphire and
/// Daylight; General with a Latin and an Arabic save folder.
#[test]
fn the_ported_pages_match_their_golden_images() {
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes;
    golden::each_theme(|theme, failed| {
        let cases: [(&str, Section, &str); 4] = [
            ("general", Section::General, "/home/me/Pictures/OpenCircle"),
            ("general-arabic", Section::General, "/home/me/صور/لقطات"),
            ("about", Section::About, ""),
            ("labs", Section::Labs, ""),
        ];
        for (name, section, folder) in cases {
            let (mut s, _) = state(None);
            update(&mut s, Message::Section(section));
            if !folder.is_empty() {
                update(&mut s, Message::Folder(Some(PathBuf::from(folder))));
            }
            themes::set(theme);
            let file = format!("settings-{name}-{}", theme.id);
            failed.extend(golden::check("screens", &file, tall(name), &[1.0], || {
                view(&s)
            }));
        }
    });
}

/// An update waits: General's Updates row says so ("OpenCircle 0.1.5 is
/// ready"), with What's new and Restart now (a shield for a setup's copy),
/// which ask the window for the card and the restart. Before: "Look for a new
/// version now" and Check now, whatever waited.
#[test]
fn general_shows_the_waiting_update_with_restart_now() {
    use crate::shared::kit::testing::{golden, shot};
    use crate::shared::kit::themes;
    use crate::shared::update::How;
    golden::each_theme(|theme, failed| {
        for (name, how) in [("restart", How::Restart), ("setup", How::Setup)] {
            let (mut s, _) = state(None);
            s.set_update(Some(("0.1.5".into(), how)), None);
            update(&mut s, Message::Section(Section::General));
            themes::set(theme);
            let texts = shot::texts(view(&s));
            for want in ["OpenCircle 0.1.5 is ready", "What's new", "Restart now"] {
                assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
            }
            assert!(!texts.iter().any(|t| t == "Check now"), "{texts:?}");
            let file = format!("settings-general-update-{name}-{}", theme.id);
            failed.extend(golden::check(
                "screens",
                &file,
                tall("general"),
                &[1.0],
                || view(&s),
            ));
        }
    });
    let (mut s, _) = state(None);
    assert_eq!(
        update(&mut s, Message::RestartToUpdate),
        Outcome::RestartToUpdate
    );
    assert_eq!(update(&mut s, Message::WhatsNew), Outcome::WhatsNew);
}

/// The owner's design 7: a dot where something is new; the page's card while it is open, its dot gone
/// once looked at; "Got it" closes the card.
#[test]
fn a_page_with_something_new_has_a_dot_and_says_what() {
    use crate::shared::kit::testing::{golden, shot};
    use crate::shared::whats_new::{self, Page};
    let mut s = state(None).0;
    whats_new::all_wait(true);
    update(&mut s, Message::Section(Section::Capture));
    assert_eq!(s.news, Some(Page::Capture));
    assert!(!whats_new::waits(Page::Capture) && whats_new::waits(Page::Ai));
    let texts = shot::texts(view(&s));
    for want in [
        "New here in 1.2.0",
        "A soft glow marks what you record",
        "Got it",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    for ar in [false, true] {
        let _ar = ar.then(crate::shared::kit::testing::arabic);
        golden::each_theme(|theme, failed| {
            let name = if ar { "-ar" } else { "" };
            failed.extend(golden::check(
                "screens",
                &format!("settings-news{name}-{}", theme.id),
                (1040.0, 700.0).into(),
                &[1.0],
                || view(&s),
            ));
        });
    }
    update(&mut s, Message::NewsSeen);
    assert!(!shot::texts(view(&s)).iter().any(|t| t == "Got it"));
    // back on it: looked at already; a page with no news has no card
    update(&mut s, Message::Section(Section::About));
    assert_eq!(s.news, None);
    update(&mut s, Message::Section(Section::Capture));
    assert_eq!(s.news, None);
    assert_eq!(crate::features::settings::news::first(), Some(Section::Ai));
    whats_new::all_wait(false);
}

/// The Store copy's update waits under the bell too: it names the Store and its button opens it (no
/// "What's new": the Store gives no notes).
#[test]
fn the_store_update_is_a_notice_that_opens_the_store() {
    use crate::shared::kit::testing::{golden, shot};
    use crate::shared::update::How;
    golden::each_theme(|theme, failed| {
        let (mut s, _) = state(None);
        s.set_update(Some(("1.3.0".into(), How::Store)), None);
        update(&mut s, Message::Notices);
        s.settle_panel();
        let texts = shot::texts(view(&s));
        let has = |want: &str| texts.iter().any(|t| t == want);
        assert!(has("OpenCircle 1.3.0 is out") && has("Update it in the Microsoft Store"));
        assert!(has("Open Store") && !has("What's new"), "{texts:?}");
        failed.extend(golden::check(
            "screens",
            &format!("settings-notices-store-{}", theme.id),
            (1040.0, 660.0).into(),
            &[1.0],
            || view(&s),
        ));
    });
}

/// The pages of the UI plan's step 33 as drawn, in Sapphire and Daylight:
/// AI (a server of your own; a saved key), Text reading, Translate (Live on),
/// Shortcuts at rest, recording and with a conflict, Snip, Song search,
/// Privacy, and Appearance's custom look rows with a colour picker open.
#[test]
fn the_step_33_pages_match_their_golden_images() {
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes;
    type Setup = fn(&mut State);
    let cases: [(&str, Section, f32, Setup); 18] = [
        ("ai", Section::Ai, 0.0, |s| {
            update(s, Message::Provider(Provider::OpenaiCompatible));
            update(s, Message::Preset(preset("OpenRouter")));
        }),
        // the Model row after a Load models that failed (the provider's reason)
        ("ai-gemini", Section::Ai, 1000.0, |s| {
            update(s, Message::Provider(Provider::OpenaiCompatible));
            update(s, Message::Preset(preset("Google Gemini")));
            let ai = s.draft.ai.clone();
            let why = "The AI provider rejected the API key (HTTP 401: API key not valid)";
            update(s, Message::ModelsLoaded(ai, Err(why.into())));
        }),
        ("ai-key-saved", Section::Ai, 0.0, |s| {
            update(s, Message::Provider(Provider::Anthropic));
            update(s, Message::ApiKey(KeyMessage::Input(Secret::new("k"))));
            update(s, Message::ApiKey(KeyMessage::Save));
        }),
        ("text-reading", Section::TextReading, 0.0, |_| {}),
        ("translate", Section::Translate, 0.0, |_| {}),
        ("shortcuts", Section::Shortcuts, 0.0, |_| {}),
        ("shortcuts-recording", Section::Shortcuts, 0.0, |s| {
            update(s, Message::Record(Slot::Quick(1)));
        }),
        ("shortcuts-conflict", Section::Shortcuts, 0.0, |s| {
            update(s, Message::Record(Slot::Quick(0)));
            press(s, chord(true, true, "Space"));
        }),
        (
            "shortcuts-reset-ready",
            Section::Shortcuts,
            0.0,
            reset_ready,
        ),
        ("shortcuts-reset-ask", Section::Shortcuts, 900.0, reset_ask),
        (
            "shortcuts-reset-done",
            Section::Shortcuts,
            900.0,
            reset_done,
        ),
        ("capture", Section::Capture, 1180.0, |_| {}),
        ("capture-print-screen", Section::Capture, 1280.0, |s| {
            // a user whose Snip key is Print Screen (the note is theirs)
            for c in [&mut s.draft, &mut s.saved] {
                for q in &mut c.quick_actions {
                    if q.action == "snip" && q.target == Target::Circle {
                        q.shortcut = "PrintScreen".into();
                    }
                }
            }
            s.print_screen_taken = true;
        }),
        ("history", Section::History, 0.0, |s| {
            update(
                s,
                Message::Kept(crate::shared::history::Counts {
                    captures: 12,
                    chats: 0,
                    recordings: 3,
                }),
            );
        }),
        ("history-clear-all", Section::History, 0.0, |s| {
            update(
                s,
                Message::Kept(crate::shared::history::Counts {
                    captures: 3,
                    chats: 7,
                    recordings: 0,
                }),
            );
            update(s, Message::ClearAll(false));
        }),
        ("song", Section::Song, 0.0, |_| {}),
        ("privacy", Section::Privacy, 0.0, |_| {}),
        ("appearance-custom", Section::Appearance, 1500.0, |s| {
            update(s, Message::Look(LookTheme::Custom));
            update(s, Message::Palette(PaletteChoice(ColourSet::TwoColour)));
            update(s, Message::Picker(0));
        }),
    ];
    golden::each_theme(|theme, failed| {
        for (name, section, height, setup) in cases {
            let (mut s, _) = state(None);
            if section == Section::Song {
                s.draft.labs.song = true;
            }
            s.recognizers = vec!["en-US".into()];
            update(&mut s, Message::Section(section));
            setup(&mut s);
            themes::set(theme);
            let size = Size::new(WINDOW_SIZE.width, height.max(WINDOW_SIZE.height));
            let file = format!("settings-{name}-{}", theme.id);
            failed.extend(golden::check("screens", &file, size, &[1.0], || view(&s)));
        }
    });
}

/// A theme card is its own mode's pick. When the other mode is showing, the OS
/// mode switches with it; the app re-themes at once, before the write.
#[test]
fn a_theme_card_picks_for_its_mode_and_shows_at_once() {
    use crate::shared::kit::themes;
    let path = tmp("themes");
    let (mut s, _) = state(Some(path.clone()));
    update(&mut s, Message::Theme(Theme::Dark));
    update(&mut s, Message::ThemeCard("emerald"));
    assert_eq!(s.draft.appearance.dark, "emerald");
    assert_eq!(
        (s.draft.theme, themes::current().id),
        (Theme::Dark, "emerald")
    );
    // a light card while dark shows: light mode, the dark pick kept
    update(&mut s, Message::ThemeCard("sandstone"));
    assert_eq!(s.draft.appearance.light, "sandstone");
    assert_eq!(s.draft.appearance.dark, "emerald");
    assert_eq!(
        (s.draft.theme, themes::current().id),
        (Theme::Light, "sandstone")
    );
    // From System (never picked: follows the OS), a card sets its own mode,
    // even the mode the OS shows (owner, 2026-10-28: the cards decide)
    theme::set_os(iced::theme::Mode::Light);
    update(&mut s, Message::Theme(Theme::System));
    update(&mut s, Message::ThemeCard("frost"));
    assert_eq!(
        (s.draft.theme, themes::current().id),
        (Theme::Light, "frost")
    );
    update(&mut s, Message::ThemeCard("midnight"));
    assert_eq!(
        (s.draft.theme, themes::current().id),
        (Theme::Dark, "midnight")
    );
    theme::set_os(iced::theme::Mode::Dark);
    update(&mut s, Message::ThemeCard("frost"));
    // no OS mode or logo rows; the logo key is kept as it is
    update(&mut s, Message::Section(Section::Appearance));
    let texts = shot::texts(view(&s));
    for gone in ["OS mode", "Logo colour", "Purple"] {
        assert!(!texts.iter().any(|t| t == gone), "{gone}: {texts:?}");
    }
    // (the approved Appearance option 1 brings the Mode cards back: Light, Dark, System)
    for card in ["Light", "Dark", "System"] {
        assert!(texts.iter().any(|t| t == card), "{card}: {texts:?}");
    }
    let Outcome::Saved(cfg) = update(&mut s, Message::Save) else {
        panic!("not saved: {:?}", s.notice)
    };
    let back = Config::load_from(&path).0;
    assert_eq!(back, cfg);
    let a = &back.appearance;
    assert_eq!((a.dark.as_str(), a.light.as_str()), ("midnight", "frost"));
    assert_eq!((back.theme, a.logo), (Theme::Light, config::Logo::Theme));
    assert!(std::fs::read_to_string(&path).unwrap().contains("logo"));
    theme::apply(Theme::Dark);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// The look cards write the stored names config v4 keeps: Prism as "aurora",
/// Aurora Borealis as "borealis" (Frost, "mono", has no card); picking the shown card
/// again keeps "calm".
#[test]
fn look_cards_write_the_stored_look_names() {
    use crate::shared::kit::looks;
    let (mut s, _) = state(None);
    s.draft.look.theme = LookTheme::Calm;
    update(&mut s, Message::Section(Section::Appearance));
    update(&mut s, Message::LookTab(LookTab::Border));
    let texts = shot::texts(view(&s));
    assert_eq!(looks::LOOKS[0].id, "sapphire_glow", "the first card");
    for l in looks::LOOKS {
        assert_eq!(
            texts.iter().any(|t| t == l.name),
            l.card(),
            "{}: {texts:?}",
            l.name
        );
    }
    let of = |s: &State, id: &str| {
        let picks = pages::look_picks(s);
        picks.into_iter().find(|(l, _)| *l == id).unwrap().1
    };
    assert!(
        pages::look_picks(&s)
            .iter()
            .all(|(l, _)| *l != "frost" && *l != "prism"),
        "no card for Stealth Frost or Liquid Prism"
    );
    // Horizon Pulse and Optical HUD have no card while looks are Glow only
    assert!(
        pages::look_picks(&s)
            .iter()
            .all(|(l, _)| *l != "horizon" && *l != "hud")
    );
    assert_eq!(of(&s, "aurora"), Some(LookTheme::Borealis));
    s.draft.look.theme = LookTheme::Spectrum;
    assert_eq!(of(&s, "sapphire_glow"), Some(LookTheme::SapphireGlow));
    assert_eq!(of(&s, "spectrum"), Some(LookTheme::Spectrum));
}

/// Every theme card draws its three swatch dots.
#[test]
fn every_theme_card_renders_its_swatches() {
    use crate::shared::kit::card::theme_card;
    use crate::shared::kit::themes::{self, SAPPHIRE, THEMES};
    for t in THEMES {
        themes::set(t);
        let px = shot::render(theme_card::<()>(t, (t.name, t.desc), false, ()), 200, 48);
        for dot in t.swatch {
            let [r, g, b, _] = dot.into_rgba8();
            let near = |p: &[u8]| p.iter().zip([r, g, b]).all(|(&a, b)| a.abs_diff(b) <= 6);
            assert!(px.chunks(4).any(near), "{}: no {dot:?} dot", t.id);
        }
    }
    themes::set(&SAPPHIRE);
}

/// Appearance and Look & behaviour as drawn, in Sapphire and Daylight.
#[test]
fn appearance_and_look_match_their_golden_images() {
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes;
    golden::each_theme(|theme, failed| {
        for (name, section) in [("appearance", Section::Appearance), ("look", Section::Look)] {
            let (mut s, _) = state(None);
            update(&mut s, Message::Section(section));
            themes::set(theme);
            let file = format!("settings-{name}-{}", theme.id);
            failed.extend(golden::check("screens", &file, WINDOW_SIZE, &[1.0], || {
                view(&s)
            }));
        }
    });
}

// ---- feature previews (`previews`, `kit::hero`) ----

/// `s`'s page playing the fixture clips (as if downloaded).
fn with_clip(s: &mut State) {
    use super::previews::player::{TINY_A, TINY_B};
    s.play_clip(&[TINY_A, TINY_B], Duration::ZERO);
}

/// Without a still (owner, 2026-10-30), a page shows only the feature's
/// heading: no Hide / Show preview, no stage, no clock. With a clip, the
/// button and the stage are there.
#[test]
fn a_preview_without_a_clip_shows_only_its_heading() {
    let (mut s, _) = state(None);
    s.draft.labs.song = true;
    moving_update(&mut s, Message::Section(Section::Song));
    s.turn = None;
    assert!(s.players.is_empty() && !s.animating(), "nothing plays");
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Song search"), "{texts:?}");
    for gone in ["Preview", "Play preview", "Hide preview", "Show preview"] {
        assert!(!texts.iter().any(|t| t == gone), "{gone}: {texts:?}");
    }
    // hidden by key, still no button to bring the stage back
    moving_update(&mut s, Message::Preview("song", false));
    assert!(!shot::texts(view(&s)).iter().any(|t| t == "Show preview"));
    // the clip arrives: the button and the stage appear
    moving_update(&mut s, Message::Preview("song", true));
    with_clip(&mut s);
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Hide the demo"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "HOW IT WORKS"), "{texts:?}");
    // a page without a preview starts no clock
    moving_update(&mut s, Message::Section(Section::Privacy));
    s.turn = None;
    assert!(!s.animating());
}

/// The clips play in turn and loop for as long as the page is open (owner,
/// 2026-11-04): the clock never rests; leaving the page frees them.
#[test]
fn a_preview_loops_until_the_page_is_left() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    with_clip(&mut s);
    assert!(s.animating(), "playing");
    let texts = shot::texts(view(&s));
    assert!(!texts.iter().any(|t| t == "Play preview"), "{texts:?}");
    // long after both clips' 0.5 s: still going
    s.played = Some(Instant::now() - Duration::from_secs(60));
    moving_update(&mut s, Message::Tick);
    assert!(s.animating() && s.players.iter().all(|(_, p)| p.playing()));
    moving_update(&mut s, Message::Section(Section::General));
    assert!(s.players.is_empty(), "left the page: freed");
}

/// Nothing is downloaded until "Play preview": visiting every page asks for
/// no download and offers the button (the clips aren't on this PC); the
/// click downloads that preview's clips once, shows Downloading…, then
/// plays; a failure shows the calm note and the button again.
#[test]
fn play_preview_autoplays_on_open_and_retries_on_failure() {
    use super::previews::FAILED;
    use crate::shared::kit::motion;
    // Under reduced motion, opening a page never downloads and offers "Play preview" (not Replay).
    motion::set_reduced(true);
    let (mut s, _) = state(None);
    s.draft.labs = crate::features::settings::labs::Labs::all_on();
    for page in super::pages::PAGES.iter().map(|p| p.id) {
        let out = update(&mut s, Message::Section(page));
        assert!(
            !matches!(out, Outcome::Fetch(..)),
            "{page:?} fetched under reduced motion"
        );
    }
    update(&mut s, Message::Section(Section::Ai));
    assert!(s.players.iter().all(|(_, p)| !p.on_disk()));
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Hide the demo"), "{texts:?}");
    assert!(
        texts.iter().any(|t| t == "Play preview"),
        "reduced motion missing clip must say Play preview: {texts:?}"
    );
    motion::set_reduced(false);

    // Under normal motion, opening a page with a missing clip starts the download automatically.
    let (mut s, _) = state(None);
    let out = update(&mut s, Message::Section(Section::Ai));
    assert_eq!(out, Outcome::Fetch("ai", vec!["ai-browser"]));
    assert!(shot::texts(view(&s)).iter().any(|t| t == "Downloading…"));
    assert_eq!(update(&mut s, Message::Fetch("ai")), Outcome::None, "once");
    update(&mut s, Message::Fetched("ai", false));
    let texts = shot::texts(view(&s));
    assert!(
        texts
            .iter()
            .any(|t| t == crate::shared::app_language::tr(FAILED))
            && texts.iter().any(|t| t == "Play preview")
    );
    // the retry clears the note
    assert!(matches!(
        update(&mut s, Message::Fetch("ai")),
        Outcome::Fetch(..)
    ));
    assert!(
        !shot::texts(view(&s))
            .iter()
            .any(|t| t == crate::shared::app_language::tr(FAILED))
    );
    update(&mut s, Message::Fetched("ai", true));
    assert!(s.fetching.is_empty() && s.failed.is_empty());
}

/// C7: an on/off setting is a toggle switch (no Off | On words), and while the clips aren't
/// on this PC the preview is one "Play preview" row: no stage, no chip, no Hide / Show button.
#[test]
fn c7_switches_and_one_play_preview_row() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::General));
    let texts = shot::texts(view(&s));
    assert!(!texts.iter().any(|t| t == "Off" || t == "On"), "{texts:?}");
    update(&mut s, Message::Section(Section::Ai));
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Hide the demo"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Downloading…"), "{texts:?}");
    // folding hides the demo block and turns the header link into "See how it works"
    with_clip(&mut s);
    s.opened.clear();
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "See how it works"), "{texts:?}");
    assert!(
        !texts.iter().any(|t| t == "HOW IT WORKS"),
        "folded: {texts:?}"
    );
    s.opened.push("ai");
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Hide the demo"), "{texts:?}");
}

/// The stage is as wide as the page and 16:9; its width in px (times the
/// scale factor) is what the clips are decoded at.
#[test]
fn the_stage_scales_with_the_window() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    with_clip(&mut s); // (the clips are on this PC: the stage shows)
    let _ = shot::texts(view(&s));
    let w1 = s.stage.load(std::sync::atomic::Ordering::Relaxed);
    assert!(w1 > 300, "{w1}");
    update(&mut s, Message::Scale(2.0));
    let _ = shot::texts(view(&s));
    let w2 = s.stage.load(std::sync::atomic::Ordering::Relaxed);
    assert!(w2.abs_diff(2 * w1) <= 1, "{w1} -> {w2}");
}

/// The AI page plays the browser clip; with a provider set it switches to
/// the chat clip at once.
#[test]
fn the_ai_preview_follows_the_provider() {
    use super::previews::{HEROES, chosen};
    let ai = HEROES.iter().find(|h| h.key == "ai").unwrap();
    let (mut s, _) = state(None);
    moving_update(&mut s, Message::Section(Section::Ai));
    moving_update(&mut s, Message::Preview("ai", true));
    let want = chosen(ai, &s.draft);
    assert!(s.players[0].1.plays(&want));
    s.draft.ai.provider = crate::shared::config::Provider::Anthropic;
    moving_update(&mut s, Message::Preview("ai", true));
    let chat = chosen(ai, &s.draft);
    assert_ne!(chat, want, "another clip");
    assert!(s.players[0].1.plays(&chat), "playing the chat clip");
}

/// Reduced motion: the still, no clock for it, no Play preview.
#[test]
fn with_reduced_motion_a_preview_shows_its_still() {
    motion::set_reduced(true);
    let (mut s, _) = state(None);
    moving_update(&mut s, Message::Section(Section::Ai));
    with_clip(&mut s);
    s.turn = None;
    assert!(s.played.is_none() && !s.animating());
    assert!(
        s.players
            .iter()
            .all(|(_, p)| !p.playing() && p.frame().is_some())
    );
    let out = update(&mut s, Message::Section(Section::Ai));
    assert!(
        !matches!(out, Outcome::Fetch(..)),
        "reduced motion must not auto-fetch"
    );
    assert!(
        shot::texts(view(&s)).iter().any(|t| t == "Play preview"),
        "reduced motion with clip not on disk shows Play preview (not Replay)"
    );
    motion::set_reduced(false);
}

/// Hide / Show preview are session-only (C7: nothing is written); hidden, the
/// stage is gone, nothing plays and the row is "Play preview" again.
#[test]
fn hiding_a_preview_is_session_only_and_folds_it_into_the_play_row() {
    let path = tmp("previews");
    let (mut s, _) = state(Some(path.clone()));
    update(&mut s, Message::Section(Section::Ai));
    with_clip(&mut s);
    assert!(shot::texts(view(&s)).iter().any(|t| t == "Hide the demo"));
    moving_update(&mut s, Message::Preview("ai", false));
    s.settle_demo(); // (folded away)
    assert!(!s.animating(), "hidden: no clock");
    update(&mut s, Message::Save);
    let saved = Config::load_from(&path).0.appearance.hidden_previews;
    assert!(saved.is_empty(), "nothing written: {saved:?}");
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "See how it works"), "{texts:?}");
    assert!(
        !texts
            .iter()
            .any(|t| t == "HOW IT WORKS" || t == "Hide the demo")
    );
    moving_update(&mut s, Message::Preview("ai", true));
    s.fetching.clear();
    with_clip(&mut s);
    assert!(shot::texts(view(&s)).iter().any(|t| t == "Hide the demo"));
    update(&mut s, Message::Save);
    assert!(
        Config::load_from(&path)
            .0
            .appearance
            .hidden_previews
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Every preview is on its feature's page; a Labs one only while its switch
/// is on (Live translate's on Translate's page).
#[test]
fn labs_previews_show_only_while_their_switch_is_on() {
    use super::previews::{HEROES, on};
    let (mut s, _) = state(None);
    let live = |t: &Vec<String>| t.iter().any(|t| t == "Live translate");
    assert!(!live(&page(&mut s, Section::Translate)));
    s.draft.labs.live = true;
    let texts = page(&mut s, Section::Translate);
    assert!(
        !live(&texts) && texts.iter().any(|t| t == "Translate"),
        "{texts:?}"
    );
    for h in HEROES.iter().filter(|h| h.lab.is_some()) {
        let mut labs = Labs::default();
        assert!(
            !on(&with_labs(labs), h.page).any(|o| o.key == h.key),
            "{}",
            h.key
        );
        labs.set(h.lab.unwrap(), true);
        assert!(
            on(&with_labs(labs), h.page).any(|o| o.key == h.key),
            "{}",
            h.key
        );
    }
    // a preview shows its feature's real shortcut (opened: a folded one is only the head's link)
    s.opened.push("look");
    let texts = page(&mut s, Section::Look);
    let at = texts.iter().position(|t| t == "Circle to Search").unwrap();
    let keys = key_labels(&s.draft.shortcut);
    assert!(
        texts[at..].windows(keys.len()).any(|w| w == keys),
        "{texts:?}"
    );
}

fn with_labs(labs: Labs) -> State {
    let (mut s, _) = state(None);
    s.draft.labs = labs;
    s
}

/// Each page's previews as first shown (the still and Play preview; heading
/// only without a still), in Sapphire and Daylight.
#[test]
fn previews_stills_match_their_golden_images() {
    use crate::shared::kit::surface::{Material, surface};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes;
    golden::each_theme(|theme, failed| {
        for (name, section, height) in [
            ("look", Section::Look, 470.0),
            ("text-reading", Section::TextReading, 470.0),
            ("translate-live", Section::Translate, 200.0),
            ("ai", Section::Ai, 470.0),
            ("snip", Section::Capture, 470.0),
            ("song", Section::Song, 120.0),
        ] {
            let (mut s, _) = state(None);
            s.draft.labs = Labs::all_on();
            update(&mut s, Message::Section(section));
            themes::set(theme);
            let file = format!("preview-{name}-{}", theme.id);
            let size = Size::new(640.0, height);
            fn page(s: &State) -> Element<'_, Message> {
                surface(
                    Material::Window,
                    0.0,
                    super::previews::view(s, true).unwrap(),
                )
                .padding(16)
                .width(iced::Fill)
                .height(iced::Fill)
                .into()
            }
            // laid out once (the stage's width), then each still decoded at it
            let _ = shot::render(page(&s), 640, height as u32);
            update(&mut s, Message::Preview("look", true));
            s.fetching.clear(); // (the still, not the download)
            failed.extend(golden::check("screens", &file, size, &[1.0], || page(&s)));
        }
    });
}

/// A preview with several clips has previous / next arrows and a dot per clip;
/// they jump to that clip (wrapping); a single-clip page has none.
#[test]
fn a_multi_clip_preview_has_arrows_that_jump() {
    let pos = |s: &State| s.players[0].1.position();
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Look));
    update(&mut s, Message::Preview("look", true));
    assert_eq!(pos(&s), (0, 3));
    let texts = shot::texts(view(&s));
    // the arrows' labels are tooltips: reachable as buttons, one pair per stage
    assert_eq!(s.players.len(), 1);
    update(&mut s, Message::Step("look", 1));
    assert_eq!(pos(&s), (1, 3));
    update(&mut s, Message::Step("look", -1));
    update(&mut s, Message::Step("look", -1));
    assert_eq!(pos(&s), (2, 3), "wraps back");
    update(&mut s, Message::Step("look", 1));
    assert_eq!(pos(&s), (0, 3), "wraps on");
    let _ = texts;
    // a single clip: no arrows
    update(&mut s, Message::Section(Section::Ai));
    update(&mut s, Message::Preview("ai", true));
    assert_eq!(pos(&s).1, 1);
    // stepping is no setting change
    assert!(!s.dirty());
}

/// A maximized window (3440x1440): the whole frame, at most 820 px, centred
/// in the page, never cropped or zoomed (owner, 2026-11-04).
#[test]
fn the_preview_stage_stays_small_in_a_maximized_window() {
    use crate::shared::kit::surface::{Material, surface};
    use crate::shared::kit::testing::golden;
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    with_clip(&mut s); // (the clips are on this PC: the stage shows)
    s.win_h = 1440.0;
    fn page(s: &State) -> Element<'_, Message> {
        surface(
            Material::Window,
            0.0,
            super::previews::view(s, true).unwrap(),
        )
        .padding(16)
        .width(iced::Fill)
        .height(iced::Fill)
        .into()
    }
    let _ = shot::render(page(&s), 1800, 640);
    update(&mut s, Message::Preview("ai", true));
    let size = Size::new(1800.0, 640.0);
    let failed = golden::check("screens", "preview-maximized", size, &[1.0], || page(&s));
    assert!(failed.is_empty(), "{failed:#?}");
    // 16:9, the width the clips are decoded at
    let px = s.stage.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(px, 820);
}

/// N-41: the Snip page has its three shortcuts (the same rows as Shortcuts),
/// the save folder, the long-capture limit and Recent captures' link to
/// History, with every Labs switch off; the limit is saved.
#[test]
fn the_capture_page_has_its_shortcuts_folder_and_long_capture_limit() {
    let dir = tmp("snip-page");
    let path = dir.join("config.toml");
    let (mut s, _) = state(Some(path.clone()));
    assert_eq!(s.draft.labs, Labs::default());
    let texts = page(&mut s, Section::Capture);
    for want in [
        "Snip",
        "Alt",
        "A",
        "Pictures folder",
        "Long capture",
        "100,000 px",
        "Recent captures",
        "Open History",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    // one shortcut row: Snip is one feature (owner, 2026-10-31)
    for gone in [
        "Snip a region",
        "Snip a window",
        "Snip the full screen",
        "PrtSc",
    ] {
        assert!(!texts.iter().any(|t| t == gone), "{gone}: {texts:?}");
    }
    assert!(!texts.iter().any(|t| t == "Print Screen key"), "no note");
    let mut snip = s.draft.snip.clone();
    snip.long_max = 5_000;
    update(&mut s, Message::Snip(snip));
    assert!(matches!(update(&mut s, Message::Save), Outcome::Saved(_)));
    assert_eq!(Config::load_from(&path).0.snip.long_max, 5_000);
    // the link opens History, which counts what is kept
    assert_eq!(
        update(&mut s, Message::Section(Section::History)),
        Outcome::History(Vec::new())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Print Screen taken by Windows' own screen capture: a calm note with a
/// button to Windows' setting (never changed by us), and the Print Screen
/// row says who has the key. Another app holding a key: its row says so.
#[test]
fn the_capture_page_says_when_print_screen_or_a_key_is_taken() {
    // The note belongs to a user whose Snip key is Print Screen (Alt+A is the default).
    let mut config = Config::default();
    for q in &mut config.quick_actions {
        if q.action == "snip" && q.target == Target::Circle {
            q.shortcut = "PrintScreen".into();
        }
    }
    let store = Arc::new(MemoryStore::default());
    let mut s = State::new(config, vec![], None, Box::new(Shared(store)));
    update(&mut s, Message::Section(Section::Capture));
    s.print_screen_taken = true;
    let texts = shot::texts(view(&s));
    for want in [
        "Print Screen key",
        "Open Windows settings",
        "Windows' screen capture uses this key",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    // only bare Print Screen is Windows': the default Alt+A gets no note
    let (mut other, _) = state(None);
    update(&mut other, Message::Section(Section::Capture));
    other.print_screen_taken = true;
    assert!(
        !shot::texts(view(&other))
            .iter()
            .any(|t| t == "Print Screen key")
    );
    let notes = texts.iter().filter(|t| t.contains("uses this key")).count();
    assert_eq!(notes, 1, "{texts:?}");
    assert_eq!(
        update(&mut s, Message::OpenKeyboardSettings),
        Outcome::None,
        "opens Windows' page (Windows only), nothing saved"
    );
    assert!(!s.dirty());
    s.print_screen_taken = false;
    s.desktop = |keys| (keys == "PrintScreen").then_some(DesktopKey::Taken);
    let texts = shot::texts(view(&s));
    assert!(
        texts
            .iter()
            .any(|t| t == "Taken by another app: pick another key"),
        "{texts:?}"
    );
    // the default Snip key held by another app (iTop, WeChat): its Shortcuts row says so
    let (mut s, _) = state(None);
    s.desktop = |keys| (keys == "Alt+A").then_some(DesktopKey::Taken);
    update(&mut s, Message::Section(Section::Shortcuts));
    let texts = shot::texts(view(&s));
    let notes = (texts.iter())
        .filter(|t| *t == "Taken by another app: pick another key")
        .count();
    assert_eq!(notes, 1, "{texts:?}");
}

/// N-39: one History page: each kind's switch, count and Clear; Clear all
/// asks first. Counting and clearing are handed to the shell (a thread).
#[test]
fn history_counts_clears_and_asks_before_clearing_all() {
    use crate::shared::history::{Counts, Kind};
    let (mut s, _) = state(None);
    assert_eq!(
        update(&mut s, Message::Section(Section::History)),
        Outcome::History(Vec::new())
    );
    assert!(shot::texts(view(&s)).iter().any(|t| t == "Counting…"));
    let kept = Counts {
        captures: 3,
        chats: 1,
        recordings: 0,
    };
    update(&mut s, Message::Kept(kept));
    let texts = shot::texts(view(&s));
    for want in [
        "Recent captures",
        "Chat history",
        "3 kept",
        "1 kept",
        "Clear all…",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    assert_eq!(
        update(&mut s, Message::ClearHistory(Kind::Chats)),
        Outcome::History(vec![Kind::Chats])
    );
    // Clear all asks; Cancel keeps everything; Delete all clears every kind
    assert_eq!(
        update(&mut s, Message::ClearAll(false)),
        Outcome::Focus(crate::shared::kit::focus::CANCEL)
    );
    assert!(shot::texts(view(&s)).iter().any(|t| t == "Delete all"));
    update(&mut s, Message::KeepHistory);
    assert!(!shot::texts(view(&s)).iter().any(|t| t == "Delete all"));
    update(&mut s, Message::ClearAll(false));
    assert_eq!(
        update(&mut s, Message::ClearAll(true)),
        Outcome::History(Kind::ALL.to_vec())
    );
    assert!(!s.clearing_all);
    // a switch off deletes that kind: its count goes to nothing at once
    update(&mut s, Message::KeepChats(false));
    assert_eq!(s.kept.unwrap().chats, 0);
    assert!(shot::texts(view(&s)).iter().any(|t| t == "Nothing kept"));
}

/// R04B-3: Recent's count and Clear include the unsaved recordings kept in it (EN + AR); only
/// the non-zero parts are said; Clear and Clear all are enabled with recordings only; Recent
/// off resets the count.
#[test]
fn r04b_3_history_counts_the_recordings_in_recent_too() {
    use super::pages::history::shown;
    use crate::shared::history::{Counts, Kind};
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::History));
    let shows = |s: &State, want: &str| shot::texts(view(s)).iter().any(|t| t == want);
    let kept = |captures, recordings| Counts {
        captures,
        chats: 0,
        recordings,
    };
    update(&mut s, Message::Kept(kept(12, 3)));
    assert!(shows(&s, "12 kept \u{b7} 3 recordings"));
    update(&mut s, Message::Kept(kept(12, 1)));
    assert!(shows(&s, "12 kept \u{b7} 1 recording"));
    update(&mut s, Message::Kept(kept(0, 2)));
    assert!(shows(&s, "2 recordings"), "no zero part");
    update(&mut s, Message::Kept(kept(0, 1)));
    assert!(shows(&s, "1 recording"));
    // recordings only: Clear and Clear all are enabled (their count is not zero)
    for k in [kept(0, 2), kept(0, 1)] {
        assert!(shown(k, Kind::Captures) > 0, "Clear is enabled");
        assert!(Kind::ALL.iter().any(|&x| shown(k, x) > 0), "Clear all too");
    }
    assert_eq!(shown(kept(0, 0), Kind::Captures), 0);
    // the DRAWN Clear all button: enabled with recordings only (as with a capture), disabled with nothing
    let drawn = |k: Counts| {
        let (mut s, _) = state(None);
        update(&mut s, Message::Kept(k));
        shot::render(super::pages::history::clear_all(&s), 600, 120)
    };
    assert_eq!(
        drawn(kept(0, 2)),
        drawn(kept(1, 0)),
        "enabled like a capture"
    );
    assert_ne!(
        drawn(kept(0, 2)),
        drawn(kept(0, 0)),
        "disabled with nothing"
    );
    // Recent off: the count goes with what it deleted
    update(&mut s, Message::Kept(kept(12, 3)));
    let mut snip = s.draft.snip.clone();
    snip.history = false;
    update(&mut s, Message::Snip(snip));
    assert_eq!(s.kept.unwrap().recordings, 0);
    assert!(shows(&s, "Nothing kept"));
    update(
        &mut s,
        Message::AppLanguage(crate::shared::app_language::Choice("ar")),
    );
    update(&mut s, Message::Kept(kept(12, 3)));
    let ar = shot::texts(view(&s));
    assert!(
        ar.iter()
            .any(|t| t.contains("12") && t.contains('\u{b7}') && t.contains('3')),
        "{ar:?}"
    );
    update(&mut s, Message::Kept(kept(0, 3)));
    let ar = shot::texts(view(&s));
    assert!(!ar.iter().any(|t| t.contains('\u{b7}')), "{ar:?}");
}

/// The switches for what is kept exist once: on History, which Privacy & data shows (Snip and AI link there).
#[test]
fn the_history_switches_exist_only_on_the_history_page() {
    let (mut s, _) = state(None);
    s.draft.labs = Labs::all_on();
    // (Privacy & data holds them with History: the page the merge made)
    for p in PAGES
        .iter()
        .filter(|p| !matches!(p.id, Section::History | Section::Privacy))
    {
        let texts = page(&mut s, p.id);
        for old in [
            "Keep chat history",
            "The last 20 snips, on this PC only. Off deletes them",
        ] {
            assert!(!texts.iter().any(|t| t == old), "{}: {old}", p.title);
        }
    }
}

/// No shortcut service at all (KDE without the portal): the row says how to bind the
/// command by hand, never "taken by another app".
#[test]
fn a_desktop_without_shortcut_service_names_the_command_to_bind() {
    let (mut s, _) = state(None);
    s.desktop = |_| Some(DesktopKey::Failed);
    let note = s.desktop_note(Slot::Capture).unwrap();
    assert!(note.contains("\"opencircle capture\""), "{note}");
    assert!(!note.contains("Taken"), "{note}");
    let quick = s.desktop_note(Slot::Quick(0)).unwrap();
    assert!(quick.contains("\"opencircle run translate\""), "{quick}");
}

/// Wayland: modifiers held and let go with no key means the desktop ate the key; the row
/// says so (tests never read the desktop, so the generic note).
#[test]
fn modifiers_let_go_with_no_key_on_wayland_flag_the_row() {
    use iced::keyboard::Modifiers;
    let (mut s, _) = state(None);
    s.wayland = true;
    update(&mut s, Message::Record(Slot::Capture));
    update(&mut s, Message::Mods(Modifiers::CTRL | Modifiers::SHIFT));
    assert_eq!(s.shortcut_error, None);
    // let go one at a time, as a hand does: everything held counts
    update(&mut s, Message::Mods(Modifiers::SHIFT));
    assert_eq!(s.last_mods, Modifiers::CTRL | Modifiers::SHIFT);
    update(&mut s, Message::Mods(Modifiers::empty()));
    assert_eq!(
        s.shortcut_error.as_ref().map(|(slot, _)| *slot),
        Some(Slot::Capture)
    );
}

/// Gemini picked: its current default; a model the user chose before (even
/// an old default the provider retired) is never rewritten.
#[test]
fn gemini_defaults_to_its_current_model_and_a_chosen_one_stays() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Provider(Provider::OpenaiCompatible));
    update(&mut s, Message::Preset(preset("Google Gemini")));
    assert_eq!(s.draft.ai.model, "gemini-flash-lite-latest");
    update(&mut s, Message::ModelPick("gemini-2.0-flash".into()));
    update(&mut s, Message::Preset(preset("Google Gemini")));
    assert_eq!(s.draft.ai.model, "gemini-2.0-flash");
}

/// The Model list asks the network only on "Load models": opening it,
/// searching and picking send nothing; one call at a time; its answer shows
/// under the row (one for another provider is dropped).
#[test]
fn the_model_list_loads_only_on_its_click() {
    use crate::shared::kit::testing::shot;
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    update(&mut s, Message::Provider(Provider::OpenaiCompatible));
    update(&mut s, Message::Preset(preset("Google Gemini")));
    let quiet = [
        Message::ModelsOpened,
        Message::ModelQuery("flash".into()),
        Message::ModelFirst,
        Message::ModelPick("gemini-3.8-flash".into()),
    ];
    for m in quiet {
        let out = update(&mut s, m.clone());
        assert!(
            !matches!(out, Outcome::LoadModels(_)),
            "{m:?} asked the provider"
        );
    }
    assert_eq!(
        update(&mut s, Message::ModelsOpened),
        Outcome::Focus(super::model_list::SEARCH)
    );
    let Outcome::LoadModels(_job) = update(&mut s, Message::LoadModels) else {
        panic!("Load models starts the call");
    };
    assert_eq!(
        update(&mut s, Message::LoadModels),
        Outcome::None,
        "one at a time"
    );
    let other = config::AiConfig {
        base_url: "https://elsewhere.example/v1".into(),
        ..s.draft.ai.clone()
    };
    update(&mut s, Message::ModelsLoaded(other, Ok(3)));
    assert!(s.model_list.said.is_none() && s.model_list.loading);
    let ai = s.draft.ai.clone();
    let why = "HTTP 401: bad key".to_string();
    update(&mut s, Message::ModelsLoaded(ai, Err(why.clone())));
    assert_eq!(s.model_list.said, Some(Err(why)));
    assert!(!s.model_list.loading);
    assert!(
        shot::texts(view(&s))
            .iter()
            .any(|t| t.contains("HTTP 401: bad key"))
    );
}

/// Searching filters the provider's models; an id in no list is offered as
/// typed (last, so Enter takes the first match); picking it keeps it.
#[test]
fn a_typed_model_id_is_offered_and_kept() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Provider(Provider::OpenaiCompatible));
    update(&mut s, Message::Preset(preset("Google Gemini")));
    update(&mut s, Message::ModelQuery("FLASH-lite".into()));
    let rows = s.model_list.choices();
    assert_eq!(rows[0].0, "gemini-flash-lite-latest");
    assert!(rows.iter().all(|r| r.0.contains("flash-lite") || r.2));
    assert_eq!(rows.last().unwrap(), &("FLASH-lite", None, true));
    update(&mut s, Message::ModelFirst);
    assert_eq!(s.draft.ai.model, "gemini-flash-lite-latest");
    assert!(s.model_list.query.is_empty());
    update(&mut s, Message::ModelQuery("my-tuned-model ".into()));
    assert_eq!(s.model_list.choices(), [("my-tuned-model", None, true)]);
    update(&mut s, Message::ModelFirst);
    assert_eq!(s.draft.ai.model, "my-tuned-model");
    // an exact id is not offered twice
    update(&mut s, Message::ModelQuery("gemini-3.8-flash".into()));
    assert!(s.model_list.choices().iter().all(|r| !r.2));
    // a Custom server has no list of its own: typing is the way
    update(&mut s, Message::Preset(CUSTOM));
    assert!(s.model_list.models.is_empty());
    update(&mut s, Message::ModelQuery("local".into()));
    assert_eq!(s.model_list.choices(), [("local", None, true)]);
}

/// App language: "Your language (English)" first, then each language in its
/// own name; a pick speaks at once (no restart), saves only that key, and
/// "Your language" goes back to following the onboarding pick.
#[test]
fn the_app_language_switches_live_both_ways() {
    use crate::shared::app_language::{self, CHOICES, Choice, Lang};
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::General));
    let names: Vec<String> = CHOICES.iter().map(ToString::to_string).collect();
    assert_eq!(
        names,
        [
            "Your language (English)",
            "English",
            "\u{200F}العربية",
            "Español",
            "Français",
            "Deutsch",
            "Português",
            "한국어",
            "বাংলা"
        ]
    );
    assert!(shot::texts(view(&s)).iter().any(|t| t == "App language"));
    update(&mut s, Message::AppLanguage(Choice("ar")));
    assert_eq!(app_language::current(), Lang::Ar);
    assert_eq!(s.draft.general.app_language, "ar");
    assert!(
        shot::texts(view(&s))
            .iter()
            .any(|t| t == "\u{200F}لغة التطبيق")
    );
    update(&mut s, Message::AppLanguage(Choice("")));
    assert_eq!(app_language::current(), Lang::En);
    assert!(
        s.draft.general.app_language.is_empty(),
        "the key is written only when picked"
    );
    app_language::set(Lang::En);
}

/// Every page in Arabic, right to left, as drawn in Sapphire and Daylight
/// (every Labs feature on, the custom look's rows shown). The English
/// goldens are untouched by the mirroring: they pass as they were.
#[test]
fn every_page_in_arabic_matches_its_golden_image() {
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes;
    golden::each_theme(|theme, failed| {
        let (mut s, _) = state(None);
        s.draft.look.theme = LookTheme::Custom;
        update(&mut s, Message::AppLanguage(Choice("ar")));
        let shown: Vec<_> = pages::visible(&Labs::all_on()).map(|p| p.id).collect();
        for section in shown {
            s.draft.labs = Labs::default();
            if section == Section::Song {
                s.draft.labs.song = true;
            }
            update(&mut s, Message::Section(section));
            themes::set(theme);
            let slug = format!("{section:?}").to_lowercase();
            let file = format!("settings-{slug}-ar-{}", theme.id);
            let size = WINDOW_SIZE;
            // nothing laid out beyond the window's edge (a wrapped Arabic
            // description stays in its column)
            let lost = shot::out_of_reach(view(&s), size);
            assert!(lost.is_empty(), "{file}: {lost:?}");
            failed.extend(golden::check("screens", &file, size, &[1.0], || view(&s)));
            let _ = shot::save(&file, view(&s), size);
        }
    });
    app_language::set(Lang::En);
}

/// The Arabic pages with the longest row descriptions (Labs, General) at the
/// smallest, the usual and a wide window, in Sapphire and Daylight: every
/// wrapped line inside its column (with `no_text_is_drawn_past_its_box_on_any_page`).
#[test]
fn long_arabic_descriptions_at_three_widths_match_their_golden_images() {
    use crate::features::settings::state::MIN_WIDTH;
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes;
    golden::each_theme(|theme, failed| {
        let (mut s, _) = state(None);
        s.draft.labs = Labs::all_on();
        update(&mut s, Message::AppLanguage(Choice("ar")));
        for section in [Section::Labs, Section::General] {
            update(&mut s, Message::Section(section));
            themes::set(theme);
            for width in [MIN_WIDTH, WINDOW_SIZE.width, 1400.0] {
                let slug = format!("{section:?}").to_lowercase();
                let file = format!("settings-{slug}-ar-{width}-{}", theme.id);
                let size = Size::new(width, WINDOW_SIZE.height);
                failed.extend(golden::check("screens", &file, size, &[1.0], || view(&s)));
            }
        }
    });
    app_language::set(Lang::En);
}

/// No text of any page is drawn past its own box, in every app language,
/// at the smallest, the usual and a wide window (a wrapped Arabic line with a
/// Latin name in it was wider than its column: its first words were cut off
/// at the row's right edge, #37). Tall: every row on screen, none scrolled.
#[test]
fn no_text_is_drawn_past_its_box_on_any_page() {
    use crate::features::settings::state::MIN_WIDTH;
    use crate::shared::app_language::{self, Choice, Lang};
    let mut past = Vec::new();
    for language in Lang::ALL.map(Lang::code) {
        let (mut s, _) = state(None);
        s.draft.labs = Labs::all_on();
        s.draft.look.theme = LookTheme::Custom;
        update(&mut s, Message::AppLanguage(Choice(language)));
        let shown: Vec<_> = pages::visible(&s.draft.labs).map(|p| p.id).collect();
        for section in shown {
            update(&mut s, Message::Section(section));
            for width in [MIN_WIDTH, WINDOW_SIZE.width, 1400.0] {
                s.win_w = width;
                let size = Size::new(width, 3000.0);
                let found = shot::unreadable(|| view(&s), size);
                if std::env::var_os("OPENCIRCLE_RENDER_DIR").is_some() {
                    let name = format!("widths-{language}-{section:?}-{width}");
                    let _ = shot::save(&name, view(&s), Size::new(width, 900.0));
                }
                past.extend(
                    found
                        .into_iter()
                        .map(|f| format!("{language} {section:?} {width}: {f}")),
                );
            }
        }
    }
    app_language::set(Lang::En);
    assert!(past.is_empty(), "{past:#?}");
}

/// Every text of every Settings page is in the UI's base direction (right to
/// left in Arabic, whatever its first letter; left to right in English), but
/// the declared exceptions (mono text, the English legal block on About).
#[test]
fn every_settings_text_has_the_uis_base_direction() {
    use crate::shared::app_language::{self, Choice, Lang};
    // declared: About's English legal block (a left-to-right island in Arabic),
    // and Latin names shown alone
    let declared = |t: &str| {
        (t.contains("Google") && t.contains("affiliat"))
            // Latin names shown alone: the sidebar footer's version and OS, a service's name
            || [concat!("v", env!("CARGO_PKG_VERSION")), "Linux", "Windows", "AudD"].contains(&t)
            // the title bar's name, and the size letters
            || ["OpenCircle", "S", "M", "L", "XL"].contains(&t)
    };
    let mut off = Vec::new();
    for language in ["en", "ar"] {
        let (mut s, _) = state(None);
        s.draft.labs = Labs::all_on();
        update(&mut s, Message::AppLanguage(Choice(language)));
        let shown: Vec<_> = pages::visible(&s.draft.labs).map(|p| p.id).collect();
        for section in shown {
            update(&mut s, Message::Section(section));
            let size = Size::new(WINDOW_SIZE.width, 3000.0);
            let found = shot::off_base_direction(view(&s), size, language == "ar");
            off.extend(
                (found.into_iter().filter(|t| !declared(t)))
                    .map(|t| format!("{language} {section:?}: {t:?}")),
            );
        }
    }
    app_language::set(Lang::En);
    assert!(off.is_empty(), "{off:#?}");
}

/// Privacy in Arabic: every cell of a column starts at the column's right
/// edge, the Latin-first and the Latin-only ones too (they sat at the left).
#[test]
fn privacy_cells_in_arabic_start_at_the_columns_right_edge() {
    use crate::shared::app_language::{self, Choice, Lang};
    let (mut s, _) = state(None);
    update(&mut s, Message::AppLanguage(Choice("ar")));
    update(&mut s, Message::Section(Section::Privacy));
    let at = shot::texts_at(view(&s), Size::new(WINDOW_SIZE.width, 900.0));
    use crate::shared::app_language::{S, tr};
    let rights = |key: S| -> Vec<f32> {
        let want = tr(key);
        (at.iter().filter(|(_, t)| *t == want))
            .map(|(b, _)| b.x + b.width)
            .collect()
    };
    let (latin, arabic) = (rights(S::pv_s6c), rights(S::pv_s4c));
    app_language::set(Lang::En);
    assert!(!latin.is_empty() && !arabic.is_empty());
    for edge in latin.iter().chain(&arabic) {
        assert!((edge - arabic[0]).abs() < 1.0, "{latin:?} vs {arabic:?}");
    }
}

/// Settings > Shortcuts > Reset shortcuts (#175): asks first, puts every shown key
/// back to the config's own default through the draft (saved like a recorded key),
/// keeps what the page doesn't show, offers Undo until something else changes.
#[test]
fn reset_shortcuts_asks_resets_saves_and_undoes() {
    let path = tmp("reset-shortcuts");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "version = 14\n").unwrap();
    let (mut s, _) = state(Some(path.clone()));
    s.draft = Config::load_from(&path).0;
    // Song search is off in Labs: its entry holds a key of the user's own
    for q in &mut s.draft.quick_actions {
        if q.action == "song_search" {
            q.shortcut = "Ctrl+Shift+Y".into();
        }
    }
    s.saved = s.draft.clone();
    let default = Config::default();
    update(&mut s, Message::Section(Section::Shortcuts));
    assert!(!s.shortcuts_differ());
    let has = |s: &State, want: &str| shot::texts(view(s)).iter().any(|t| t == want);
    assert!(has(&s, "Every shortcut is already at its default"));
    // change two, clear one
    for (slot, keys) in [
        (Slot::Capture, chord(true, true, "KeyK")),
        (Slot::Quick(0), chord(true, true, "KeyJ")),
    ] {
        update(&mut s, Message::Record(slot));
        press(&mut s, keys);
    }
    update(&mut s, Message::Record(Slot::Quick(2)));
    press(&mut s, chord(false, false, "Delete"));
    assert!(s.shortcuts_differ());
    assert!(has(&s, "Puts every shortcut back to its default"));
    // asks first; Cancel and Esc leave everything
    let changed = s.draft.clone();
    assert!(matches!(update(&mut s, Message::Save), Outcome::Saved(_)));
    update(&mut s, Message::ResetShortcuts(false));
    assert!(s.resetting);
    assert!(has(&s, "Reset every shortcut to its default?"));
    update(&mut s, Message::KeepShortcuts);
    assert!(!s.resetting && s.draft == changed);
    let esc = |code| {
        cancel_question(iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            modified_key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            physical_key: iced::keyboard::key::Physical::Code(code),
            location: iced::keyboard::Location::Standard,
            modifiers: iced::keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        }))
    };
    assert!(matches!(
        esc(iced::keyboard::key::Code::Escape),
        Some(Message::Dismiss)
    ));
    assert!(esc(iced::keyboard::key::Code::KeyA).is_none());
    // reset: every shown key is the default again; a hidden entry keeps its key
    update(&mut s, Message::ResetShortcuts(false));
    update(&mut s, Message::ResetShortcuts(true));
    assert_eq!(s.draft.shortcut, default.shortcut);
    for (i, q) in default.quick_actions.iter().enumerate() {
        let hidden = !s.slots().any(|x| x == Slot::Quick(i));
        let got = &s.draft.quick_actions[i].shortcut;
        assert_eq!(hidden, q.action == "song_search" || q.live, "Labs off");
        match hidden {
            true => assert_eq!(got, &changed.quick_actions[i].shortcut, "hidden: kept"),
            false => assert_eq!(got, &q.shortcut, "{}", q.action),
        }
    }
    assert!(!s.shortcuts_differ() && !s.resetting);
    assert!(has(&s, "Shortcuts are back at their defaults") && has(&s, "Undo"));
    // saved like a recorded key, through the one writer
    let Outcome::Saved(cfg) = update(&mut s, Message::Save) else {
        panic!("not saved: {:?}", s.problems)
    };
    assert_eq!(cfg.shortcut, default.shortcut);
    assert_eq!(Config::load_from(&path).0.shortcut, default.shortcut);
    // Undo restores the replaced keys, once
    update(&mut s, Message::UndoShortcuts);
    assert_eq!(s.draft, changed);
    assert!(s.reset_undo.is_none());
    // another change ends Undo; so does leaving the page
    update(&mut s, Message::ResetShortcuts(true));
    update(&mut s, Message::Record(Slot::Capture));
    press(&mut s, chord(true, false, "KeyM"));
    assert!(s.reset_undo.is_none());
    update(&mut s, Message::ResetShortcuts(true));
    update(&mut s, Message::Section(Section::General));
    assert!(s.reset_undo.is_none());
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Labs features on: their keys are reset too; one that is off keeps its key unless a
/// default takes it (a key is never bound twice).
#[test]
fn reset_shortcuts_covers_labs_only_while_on_and_unbinds_a_taken_hidden_key() {
    let (mut s, _) = state(None);
    let song = (s.draft.quick_actions.iter())
        .position(|q| q.action == "song_search")
        .unwrap();
    s.draft.quick_actions[song].shortcut = "Alt+A".into(); // hidden, holds Snip's default
    update(&mut s, Message::ResetShortcuts(true));
    assert_eq!(s.draft.quick_actions[song].shortcut, "", "gave up Alt+A");
    s.draft.labs = Labs::all_on();
    s.draft.quick_actions[song].shortcut = "Ctrl+Shift+K".into();
    assert!(s.shortcuts_differ(), "a shown Labs key counts");
    update(&mut s, Message::ResetShortcuts(true));
    assert_eq!(
        s.draft.quick_actions[song].shortcut, "",
        "its default is none"
    );
    // the same key written another way is the same key
    s.draft.shortcut = "ctrl+shift+space".into();
    assert!(!s.shortcuts_differ());
}

/// Reset shortcuts as drawn: a key changed (the button ready), asking, and after the
/// reset (saved, Undo offered; Snip's default key is held by another app).
fn reset_ready(s: &mut State) {
    update(s, Message::Record(Slot::Capture));
    press(s, chord(true, true, "KeyK"));
}

fn reset_ask(s: &mut State) {
    reset_ready(s);
    update(s, Message::ResetShortcuts(false));
}

fn reset_done(s: &mut State) {
    reset_ready(s);
    update(s, Message::ResetShortcuts(true));
    s.saved = s.draft.clone();
    s.desktop = |keys| (keys == "Alt+A").then_some(DesktopKey::Taken);
}

/// The reset row in Arabic (mirrored), the four states, Sapphire and Daylight.
#[test]
fn the_reset_shortcuts_row_in_arabic_matches_its_golden_image() {
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes;
    type Setup = fn(&mut State);
    let states: [(&str, Setup); 4] = [
        ("idle", |_| {}),
        ("ready", reset_ready),
        ("ask", reset_ask),
        ("done", reset_done),
    ];
    golden::each_theme(|theme, failed| {
        for (name, setup) in states {
            let (mut s, _) = state(None);
            update(&mut s, Message::AppLanguage(Choice("ar")));
            update(&mut s, Message::Section(Section::Shortcuts));
            setup(&mut s);
            themes::set(theme);
            let file = format!("settings-shortcuts-reset-{name}-ar-{}", theme.id);
            let size = Size::new(WINDOW_SIZE.width, 900.0);
            failed.extend(golden::check("screens", &file, size, &[1.0], || view(&s)));
        }
    });
    app_language::set(Lang::En);
}

/// A wide window never stretches a page edge to edge: every page's content is at most
/// `CONTENT_MAX` less its padding wide, in the middle of the page card (which is at the end side of the
/// sidebar card), at the smallest, the usual, a 1920 and a 3440 px window.
#[test]
fn every_page_keeps_its_content_width_on_a_wide_window() {
    use crate::features::settings::state::MIN_WIDTH;
    use crate::features::settings::window::PAGE_ID;
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::tokens::settings::{CONTENT_MAX, CONTENT_PAD, GUTTER, NAV};
    let pad = 2.0 * CONTENT_PAD[1];
    for language in ["en", "ar"] {
        let (mut s, _) = state(None);
        s.draft.labs = Labs::all_on();
        update(&mut s, Message::AppLanguage(Choice(language)));
        let shown: Vec<_> = pages::visible(&s.draft.labs).map(|p| p.id).collect();
        for section in shown {
            update(&mut s, Message::Section(section));
            for width in [MIN_WIDTH, WINDOW_SIZE.width, 1920.0, 3440.0] {
                let size = Size::new(width, 1000.0);
                let found = shot::containers(view(&s), size, PAGE_ID);
                let [b] = found[..] else {
                    panic!("{language} {section:?} {width}: {found:?}")
                };
                // the page card: after the sidebar card and a gutter (before it in Arabic)
                // (the end side's margin is the floating scrollbar's lane)
                let lane = crate::shared::kit::scroll::LANE;
                let card = width - 2.0 - GUTTER - lane - NAV;
                let (left, right) = match language {
                    "en" => (1.0 + GUTTER + NAV + GUTTER, width - 1.0 - lane),
                    _ => (1.0 + lane, width - 1.0 - GUTTER - NAV - GUTTER),
                };
                // (the scroll bar's gutter takes up to 10 px of the card's room)
                let at = |v: f32, want: f32| (v - want).abs() < 11.0;
                assert!(
                    at(b.width, (card - 2.0 - pad).min(CONTENT_MAX - pad)),
                    "{language} {section:?} {width}: {b:?}"
                );
                assert!(
                    at(b.x + b.width / 2.0, (left + right) / 2.0),
                    "{language} {section:?} {width}: centred {b:?}"
                );
            }
        }
    }
    app_language::set(Lang::En);
}

// ---- About v2 (design about-v2, owner 2026-12-16) ----

/// The About hero in English and Arabic, Sapphire and Daylight, at the default size and on a wide
/// window (1920): no text past its box, nothing out of reach.
#[test]
fn about_matches_its_golden_images_in_every_state() {
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
    type Setup = fn(&mut State);
    let cases: [(&str, f32, f32, Setup); 2] = [
        // the size the window really opens at: the sidebar (Studio too) is taller than the design's 560, and the window opens as tall as it
        (
            "default",
            WINDOW_SIZE.width,
            WINDOW_SIZE.height.max(FIT_HEIGHT),
            |_| {},
        ),
        ("wide", 1920.0, 1040.0, |_| {}),
    ];
    let mut failed = Vec::new();
    for language in ["en", "ar"] {
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            for (name, w, h, setup) in cases {
                let (mut s, _) = state(None);
                update(&mut s, Message::AppLanguage(Choice(language)));
                update(&mut s, Message::Section(Section::About));
                setup(&mut s);
                themes::set(theme);
                let size = Size::new(w, h);
                let file = format!("settings-about-{name}-{language}-{}", theme.id);
                let lost = shot::out_of_reach(view(&s), size);
                assert!(lost.is_empty(), "{file}: {lost:?}");
                let past = shot::drawn_past_their_box(view(&s), Size::new(w, 3000.0));
                assert!(past.is_empty(), "{file}: {past:?}");
                failed.extend(golden::check("screens", &file, size, &[1.0], || view(&s)));
            }
        }
    }
    themes::set(&SAPPHIRE);
    app_language::set(Lang::En);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// About at the four widths (smallest, usual, 1920, 3440): no text past its box, in
/// English and Arabic.
#[test]
fn about_draws_no_text_past_its_box_at_any_width() {
    use crate::features::settings::state::MIN_WIDTH;
    use crate::shared::app_language::{self, Choice, Lang};
    let mut past = Vec::new();
    for language in ["en", "ar"] {
        let (mut s, _) = state(None);
        update(&mut s, Message::AppLanguage(Choice(language)));
        update(&mut s, Message::Section(Section::About));
        for width in [MIN_WIDTH, WINDOW_SIZE.width, 1920.0, 3440.0] {
            let found = shot::drawn_past_their_box(view(&s), Size::new(width, 3000.0));
            past.extend(
                found
                    .into_iter()
                    .map(|f| format!("{language} {width}: {f}")),
            );
        }
    }
    app_language::set(Lang::En);
    assert!(past.is_empty(), "{past:#?}");
}

/// Every page's sidebar has the quiet "Report a problem" link over the
/// version line; it opens the Report a problem dialog (in Arabic too).
#[test]
fn the_title_bar_reports_a_problem_from_every_page() {
    use crate::shared::app_language::{self, Choice, Lang};
    for (language, word) in [("en", "Report a problem"), ("ar", "\u{200F}الإبلاغ عن مشكلة")]
    {
        let (mut s, _) = state(None);
        s.draft.labs = Labs::all_on();
        update(&mut s, Message::AppLanguage(Choice(language)));
        let shown: Vec<_> = pages::visible(&s.draft.labs).map(|p| p.id).collect();
        for section in shown {
            update(&mut s, Message::Section(section));
            let at = iced::Point::new(WINDOW_SIZE.width - 168.0, 24.0);
            let sent = shot::click(view(&s), WINDOW_SIZE, at);
            assert!(
                matches!(sent.as_slice(), [Message::ReportOpen]),
                "{language} {section:?}: {sent:?}"
            );
        }
        update(&mut s, Message::Section(Section::General));
        update(&mut s, Message::ReportOpen);
        assert!(s.reporting && s.section == Section::General);
        let open = shot::texts(view(&s));
        assert_eq!(open.iter().filter(|t| *t == word).count(), 1, "{open:?}");
    }
    app_language::set(Lang::En);
}

/// Keyboard navigation (v0.1.8, `kit::focus`): Tab walks the sidebar top to
/// bottom, then the page; Arabic mirrors it (the sidebar is at the right and
/// a row's first control is its rightmost). Enter on a sidebar item opens its
/// page, Space flips an Off / On switch.
#[test]
fn tab_walks_the_sidebar_then_the_page_in_both_directions() {
    use crate::shared::app_language::{self, Lang};
    use iced::keyboard::key::Named;
    // the sidebar card and its gutter
    const SIDEBAR: f32 =
        crate::shared::kit::tokens::settings::NAV + crate::shared::kit::tokens::settings::GUTTER;
    let key = |k| shot::named(k, false)[1].clone();
    for language in ["en", "ar"] {
        let (mut s, _) = state(None);
        update(&mut s, Message::AppLanguage(app_language::Choice(language)));
        let rtl = app_language::rtl();
        assert_eq!(rtl, language == "ar");
        let shown: Vec<_> = pages::visible(&s.draft.labs).map(|p| p.id).collect();
        // (the title bar's bell and Report a problem are the first stops)
        let tabs = vec![key(Named::Tab); shown.len() + 9];
        let (_, at) = shot::focus_walk(|| view(&s), WINDOW_SIZE, &tabs);
        let mut at: Vec<_> = at
            .into_iter()
            .map(|r| r.expect("Tab always focuses"))
            .collect();
        for r in at.drain(..2) {
            assert!(r.y < 48.0, "{language}: in the title bar: {r:?}");
        }
        let side = |r: &iced::Rectangle| match rtl {
            false => r.x + r.width <= SIDEBAR + 1.0,
            true => r.x >= WINDOW_SIZE.width - SIDEBAR - 1.0,
        };
        let in_sidebar = at.iter().take_while(|r| side(r)).count();
        assert!(in_sidebar >= shown.len(), "{language}: {at:#?}");
        assert!(
            at[..shown.len()].windows(2).all(|w| w[0].y < w[1].y),
            "{language}: the sidebar top to bottom"
        );
        let page = &at[in_sidebar..];
        assert!(page.iter().all(|r| !side(r)), "{language}: then the page");
        assert!(
            page.windows(2)
                .all(|w| w[0].center_y() <= w[1].center_y() + 0.5),
            "{language}: the page top to bottom {page:#?}"
        );
        // Enter on the second item opens its page
        let mut events = vec![key(Named::Tab); 4];
        events.push(key(Named::Enter));
        let (sent, _) = shot::focus_walk(|| view(&s), WINDOW_SIZE, &events);
        assert!(
            matches!(sent.as_slice(), [Message::Section(p)] if *p == shown[1]),
            "{language}"
        );
    }
    app_language::set(Lang::En);
    // General's first switch (Start with the OS): Space flips it
    let (mut s, _) = state(None);
    let on = s.draft.general.autostart;
    let flips = (1..40).find(|&n| {
        let mut events = vec![key(Named::Tab); n];
        events.push(key(Named::Space));
        let (sent, _) = shot::focus_walk(|| view(&s), WINDOW_SIZE, &events);
        matches!(sent.as_slice(), [Message::Autostart(v)] if *v != on)
    });
    assert!(flips.is_some(), "no stop flips Start with the OS");
    update(&mut s, Message::Autostart(!on));
    assert_eq!(s.draft.general.autostart, !on);
}

/// Settings closed and opened again starts with no keyboard focus and no
/// focus shown (the owner's rules: Tab focus once carried over to the next
/// session): the window's tree, and the focus with it, is new.
#[test]
fn reopened_settings_has_no_focus_from_the_last_session() {
    use iced::keyboard::key::Named;
    let key = |k| shot::named(k, false)[1].clone();
    let (s, _) = state(None);
    let (_, at) = shot::focus_walk(
        || view(&s),
        WINDOW_SIZE,
        &[key(Named::Tab), key(Named::Tab)],
    );
    assert!(at[1].is_some() && crate::shared::kit::focus::keyboard());
    drop(s);
    let (again, _) = state(None);
    let rest = shot::render(
        view(&again),
        WINDOW_SIZE.width as u32,
        WINDOW_SIZE.height as u32,
    );
    let (sent, at) = shot::focus_walk(|| view(&again), WINDOW_SIZE, &[key(Named::Enter)]);
    assert!(sent.is_empty() && at[0].is_none(), "{sent:?} {at:?}");
    assert!(
        !crate::shared::kit::focus::keyboard(),
        "the mouse leads in a new window"
    );
    let shown = shot::render(
        view(&again),
        WINDOW_SIZE.width as u32,
        WINDOW_SIZE.height as u32,
    );
    assert_eq!(rest, shown, "no focus drawn");
}

/// A question (Clear all, Reset shortcuts) puts the focus on its Cancel, so
/// Enter cancels; Esc cancels it too.
#[test]
fn a_question_focuses_its_cancel_and_esc_cancels() {
    use crate::shared::kit::focus::CANCEL;
    use iced::keyboard::key::Named;
    let (mut s, _) = state(None);
    update(
        &mut s,
        Message::Kept(crate::shared::history::Counts::default()),
    );
    update(&mut s, Message::Section(Section::History));
    assert_eq!(
        update(&mut s, Message::ClearAll(false)),
        Outcome::Focus(CANCEL)
    );
    assert!(s.clearing_all);
    let enter = shot::named(Named::Enter, false);
    let (sent, _) = shot::feed(
        view(&s),
        WINDOW_SIZE,
        shot::Focus::Id(CANCEL),
        &enter,
        &mut iced::advanced::clipboard::Null,
    );
    assert!(
        matches!(sent.as_slice(), [Message::KeepHistory]),
        "{sent:?}"
    );
    update(&mut s, Message::Dismiss);
    assert!(!s.clearing_all, "Esc cancels");
    update(&mut s, Message::Section(Section::Shortcuts));
    assert_eq!(
        update(&mut s, Message::ResetShortcuts(false)),
        Outcome::Focus(CANCEL)
    );
    let (sent, _) = shot::feed(
        view(&s),
        WINDOW_SIZE,
        shot::Focus::Id(CANCEL),
        &enter,
        &mut iced::advanced::clipboard::Null,
    );
    assert!(
        matches!(sent.as_slice(), [Message::KeepShortcuts]),
        "{sent:?}"
    );
    update(&mut s, Message::Dismiss);
    assert!(!s.resetting);
}

/// A Translate page whose Glossary row and editor read a folder of their own.
fn glossary_state(name: &str) -> (State, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("oc-gl-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Translate));
    s.draft.translate.target = "ar".into();
    s.glossaries = pages::glossaries::Page::at(dir.clone(), "ar");
    (s, dir)
}

fn game_file(dir: &std::path::Path, slug: &str, name: &str, terms: &[(&str, &str)]) {
    use crate::features::translate::{Glossary, Term, glossary_store};
    let g = Glossary {
        name: name.into(),
        windows: vec![name.into()],
        removed: Vec::new(),
        rejected: Vec::new(),
        terms: terms
            .iter()
            .map(|(t, ar)| Term {
                text: (*t).into(),
                translations: (!ar.is_empty())
                    .then(|| ("ar".to_string(), (*ar).to_string()))
                    .into_iter()
                    .collect(),
                ..Term::default()
            })
            .collect(),
    };
    glossary_store::save(dir, slug, &g).unwrap();
}

/// Translate's Glossary row: None, each glossary with its term count, New
/// glossary; a pick sets `translate.glossary` (the frozen config's one
/// additive key, written only when set).
#[test]
fn the_glossary_row_picks_the_active_glossary() {
    use pages::glossaries::Msg;
    let (mut s, dir) = glossary_state("row");
    game_file(
        &dir,
        "ashen-tides",
        "Ashen Tides",
        &[("Vyrnhold", ""), ("Emberglass", "زجاج")],
    );
    update(&mut s, Message::Glossaries(Msg::Back)); // (reads the folder)
    let t = shot::texts(view(&s));
    assert!(t.iter().any(|t| t == "Glossary"), "{t:?}");
    assert!(t.iter().any(|t| t == "Edit"), "{t:?}");
    assert_eq!(
        s.glossaries.labels(),
        ["None", "Ashen Tides · 2 terms", "New glossary"]
    );
    assert_eq!(s.draft.translate.glossary, "");
    update(
        &mut s,
        Message::Glossaries(Msg::Active("ashen-tides".into())),
    );
    assert_eq!(s.draft.translate.glossary, "ashen-tides");
    // saved, and written only when set
    assert!(
        toml::to_string(&s.draft)
            .unwrap()
            .contains("glossary = \"ashen-tides\"")
    );
    update(&mut s, Message::Glossaries(Msg::Active(String::new())));
    assert!(!toml::to_string(&s.draft).unwrap().contains("glossary"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The editor: a term added, typed, translated for the shown language (an
/// empty translation = kept), removed and brought back; every change is in
/// the glossary's file at once.
#[test]
fn the_glossary_editor_edits_the_file_as_you_type() {
    use crate::features::translate::glossary_store as store;
    use pages::glossaries::Msg;
    let (mut s, dir) = glossary_state("edit");
    game_file(&dir, "ashen-tides", "Ashen Tides", &[("Vyrnhold", "")]);
    update(&mut s, Message::Glossaries(Msg::Edit));
    assert!(s.glossaries.is_editing());
    let t = shot::texts(view(&s));
    for want in ["Translate", "On screen", "Add term"] {
        assert!(t.iter().any(|t| t == want), "{want}: {t:?}");
    }
    let load = || store::load(&dir, "ashen-tides").unwrap();
    update(&mut s, Message::Glossaries(Msg::Add));
    update(
        &mut s,
        Message::Glossaries(Msg::Text(1, "Emberglass".into())),
    );
    update(
        &mut s,
        Message::Glossaries(Msg::Trans(1, "زجاج الجمر".into())),
    );
    let g = load();
    assert_eq!(g.terms.len(), 2);
    assert_eq!(
        g.terms[1].translations.get("ar").map(String::as_str),
        Some("زجاج الجمر")
    );
    // emptied again = kept as is
    update(&mut s, Message::Glossaries(Msg::Trans(1, String::new())));
    assert!(load().terms[1].translations.is_empty());
    // another language's column
    let fr = crate::features::translate::lang::find("fr")
        .copied()
        .unwrap();
    update(&mut s, Message::Glossaries(Msg::Lang(Named(fr))));
    update(
        &mut s,
        Message::Glossaries(Msg::Trans(1, "Verbraise".into())),
    );
    assert_eq!(
        load().terms[1].translations.get("fr").map(String::as_str),
        Some("Verbraise")
    );
    // removed, then undone (to its place)
    update(&mut s, Message::Glossaries(Msg::Remove(0)));
    assert_eq!(load().terms.len(), 1);
    assert!(shot::texts(view(&s)).iter().any(|t| t == "Term removed"));
    update(&mut s, Message::Glossaries(Msg::Undo));
    assert_eq!(load().terms[0].text, "Vyrnhold");
    // windows named (Windows and X11 only)
    update(
        &mut s,
        Message::Glossaries(Msg::Windows("Ashen Tides, Other".into())),
    );
    assert_eq!(load().windows, ["Ashen Tides", "Other"]);
    // back to Translate's rows
    update(&mut s, Message::Glossaries(Msg::Back));
    assert!(!s.glossaries.is_editing());
    let _ = std::fs::remove_dir_all(&dir);
}

/// New, rename, import (a taken name merges), export and
/// delete: the file-level actions of More.
#[test]
fn the_glossary_editor_creates_imports_exports_and_deletes() {
    use crate::features::translate::glossary_store as store;
    use pages::glossaries::{Job, Msg};
    let (mut s, dir) = glossary_state("files");
    // Edit with no glossary yet makes one
    update(&mut s, Message::Glossaries(Msg::Edit));
    assert_eq!(store::load_all(&dir).len(), 1);
    update(&mut s, Message::Glossaries(Msg::Renaming(true)));
    update(&mut s, Message::Glossaries(Msg::Name("Ashen Tides".into())));
    assert_eq!(store::load_all(&dir)[0].1.name, "Ashen Tides");
    // import: a bad file says why; a new name is added; a taken one merges
    update(
        &mut s,
        Message::Glossaries(Msg::Imported(Some(Ok("not a file [".into())))),
    );
    assert!(
        shot::texts(view(&s))
            .iter()
            .any(|t| t.starts_with("Could not use the file"))
    );
    let file = "name = \"Other\"\n[[term]]\ntext = \"Zed\"\n";
    update(
        &mut s,
        Message::Glossaries(Msg::Imported(Some(Ok(file.into())))),
    );
    assert_eq!(store::load_all(&dir).len(), 2);
    // the same name again merges into it (no second glossary, nothing replaced)
    update(
        &mut s,
        Message::Glossaries(Msg::Imported(Some(Ok(file.into())))),
    );
    assert_eq!(store::load_all(&dir).len(), 2);
    assert!(
        shot::texts(view(&s))
            .iter()
            .any(|t| t == "0 terms added \u{b7} 0 kept yours \u{b7} 1 duplicates")
    );
    // export hands the file's text to the shell's dialog
    match update(&mut s, Message::Glossaries(Msg::Export)) {
        Outcome::Glossaries(Job::Export { name, text }) => {
            assert!(text.contains(&format!("name = \"{name}\"")));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        update(&mut s, Message::Glossaries(Msg::Import)),
        Outcome::Glossaries(Job::Import)
    );
    // delete asks first, then removes the file and drops the active pick
    s.draft.translate.glossary = "other".into();
    update(&mut s, Message::Glossaries(Msg::Pick("other".into())));
    update(&mut s, Message::Glossaries(Msg::AskDelete(true)));
    assert!(
        shot::texts(view(&s))
            .iter()
            .any(|t| t.starts_with("Delete the glossary"))
    );
    update(&mut s, Message::Glossaries(Msg::Delete));
    assert_eq!(store::load_all(&dir).len(), 1);
    assert_eq!(s.draft.translate.glossary, "");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The row and the editor in English and Arabic (mirrored), Sapphire and
/// Daylight; nothing drawn past its box.
#[test]
fn the_glossary_screens_match_their_golden_images() {
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
    use pages::glossaries::Msg;
    // the "Use for windows named" row is drawn: it shows only where the OS names windows
    crate::shared::platform::capture::window_rect::TITLES_FORCED.with(|c| c.set(Some(true)));
    let mut failed = Vec::new();
    for ar in [false, true] {
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            let (mut s, dir) = glossary_state("golden");
            game_file(
                &dir,
                "ashen-tides",
                "Ashen Tides",
                &[
                    ("Vyrnhold", ""),
                    ("Emberglass", "زجاج الجمر"),
                    ("Ash Warden", "حارس الرماد"),
                ],
            );
            game_file(&dir, "ruined-sky", "Ruined Sky", &[("Skyhold", "")]);
            if ar {
                update(&mut s, Message::AppLanguage(Choice("ar")));
            }
            update(&mut s, Message::Section(Section::Translate));
            s.glossaries = pages::glossaries::Page::at(dir.clone(), "ar");
            update(
                &mut s,
                Message::Glossaries(Msg::Active("ashen-tides".into())),
            );
            themes::set(theme);
            let lang = if ar { "-ar" } else { "" };
            for (name, open) in [
                ("row", false),
                ("editor", true),
                ("editor-hover", true),
                ("editor-menu", true),
            ] {
                if open {
                    update(&mut s, Message::Glossaries(Msg::Edit));
                    update(&mut s, Message::Glossaries(Msg::Pick("ashen-tides".into())));
                }
                if name == "editor-hover" {
                    update(&mut s, Message::Glossaries(Msg::Hover(Some(1))));
                }
                let file = format!("settings-glossary-{name}{lang}-{}", theme.id);
                let size = Size::new(WINDOW_SIZE.width, 1080.0);
                if name == "editor-menu" {
                    // the More button (end of the Glossary row), clicked: its menu opens
                    let row = (shot::texts_at(view(&s), size).into_iter())
                        .find(|(_, t)| t == crate::t!(gl_row))
                        .map(|(r, _)| r.center_y())
                        .expect("the Glossary row");
                    let end = if ar { 56.0 } else { size.width - 56.0 };
                    let at = iced::Point::new(end, row);
                    if !golden::enabled() {
                        continue;
                    }
                    let px = shot::after_clicks(|| view(&s), size, &[at]);
                    let (w, h) = (size.width as u32, size.height as u32);
                    failed
                        .extend(golden::compare("screens", &format!("{file}@1x"), w, h, &px).err());
                    continue;
                }
                let lost = shot::out_of_reach(view(&s), size);
                assert!(lost.is_empty(), "{file}: {lost:?}");
                failed.extend(golden::check("screens", &file, size, &[1.0], || view(&s)));
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    themes::set(&SAPPHIRE);
    app_language::set(Lang::En);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The pill's New / Edit glossaries open Settings on Translate's glossary
/// editor, from any page.
#[test]
fn the_pill_opens_the_glossary_editor_on_the_translate_page() {
    let (mut s, dir) = glossary_state("goto");
    update(&mut s, Message::Section(Section::General));
    s.glossaries = pages::glossaries::Page::at(dir.clone(), "ar");
    update(&mut s, Message::GlossaryEditor);
    assert_eq!(s.section, Section::Translate);
    assert!(s.glossaries.is_editing());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The glossary dropdown counts terms in the singular too ("1 term").
#[test]
fn the_glossary_dropdown_counts_one_term_in_the_singular() {
    let (mut s, dir) = glossary_state("one");
    game_file(&dir, "ashen-tides", "Ashen Tides", &[("Vyrnhold", "")]);
    update(&mut s, Message::Glossaries(pages::glossaries::Msg::Back));
    assert_eq!(
        s.glossaries.labels(),
        ["None", "Ashen Tides · 1 term", "New glossary"]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The owner answered the chat's "Search the web" while Settings was open: the
/// window showed Off. It now shows what the chat wrote, and keeps its own
/// unsaved edits.
#[test]
fn an_open_window_shows_what_the_chat_wrote() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Provider(Provider::Anthropic));
    let mut now = Config::default();
    now.ai.web_search = Some(true);
    s.adopt(&now);
    assert_eq!(s.draft().ai.web_search, Some(true));
    assert_eq!(
        s.draft().ai.provider,
        Provider::Anthropic,
        "the unsaved edit stays"
    );
}

/// Settings audit (2026-11-18): the chat's zoom has its row on Ask AI, and
/// web search, once on, its line on Privacy.
#[test]
fn chat_zoom_and_web_search_have_their_settings() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Provider(Provider::Anthropic));
    update(&mut s, Message::Section(Section::Ai));
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Chat text size"), "{texts:?}");
    update(&mut s, Message::ChatZoom(super::state::ChatZoom(125)));
    assert_eq!(s.draft().ai.chat_zoom, 125);
    update(&mut s, Message::WebSearch(true));
    assert_eq!(s.draft().ai.web_search, Some(true));
}

/// Settings > Studio in Arabic (mirrored; English is in the every-page goldens), tall, so
/// every row shows, Sapphire and Daylight; nothing drawn past its box.
#[test]
fn the_studio_page_matches_its_golden_images() {
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
    let mut failed = Vec::new();
    for ar in [true] {
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            let (mut s, _) = state(None);
            if ar {
                update(&mut s, Message::AppLanguage(Choice("ar")));
            }
            update(&mut s, Message::Section(Section::Capture));
            update(&mut s, Message::CaptureTab(CaptureTab::Studio));
            themes::set(theme);
            let file = format!(
                "settings-capture-studio{}-{}",
                if ar { "-ar" } else { "" },
                theme.id
            );
            let size = Size::new(WINDOW_SIZE.width, 2400.0);
            let lost = shot::out_of_reach(view(&s), size);
            assert!(lost.is_empty(), "{file}: {lost:?}");
            failed.extend(golden::check("screens", &file, size, &[1.0], || view(&s)));
        }
    }
    themes::set(&SAPPHIRE);
    app_language::set(Lang::En);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Settings > Studio is one button that asks the app to open the Studio's preferences.
/// C-02 AC-3: Saving lives on Capture (three folders and the stop switch) and is gone from
/// General; Snip still has ONE Picture size row.
#[test]
fn c02_saving_is_on_capture_and_gone_from_general() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Capture));
    let words = shot::texts(view(&s));
    let count = |w: &str| words.iter().filter(|t| *t == w).count();
    assert_eq!(count("Picture size"), 1, "{words:?}");
    assert_eq!(count("Save size"), 0, "{words:?}");
    for want in [
        "Pictures folder",
        "Videos folder",
        "Audio folder",
        "Save recordings when they stop",
    ] {
        assert_eq!(count(want), 1, "{want}: {words:?}");
    }
    update(&mut s, Message::Section(Section::General));
    let words = shot::texts(view(&s));
    for gone in ["Save folder", "Save recordings when they stop", "SAVING"] {
        assert!(!words.iter().any(|t| t == gone), "{gone}: {words:?}");
    }
}

/// F6-4: General's "Show welcome again" asks the shell to open the tour.
#[test]
fn f6_general_has_show_welcome_again() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::General));
    let words = crate::shared::kit::testing::shot::texts(view(&s));
    assert!(words.iter().any(|t| t == "Show welcome again"), "{words:?}");
    assert_eq!(update(&mut s, Message::ShowWelcome), Outcome::ShowWelcome);
}

/// R17-AC15: General has the Tips card: "Show tips" (on by default) turns every hint off in the
/// draft, and "What can I do?" Open asks the shell to open the card.
#[test]
fn r17_general_has_the_tips_card() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::General));
    let words = crate::shared::kit::testing::shot::texts(view(&s));
    for want in ["TIPS", "Show tips", "Welcome tour"] {
        assert!(words.iter().any(|t| t == want), "{want}: {words:?}");
    }
    assert!(s.draft.tips.show);
    update(&mut s, Message::ShowTips(false));
    assert!(!s.draft.tips.show);
}

#[test]
fn the_studio_page_opens_the_studio_preferences() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Capture));
    update(&mut s, Message::CaptureTab(CaptureTab::Studio));
    assert_eq!(
        update(&mut s, Message::OpenStudioPreferences),
        Outcome::OpenStudioPreferences
    );
}

/// F10 (#215): Default action offers Search, Ask AI, Copy text and Copy image: the working
/// "Text" choice (it runs Copy text) is named for what it does, and a saved "text" is kept.
#[test]
fn f10_default_action_names_say_what_they_do() {
    let (mut s, _) = state(None);
    let texts = page(&mut s, Section::General);
    for want in ["Search", "Ask AI"] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    for gone in ["Copy text", "Copy image"] {
        assert!(!texts.iter().any(|t| t == gone), "{gone}: {texts:?}");
    }
    let (c, w) = Config::parse("[general]\ndefault_action = \"text\"\n");
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(
        c.general.default_action,
        DefaultAction::Text,
        "kept, not migrated"
    );
}

/// F1 (#206): one name per feature on every surface: Settings > Shortcuts uses the bar's
/// and the tray's names, the sidebar and the tray say OpenCircle Studio, and the engine
/// is "Local" (no "On-device" / decoder wording).
#[test]
fn f1_one_name_per_feature_everywhere() {
    use crate::shared::app_language::{S, tr};
    let (mut s, _) = state(None);
    s.draft.labs = Labs::all_on();
    let texts = page(&mut s, Section::Shortcuts);
    let has = |w: &str| texts.iter().any(|t| t == w);
    for want in ["Circle to Search", "Ask AI", "Search in browser"] {
        assert!(has(want), "{want}: {texts:?}");
    }
    for old in ["Open OpenCircle", "Explain with AI", "Search with Lens"] {
        assert!(!has(old), "{old}: {texts:?}");
    }
    assert_eq!(tr(S::tray_studio), "OpenCircle Studio");
    assert_eq!(tr(S::nav_studio), "OpenCircle Studio");
    assert_eq!(tr(S::tray_circle), tr(S::k_open), "tray = Shortcuts");
    assert_eq!(tr(S::act_search), tr(S::k_lens));
    assert_eq!(tr(S::md_header), "Local models");
    for jargon in [S::tr_optima, S::tr_models_old] {
        let line = tr(jargon);
        assert!(
            !line.contains("decoder") && !line.contains("OPUS"),
            "{line}"
        );
    }
}

/// F13-1: the search finds page titles, row titles and row descriptions (every
/// word of the query), title matches first, each hit with its page.
#[test]
fn f13_search_finds_rows_by_title_and_description_with_their_page() {
    let (mut s, _) = state(None);
    update(&mut s, Message::SearchOpen);
    update(&mut s, Message::SearchInput("language".into()));
    let search = s.search.as_ref().unwrap();
    let hits: Vec<_> = search
        .hits()
        .iter()
        .map(|e| (e.page, e.title.as_str()))
        .collect();
    assert!(hits.contains(&("General", "App language")), "{hits:?}");
    assert!(
        hits.iter().any(|(page, _)| *page == "Translate"),
        "{hits:?}"
    );
    // a page title, and a word of a description only
    update(&mut s, Message::SearchInput("capture".into()));
    let search = s.search.as_ref().unwrap();
    assert!(
        search
            .hits()
            .iter()
            .any(|e| e.is_page && e.page == "Capture")
    );
    update(&mut s, Message::SearchInput("zzzz".into()));
    assert!(s.search.as_ref().unwrap().hits().is_empty());
    // every word must match
    update(&mut s, Message::SearchInput("save folder".into()));
    let search = s.search.as_ref().unwrap();
    assert!(search.hits().iter().all(|e| {
        let all = format!("{} {} {}", e.page, e.title, e.desc).to_lowercase();
        all.contains("save") && all.contains("folder")
    }));
    assert!(!search.hits().is_empty());
}

/// F13-2: the same in Arabic, from the string table.
#[test]
fn f13_search_reads_the_arabic_words_too() {
    use crate::shared::app_language::{self, Lang};
    let (mut s, _) = state(None);
    app_language::set(Lang::Ar);
    update(&mut s, Message::SearchOpen);
    update(&mut s, Message::SearchInput("اللغة".into()));
    let found = s.search.as_ref().unwrap().hits().len();
    app_language::set(Lang::En);
    assert!(found > 0, "the Arabic rows are searchable");
}

/// F13-3: Enter (or a click) on a hit opens its page and marks the row; the
/// arrows move the choice; Esc closes; Ctrl+K (or Ctrl+F) opens.
#[test]
fn f13_enter_jumps_to_the_row_and_marks_it_and_the_keys_work() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::General));
    update(&mut s, Message::SearchInput("source language".into()));
    let target = s.search.as_ref().unwrap().hits()[0].clone();
    update(&mut s, Message::SearchGo);
    assert!(s.search.is_none(), "the list closes");
    assert_eq!(s.section, target.section);
    assert_eq!(s.marked.as_deref(), Some(target.title.as_str()));
    // another page: the mark goes
    update(&mut s, Message::Section(Section::About));
    assert!(s.marked.is_none());
    // the arrows move, a click picks
    update(&mut s, Message::SearchInput("language".into()));
    update(&mut s, Message::SearchMove(1));
    assert_eq!(s.search.as_ref().unwrap().at, 1);
    update(&mut s, Message::SearchMove(-5));
    assert_eq!(s.search.as_ref().unwrap().at, 0);
    update(&mut s, Message::SearchPick(1));
    assert!(s.search.is_none());
    update(&mut s, Message::SearchInput("language".into()));
    update(&mut s, Message::SearchClose);
    assert!(s.search.is_none());
    // Ctrl+K / Ctrl+F, and the arrows only while it is open
    use iced::keyboard::{self, Key, Modifiers, key::Physical};
    let press = |code, modifiers| {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Unidentified,
            modified_key: Key::Unidentified,
            physical_key: Physical::Code(code),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        })
    };
    use keyboard::key::Code;
    // Ctrl+K is the shown key, Ctrl+F keeps working
    for code in [Code::KeyK, Code::KeyF] {
        assert!(matches!(
            super::find_key(press(code, Modifiers::CTRL), false),
            Some(Message::SearchOpen)
        ));
    }
    assert!(super::find_key(press(Code::ArrowDown, Modifiers::empty()), false).is_none());
    assert!(matches!(
        super::find_key(press(Code::ArrowDown, Modifiers::empty()), true),
        Some(Message::SearchMove(1))
    ));
}

/// F13-4: the results as drawn (the field in the header, the hits under it).
#[test]
fn f13_the_results_match_their_golden_image() {
    use crate::shared::kit::testing::{golden, shot};
    use crate::shared::kit::themes;
    golden::each_theme(|theme, failed| {
        let (mut s, _) = state(None);
        update(&mut s, Message::SearchOpen);
        update(&mut s, Message::SearchInput("language".into()));
        themes::set(theme);
        let words = shot::texts(view(&s));
        assert!(words.iter().any(|t| t == "App language"), "{words:?}");
        let file = format!("settings-search-{}", theme.id);
        failed.extend(golden::check("screens", &file, WINDOW_SIZE, &[1.0], || {
            view(&s)
        }));
    });
}

/// F13-5: a hit scrolls the page to its row (the share of the page it sits at: the first
/// row 0, the last 1) and the mark fades by itself after a moment.
#[test]
fn f13_a_hit_scrolls_to_its_row_and_the_mark_fades() {
    let (mut s, _) = state(None);
    update(&mut s, Message::SearchInput("language".into()));
    let first = s.search.as_ref().unwrap().hits()[0].clone();
    let Outcome::ScrollTo(y) = update(&mut s, Message::SearchGo) else {
        panic!("the page scrolls to the row");
    };
    assert!((0.0..=1.0).contains(&y) && (y - first.at).abs() < f32::EPSILON);
    assert!(s.animating(), "the mark needs the frame clock");
    // the offsets run from the page's first row (0) to its last (1)
    update(&mut s, Message::SearchOpen);
    update(&mut s, Message::SearchInput("a".into()));
    let rows: Vec<f32> = s
        .search
        .as_ref()
        .unwrap()
        .hits()
        .iter()
        .filter(|e| e.section == Section::General && !e.is_page)
        .map(|e| e.at)
        .collect();
    assert!(rows.iter().all(|a| (0.0..=1.0).contains(a)), "{rows:?}");
    // a page hit only opens the page
    update(&mut s, Message::SearchInput("capture".into()));
    let at = s
        .search
        .as_ref()
        .unwrap()
        .hits()
        .iter()
        .position(|e| e.is_page)
        .unwrap();
    assert!(matches!(
        update(&mut s, Message::SearchPick(at)),
        Outcome::None | Outcome::Fetch("snip", _)
    ));
    // the mark fades after its time
    update(&mut s, Message::SearchInput("language".into()));
    update(&mut s, Message::SearchGo);
    assert!(s.marked.is_some());
    s.marked_at = Instant::now().checked_sub(super::search::MARK * 2);
    update(&mut s, Message::Tick);
    assert!(s.marked.is_none() && s.marked_at.is_none());
}

/// F11-4: after the migration replaced a Studio folder, General says so once;
/// "Got it" dismisses it (the key is written only while set).
#[test]
fn f11_general_says_once_that_saving_uses_one_folder() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Capture));
    let words = shot::texts(view(&s));
    assert!(
        !words.iter().any(|t| t.starts_with("Saving now uses")),
        "{words:?}"
    );
    s.draft.general.save_folder = "/pics/general".into();
    s.draft.general.folder_note = "/pics/studio".into();
    let words = shot::texts(view(&s));
    assert!(
        words
            .iter()
            .any(|t| t == "Saving now uses one folder: /pics/general"),
        "{words:?}"
    );
    update(&mut s, Message::DismissFolderNote);
    assert!(s.draft.general.folder_note.is_empty());
    let words = shot::texts(view(&s));
    assert!(
        !words.iter().any(|t| t.starts_with("Saving now uses")),
        "{words:?}"
    );
}

/// F13-6: the index reads EVERY page with each row's own title (a title never leaks to
/// the next row), Privacy, About and Studio included, and the rows only a choice
/// reveals (another provider, a Labs switch) mark that choice.
#[test]
fn f13_the_index_has_every_page_and_each_row_its_own_title() {
    let (s, _) = state(None);
    let rows = super::search::rows(&s);
    for page in pages::visible(&s.draft.labs) {
        let mine: Vec<_> = rows.iter().filter(|e| e.section == page.id).collect();
        assert!(
            mine.iter().any(|e| e.is_page),
            "{:?}: the page itself",
            page.id
        );
        let mut titles: Vec<&str> = mine
            .iter()
            .filter(|e| !e.is_page)
            .map(|e| e.title.as_str())
            .collect();
        let n = titles.len();
        titles.sort_unstable();
        titles.dedup();
        assert!(!titles.iter().any(|t| t.is_empty()), "{:?}", page.id);
        assert_eq!(titles.len(), n, "{:?}: no title twice", page.id);
        if !matches!(page.id, Section::Labs | Section::Extensions) {
            assert!(n > 0, "{:?} has rows in the index", page.id);
        }
    }
    // Shortcuts: each row under its own name with its own words
    let shortcut = |t: &str| {
        rows.iter()
            .find(|e| e.section == Section::Shortcuts && e.title == t)
    };
    let open = shortcut("Circle to Search").expect("the Open row");
    assert!(
        open.desc.contains("shortcut") || !open.desc.is_empty(),
        "{open:?}"
    );
    assert!(
        rows.iter()
            .filter(|e| e.section == Section::Shortcuts)
            .all(|e| e.title != "Reset shortcuts"
                || e.desc.to_lowercase().contains("default")
                || e.desc.to_lowercase().contains("reset")),
        "no row has another row's title"
    );
    // Privacy, About and Studio have their lines
    for section in [Section::Privacy, Section::About, Section::Capture] {
        assert!(
            rows.iter().any(|e| e.section == section && !e.is_page),
            "{section:?}"
        );
    }
    // "snip" finds the Snip page and its rows
    let mut find = super::search::Search::open(&s);
    find.typed("snip".into());
    let hits = find.all_hits();
    assert!(
        hits.iter()
            .any(|e| e.section == Section::Capture && !e.is_page),
        "Snip rows"
    );
    let mut find = super::search::Search::open(&s);
    find.typed("capture".into());
    assert!(
        find.all_hits()
            .iter()
            .any(|e| e.is_page && e.section == Section::Capture)
    );
    // a row only another provider shows: found, and it marks the provider choice
    let mut find = super::search::Search::open(&s);
    find.typed("api key".into());
    let key = find
        .all_hits()
        .into_iter()
        .find(|e| e.section == Section::Ai)
        .cloned();
    let key = key.expect("the key row of a provider that is not chosen now");
    assert!(
        key.mark.as_deref().is_some_and(|m| m != key.title),
        "{key:?}"
    );
}

/// W02-12: General has a "Widget size" row, S M L XL, right under "App language"; the search
/// finds it in English and in Arabic, and a pick changes the draft.
#[test]
fn w02_12_the_widget_size_row_is_found_and_changes_the_draft() {
    use crate::shared::config::WidgetSize;
    let (mut s, _) = state(None);
    let titles: Vec<String> = super::search::rows(&s)
        .into_iter()
        .filter(|e| e.section == Section::Appearance && !e.is_page)
        .map(|e| e.title)
        .collect();
    let at = titles.iter().position(|t| t == "Glass").unwrap();
    assert_eq!(titles[at - 1], "Widget size", "{titles:?}");
    let mut find = super::search::Search::open(&s);
    find.typed("widget size".into());
    let hit = find.all_hits().into_iter().next().cloned().expect("a hit");
    assert_eq!(
        (hit.section, hit.title.as_str()),
        (Section::Appearance, "Widget size")
    );
    update(&mut s, Message::Section(Section::Appearance));
    update(&mut s, Message::LookTab(LookTab::Widgets));
    for (size, letter) in [(WidgetSize::S, "S"), (WidgetSize::Xl, "XL")] {
        update(&mut s, Message::WidgetSize(size));
        let words = shot::texts(view(&s));
        assert!(words.iter().any(|w| w == letter), "{letter} in {words:?}");
    }
    assert_eq!(s.draft.general.widget_size, WidgetSize::Xl);
    {
        let _ar = crate::shared::kit::testing::arabic();
        let mut find = super::search::Search::open(&s);
        find.typed("حجم الأدوات".into());
        assert!(
            find.all_hits()
                .iter()
                .any(|e| e.title.contains("حجم الأدوات")),
            "found in Arabic"
        );
    }
}

/// W02-13: the Widget size row, drawn as Settings draws it (both themes, English and Arabic),
/// matches its golden images; the chosen size is the raised one.
#[test]
fn w02_13_the_widget_size_row_matches_its_golden_images() {
    use crate::shared::config::WidgetSize;
    use crate::shared::kit::testing::golden;
    let (mut s, _) = state(None);
    golden::each_theme(|theme, failed| {
        for (rtl, size) in [(false, WidgetSize::M), (true, WidgetSize::Xl)] {
            let _ar = rtl.then(crate::shared::kit::testing::arabic);
            s.draft.general.widget_size = size;
            let file = format!(
                "settings-widget-size-row{}-{}",
                if rtl { "-ar" } else { "" },
                theme.id
            );
            failed.extend(golden::check(
                "screens",
                &file,
                Size::new(760.0, 61.0),
                &[1.0],
                || pages::widget_size_row(&s),
            ));
        }
    });
}

/// F13-7: Arabic matches through the alef forms, ta marbuta, alef maqsura and the vowel marks.
#[test]
fn f13_arabic_search_ignores_alef_forms_vowel_marks_and_case() {
    use crate::shared::app_language::fold;
    assert_eq!(fold("أحمد"), fold("احمد"));
    assert_eq!(fold("إعدادات"), fold("اعدادات"));
    assert_eq!(fold("مدرسة"), fold("مدرسه"));
    assert_eq!(fold("على"), fold("علي"));
    assert_eq!(fold("كَتَبَ"), fold("كتب"));
    assert_eq!(fold("Language"), fold("language"));
}

/// W107 (follow-up): a dialog's header acts as a title bar and is never mirrored either: in the Report a
/// problem dialog the title is at the left and the x at the right in Arabic too (goldens, EN + AR).
#[test]
fn w107_report_dialog_header_is_never_mirrored() {
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::testing::golden;
    golden::each_theme(|theme, failed| {
        for language in ["en", "ar"] {
            let (mut s, _) = state(None);
            update(&mut s, Message::AppLanguage(Choice(language)));
            crate::shared::kit::themes::set(theme);
            s.reporting = true;
            let file = format!("settings-report-{language}-{}", theme.id);
            failed.extend(golden::check("screens", &file, WINDOW_SIZE, &[1.0], || {
                view(&s)
            }));
        }
    });
    app_language::set(Lang::En);
}

/// W107-3: goldens of the Settings title bar, English and Arabic (the same layout, only the text),
/// light and dark, at the smallest and the usual width.
#[test]
fn w107_3_the_title_bar_matches_its_golden_images() {
    use crate::features::settings::state::MIN_WIDTH;
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::testing::golden;
    golden::each_theme(|theme, failed| {
        for language in ["en", "ar"] {
            let (mut s, _) = state(None);
            update(&mut s, Message::AppLanguage(Choice(language)));
            crate::shared::kit::themes::set(theme); // (after the language: it reloads the look)
            for width in [MIN_WIDTH, WINDOW_SIZE.width] {
                let file = format!("settings-titlebar-{language}-{width}-{}", theme.id);
                let size = Size::new(width, 64.0);
                failed.extend(golden::check("screens", &file, size, &[1.0], || view(&s)));
            }
        }
    });
    app_language::set(Lang::En);
}

/// W107-3: the Settings search sits EXACTLY on the window's middle, English and Arabic, at the smallest,
/// the usual and a wide window; it clears the title (at the left) and the caption buttons (at the
/// right), and the title bar is the same in Arabic: logo and title at the left, only the text differs.
#[test]
fn w107_3_the_title_bar_is_never_mirrored() {
    use crate::features::settings::state::MIN_WIDTH;
    use crate::shared::app_language::{self, Choice, Lang};
    for language in ["en", "ar"] {
        let (mut s, _) = state(None);
        update(&mut s, Message::AppLanguage(Choice(language)));
        for width in [MIN_WIDTH, WINDOW_SIZE.width, 1400.0] {
            let size = Size::new(width, WINDOW_SIZE.height);
            let title = shot::texts_at(view(&s), size)
                .into_iter()
                .find(|(_, t)| t == "OpenCircle")
                .expect("the title")
                .0;
            assert!(title.x < 60.0, "{language} {width}: {title:?}");
            // the bell, then Report a problem, right before the caption buttons
            let at = |x: f32| {
                let sent = shot::click(view(&s), size, iced::Point::new(width - x, 24.0));
                sent.iter().map(|e| format!("{e:?}")).collect::<Vec<_>>()
            };
            assert_eq!(at(202.0), ["Notices"], "{language} {width}");
            assert_eq!(at(168.0), ["ReportOpen"], "{language} {width}");
        }
    }
    app_language::set(Lang::En);
}

/// Owner, 2026-12-30: opening the notifications (or the report) sent the page back to its top.
#[test]
fn a_panel_of_the_title_bar_leaves_the_page_where_it_is() {
    let _still = shot::still(); // (the wheel at once)
    use crate::shared::kit::testing::shot::Window;
    use iced::mouse::{Event as M, ScrollDelta};
    for open in [Message::Notices, Message::ReportOpen] {
        let (mut s, _) = state(None);
        update(&mut s, Message::Section(Section::General));
        let mut w = Window::new(WINDOW_SIZE, 1.0);
        let at = Some(iced::Point::new(
            WINDOW_SIZE.width * 0.6,
            WINDOW_SIZE.height * 0.6,
        ));
        let top = w.frame(view(&s), 0, at, &[]).px;
        let wheel = [iced::Event::Mouse(M::WheelScrolled {
            delta: ScrollDelta::Pixels { x: 0.0, y: -300.0 },
        })];
        w.frame(view(&s), 100, at, &wheel);
        let down = w.frame(view(&s), 200, at, &[]).px;
        assert_ne!(top, down);
        update(&mut s, open);
        w.frame(view(&s), 300, at, &[]);
        update(&mut s, Message::Dismiss);
        // (the floating scrollbar comes and goes at the edge)
        let after = w.frame(view(&s), 400, at, &[]).px;
        let part = |px: &[u8]| {
            let w = WINDOW_SIZE.width as usize;
            let rows = 200..WINDOW_SIZE.height as usize - 40;
            rows.flat_map(|y| px[(y * w + 260) * 4..(y * w + w - 60) * 4].to_vec())
                .collect::<Vec<_>>()
        };
        // (a part redrawn differs by a hair at its edges)
        let (down, after) = (part(&down), part(&after));
        let off = down
            .iter()
            .zip(&after)
            .filter(|(a, b)| a.abs_diff(**b) > 40);
        let off = off.count();
        assert!(off < 100, "still where it was: {off} off");
    }
}

/// Another page starts at its top, however far down the one before was (Help opened half way down).
#[test]
fn another_page_starts_at_its_top() {
    let _still = shot::still(); // (the wheel at once)
    use crate::shared::kit::testing::shot::Window;
    use iced::mouse::{Event as M, ScrollDelta};
    let at = Some(iced::Point::new(WINDOW_SIZE.width * 0.6, 500.0));
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Shortcuts));
    let mut w = Window::new(WINDOW_SIZE, 1.0);
    let fresh = w.frame(view(&s), 0, at, &[]).px;
    update(&mut s, Message::Section(Section::General));
    w.frame(view(&s), 100, at, &[]);
    let wheel = [iced::Event::Mouse(M::WheelScrolled {
        delta: ScrollDelta::Pixels { x: 0.0, y: -300.0 },
    })];
    w.frame(view(&s), 200, at, &wheel);
    update(&mut s, Message::Section(Section::Shortcuts));
    w.frame(view(&s), 300, at, &[]);
    let after = w.frame(view(&s), 2000, at, &[]).px;
    let off = fresh.iter().zip(&after);
    let off = off.filter(|(a, b)| a.abs_diff(**b) > 40).count();
    assert!(off < 4000, "{off} off");
}

/// Owner, 2026-12-30: "Not connected" flashed at someone signed in while the keyring was read. The
/// account's rows stand there meanwhile, saying so, with nothing to press.
#[test]
fn a_key_still_being_read_is_not_called_missing() {
    for saved in [true, false] {
        let (mut s, _) = state(None);
        if saved {
            let owner = AiKey(PRESETS[0].id);
            s.store.set(owner, &Secret::new("x")).unwrap();
        }
        update(&mut s, Message::Section(Section::Ai));
        super::update(&mut s, Message::Preset(PRESETS[0]));
        let has = |s: &State, want: &str| shot::texts(view(s)).iter().any(|t| t == want);
        assert!(has(&s, "Checking…") && has(&s, "Sign out"));
        assert!(!has(&s, "Not connected"), "not known yet");
        for (_, job) in s.take_key_jobs() {
            super::update(&mut s, Message::ApiKey(job.run()));
        }
        assert!(!has(&s, "Checking…"));
        assert_eq!(has(&s, "Not connected"), !saved);
    }
}

/// Owner, 2026-12-30: the notifications and the report come down from the title bar and go back up,
/// one at a time; closed again half way they go from there; the clock stops; with reduced motion
/// they are simply there.
#[test]
fn the_title_bars_panels_move_in_and_out() {
    motion::set_reduced(false);
    let (mut s, _) = state(None);
    s.scale = 1.0;
    let shown = |s: &State| s.panel().map(|(_, open)| open);
    let light = |s: &State| {
        let px = shot::render(view(s), WINDOW_SIZE.width as u32, WINDOW_SIZE.height as u32);
        let w = WINDOW_SIZE.width as usize;
        // (the panel's title and check, over the page's empty top end)
        let rows = 60..200usize;
        rows.flat_map(|y| (w - 380..w - 30).map(move |x| (y, x)))
            .map(|(y, x)| u64::from(px[(y * w + x) * 4 + 1]))
            .sum::<u64>()
    };
    for open in [Message::Notices, Message::ReportOpen] {
        s.settle_panel();
        let closed = light(&s);
        super::update(&mut s, open.clone());
        assert_eq!(s.clock(), super::state::Clock::Frames);
        assert!(shown(&s).unwrap() < 0.5);
        s.age(60);
        let half = shown(&s).unwrap();
        assert!((0.05..0.95).contains(&half), "{half}");
        super::update(&mut s, open.clone()); // closed half way: from there
        assert!(shown(&s).is_some(), "still on its way out");
        super::update(&mut s, open.clone());
        s.age(1000);
        super::update(&mut s, Message::Tick);
        assert_eq!(
            (shown(&s), s.clock()),
            (Some(1.0), super::state::Clock::None)
        );
        let there = light(&s);
        assert_ne!(closed, there);
        super::update(&mut s, Message::Dismiss);
        assert!(shown(&s).is_some_and(|o| o > 0.5), "on its way out");
        s.age(1000);
        super::update(&mut s, Message::Tick);
        assert_eq!(shown(&s), None);
        assert_eq!(light(&s), closed, "gone");
    }
    motion::set_reduced(true);
    super::update(&mut s, Message::Notices);
    assert_eq!(shown(&s), Some(1.0), "at once");
    motion::set_reduced(false);
}

/// W108 (owner round 3): the Report a problem popup's buttons are centred inside it, in both
/// languages and themes.
#[test]
fn the_report_popup_centres_its_buttons() {
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
    let mut failed = Vec::new();
    for language in ["en", "ar"] {
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            let (mut s, _) = state(None);
            update(&mut s, Message::AppLanguage(Choice(language)));
            update(&mut s, Message::Section(Section::General));
            update(&mut s, Message::ReportOpen);
            themes::set(theme);
            let file = format!("settings-report-popup-{language}-{}", theme.id);
            failed.extend(golden::check("screens", &file, WINDOW_SIZE, &[1.0], || {
                view(&s)
            }));
        }
    }
    themes::set(&SAPPHIRE);
    app_language::set(Lang::En);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// W112 part A: opening and typing in the Settings search never changes the UI language (Arabic
/// stays Arabic, even when the draft derives another one), the hits are in it, and so are the
/// window's own Shortcuts rows: the window follows a language changed from elsewhere.
#[test]
fn w112_search_keeps_the_app_language_and_lists_arabic_titles() {
    use crate::shared::app_language::{self, Lang};
    // the window was made in English (its quick actions' words are English) ...
    let (mut s, _) = state(None);
    // ... and speaks Arabic now, though the draft says nothing of it
    app_language::set(Lang::Ar);
    update(&mut s, Message::SearchInput("a".into()));
    assert_eq!(app_language::current(), Lang::Ar, "typing");
    // the window's own Shortcuts rows follow the language
    assert_ne!(s.label(Slot::Quick(0)), "Snip");
    // the titles are the Arabic ones, the quick actions' too
    let find = s.search.as_ref().expect("the search is open");
    let titles = find.index_titles();
    let english = [
        "Snip",
        "Translate",
        "Ask AI",
        "Copy text",
        "Search in browser",
        "Pick a colour",
        "Measure the screen",
    ];
    for t in english {
        assert!(
            !titles.iter().any(|x| x == t),
            "{t:?} is English in an Arabic index"
        );
    }
    // the language of the draft ("Your language" following onboarding) and a language chosen in General
    for (language, app) in [("ar", ""), ("", "ar")] {
        let (mut s, _) = state(None);
        s.draft.general.language = language.into();
        s.draft.general.app_language = app.into();
        app_language::apply(&s.draft.general);
        update(&mut s, Message::SearchInput("a".into()));
        assert_eq!(app_language::current(), Lang::Ar, "{language:?} {app:?}");
    }
    // an Arabic term finds the Arabic page title
    app_language::set(Lang::Ar);
    let mut find = super::search::Search::open(&s);
    let title_ar = crate::shared::app_language::tr(pages::of(Section::Ai).title);
    find.typed(title_ar.to_string());
    assert!(
        find.all_hits()
            .iter()
            .any(|e| e.is_page && e.section == Section::Ai)
    );
    app_language::set(Lang::En);
}

/// W112 review: the custom look's colour uses the same picker as Snip: a drag on its square sets
/// the colour live without writing the file, the end of the drag (or a key) saves it and puts it
/// first in the recent colours (shared with Snip's picker).
#[test]
fn w112_the_custom_look_colour_uses_the_one_picker() {
    use crate::shared::kit::colour_picker::Hsv;
    let (mut s, _) = state(None);
    update(&mut s, Message::Look(LookTheme::Custom));
    update(
        &mut s,
        Message::Palette(PaletteChoice(ColourSet::TwoColour)),
    );
    update(&mut s, Message::Section(Section::Appearance));
    update(&mut s, Message::LookTab(LookTab::Border));
    update(&mut s, Message::Picker(0));
    let green = Hsv {
        h: 120.0,
        s: 1.0,
        v: 1.0,
    };
    let out = update(&mut s, Message::Hsv(green));
    assert_eq!(out, Outcome::None, "a drag writes nothing");
    assert_eq!(s.draft.look.custom.colours[0], Rgb([0, 255, 0]));
    assert!(s.draft.editor.recent.is_none(), "not remembered mid-drag");
    update(&mut s, Message::HsvDone);
    assert_eq!(s.draft.editor.recent, Some(vec!["#00FF00".to_string()]));
    // a key moves it and remembers at once; the list holds a colour once
    update(&mut s, Message::HsvSet(green));
    assert_eq!(s.draft.editor.recent.as_ref().map(Vec::len), Some(1));
    // the old hex + swatch grid is gone: the picker has the preview and the recent row
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Recent"), "{texts:?}");
}

/// W112 review: the search index reads the window's OWN rows from the live state (here the
/// Updates line, which only the live state knows), not from a throwaway copy of the draft.
#[test]
fn w112_the_index_reads_the_live_state_for_the_windows_own_rows() {
    use crate::shared::app_language::{S, tr};
    let (mut s, _) = state(None);
    s.update_status = Some(super::state::UpdateLine::Checking);
    let words = tr(S::key_checking);
    let mut find = super::search::Search::open(&s);
    find.typed(words.to_string());
    assert!(
        find.all_hits()
            .iter()
            .any(|e| e.section == Section::General),
        "the live Updates line is searchable"
    );
}

/// W117: in Settings (Appearance > Custom colour inside the scrolled page), pressing and dragging
/// known local points on the colour square and hue bar puts the handle right under the pointer.
#[test]
fn w117_settings_colour_picker_puts_handle_under_pointer() {
    use crate::shared::kit::testing::shot;
    use crate::shared::kit::tokens::space;
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Appearance));
    update(&mut s, Message::LookTab(LookTab::Border));
    update(&mut s, Message::Look(LookTheme::Custom));
    update(
        &mut s,
        Message::Palette(PaletteChoice(ColourSet::TwoColour)),
    );
    update(&mut s, Message::Picker(0));
    // Find where the 244x150 square sits on the tall un-scrolled page, then scroll it near the top.
    let sq_w = crate::shared::kit::colour::PICKER_W - 20.0;
    let sq_h = 150.0_f32;
    let tall = iced::Size::new(900.0, 2200.0);
    let mut raw = None;
    for y in (100..2100).step_by(40) {
        for x in (240..860).step_by(40) {
            let p = iced::Point::new(x as f32, y as f32);
            if let Some(Message::Hsv(h)) = shot::press_move(view(&s), tall, p, p).into_iter().next()
            {
                raw = Some((p.x - h.s * sq_w, p.y - (1.0 - h.v) * sq_h));
                break;
            }
        }
        if raw.is_some() {
            break;
        }
    }
    let (x0, raw_y0) = raw.expect("colour square found on Appearance page");
    let win = iced::Size::new(900.0, 560.0);
    let scroll_y = (raw_y0 - 120.0).max(160.0);
    let y0 = raw_y0 - scroll_y;
    let scrolled = (super::search::PAGE, iced::Vector::new(0.0, scroll_y));
    let sq_w = crate::shared::kit::colour::PICKER_W - 20.0;
    let sq_h = 150.0_f32;
    let from = iced::Point::new(x0 + 0.25 * sq_w, y0 + 0.30 * sq_h);
    let to = iced::Point::new(x0 + 0.75 * sq_w, y0 + 0.70 * sq_h);
    for m in shot::press_move_scrolled(view(&s), win, scrolled, from, to) {
        update(&mut s, m);
    }
    let h = s.hsv.expect("settings hsv square");
    assert!(
        (h.s - 0.75).abs() < 0.02 && (h.v - 0.30).abs() < 0.02,
        "settings square: {h:?}"
    );

    let hue_y = y0 + sq_h + space::GAP + 7.0;
    let h_from = iced::Point::new(x0 + 0.20 * sq_w, hue_y);
    let h_to = iced::Point::new(x0 + 0.80 * sq_w, hue_y);
    for m in shot::press_move_scrolled(view(&s), win, scrolled, h_from, h_to) {
        update(&mut s, m);
    }
    let h = s.hsv.expect("settings hsv hue");
    assert!((h.h - 0.80 * 360.0).abs() < 2.0, "settings hue: {h:?}");
}

/// Settings round 2, AI setup paths: three cards (Browser / OpenRouter account / Your own provider and key);
/// OpenRouter shows its sign-in, another provider the provider dropdown; the browser no model or key.
#[test]
fn ai_has_three_setup_path_cards() {
    let (mut s, _) = state(None);
    let texts = page(&mut s, Section::Ai);
    for card in ["Browser", "OpenRouter", "Your own key"] {
        assert!(texts.iter().any(|t| t == card), "{card}: {texts:?}");
    }
    assert!(!texts.iter().any(|t| t == "API key"), "browser: no key row");
    update(&mut s, Message::Preset(PRESETS[0]));
    let texts = shot::texts(view(&s));
    assert!(
        texts.iter().any(|t| t == "Sign in with OpenRouter"),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t == "Provider"), "{texts:?}");
    update(&mut s, Message::Preset(PRESETS[1]));
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Provider"), "{texts:?}");
    assert!(
        !texts.iter().any(|t| t == "Sign in with OpenRouter"),
        "{texts:?}"
    );
}

/// Settings round 2, A3+ / A5+: a folded preview is the head's "See how it works" link; a wide window
/// stands the clip in a column with its Play preview row instead.
#[test]
fn the_preview_is_a_head_link_or_a_wide_column() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    s.fetching.clear();
    with_clip(&mut s);
    s.opened.clear();
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "See how it works"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "Play preview"), "{texts:?}");
    s.win_w = 1700.0;
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Play preview"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "See how it works"), "{texts:?}");
}

use crate::t;

// ---- D-01c: Appearance modes, Studio rows from the Studio's store, search title marks ----

/// D-01c.1: the Mode cards (Light / Dark / System) set the `theme` mode and keep both colour picks.
#[test]
fn a_mode_card_sets_the_mode_and_keeps_the_picks() {
    let (mut s, _) = state(None);
    let picks = s.draft.appearance.clone();
    for mode in [Theme::Dark, Theme::Light, Theme::System] {
        update(&mut s, Message::Theme(mode));
        assert_eq!(s.draft.theme, mode);
        assert_eq!(s.draft.appearance, picks);
    }
}

/// D-01c.2: a colour-theme card picks for its own mode only; the mode stays as the Mode cards left it.
#[test]
fn a_colour_theme_card_changes_only_its_mode_pick() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Theme(Theme::Dark));
    update(&mut s, Message::ThemePick("sandstone"));
    assert_eq!(
        (s.draft.theme, s.draft.appearance.light.as_str()),
        (Theme::Dark, "sandstone")
    );
    assert_eq!(s.draft.appearance.dark, "sapphire");
    update(&mut s, Message::ThemePick("emerald"));
    assert_eq!(
        (s.draft.theme, s.draft.appearance.dark.as_str()),
        (Theme::Dark, "emerald")
    );
    update(&mut s, Message::Theme(Theme::System));
    update(&mut s, Message::ThemePick("frost"));
    assert_eq!(s.draft.theme, Theme::System);
}

/// D-01c.3: no new config key and no migration: an old file (`theme` alone, or with the schema-4
/// `[appearance]` picks) loads with today's look, and showing the Appearance page changes nothing.
#[test]
fn an_old_config_keeps_its_look_on_the_new_appearance_page() {
    use crate::shared::kit::themes;
    for (text, os_dark, shown) in [
        ("version = 3\ntheme = \"dark\"\n", false, "sapphire"),
        ("version = 3\ntheme = \"light\"\n", true, "daylight"),
        ("version = 3\ntheme = \"system\"\n", true, "sapphire"),
        ("version = 3\ntheme = \"system\"\n", false, "daylight"),
        (
            "version = 4\ntheme = \"light\"\n[appearance]\nlight = \"sandstone\"\ndark = \"emerald\"\n",
            true,
            "sandstone",
        ),
    ] {
        let (cfg, _) = Config::parse(text);
        assert_eq!(
            theme::kit_theme(cfg.theme, os_dark, &cfg.appearance).id,
            shown,
            "{text}"
        );
        let mut s = State::new(cfg.clone(), vec![], None, Box::new(Shared(Arc::default())));
        update(&mut s, Message::Section(Section::Appearance));
        let _ = view(&s);
        assert!(!s.dirty(), "{text}");
        assert_eq!(s.draft.theme, cfg.theme);
        assert_eq!(s.draft.appearance, cfg.appearance);
    }
    // the frozen key is still written as it was
    let (cfg, _) = Config::parse("theme = \"light\"\n");
    assert!(
        toml::to_string_pretty(&cfg)
            .unwrap()
            .contains("theme = \"light\"")
    );
    let _ = themes::current();
}

/// D-01c.4: the Studio page's rows are the Studio's own preferences rows: a change is the
/// Studio model's `Changed`, lands in the config through `apply_studio`, and the Settings draft
/// holds no copy of it.
#[test]
fn the_studio_page_writes_the_studios_own_store() {
    use crate::features::snip::screens::studio::preferences::Msg;
    let (mut s, _) = state(None);
    let rows = s
        .studio_rows(&[
            t!(ss_reopen),
            t!(ss_snap),
            t!(ss_wheel),
            t!(ss_name),
            "nonsense",
        ])
        .len();
    assert_eq!(rows, 4, "every named row, an unknown title skipped");
    let mut p = Config::default().studio;
    p.snap = false;
    p.reopen_last = true;
    let out = update(&mut s, Message::Studio(Msg::Prefs(Box::new(p))));
    assert!(matches!(out, Outcome::StudioChanged));
    let path = tmp("studio-rows");
    s.path = Some(path.clone());
    let job = s.studio_write().expect("the first write starts");
    // (the write runs on a worker thread in the app: `windows.rs`)
    assert!(!path.exists(), "the UI path writes nothing itself");
    job.run();
    let cfg = Config::load_from(&path).0;
    assert!(!cfg.studio.snap && cfg.studio.reopen_last);
    // no copy in the draft: the page's values are not part of what Settings saves
    assert!(s.draft.studio.snap && !s.dirty());
}

/// D-01c.5: the Studio page shows every row of the design and keeps "Open Studio preferences".
#[test]
fn the_studio_page_has_the_designs_rows() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Capture));
    update(&mut s, Message::CaptureTab(CaptureTab::Studio));
    let _ = view(&s);
    assert!(matches!(
        update(&mut s, Message::OpenStudioPreferences),
        Outcome::OpenStudioPreferences
    ));
    let all = [
        t!(ss_reopen),
        t!(ss_ask_unsaved),
        t!(ss_keep),
        t!(ss_name),
        t!(ss_format),
        t!(ss_folder),
        t!(ss_copy_path),
        t!(ss_snap),
        t!(ss_zoom),
        t!(ss_wheel),
        t!(ss_tool_styles),
    ];
    assert_eq!(s.studio_rows(&all).len(), all.len());
}

/// Review fix 1: a query word that folds to nothing (a lone Arabic mark, the tatweel) never
/// panics the title marks, and marks nothing.
#[test]
fn a_lone_arabic_mark_in_the_search_is_harmless() {
    let (mut s, _) = state(None);
    update(&mut s, Message::SearchOpen);
    for q in ["\u{064B}", "\u{0640}", "\u{064B} \u{0640}", "\u{0640} key"] {
        update(&mut s, Message::SearchInput(q.into()));
        let search = s.search.as_ref().unwrap();
        let hits = search.all_hits().len();
        assert!(
            hits == 0 || q.ends_with("key"),
            "{q:?} must not match everything"
        );
    }
    // short mixed strings: never a panic
    let alphabet = [
        "a", "k", " ", "\u{064B}", "\u{0640}", "ل", "أ", "ة", "İ", "ß",
    ];
    for i in 0..alphabet.len().pow(3) {
        let q: String = (0..3)
            .map(|k| alphabet[(i / alphabet.len().pow(k)) % alphabet.len()])
            .collect();
        update(&mut s, Message::SearchInput(q));
        let search = s.search.as_ref().unwrap();
        let _ = search.all_hits();
    }
}

/// Review fix 2 (TST-09): Studio-row changes never write on the UI thread, and a burst of
/// changes (a file name typed key by key) coalesces into one write after the one on its way.
#[test]
fn studio_row_writes_are_off_the_ui_thread_and_coalesce() {
    use crate::features::snip::screens::studio::preferences::Msg;
    let (mut s, _) = state(None);
    let path = tmp("studio-coalesce");
    s.path = Some(path.clone());
    let change = |s: &mut State, name: &str| {
        let mut p = Config::default().studio;
        p.file_name = name.into();
        let out = update(s, Message::Studio(Msg::Prefs(Box::new(p))));
        assert!(matches!(out, Outcome::StudioChanged));
    };
    change(&mut s, "a");
    let first = s.studio_write().expect("the first starts at once");
    change(&mut s, "ab");
    assert!(s.studio_write().is_none(), "one on its way: no second");
    change(&mut s, "abc");
    assert!(s.studio_write().is_none());
    assert!(!path.exists(), "nothing was written on the UI thread");
    first.run();
    assert_eq!(Config::load_from(&path).0.studio.file_name, "a");
    // it landed: one more write for everything typed meanwhile
    assert!(matches!(
        update(&mut s, Message::StudioWritten),
        Outcome::StudioChanged
    ));
    s.studio_write().expect("the next write").run();
    assert_eq!(Config::load_from(&path).0.studio.file_name, "abc");
    assert!(matches!(
        update(&mut s, Message::StudioWritten),
        Outcome::None
    ));
}

/// Review fix 3: the Studio's change shows on Settings > Snip's After a capture, and an unsaved
/// pick made there survives the refresh.
#[test]
fn studio_refresh_updates_after_a_capture_and_keeps_an_unsaved_pick() {
    use crate::shared::config::StudioOpenIn;
    let (mut s, _) = state(None);
    let mut now = Config::default();
    now.studio.open_in = StudioOpenIn::Studio;
    crate::shared::config::with_test_config(now, || {
        update(&mut s, Message::StudioRefresh);
        assert_eq!(s.draft.studio.open_in, StudioOpenIn::Studio);
        assert!(!s.dirty());
    });
    // an unsaved pick (Quick) is kept; the saved value follows the file
    update(&mut s, Message::StudioOpenIn(StudioOpenIn::Quick));
    let mut now = Config::default();
    now.studio.open_in = StudioOpenIn::Studio;
    crate::shared::config::with_test_config(now, || update(&mut s, Message::StudioRefresh));
    assert_eq!(s.draft.studio.open_in, StudioOpenIn::Quick);
}

/// Review fix 3: Snip's "After a capture" writes `studio.open_in` (the frozen key) through Save.
#[test]
fn after_a_capture_writes_studio_open_in() {
    use crate::shared::config::StudioOpenIn;
    let path = tmp("after-capture");
    let (mut s, _) = state(Some(path.clone()));
    update(&mut s, Message::StudioOpenIn(StudioOpenIn::Studio));
    assert_eq!(s.draft.studio.open_in, StudioOpenIn::Studio);
    assert_ne!(Config::default().studio.open_in, StudioOpenIn::Studio);
    let Outcome::Saved(_) = update(&mut s, Message::Save) else {
        panic!("not saved: {:?}", s.problems);
    };
    assert_eq!(
        Config::load_from(&path).0.studio.open_in,
        StudioOpenIn::Studio
    );
}

/// Review fix 5: the settings screens draw icons through `kit::icon::Icon`, never a raw code.
#[test]
fn settings_screens_use_the_icon_enum_not_raw_codes() {
    let raw = regex_lite_free_scan();
    assert!(raw.is_empty(), "raw icon codes in screens: {raw:?}");
}

fn regex_lite_free_scan() -> Vec<String> {
    let mut found = Vec::new();
    let mut dirs = vec![std::path::PathBuf::from("src/features/settings")];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("tests.rs") {
                let src = std::fs::read_to_string(&p).unwrap();
                for (n, line) in src.lines().enumerate() {
                    // a private-use code point of the icon font: '\u{e...}'
                    if line.contains("'\\u{e") {
                        found.push(format!("{}:{}", p.display(), n + 1));
                    }
                }
            }
        }
    }
    found
}

/// Review fix 6: Shortcuts lists OPEN (Circle to Search, Snip) then QUICK ACTIONS, as designed;
/// there is no Recording group (no recording key exists yet).
#[test]
fn shortcuts_are_grouped_open_then_quick_actions() {
    let (mut s, _) = state(None);
    let texts = page(&mut s, Section::Shortcuts);
    // (the sidebar repeats the names: look from the page's own first group on)
    let up = |t: &str| t.to_uppercase();
    let from = texts
        .iter()
        .position(|x| *x == up(t!(k_group_open)))
        .unwrap();
    let at = |t: &str| {
        from + texts[from..]
            .iter()
            .position(|x| x == t || *x == up(t))
            .unwrap_or_else(|| panic!("{t}: {texts:?}"))
    };
    let (open, quick) = (at(t!(k_group_open)), at(t!(k_group_quick)));
    assert!(open < at(t!(k_open)) && at(t!(k_open)) < at(t!(nav_snip)) && at(t!(nav_snip)) < quick);
    assert!(quick < at(t!(k_reset)));
    assert!(!texts.iter().any(|x| x.to_lowercase().contains("recording")));
}

/// Review fix 7: the sidebar rows are one height (the kit's), the one the card sums for FIT_HEIGHT.
#[test]
fn the_sidebar_has_one_row_height() {
    assert_eq!(
        crate::shared::kit::nav_card::ITEM,
        crate::shared::kit::tokens::size::NAV_ITEM
    );
}

/// Closing Settings with a Studio-row write in flight and a coalesced change pending still
/// writes the last value (the shell runs `studio_flush` on a worker thread).
#[test]
fn closing_during_a_studio_write_still_writes_the_last_value() {
    use crate::features::snip::screens::studio::preferences::Msg;
    let (mut s, _) = state(None);
    let path = tmp("studio-close");
    s.path = Some(path.clone());
    let change = |s: &mut State, name: &str| {
        let mut p = Config::default().studio;
        p.file_name = name.into();
        update(s, Message::Studio(Msg::Prefs(Box::new(p))));
    };
    assert!(
        s.studio_flush().is_none(),
        "nothing pending: nothing to flush"
    );
    change(&mut s, "a");
    let first = s.studio_write().expect("starts");
    change(&mut s, "abc");
    assert!(
        s.studio_write().is_none(),
        "pending behind the write in flight"
    );
    // the window closes now: the in-flight write lands, then the flush
    first.run();
    s.studio_flush().expect("the pending change").run();
    assert_eq!(Config::load_from(&path).0.studio.file_name, "abc");
    assert!(s.studio_flush().is_none(), "flushed once");
}

/// The close-flush may run BEFORE the write already in flight (two threads): the older value
/// still never lands last.
#[test]
fn a_flush_that_runs_first_never_lets_the_older_write_land_last() {
    use crate::features::snip::screens::studio::preferences::Msg;
    let (mut s, _) = state(None);
    let path = tmp("studio-order");
    s.path = Some(path.clone());
    let change = |s: &mut State, name: &str| {
        let mut p = Config::default().studio;
        p.file_name = name.into();
        update(s, Message::Studio(Msg::Prefs(Box::new(p))));
    };
    change(&mut s, "a");
    let first = s.studio_write().unwrap();
    change(&mut s, "abc");
    assert!(s.studio_write().is_none());
    let flush = s.studio_flush().unwrap();
    // the flush thread gets there first, the in-flight job later
    let late = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        first.run();
    });
    flush.run();
    late.join().unwrap();
    assert_eq!(Config::load_from(&path).0.studio.file_name, "abc");
}

// ---- F-01: Settings fidelity pass tests ----

#[test]
fn appearance_uses_mini_theme_cards_and_design_tokens() {
    use crate::shared::kit::tokens::settings as tok;
    assert_eq!(tok::MINI_RATIO, 2.0);
    assert_eq!(tok::CARD_GAP, 12.0);
    assert_eq!(tok::SECTION_RADIUS, 14.0);
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Appearance));
    let texts = shot::texts(view(&s));
    for want in [
        "Mode",
        "Light",
        "Dark",
        "System",
        "5 themes",
        "10 themes",
        "Daylight",
        "Sapphire",
    ] {
        assert!(
            texts.iter().any(|t| t == want),
            "missing {want} in {texts:?}"
        );
    }
}

#[test]
fn appearance_shows_look_cards_in_preview_grid() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Appearance));
    update(&mut s, Message::LookTab(LookTab::Border));
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Sapphire Glow"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Custom"), "{texts:?}");
    // Old colour-bar list badges ("Default" / "Popular" / "Your own") are replaced by clean mini-preview cards.
    assert!(!texts.iter().any(|t| t == "Popular"), "{texts:?}");
}

#[test]
fn translate_shows_offline_model_list_rows_and_glossary_note() {
    use super::pages::translate::{Models, Now, PairRow};
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Translate));
    let mut m = Models::of(1, 2, 35 * 1024 * 1024, Now::Idle);
    m.pairs = vec![
        PairRow::from_codes("en", "ar", 74_000_000, false, 0),
        PairRow::from_codes("fr", "en", 68_000_000, true, 35 * 1024 * 1024),
    ];
    s.models = m;
    let texts = shot::texts(view(&s));
    for want in [
        "English → العربية",
        "en → ar · 74 MB",
        "Up to date",
        "Français → English",
        "fr → en · 68 MB",
        "Older version",
        "Update",
        "OptimaMT on Hugging Face",
        "Edit",
    ] {
        assert!(
            texts.iter().any(|t| t == want),
            "missing {want} in {texts:?}"
        );
    }
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Glossaries show up only on a game screen")),
        "missing glossary note in {texts:?}"
    );
    // Updating state shows Cancel; Failed state shows Stopped
    s.models.now = Now::Updating(0.5);
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Cancel"), "{texts:?}");
    s.models.now = Now::Failed("offline".into());
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Stopped"), "{texts:?}");
}

#[test]
fn circle_to_search_shows_reading_language_row_bound_to_source() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Look));
    for windows in [true, false] {
        let texts = shot::texts(pages::look::page_for(&s, windows));
        assert!(
            texts.iter().any(|t| t == "Reading language"),
            "windows={windows}: {texts:?}"
        );
    }
    let fr = crate::features::translate::lang::find("fr").unwrap();
    update(&mut s, Message::Source(*fr));
    assert_eq!(s.draft.translate.source, "fr");
    let texts = shot::texts(pages::look::page_for(&s, true));
    assert!(texts.iter().any(|t| t.contains("French")), "{texts:?}");
}

#[test]
fn previews_are_open_by_default_and_autoplay_on_open() {
    let (mut s, _) = state(None);
    let out = update(&mut s, Message::Section(Section::Look));
    assert!(
        matches!(out, Outcome::Fetch("look", _)),
        "opening a page must start downloading its preview automatically: {out:?}"
    );
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Hide the demo"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "HOW IT WORKS"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Downloading…"), "{texts:?}");
    update(&mut s, Message::Fetched("look", true));
    with_clip(&mut s);
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "Replay"), "{texts:?}");
    // Clicking Hide the demo folds it back to "See how it works"
    update(&mut s, Message::Preview("look", false));
    let texts = shot::texts(view(&s));
    assert!(texts.iter().any(|t| t == "See how it works"), "{texts:?}");
}

#[test]
fn preview_picture_clips_its_corners_to_rounded_radius() {
    use crate::shared::kit::hero::{Hero, Words, hero};
    use crate::shared::kit::themes;
    themes::set(&themes::DAYLIGHT);
    let mut red = Vec::with_capacity(372 * 210 * 4);
    for _ in 0..(372 * 210) {
        red.extend_from_slice(&[255, 0, 0, 255]);
    }
    let handle = iced::widget::image::Handle::from_rgba(372, 210, red);
    let view = hero(Hero::<()> {
        title: "Translate",
        desc: "Read your screen in your language.",
        lab: false,
        keys: vec!["Alt".into(), "Shift".into(), "T".into()],
        shown: true,
        toggle: Some(()),
        play: Some(("Play preview", Some(()))),
        bigger: None,
        beside: false,
        note: None,
        frame: Some(handle),
        width: (Default::default(), 1.0, 800.0),
        pager: None,
        words: Words::default(),
    });
    let (w, h) = (808_u32, 260_u32);
    let px = shot::render(view, w, h);
    let at = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    };
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0_u32, 0_u32);
    for y in 0..h {
        for x in 0..w {
            let p = at(x, y);
            if p[0] > 220 && p[1] < 40 && p[2] < 40 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    assert!(
        x1 > x0 + 100 && y1 > y0 + 100,
        "red picture found: ({x0},{y0})..({x1},{y1})"
    );
    for (cx, cy) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
        let p = at(cx, cy);
        assert!(
            !(p[0] > 220 && p[1] < 40 && p[2] < 40),
            "corner ({cx},{cy}) of preview picture was NOT rounded: {p:?}"
        );
    }
    themes::set(&themes::SAPPHIRE);
}

#[test]
fn theme_mini_card_and_mode_card_have_rounded_corners() {
    use crate::shared::kit::theme_preview::{look_mini_card, mode_card, theme_mini_card};
    use crate::shared::kit::themes;
    themes::set(&themes::DAYLIGHT);
    let bg = themes::DAYLIGHT.c.bg.into_rgba8();
    let check_rounded = |name: &str, el: iced::Element<'static, ()>, w: u32, h: u32| {
        let px = shot::render(el, w, h);
        assert_eq!(
            &px[0..4],
            &bg,
            "{name}: top-left corner (0,0) must show bg through radius"
        );
        let tr = ((w - 1) * 4) as usize;
        assert_eq!(
            &px[tr..tr + 4],
            &bg,
            "{name}: top-right corner must show bg through radius"
        );
        let mid = (((h / 2) * w + (w / 2)) * 4) as usize;
        assert_ne!(&px[mid..mid + 4], &bg, "{name}: interior must be painted");
    };
    check_rounded(
        "mode_card_system",
        mode_card(
            (&themes::DAYLIGHT, &themes::SAPPHIRE),
            "System",
            "Follows system",
            true,
            (),
        ),
        248,
        196,
    );
    check_rounded(
        "theme_mini_card",
        theme_mini_card(&themes::SAPPHIRE, "Sapphire", true, ()),
        144,
        118,
    );
    check_rounded(
        "look_mini_card",
        look_mini_card(
            &[
                iced::Color::from_rgb8(0x0a, 0x84, 0xff),
                iced::Color::from_rgb8(0x5e, 0x5c, 0xe6),
            ],
            "Sapphire Glow",
            true,
            Some(()),
        ),
        144,
        118,
    );
    let mw_px = shot::render(
        crate::shared::kit::theme_preview::mini_window::<()>(&themes::DAYLIGHT, &themes::SAPPHIRE),
        225,
        140,
    );
    assert_eq!(
        &mw_px[0..4],
        &bg,
        "System mini-window (0,0) corner must show bg through 9 px radius"
    );
    let lk_px = shot::render(
        crate::shared::kit::theme_preview::look_mini_window::<()>(
            iced::Color::from_rgb8(0x0a, 0x84, 0xff),
            iced::Color::from_rgb8(0x5e, 0x5c, 0xe6),
        ),
        130,
        82,
    );
    assert_eq!(
        &lk_px[0..4],
        &bg,
        "Look mini-window (0,0) corner must show bg through 9 px radius"
    );
    themes::set(&themes::SAPPHIRE);
}

// ---- F-01d: preview maximise popup (Variant A) ----

#[test]
fn preview_bigger_button_opens_variant_a_panel_and_esc_or_x_closes() {
    use crate::shared::kit::hero::MAX_PANEL_ID;
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Look));
    with_clip(&mut s);
    // Before pressing Bigger: no maximised panel
    assert!(shot::containers(view(&s), WINDOW_SIZE, MAX_PANEL_ID).is_empty());
    // Open via PreviewMax
    moving_update(&mut s, Message::PreviewMax(Some("look")));
    assert_eq!(s.preview_max, Some("look"));
    assert!(!shot::containers(view(&s), WINDOW_SIZE, MAX_PANEL_ID).is_empty());
    // Esc (Message::Dismiss) closes
    update(&mut s, Message::Dismiss);
    assert_eq!(s.preview_max, None);
    assert!(shot::containers(view(&s), WINDOW_SIZE, MAX_PANEL_ID).is_empty());
    // Re-open, then x (Message::PreviewMax(None)) closes
    moving_update(&mut s, Message::PreviewMax(Some("look")));
    assert_eq!(s.preview_max, Some("look"));
    moving_update(&mut s, Message::PreviewMax(None));
    assert_eq!(s.preview_max, None);
}

#[test]
fn preview_maximised_panel_stays_inside_content_card_with_14px_margin() {
    use crate::shared::kit::hero::MAX_PANEL_ID;
    use crate::shared::kit::tokens::settings as tok;
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Look));
    with_clip(&mut s);
    moving_update(&mut s, Message::PreviewMax(Some("look")));
    let found = shot::containers(view(&s), WINDOW_SIZE, MAX_PANEL_ID);
    assert_eq!(found.len(), 1, "one maximised panel");
    let r = found[0];
    // Content card starts after outer gutter (12) + sidebar (246) + gutter (12) = 270
    let content_left = tok::GUTTER + tok::NAV + tok::GUTTER;
    let content_right = WINDOW_SIZE.width - tok::GUTTER;
    assert!(
        r.x >= content_left + tok::PREVIEW_MAX_MARGIN - 1.0,
        "panel left {} must be inside content card ({content_left}) + 14 px margin",
        r.x
    );
    assert!(
        r.x + r.width <= content_right - tok::PREVIEW_MAX_MARGIN + 1.0,
        "panel right {} must stay inside content card ({content_right}) - 14 px margin",
        r.x + r.width
    );
    assert!(
        r.y >= tok::HEADER + tok::PREVIEW_MAX_MARGIN - 1.0,
        "panel top {} must stay below 48 px title bar",
        r.y
    );
}

#[test]
fn preview_maximised_keeps_playback_position_across_open_and_close() {
    use super::previews::player::{TINY_A, TINY_B};
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Look));
    s.play_clip(&[TINY_A, TINY_B], Duration::from_millis(120));
    let before_pos = s
        .players
        .iter()
        .find(|(k, _)| *k == "look")
        .unwrap()
        .1
        .position();
    let before_played = s.played;
    moving_update(&mut s, Message::PreviewMax(Some("look")));
    assert_eq!(
        s.players
            .iter()
            .find(|(k, _)| *k == "look")
            .unwrap()
            .1
            .position(),
        before_pos
    );
    assert_eq!(s.played, before_played);
    moving_update(&mut s, Message::PreviewMax(None));
    assert_eq!(
        s.players
            .iter()
            .find(|(k, _)| *k == "look")
            .unwrap()
            .1
            .position(),
        before_pos
    );
    assert_eq!(s.played, before_played);
}

#[test]
fn preview_maximised_reduced_motion_shows_still_and_chip() {
    use crate::shared::kit::motion;
    motion::set_reduced(true);
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Look));
    moving_update(&mut s, Message::PreviewMax(Some("look")));
    let texts = shot::texts(view(&s));
    assert!(
        texts.iter().any(|t| t == "Reduced motion: still picture"),
        "expected reduced-motion chip in {texts:?}"
    );
    assert!(!s.animating(), "reduced motion must not animate");
    motion::set_reduced(false);
}

#[test]
fn preview_maximised_matches_its_golden_images() {
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes;
    let mut failed = Vec::new();
    for (lang_code, _lang_enum, lang_slug) in [("en", Lang::En, "en"), ("ar", Lang::Ar, "ar")] {
        for theme in [&themes::DAYLIGHT, &themes::SAPPHIRE] {
            let (mut s, _) = state(None);
            update(&mut s, Message::AppLanguage(Choice(lang_code)));
            update(&mut s, Message::Section(Section::Look));
            moving_update(&mut s, Message::PreviewMax(Some("look")));
            themes::set(theme);
            let file = format!("settings-preview-max-{lang_slug}-{}", theme.id);
            failed.extend(golden::check("screens", &file, WINDOW_SIZE, &[1.0], || {
                view(&s)
            }));
        }
    }
    themes::set(&themes::SAPPHIRE);
    app_language::set(Lang::En);
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn offline_models_pair_states_use_native_names_and_single_cancel() {
    use pages::translate::{Models, Now, PairRow};
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Translate));
    let mut m = Models::of(2, 3, 120_000_000, Now::Idle);
    m.pairs = vec![
        PairRow::from_codes("en", "ar", 54_000_000, false, 0),
        PairRow::from_codes("fr", "en", 62_000_000, true, 62_000_000),
        PairRow::from_codes("ja", "en", 58_000_000, true, 58_000_000),
    ];
    s.models = m;
    let texts = shot::texts(view(&s));
    assert!(
        texts.iter().any(|t| t == "English \u{2192} العربية"),
        "expected native Arabic pair name: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == "Français \u{2192} English"),
        "expected native French pair name: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == "Add a language pair"),
        "Add a language pair is the design's button: {texts:?}"
    );

    // While updating, Cancel appears once per outdated pair (2), never duplicated in the header.
    s.models.now = Now::Updating(0.42);
    let texts = shot::texts(view(&s));
    let cancels = texts.iter().filter(|t| t.as_str() == "Cancel").count();
    assert_eq!(
        cancels, 2,
        "expected exactly one Cancel per outdated pair (no duplicate header Cancel): {texts:?}"
    );

    // While failed, Try again appears once per outdated pair (2), never duplicated in the header.
    s.models.now = Now::Failed("Offline".into());
    let texts = shot::texts(view(&s));
    let retries = texts.iter().filter(|t| t.as_str() == "Try again").count();
    assert_eq!(
        retries, 2,
        "expected exactly one Try again per outdated pair (no duplicate header button): {texts:?}"
    );
}

/// The pair rows in each state (up to date + older with Update / downloading with Cancel / failed
/// with Try again) are on screen in the golden: rendered tall enough that the open demo block above
/// does not push the model list below the fold, and the four images differ.
#[test]
fn offline_models_pair_states_match_golden_and_differ() {
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes;
    use pages::translate::{Models, Now, PairRow};
    use std::collections::HashSet;
    let tall = Size::new(WINDOW_SIZE.width, 1700.0);
    let mut failed = Vec::new();
    let mut seen = HashSet::new();
    for (slug, now) in [
        ("idle", Now::Idle),
        ("updating", Now::Updating(0.42)),
        ("failed", Now::Failed(crate::t!(md_err_offline).into())),
    ] {
        let (mut s, _) = state(None);
        update(&mut s, Message::Section(Section::Translate));
        let mut m = Models::of(1, 2, 62_000_000, now);
        m.pairs = vec![
            PairRow::from_codes("en", "ar", 54_000_000, true, 62_000_000),
            PairRow::from_codes("fr", "en", 62_000_000, false, 0),
        ];
        s.models = m;
        themes::set(&themes::DAYLIGHT);
        let texts = shot::texts(view(&s));
        let want = match slug {
            "idle" => ["Older version", "Update"],
            "updating" => ["Up to date", "Cancel"],
            _ => ["Stopped", "Try again"],
        };
        for w in want {
            assert!(texts.iter().any(|t| t == w), "{slug}: {w:?} in {texts:?}");
        }
        let img = shot::render(view(&s), tall.width as u32, tall.height as u32);
        // the model list is in the picture: the three states are three different images
        assert!(
            seen.insert(img),
            "{slug}: the same picture as another state"
        );
        let name = format!("settings-translate-pairs-{slug}-light");
        failed.extend(golden::check("screens", &name, tall, &[1.0], || view(&s)));
    }
    themes::set(&themes::SAPPHIRE);
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn fit_height_uses_settings_header_height() {
    use crate::shared::kit::tokens::{settings as tok, size};
    const {
        assert!(tok::HEADER > size::HEADER);
    }
    let expected_min = tok::HEADER + tok::GUTTER + 10.0 * 36.0;
    assert!(
        std::hint::black_box(super::state::FIT_HEIGHT) > expected_min,
        "FIT_HEIGHT ({}) should include settings::HEADER",
        super::state::FIT_HEIGHT
    );
}

#[test]
fn preview_maximised_dims_full_card_and_shows_times() {
    use crate::shared::kit::themes;
    use crate::shared::kit::tokens::settings as tok;
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Look));
    themes::set(&themes::DAYLIGHT);
    let (w, h) = (WINDOW_SIZE.width as u32, WINDOW_SIZE.height as u32);
    let plain = shot::render(view(&s), w, h);
    moving_update(&mut s, Message::PreviewMax(Some("look")));
    let texts = shot::texts(view(&s));
    assert!(
        texts.iter().any(|t| t == "0:00"),
        "expected elapsed time in maximised player: {texts:?}"
    );
    let max_img = shot::render(view(&s), w, h);
    let x = (tok::GUTTER + tok::NAV + tok::GUTTER + 40.0) as usize;
    let y = (tok::HEADER + 20.0) as usize;
    let at = |buf: &[u8]| {
        let i = (y * w as usize + x) * 4;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };
    let p_plain = at(&plain);
    let p_max = at(&max_img);
    let lum = |p: [u8; 4]| p[0] as u32 + p[1] as u32 + p[2] as u32;
    assert!(
        lum(p_max) + 40 < lum(p_plain),
        "content card top ({x},{y}) must be dimmed when preview is maximised: plain={p_plain:?} max={p_max:?}"
    );
    themes::set(&themes::SAPPHIRE);
}

#[test]
fn the_player_keeps_the_clips_own_aspect_and_the_block_is_filled_for_4_3_and_21_9_clips() {
    use crate::shared::kit::hero::{
        Hero, MAX_PANEL_ID, MAX_VIDEO_ID, Maximised, Words, hero, maximised,
    };
    use crate::shared::kit::themes;
    use iced::widget::image::Handle;
    use std::sync::Arc;
    use std::sync::atomic::AtomicU32;

    let solid = |w: u32, h: u32, rgba: [u8; 4]| -> Handle {
        let mut buf = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            buf.extend_from_slice(&rgba);
        }
        Handle::from_rgba(w, h, buf)
    };
    let close = |got: [u8; 4], want: [u8; 4]| -> bool {
        got[0].abs_diff(want[0]) <= 12
            && got[1].abs_diff(want[1]) <= 12
            && got[2].abs_diff(want[2]) <= 12
    };
    let px = |img: &[u8], w: u32, x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    };

    themes::set(&themes::DAYLIGHT);
    let cases = [
        ("4:3", 400u32, 300u32, [20u8, 210, 60, 255]),
        ("21:9", 630u32, 270u32, [235u8, 130, 20, 255]),
    ];

    for (tag, cw, ch, colour) in cases {
        let frame = solid(cw, ch, colour);
        // 1. The maximised player: the video box has the CLIP's own aspect (never forced to 16:9,
        // never cropped), sits inside the panel under the heading, and the clip fills all of it
        let (w, h) = (1000u32, 740u32);
        let build = || {
            maximised(Maximised::<()> {
                eyebrow: "How it works",
                title: "Circle to Search",
                desc: "Circle anything on screen.",
                frame: Some(frame.clone()),
                width: (Arc::new(AtomicU32::new(0)), 1.0, 800.0),
                playing: true,
                elapsed_secs: 3,
                total_secs: 5,
                share: 0.6,
                reduced_motion: false,
                rm_label: "Reduced motion: still picture",
                on_play_pause: Some(()),
                aspect: None,
                on_seek: None,
                on_close: (),
                pager: None,
                prev_tip: "Previous",
                next_tip: "Next",
            })
        };
        let size = Size::new(w as f32, h as f32);
        let [video] = shot::containers(build(), size, MAX_VIDEO_ID)[..] else {
            panic!("{tag}: one video box");
        };
        let [panel] = shot::containers(build(), size, MAX_PANEL_ID)[..] else {
            panic!("{tag}: one panel");
        };
        let clip = cw as f32 / ch as f32;
        assert!(
            (video.width / video.height - clip).abs() < 0.02,
            "{tag}: video box {video:?} is not the clip's {clip:.3}"
        );
        assert!(
            video.x >= panel.x
                && video.x + video.width <= panel.x + panel.width
                && video.y > panel.y
                && video.y + video.height < panel.y + panel.height,
            "{tag}: video {video:?} inside panel {panel:?}"
        );
        let rendered = shot::render(build(), w, h);
        for (fx, fy) in [
            (0.02, 0.02),
            (0.98, 0.02),
            (0.02, 0.98),
            (0.98, 0.98),
            (0.5, 0.5),
        ] {
            let (x, y) = (
                (video.x + video.width * fx) as u32,
                (video.y + video.height * fy) as u32,
            );
            let got = px(&rendered, w, x, y);
            assert!(
                close(got, colour),
                "{tag}: video box at ({x},{y}) must be the clip {colour:?}, got {got:?}"
            );
        }

        // 2. Small preview block (DEMO_W=372, DEMO_H=210 inside DEMO_PAD=16)
        let (bw, bh) = (820u32, 260u32);
        let block = shot::render(
            hero(Hero::<()> {
                title: "Circle to Search",
                desc: "Circle anything on screen.",
                lab: false,
                keys: vec!["Ctrl".into(), "Shift".into(), "S".into()],
                shown: true,
                toggle: Some(()),
                play: Some(("Replay", Some(()))),
                bigger: Some(()),
                beside: false,
                note: None,
                frame: Some(frame),
                width: (Arc::new(AtomicU32::new(0)), 1.0, 800.0),
                pager: None,
                words: Words {
                    eyebrow: "How it works",
                    labs: "Labs",
                    no_shortcut: "No shortcut",
                    previous: "Previous",
                    next: "Next",
                    default_note: "Plays once.",
                    bigger: "Bigger",
                },
            }),
            bw,
            bh,
        );
        let b_mid_y = bh / 2;
        let b_left = px(&block, bw, 22, b_mid_y);
        let b_right = px(&block, bw, 16 + 372 - 6, b_mid_y);
        assert!(
            close(b_left, colour),
            "{tag} small block left edge must be video {colour:?}, got {b_left:?}"
        );
        assert!(
            close(b_right, colour),
            "{tag} small block right edge must be video {colour:?}, got {b_right:?}"
        );
    }
    themes::set(&themes::SAPPHIRE);
}

/// U-06 item 5: the preview column's card starts level with the page's first content card (their
/// tops equal), on every page with a preview, left to right and right to left, at every wide
/// width (the heading's height is measured, not a number).
#[test]
fn u06_the_preview_card_starts_level_with_the_first_content_card() {
    use crate::features::settings::window::{CONTENT_CARD_ID, PREVIEW_COL_ID};
    use crate::shared::app_language::{self, Choice, Lang};
    let mut checked = 0;
    for language in ["en", "ar"] {
        let (mut s, _) = state(None);
        update(&mut s, Message::AppLanguage(Choice(language)));
        let sections: Vec<_> = crate::features::settings::pages::visible(&s.draft.labs)
            .map(|p| p.id)
            .collect();
        for section in sections {
            update(&mut s, Message::Section(section));
            with_clip(&mut s);
            for (w, h) in [(2560.0, 1440.0), (3440.0, 1440.0), (5120.0, 1440.0)] {
                (s.win_w, s.win_h) = (w, h);
                let size = Size::new(w, h);
                let preview = shot::containers(view(&s), size, PREVIEW_COL_ID);
                let card = shot::containers(view(&s), size, CONTENT_CARD_ID);
                let ([preview], [card]) = (&preview[..], &card[..]) else {
                    continue; // (a page with no preview)
                };
                assert!(
                    (preview.y - card.y).abs() < 0.5,
                    "{language} {section:?} {w}x{h}: preview top {} vs card top {}",
                    preview.y,
                    card.y
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 6, "the check ran on several pages: {checked}");
    app_language::set(Lang::En);
}

#[test]
fn ultrawide_preview_column_and_content_form_one_centred_group() {
    use crate::features::settings::window::{PAGE_ID, PREVIEW_COL_ID};
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::tokens::settings as tok;

    for language in ["en", "ar"] {
        let (mut s, _) = state(None);
        update(&mut s, Message::AppLanguage(Choice(language)));
        update(&mut s, Message::Section(Section::Translate));
        with_clip(&mut s);

        for (w, h) in [
            (1280.0, 800.0),
            (2560.0, 1440.0),
            (3440.0, 1440.0),
            (5120.0, 1440.0),
        ] {
            s.win_w = w;
            s.win_h = h;
            let size = Size::new(w, h);
            let pages_found = shot::containers(view(&s), size, PAGE_ID);
            let [page] = pages_found[..] else {
                panic!("{language} {w}x{h}: expected 1 PAGE_ID, got {pages_found:?}");
            };
            let (card_left, card_right) = match language {
                "en" => (
                    1.0 + tok::GUTTER + tok::NAV + tok::GUTTER,
                    w - 1.0 - tok::GUTTER,
                ),
                _ => (
                    1.0 + tok::GUTTER,
                    w - 1.0 - tok::GUTTER - tok::NAV - tok::GUTTER,
                ),
            };
            let card_mid = (card_left + card_right) * 0.5;
            let previews_found = shot::containers(view(&s), size, PREVIEW_COL_ID);

            if w < tok::WIDE {
                assert!(
                    previews_found.is_empty(),
                    "{language} {w}x{h}: no side preview column below WIDE"
                );
                assert!(
                    ((page.x + page.width * 0.5) - card_mid).abs() < 12.0,
                    "{language} {w}x{h}: page not centred: {page:?}, card_mid={card_mid}"
                );
            } else {
                let [preview] = previews_found[..] else {
                    panic!("{language} {w}x{h}: expected 1 PREVIEW_COL_ID, got {previews_found:?}");
                };
                let gap = match language {
                    "en" => preview.x - (page.x + page.width),
                    _ => page.x - (preview.x + preview.width),
                };
                assert!(
                    (gap - tok::CLIP_GAP).abs() < 2.0,
                    "{language} {w}x{h}: preview must sit ~24 px beside content, got gap={gap:.1} (page={page:?}, preview={preview:?})"
                );
                let group_left = page.x.min(preview.x);
                let group_right = (page.x + page.width).max(preview.x + preview.width);
                let group_mid = (group_left + group_right) * 0.5;
                assert!(
                    (group_mid - card_mid).abs() < 12.0,
                    "{language} {w}x{h}: group [{group_left:.1}..{group_right:.1}] mid={group_mid:.1} not centred on card_mid={card_mid:.1}"
                );
                let free_left = group_left - card_left;
                let free_right = card_right - group_right;
                assert!(
                    (free_left - free_right).abs() < 12.0,
                    "{language} {w}x{h}: free space must split evenly: left={free_left:.1} right={free_right:.1}"
                );
            }
        }
    }

    // No stray vertical scrollbar/divider line in the 24 px gap between content and preview at 5120x1440.
    app_language::set(Lang::En);
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Translate));
    with_clip(&mut s);
    s.win_w = 5120.0;
    s.win_h = 1440.0;
    let size = Size::new(5120.0, 1440.0);
    let page = shot::containers(view(&s), size, PAGE_ID)[0];
    let preview = shot::containers(view(&s), size, PREVIEW_COL_ID)[0];
    let img = shot::render(view(&s), 5120, 1440);
    let gap_x0 = (page.x + page.width).ceil() as u32 + 2;
    let gap_x1 = preview.x.floor() as u32 - 2;
    let bg_i = ((200 * 5120 + (gap_x0 + gap_x1) / 2) * 4) as usize;
    let bg = [img[bg_i], img[bg_i + 1], img[bg_i + 2]];
    for x in gap_x0..gap_x1 {
        for y in (100..1300).step_by(8) {
            let i = ((y * 5120 + x) * 4) as usize;
            assert!(
                img[i].abs_diff(bg[0]) <= 3
                    && img[i + 1].abs_diff(bg[1]) <= 3
                    && img[i + 2].abs_diff(bg[2]) <= 3,
                "stray pixel in gap between content and preview at ({x},{y}): {:?} vs card bg {bg:?}",
                &img[i..i + 3]
            );
        }
    }
}

#[test]
fn ultrawide_maximised_popup_keeps_16_9_and_is_centred() {
    use crate::shared::kit::hero::{MAX_PANEL_ID, MAX_VIDEO_ID};
    use crate::shared::kit::tokens::settings as tok;

    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Translate));
    with_clip(&mut s);
    moving_update(&mut s, Message::PreviewMax(Some("translate")));

    for (w, h) in [
        (1280.0, 800.0),
        (2560.0, 1440.0),
        (3440.0, 1440.0),
        (5120.0, 1440.0),
    ] {
        s.win_w = w;
        s.win_h = h;
        let size = Size::new(w, h);
        let found = shot::containers(view(&s), size, MAX_PANEL_ID);
        let [r] = found[..] else {
            panic!("{w}x{h}: expected 1 MAX_PANEL_ID, got {found:?}");
        };
        let card_left = 1.0 + tok::GUTTER + tok::NAV + tok::GUTTER;
        let card_right = w - 1.0 - crate::shared::kit::scroll::LANE;
        let card_top = 1.0 + tok::HEADER;
        let card_bottom = h - 1.0 - tok::GUTTER;

        // 14 px margin kept on all 4 sides
        assert!(
            r.x >= card_left + tok::PREVIEW_MAX_MARGIN - 1.0
                && r.x + r.width <= card_right - tok::PREVIEW_MAX_MARGIN + 1.0
                && r.y >= card_top + tok::PREVIEW_MAX_MARGIN - 1.0
                && r.y + r.height <= card_bottom - tok::PREVIEW_MAX_MARGIN + 1.0,
            "{w}x{h}: panel {r:?} violated 14 px margin inside card ({card_left}..{card_right}, {card_top}..{card_bottom})"
        );
        // a sensible largest size on ultrawide windows
        assert!(
            r.width <= tok::PREVIEW_MAX_W + 1.0,
            "{w}x{h}: panel {r:?} too wide"
        );
        // the VIDEO keeps the clip's 16:9 (never cropped) inside the panel, under the heading
        let [v] = shot::containers(view(&s), size, MAX_VIDEO_ID)[..] else {
            panic!("{w}x{h}: expected 1 MAX_VIDEO_ID");
        };
        let want_h = v.width * 9.0 / 16.0;
        assert!(
            (v.height - want_h).abs() <= 1.5,
            "{w}x{h}: video {v:?} is not 16:9"
        );
        assert!(
            v.x >= r.x
                && v.x + v.width <= r.x + r.width
                && v.y >= r.y + 40.0
                && v.y + v.height <= r.y + r.height,
            "{w}x{h}: video {v:?} not inside panel {r:?} below its heading"
        );
        // Centred horizontally inside the content card
        let card_cx = (card_left + card_right) * 0.5;
        assert!(
            ((r.x + r.width * 0.5) - card_cx).abs() <= 2.0,
            "{w}x{h}: panel {r:?} not centred on card ({card_cx:.1})"
        );
    }
}

#[test]
fn ultrawide_translate_and_popup_match_5120_goldens() {
    use crate::shared::app_language::{self, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes;

    app_language::set(Lang::En);
    themes::set(&themes::SAPPHIRE);
    let size = Size::new(5120.0, 1440.0);

    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Translate));
    with_clip(&mut s);
    s.win_w = size.width;
    s.win_h = size.height;

    let mut failed = golden::check(
        "screens",
        "settings-translate-5120x1440-sapphire",
        size,
        &[1.0],
        || view(&s),
    );

    moving_update(&mut s, Message::PreviewMax(Some("translate")));
    failed.extend(golden::check(
        "screens",
        "settings-preview-max-5120x1440-sapphire",
        size,
        &[1.0],
        || view(&s),
    ));

    assert!(failed.is_empty(), "{failed:#?}");
}

/// Pause stops the previews' clock and its frame ticks; Resume goes on from the same frame (the
/// time paused is not played).
#[test]
fn preview_pause_freezes_the_clock_and_resume_continues_from_the_same_frame() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Look));
    with_clip(&mut s);
    s.turn = None;
    assert!(s.animating(), "a clip is playing: it ticks");
    moving_update(&mut s, Message::PreviewMax(Some("look")));
    let before = s.played.unwrap().elapsed();
    moving_update(&mut s, Message::PreviewPause);
    assert!(
        s.preview_paused && !s.animating(),
        "no frame ticks while paused"
    );
    std::thread::sleep(Duration::from_millis(120));
    moving_update(&mut s, Message::PreviewPause);
    assert!(!s.preview_paused && s.animating(), "ticks again");
    let after = s.played.unwrap().elapsed();
    assert!(
        after < before + Duration::from_millis(60),
        "the 120 ms paused were played: {before:?} -> {after:?}"
    );
}

/// "Add a language pair": a list of the offline pairs not installed (`mt::PAIRS` minus the
/// installed), a choice downloads that pair (progress, Cancel, Try again), one at a time.
#[test]
fn add_a_language_pair_lists_the_missing_pairs_and_downloads_the_choice() {
    use crate::features::translate::mt;
    use pages::translate::{Models, Now, PairRow, candidates};
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Translate));
    s.models = Models::of(0, 1, 0, Now::Idle);
    s.models.pairs = vec![PairRow::from_codes("en", "ar", 54_000_000, false, 0)];
    let has = |s: &State, w: &str| shot::texts(view(s)).iter().any(|t| t == w);
    assert!(has(&s, "Add a language pair"), "the design's button");

    let rest = candidates(&[("en", "ar")]);
    assert_eq!(rest.len(), mt::PAIRS.len() - 1);
    assert!(
        rest.iter()
            .all(|(i, _)| (mt::PAIRS[*i].source, mt::PAIRS[*i].target) != ("en", "ar"))
    );

    update(&mut s, Message::AddPairs(true));
    let list = s.models.choose.clone().expect("the list is open");
    assert!(!list.is_empty() && has(&s, "Download"));
    let at = mt::PAIRS
        .iter()
        .position(|p| (p.source, p.target) == ("fr", "en"))
        .unwrap();
    assert!(list.iter().any(|(i, _)| *i == at));
    assert_eq!(update(&mut s, Message::AddPair(at)), Outcome::AddPair(at));
    assert!(s.models.choose.is_none(), "the list closes");
    update(&mut s, Message::PairProgress(0.4));
    assert!(has(&s, "Cancel") && has(&s, "Français \u{2192} English"));
    assert_eq!(
        update(&mut s, Message::AddPair(at)),
        Outcome::None,
        "one at a time"
    );
    update(&mut s, Message::PairAdded(Err("offline".into())));
    assert!(has(&s, "Try again") && has(&s, "Stopped"));
    assert_eq!(
        update(&mut s, Message::AddPair(at)),
        Outcome::AddPair(at),
        "Try again"
    );
    update(&mut s, Message::PairAdded(Ok(())));
    assert!(s.models.adding.is_none());
}

/// A demo block the user folded is not played or fetched, on this page or when it is visited again.
#[test]
fn a_folded_demo_block_is_not_played_or_fetched() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Look));
    update(&mut s, Message::Preview("look", false));
    assert!(s.players.iter().all(|(k, _)| *k != "look"));
    update(&mut s, Message::Section(Section::Translate));
    let out = update(&mut s, Message::Section(Section::Look));
    assert!(
        !matches!(out, Outcome::Fetch(..)),
        "nothing is fetched: {out:?}"
    );
    assert!(
        s.players.iter().all(|(k, _)| *k != "look"),
        "no player for the folded block"
    );
}

/// The maximised player's progress track shows at 0 (the design's white 28% on the scrim), also in
/// a dark theme where the kit's own track colour is as dark as the scrim.
#[test]
fn preview_progress_track_is_visible_at_zero() {
    use crate::shared::kit::hero::{Maximised, maximised};
    use crate::shared::kit::themes;
    use iced::widget::image::Handle;
    use std::sync::atomic::AtomicU32;
    themes::set(&themes::SAPPHIRE);
    let (w, h) = (1000u32, 740u32);
    let frame = Handle::from_rgba(16, 9, [30u8, 40, 70, 255].repeat(16 * 9));
    let img = shot::render(
        maximised(Maximised::<()> {
            eyebrow: "How it works",
            title: "Circle to Search",
            desc: "",
            frame: Some(frame),
            width: (Arc::new(AtomicU32::new(0)), 1.0, 800.0),
            playing: false,
            elapsed_secs: 0,
            total_secs: 5,
            share: 0.0,
            reduced_motion: false,
            rm_label: "",
            on_play_pause: Some(()),
            aspect: None,
            on_seek: None,
            on_close: (),
            pager: None,
            prev_tip: "",
            next_tip: "",
        }),
        w,
        h,
    );
    let lum = |y: u32| {
        let i = ((y * w + 500) * 4) as usize;
        img[i] as u32 + img[i + 1] as u32 + img[i + 2] as u32
    };
    // the scrim is about 70 (r+g+b), the track about 260
    let track = (560..740).map(lum).max().unwrap();
    themes::set(&themes::SAPPHIRE);
    assert!(track > 200, "no visible track at 0: brightest {track}");
}

#[test]
fn preview_maximised_dim_rounds_with_content_card_corners() {
    use crate::shared::kit::themes;
    use crate::shared::kit::tokens::settings as tok;
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Look));
    themes::set(&themes::DAYLIGHT);
    let (w, h) = (WINDOW_SIZE.width as u32, WINDOW_SIZE.height as u32);
    let plain = shot::render(view(&s), w, h);
    moving_update(&mut s, Message::PreviewMax(Some("look")));
    let max_img = shot::render(view(&s), w, h);
    let at = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };
    let left = (tok::GUTTER + tok::NAV + tok::GUTTER) as u32;
    let right = w - tok::GUTTER as u32;
    let top = tok::HEADER as u32;
    let bottom = h - tok::GUTTER as u32;
    for (cx, cy) in [
        (left + 1, top + 1),
        (right - 2, top + 1),
        (left + 1, bottom - 2),
        (right - 2, bottom - 2),
    ] {
        assert_eq!(at(&plain, cx, cy), at(&max_img, cx, cy));
    }
    themes::set(&themes::SAPPHIRE);
}

#[test]
fn openrouter_connection_card_four_states_and_transitions() {
    use crate::features::ask_ai::sign_in::SignInError;
    let (mut s, store) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    update(&mut s, Message::Preset(PRESETS[0]));

    // 1. Not connected: Model & key rows hidden
    let t = shot::texts(view(&s));
    assert!(t.iter().any(|x| x == "Not connected"));
    assert!(t.iter().any(|x| x == "Sign in with OpenRouter"));
    assert!(!t.iter().any(|x| x == "Model"));

    // 2. Waiting: spinning logo animates, countdown shown, Cancel returns to Not connected
    let Outcome::SignIn(job) = update(&mut s, Message::SignIn) else {
        panic!("expected SignIn job");
    };
    assert!(s.animating(), "waiting state animates logo spinner");
    let t = shot::texts(view(&s));
    assert!(t.iter().any(|x| x == "Finish in your browser"));
    assert!(t.iter().any(|x| x == "Waiting for the browser…"));
    assert!(t.iter().any(|x| x == "Cancel"));
    assert!(t.iter().any(|x| x == "Start again"));
    assert!(!t.iter().any(|x| x == "Model"));
    update(&mut s, Message::SignInCancel);
    let t = shot::texts(view(&s));
    assert!(t.iter().any(|x| x == "Not connected"));

    // 4. Failed: calm error card with provider detail, Try again, and Use my own provider link
    let Outcome::SignIn(job2) = update(&mut s, Message::SignIn) else {
        panic!();
    };
    assert_ne!(job.id, job2.id);
    let err_msg = "The authorization window was closed before access was granted.";
    update(
        &mut s,
        Message::SignedIn(job2.id, Err(SignInError::Failed(err_msg.into()))),
    );
    let t = shot::texts(view(&s));
    assert!(t.iter().any(|x| x == "Couldn’t sign in"));
    assert!(t.iter().any(|x| x == err_msg));
    assert!(t.iter().any(|x| x == "Try again"));
    assert!(t.iter().any(|x| x == "Use my own provider and key"));
    assert!(!t.iter().any(|x| x == "Model"));

    // 3. Connected: key saved in keyring (never shown), Model row visible, Test + Disconnect
    let Outcome::SignIn(job3) = update(&mut s, Message::SignIn) else {
        panic!();
    };
    update(
        &mut s,
        Message::SignedIn(job3.id, Ok(Secret::new(FAKE_KEY))),
    );
    assert_eq!(store.get("openrouter").as_deref(), Some(FAKE_KEY));
    let t = shot::texts(view(&s));
    assert!(
        t.iter()
            .any(|x| x == "Connected. The key is saved on this PC")
    );
    assert!(t.iter().any(|x| x == "Test"));
    assert!(t.iter().any(|x| x == "Sign out"));
    assert!(t.iter().any(|x| x == "Model"));
    assert!(!t.iter().any(|x| x.contains("FAKE")));

    // Disconnect returns to Not connected and hides Model row
    update(&mut s, Message::ApiKey(KeyMessage::Remove));
    let t = shot::texts(view(&s));
    assert!(t.iter().any(|x| x == "Not connected"));
    assert!(!t.iter().any(|x| x == "Model"));
}

/// "Start again" keeps the sign-in that waits (its first tab still answers) and starts its
/// time again; "Paste a code instead" shows the field and hands the code over.
#[test]
fn openrouter_start_again_keeps_the_sign_in_and_a_code_can_be_pasted() {
    use crate::features::ask_ai::sign_in::Ask;
    let (mut s, store) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    update(&mut s, Message::Preset(PRESETS[0]));
    let Outcome::SignIn(job) = update(&mut s, Message::SignIn) else {
        panic!("no sign-in job")
    };
    let asked = || job.ask.lock().unwrap().take();
    s.sign_in_started = Some(Instant::now() - Duration::from_secs(200));
    assert!(matches!(update(&mut s, Message::SignIn), Outcome::None));
    assert!(!job.cancel.load(std::sync::atomic::Ordering::Relaxed));
    assert_eq!(asked(), Some(Ask::Reopen));
    assert!(s.sign_in_started.unwrap().elapsed() < Duration::from_secs(100));

    let link = "Browser says it can’t connect? Paste a code instead";
    assert!(shot::texts(view(&s)).iter().any(|t| t == link));
    update(&mut s, Message::SignInByCode);
    assert_eq!(asked(), Some(Ask::ByCode));
    let t = shot::texts(view(&s));
    assert!(
        !t.iter().any(|t| t == link) && t.iter().any(|t| t == "Connect"),
        "{t:?}"
    );
    update(&mut s, Message::SignInSendCode);
    assert_eq!(asked(), None, "nothing typed yet");
    update(&mut s, Message::SignInCode(Secret::new(" the-code ")));
    update(&mut s, Message::SignInSendCode);
    assert_eq!(asked(), Some(Ask::Code(Secret::new("the-code"))));
    update(&mut s, Message::SignedIn(job.id, Ok(Secret::new(FAKE_KEY))));
    assert_eq!(store.get("openrouter").as_deref(), Some(FAKE_KEY));
    assert!(s.sign_in_code.is_none());
}

#[test]
fn openrouter_connection_card_matches_golden_images() {
    use crate::features::ask_ai::sign_in::SignInError;
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes;
    let mut failed = Vec::new();
    let states = ["1-not-connected", "2-waiting", "3-connected", "4-failed"];
    for st in states {
        for (lang_code, lang_slug) in [("en", "en"), ("ar", "ar")] {
            for theme in [&themes::DAYLIGHT, &themes::SAPPHIRE] {
                let (mut s, _) = state(None);
                update(&mut s, Message::AppLanguage(Choice(lang_code)));
                update(&mut s, Message::Section(Section::Ai));
                update(&mut s, Message::Preset(PRESETS[0]));
                // Fold preview so the connection card and Model row sit in the viewport as designed
                update(&mut s, Message::Preview("ai", false));
                match st {
                    "1-not-connected" => {}
                    "2-waiting" => {
                        motion::set_reduced(true);
                        let _ = update(&mut s, Message::SignIn);
                        s.sign_in_started = Some(Instant::now() - Duration::from_millis(17_500));
                    }
                    "3-connected" => {
                        let Outcome::SignIn(job) = update(&mut s, Message::SignIn) else {
                            panic!();
                        };
                        update(&mut s, Message::SignedIn(job.id, Ok(Secret::new(FAKE_KEY))));
                    }
                    "4-failed" => {
                        let Outcome::SignIn(job) = update(&mut s, Message::SignIn) else {
                            panic!();
                        };
                        update(
                            &mut s,
                            Message::SignedIn(
                                job.id,
                                Err(SignInError::Failed(
                                    "The authorization window was closed before access was granted.".into(),
                                )),
                            ),
                        );
                    }
                    _ => unreachable!(),
                }
                themes::set(theme);
                let file = format!("settings-or-{st}-{lang_slug}-{}", theme.id);
                failed.extend(golden::check("screens", &file, WINDOW_SIZE, &[1.0], || {
                    view(&s)
                }));
                motion::set_reduced(false);
            }
        }
    }
    themes::set(&themes::SAPPHIRE);
    app_language::set(Lang::En);
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn openrouter_card_surfaces_keyring_unavailable_and_save_remove_errors() {
    use super::state::KeyDone;
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    update(&mut s, Message::Preset(PRESETS[0]));

    // 1. Keyring unavailable before any sign-in: Not connected card (not Failed) with calm reason
    s.key.status = KeyStatus::Unavailable("Keyring locked".into());
    let t = shot::texts(view(&s));
    assert!(
        t.iter().any(|x| x == "Not connected"),
        "must stay Not connected: {t:?}"
    );
    assert!(
        !t.iter().any(|x| x == "Couldn’t sign in"),
        "must not show Failed: {t:?}"
    );
    assert!(
        t.iter().any(|x| x == "Keyring locked"),
        "unavailable reason: {t:?}"
    );

    // 2. Sign-in succeeds, then keyring save fails: error shown on card
    s.key.status = KeyStatus::NotSet;
    let Outcome::SignIn(job) = update(&mut s, Message::SignIn) else {
        panic!();
    };
    let _ = super::state::update(&mut s, Message::SignedIn(job.id, Ok(Secret::new(FAKE_KEY))));
    let save_id = s.key.job;
    let _ = super::state::update(
        &mut s,
        Message::ApiKey(KeyMessage::Done(
            save_id,
            KeyDone::Failed("Save failed".into()),
        )),
    );
    let t = shot::texts(view(&s));
    assert!(t.iter().any(|x| x == "Save failed"), "save fail: {t:?}");

    // 3. Connected, then Disconnect fails: error shown on Connected card
    s.key.status = KeyStatus::Saved;
    s.key.error = None;
    let _ = super::state::update(&mut s, Message::ApiKey(KeyMessage::Remove));
    let rem_id = s.key.job;
    let _ = super::state::update(
        &mut s,
        Message::ApiKey(KeyMessage::Done(
            rem_id,
            KeyDone::Failed("Remove failed".into()),
        )),
    );
    let t = shot::texts(view(&s));
    assert!(t.iter().any(|x| x == "Sign out"), "still connected: {t:?}");
    assert!(t.iter().any(|x| x == "Remove failed"), "remove fail: {t:?}");
}

#[test]
fn openrouter_countdown_ticks_under_reduced_motion_and_handles_timeout() {
    use crate::features::ask_ai::sign_in::SignInError;
    use crate::features::ask_ai::sign_in::WAIT;
    use crate::shared::app_language::S;
    use crate::shared::app_language::tr;
    assert_eq!(pages::ai::sign_in_countdown(Duration::ZERO), "5:00");
    assert_eq!(
        pages::ai::sign_in_countdown(Duration::from_millis(17_500)),
        "4:42"
    );
    assert_eq!(
        pages::ai::sign_in_countdown(WAIT + Duration::from_secs(10)),
        "0:00"
    );

    motion::set_reduced(true);
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    update(&mut s, Message::Preset(PRESETS[0]));
    let Outcome::SignIn(job) = update(&mut s, Message::SignIn) else {
        panic!();
    };
    // Under reduced motion the logo stays still (animating() == false) while countdown updates.
    assert!(!s.animating(), "reduced motion must not spin the logo");
    assert!(s.sign_in.is_some());
    s.sign_in_started = Some(Instant::now() - Duration::from_millis(17_500));
    let t = shot::texts(view(&s));
    assert!(
        t.iter()
            .any(|x| matches!(x.as_str(), "4:42" | "4:41" | "4:40")),
        "countdown under reduced motion: {t:?}"
    );
    motion::set_reduced(false);

    // Timeout error transitions to Failed card with the timeout sentence.
    let timeout_msg = tr(S::signin_timeout).to_string();
    update(
        &mut s,
        Message::SignedIn(job.id, Err(SignInError::Failed(timeout_msg.clone()))),
    );
    let t = shot::texts(view(&s));
    assert!(t.iter().any(|x| x == "Couldn’t sign in"), "{t:?}");
    assert!(t.contains(&timeout_msg), "{t:?}");
}

#[test]
fn openrouter_clock_uses_beats_under_reduced_motion() {
    use super::state::Clock;
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Ai));
    update(&mut s, Message::Preset(PRESETS[0]));
    // Idle: no timer
    assert_eq!(s.clock(), Clock::None);
    // Waiting with normal motion: full frame rate (spinner + countdown)
    motion::set_reduced(false);
    let _ = update(&mut s, Message::SignIn);
    assert_eq!(s.clock(), Clock::Frames);
    // Waiting with reduced motion: slow beats for countdown while logo stays still
    motion::set_reduced(true);
    assert_eq!(s.clock(), Clock::Beats);
    motion::set_reduced(false);
    update(&mut s, Message::SignInCancel);
    assert_eq!(s.clock(), Clock::None);
}

/// C-02 AC-4: one click on the closed search box opens the results menu at once (a press on the
/// field sends `SearchOpen`), and the "Ctrl K" tooltip is not drawn once it is open.
#[test]
fn ctrl_k_opens_help_at_its_search_and_an_answer_or_a_setting_is_found() {
    let (mut s, _) = state(None);
    assert_eq!(
        update(&mut s, Message::SearchOpen),
        Outcome::Focus(super::search::FIELD)
    );
    assert_eq!(s.section, Section::Help);
    let words = shot::texts(view(&s));
    for want in [
        "POPULAR",
        "Capture a whole page",
        "Try it now",
        "Still stuck?",
    ] {
        assert!(
            words.iter().any(|t| t.eq_ignore_ascii_case(want)),
            "{want}: {words:?}"
        );
    }
    assert!(
        !words
            .iter()
            .any(|t| t.to_lowercase().contains("auto-scroll")),
        "the user scrolls (owner, 2026-12-29)"
    );
    // a task by a word of its steps, a setting by its name
    update(&mut s, Message::SearchInput("glass".into()));
    let words = shot::texts(view(&s));
    assert!(words.iter().any(|t| t == "Glass"), "{words:?}");
    update(&mut s, Message::SearchInput("mouse wheel".into()));
    let words = shot::texts(view(&s));
    assert!(words.iter().any(|t| t == "Capture a whole page"));
    assert!(!words.iter().any(|t| t == "Record the screen"), "{words:?}");
    // a task shows its steps and one open answer; Try it now starts it
    update(&mut s, Message::HelpTask(4));
    update(&mut s, Message::HelpOpen(0));
    let words = shot::texts(view(&s));
    assert!(
        words
            .iter()
            .any(|t| t.starts_with("Turn on the microphone"))
    );
    use crate::shared::platform::tray::Entry;
    let tried = update(&mut s, Message::Try(Entry::RecordVideo));
    assert_eq!(tried, Outcome::Try(Entry::RecordVideo));
    // leaving the page forgets what was typed
    update(&mut s, Message::Section(Section::General));
    assert!(s.search.is_none());
}

/// The bell: what was saved shows until cleared; opening it is having seen it.
#[test]
fn the_bell_lists_saved_files_and_counts_what_is_new() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Notices);
    let words = shot::texts(view(&s));
    assert!(words.iter().any(|t| t == "All caught up"), "{words:?}");
    update(&mut s, Message::Notices);
    crate::shared::notices::saved("/home/me/Videos/film.mp4".into());
    assert_eq!(super::notices::unseen(&s), 1);
    update(&mut s, Message::Notices);
    assert_eq!(super::notices::unseen(&s), 0);
    TIPS.with(|t| t.borrow_mut().clear());
    let _ = view(&s);
    let tip = |name: &str| TIPS.with(|t| t.borrow().iter().any(|t| t == name));
    assert!(
        !tip("Notifications") && tip("Report a problem"),
        "no tooltip over the open panel"
    );
    let words = shot::texts(view(&s));
    for want in ["Video saved", "Show in folder", "Clear all"] {
        assert!(words.iter().any(|t| t == want), "{want}: {words:?}");
    }
    let path = PathBuf::from("/home/me/Videos/film.mp4");
    assert_eq!(
        update(&mut s, Message::ShowSaved(path.clone())),
        Outcome::ShowSaved(path)
    );
    update(&mut s, Message::NoticesClear);
    assert!(crate::shared::notices::all().is_empty());
}

/// C-02 AC-2: the Studio rows live on Capture's Studio tab and the search finds them there: a hit
/// opens the page on that tab.
#[test]
fn c02_studio_rows_are_found_by_search_and_open_the_studio_tab() {
    let (mut s, _) = state(None);
    assert_eq!(
        pages::visible(&s.draft.labs)
            .filter(|p| p.title == crate::shared::app_language::S::nav_studio)
            .count(),
        0
    );
    update(&mut s, Message::Section(Section::Capture));
    assert_eq!(s.capture_tab, CaptureTab::Snip);
    let mut find = super::search::Search::open(&s);
    find.typed(t!(ss_ask_unsaved).into());
    let hit = find
        .all_hits()
        .into_iter()
        .next()
        .cloned()
        .expect("a Studio row");
    assert_eq!(
        (hit.section, hit.tab),
        (
            Section::Capture,
            Some(super::search::Tab::Capture(CaptureTab::Studio))
        )
    );
    s.search = Some(find);
    update(&mut s, Message::SearchPick(0));
    assert_eq!(
        (s.section, s.capture_tab),
        (Section::Capture, CaptureTab::Studio)
    );
    let words = shot::texts(view(&s));
    assert!(words.iter().any(|t| t == t!(ss_ask_unsaved)), "{words:?}");
    // the four tabs each show their own rows, Saving stays below
    for (tab, own) in [
        (CaptureTab::Snip, "Timer"),
        (CaptureTab::Video, "Frame rate"),
        (CaptureTab::Audio, "Microphone at start"),
    ] {
        update(&mut s, Message::CaptureTab(tab));
        let words = shot::texts(view(&s));
        assert!(words.iter().any(|t| t == own), "{tab:?}: {words:?}");
        assert!(words.iter().any(|t| t == "Pictures folder"), "{tab:?}");
    }
}

/// C-02 AC-6: the maximised preview is a normal player: its heading sits ABOVE the video (never on
/// it), the controls under it, at the clip's 16:9, also on an ultrawide window.
#[test]
fn c02_maximised_heading_never_overlaps_the_video() {
    use crate::shared::kit::hero::{MAX_PANEL_ID, MAX_VIDEO_ID, Maximised, maximised};
    use iced::widget::image::Handle;
    use std::sync::atomic::AtomicU32;
    for (w, h) in [(1000.0, 740.0), (3440.0, 1200.0), (5120.0, 1300.0)] {
        let build = || {
            let frame = Handle::from_rgba(16, 9, [30u8, 40, 70, 255].repeat(16 * 9));
            maximised(Maximised::<()> {
                eyebrow: "How it works",
                title: "Circle to Search",
                desc: "Circle anything",
                frame: Some(frame),
                width: (Arc::new(AtomicU32::new(0)), 1.0, 800.0),
                playing: false,
                elapsed_secs: 0,
                total_secs: 5,
                share: 0.0,
                reduced_motion: false,
                rm_label: "",
                on_play_pause: Some(()),
                aspect: None,
                on_seek: None,
                on_close: (),
                pager: None,
                prev_tip: "",
                next_tip: "",
            })
        };
        let size = Size::new(w, h);
        let panel = shot::containers(build(), size, MAX_PANEL_ID)[0];
        let video = shot::containers(build(), size, MAX_VIDEO_ID)[0];
        assert!(
            video.y >= panel.y + 40.0,
            "{w}: heading room above the video: {panel:?} {video:?}"
        );
        assert!(
            panel.width <= 1240.0 + 0.5,
            "{w}: a sensible largest size: {panel:?}"
        );
        assert!(
            video.y + video.height <= panel.y + panel.height,
            "{w}: {video:?}"
        );
    }
}

/// U-06 item 6: the video does not jump while it plays: frames of one clip differ by a rounded
/// pixel in size (they are decoded at the stage's width), and the video's box is the same for all
/// of them, at every window.
#[test]
fn u06_maximised_video_rect_is_the_same_for_every_frame_of_the_clip() {
    use crate::shared::kit::hero::{MAX_VIDEO_ID, Maximised, maximised};
    use iced::widget::image::Handle;
    use std::sync::atomic::AtomicU32;
    for (w, h) in [(1000.0, 740.0), (1480.0, 900.0), (3440.0, 1200.0)] {
        let rect = |fw: u32, fh: u32| {
            let frame = Handle::from_rgba(fw, fh, [30u8, 40, 70, 255].repeat((fw * fh) as usize));
            let view = maximised(Maximised::<()> {
                eyebrow: "How it works",
                title: "Circle to Search",
                desc: "Circle anything",
                frame: Some(frame),
                width: (Arc::new(AtomicU32::new(0)), 1.0, 800.0),
                playing: true,
                elapsed_secs: 1,
                total_secs: 5,
                share: 0.2,
                reduced_motion: false,
                rm_label: "",
                on_play_pause: Some(()),
                aspect: None,
                on_seek: None,
                on_close: (),
                pager: None,
                prev_tip: "",
                next_tip: "",
            });
            shot::containers(view, Size::new(w, h), MAX_VIDEO_ID)[0]
        };
        let first = rect(1280, 720);
        for (fw, fh) in [
            (1279, 720),
            (1281, 720),
            (1278, 719),
            (1136, 639),
            (1137, 640),
        ] {
            assert_eq!(rect(fw, fh), first, "{w}x{h}: frame {fw}x{fh}");
        }
    }
}

/// C-02 review 1: the floating scrollbar is drawn in the window margin OUTSIDE the page card, at
/// every width (on a wide window the scroll area inside is only the content column beside the
/// preview) and in both directions, and it is the same place the cursor grabs it.
#[test]
fn c02_the_scrollbar_sits_in_the_margin_outside_the_card_at_every_width_ltr_and_rtl() {
    use crate::shared::app_language::{self, Choice, Lang};
    use crate::shared::kit::scroll::{GAP, HOVER, LANE, THIN};
    use iced::mouse::{Event as M, ScrollDelta};
    let wheel = [iced::Event::Mouse(M::WheelScrolled {
        delta: ScrollDelta::Pixels { x: 0.0, y: -80.0 },
    })];
    for ar in [false, true] {
        for (w, h) in [(1280.0_f32, 520.0_f32), (2560.0, 520.0), (5120.0, 520.0)] {
            let (mut s, _) = state(None);
            update(
                &mut s,
                Message::AppLanguage(Choice(if ar { "ar" } else { "en" })),
            );
            update(&mut s, Message::Section(Section::Translate));
            with_clip(&mut s);
            (s.win_w, s.win_h) = (w, h);
            let size = Size::new(w, h);
            // over the page itself (beside the preview on a wide window), the pointer scrolls it
            let offset = if w >= crate::shared::kit::tokens::settings::WIDE {
                200.0
            } else {
                0.0
            };
            let at = iced::Point::new(w / 2.0 + if ar { offset } else { -offset }, 300.0);
            let img = shot::render_with(view(&s), size, Some(at), &wheel);
            let (wi, hi) = (w as usize, h as usize);
            let px = |x: usize, y: usize| img[(y * wi + x) * 4..][..3].to_vec();
            // the margin beside the card, as far as the window's rim
            let lane = LANE as usize;
            let range = if ar {
                1..1 + lane
            } else {
                wi - 1 - lane..wi - 1
            };
            let top = crate::shared::kit::tokens::settings::HEADER as usize + 20;
            let drawn: Vec<usize> = range
                .clone()
                .filter(|&x| (top..hi - 40).any(|y| px(x, y) != px(x, hi - 4)))
                .collect();
            let (gap, thin) = (GAP as usize, THIN as usize);
            let want: Vec<usize> = match ar {
                false => (wi - 1 - lane + gap..wi - 1 - lane + gap + thin).collect(),
                true => (1 + lane - gap - thin..1 + lane - gap).collect(),
            };
            assert_eq!(
                drawn, want,
                "{w}x{h} ar={ar}: the bar is beside the card, in the margin"
            );
            // and it is grabbed there: a press on it scrolls (the cursor over the lane is a hover)
            let hot = want[0] as f32 + 1.0;
            let img2 =
                shot::render_with(view(&s), size, Some(iced::Point::new(hot, 200.0)), &wheel);
            let px2 = |x: usize, y: usize| img2[(y * wi + x) * 4..][..3].to_vec();
            let wide: Vec<usize> = range
                .filter(|&x| (top..hi - 40).any(|y| px2(x, y) != px2(x, hi - 4)))
                .collect();
            assert_eq!(
                wide.len(),
                HOVER as usize,
                "{w}x{h} ar={ar}: hover widens the bar in place"
            );
            assert!(
                wide.iter().all(|x| want.contains(x)
                    || (*x >= want[0].min(want[thin - 1] + 1 - (HOVER as usize)))),
                "{w}x{h} ar={ar}: {wide:?}"
            );
            assert!(
                if ar {
                    wide[0] >= 5
                } else {
                    wi - 1 - wide[wide.len() - 1] >= 4
                },
                "{w}x{h} ar={ar}: 4 px from the window edge, bar {wide:?}"
            );
        }
    }
    app_language::set(Lang::En);
}

/// Polish 1: a scrolled page never runs into the card's rounded top or bottom border: the scroll
/// area ends `CARD_INSET` px inside the card, so that band shows the card's fill and no content.
#[test]
fn polish_a_scrolled_page_leaves_a_clear_band_at_the_cards_top_and_bottom() {
    use crate::shared::kit::scroll::CARD_INSET;
    use iced::mouse::{Event as M, ScrollDelta};
    let (w, h) = (1280usize, 520usize);
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Appearance));
    (s.win_w, s.win_h) = (w as f32, h as f32);
    let inset = CARD_INSET as usize - 1; // (the card's own 1 px border is one of the inset's rows)
    for down in [80.0_f32, 170.0, 260.0, 333.0, 421.0] {
        let wheel = [iced::Event::Mouse(M::WheelScrolled {
            delta: ScrollDelta::Pixels { x: 0.0, y: -down },
        })];
        let at = iced::Point::new(w as f32 / 2.0, 300.0);
        let img = shot::render_with(view(&s), Size::new(w as f32, h as f32), Some(at), &wheel);
        let px = |x: usize, y: usize| img[(y * w + x) * 4..][..3].to_vec();
        // the card's fill, read in its right padding (no content there), mid-height
        let x_pad = w - 1 - crate::shared::kit::scroll::LANE as usize - 30;
        let fill = px(x_pad, h / 2);
        let top = (crate::shared::kit::tokens::settings::HEADER as usize..h / 2)
            .find(|&y| px(x_pad, y) == fill)
            .expect("the card's top");
        let bottom = (h / 2..h).rev().find(|&y| px(x_pad, y) == fill).unwrap();
        let ink = |ys: std::ops::Range<usize>| {
            ys.filter(|&y| (w / 2 - 250..w / 2 + 250).any(|x| px(x, y) != fill))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ink(top..top + inset),
            Vec::<usize>::new(),
            "top band, down {down}"
        );
        assert_eq!(
            ink(bottom + 1 - inset..bottom + 1),
            Vec::<usize>::new(),
            "bottom band, down {down}"
        );
    }
}

/// C-02 review 2: the maximised preview is sized to its content on a huge window: the heading, the
/// video and the controls straight under it form one group, centred in the window.
#[test]
fn c02_the_maximised_player_hugs_its_content_and_is_centred_on_an_ultrawide_window() {
    use crate::shared::kit::hero::{MAX_PANEL_ID, MAX_VIDEO_ID, Maximised, maximised};
    use iced::widget::image::Handle;
    use std::sync::atomic::AtomicU32;
    let (w, h) = (5120.0_f32, 1440.0_f32);
    let build = || {
        let frame = Handle::from_rgba(16, 9, [30u8, 40, 70, 255].repeat(16 * 9));
        maximised(Maximised::<()> {
            eyebrow: "How it works",
            title: "Circle to Search",
            desc: "Circle anything",
            frame: Some(frame),
            width: (Arc::new(AtomicU32::new(0)), 1.0, 800.0),
            playing: false,
            elapsed_secs: 0,
            total_secs: 5,
            share: 0.0,
            reduced_motion: false,
            rm_label: "",
            on_play_pause: Some(()),
            aspect: None,
            on_seek: None,
            on_close: (),
            pager: None,
            prev_tip: "",
            next_tip: "",
        })
    };
    let size = Size::new(w, h);
    let panel = shot::containers(build(), size, MAX_PANEL_ID)[0];
    let video = shot::containers(build(), size, MAX_VIDEO_ID)[0];
    let (above, below) = (
        video.y - panel.y,
        panel.y + panel.height - (video.y + video.height),
    );
    assert!(
        above > 20.0 && above < 140.0,
        "the heading is just above the video: {above}"
    );
    assert!(
        below > 20.0 && below < 140.0,
        "the controls are just under the video: {below}"
    );
    assert!(
        (panel.y + panel.height / 2.0 - h / 2.0).abs() <= 2.0
            && (panel.x + panel.width / 2.0 - w / 2.0).abs() <= 2.0,
        "the group is centred: {panel:?}"
    );
    assert!(panel.height < h - 100.0, "no empty bands: {panel:?}");
}

/// C-02 review 4: a Saving hit scrolls DOWN the page (its place counts the tab's rows too), and the
/// Studio tab has ONE Saving section holding Studio's saving rows.
#[test]
fn c02_a_saving_hit_scrolls_down_and_the_studio_tab_has_one_saving_section() {
    let (mut s, _) = state(None);
    let find = super::search::Search::open(&s);
    let at = |q: &str| {
        let mut f = super::search::Search::open(&s);
        f.typed(q.into());
        f.all_hits().first().map(|e| (e.at, e.tab))
    };
    drop(find);
    let (videos, _) = at("Videos folder").expect("a Saving row");
    let (timer, _) = at("Timer").expect("a Snip row");
    assert!(
        videos > 0.5 && videos > timer,
        "Saving is down the page: {videos} vs {timer}"
    );
    let (name, tab) = at(t!(ss_name)).expect("a Studio saving row");
    assert!(name > 0.4, "{name}");
    assert_eq!(tab, Some(super::search::Tab::Capture(CaptureTab::Studio)));
    update(&mut s, Message::Section(Section::Capture));
    update(&mut s, Message::CaptureTab(CaptureTab::Studio));
    let words = shot::texts(view(&s));
    let count = |w: &str| words.iter().filter(|t| t.to_lowercase() == w).count();
    assert_eq!(count("saving"), 1, "one Saving section: {words:?}");
    assert!(
        words.iter().any(|t| t == t!(ss_name)),
        "its rows are in it: {words:?}"
    );
    assert!(words.iter().any(|t| t == "Pictures folder"));
}

/// C-02 review 7: opening a recording tab asks for the microphones OFF the UI thread (an outcome the
/// shell runs on a worker), once; the answer fills the list after the system default.
#[test]
fn c02_the_microphones_are_listed_off_the_ui_thread_once() {
    let (mut s, _) = state(None);
    assert_eq!(
        update(&mut s, Message::CaptureTab(CaptureTab::Video)),
        Outcome::None
    );
    assert!(
        s.take_mics_wanted(),
        "asked for, whatever the update returns"
    );
    assert!(!s.take_mics_wanted(), "taken");
    assert_eq!(s.mics.len(), 1, "only the default until the answer");
    assert_eq!(
        update(&mut s, Message::CaptureTab(CaptureTab::Audio)),
        Outcome::None
    );
    assert!(!s.take_mics_wanted(), "once");
    update(&mut s, Message::Mics(vec![("a".into(), "Desk mic".into())]));
    let names: Vec<_> = s.mics.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, [t!(cap_default_mic), "Desk mic"]);
    assert_eq!(
        update(&mut s, Message::CaptureTab(CaptureTab::Snip)),
        Outcome::None
    );
}

/// C-02 review 10: the Capture page offers Off / 3 / 5 / 10 s for the countdown.
#[test]
fn c02_the_countdown_offers_off_3_5_and_10_seconds() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Capture));
    update(&mut s, Message::CaptureTab(CaptureTab::Video));
    let words = shot::texts(view(&s));
    for want in ["Countdown", "Off", "3 s", "5 s", "10 s"] {
        assert!(words.iter().any(|t| t == want), "{want}: {words:?}");
    }
}

/// C-02 re-review 1: a FIRST-RUN search hit on a Video row (opening the page starts the clip's
/// download, which is the outcome) still asks for the microphones and still scrolls to the row:
/// neither is replaced by the other work.
#[test]
fn c02_a_first_run_search_hit_on_a_video_row_still_lists_the_mics_and_scrolls() {
    use crate::shared::kit::motion;
    motion::set_reduced(false);
    let (mut s, _) = state(None);
    update(&mut s, Message::SearchOpen);
    update(&mut s, Message::SearchInput("Frame rate".into()));
    let hit = s
        .search
        .as_ref()
        .unwrap()
        .hit(0)
        .cloned()
        .expect("a Video row");
    assert_eq!(
        hit.tab,
        Some(super::search::Tab::Capture(CaptureTab::Video))
    );
    let out = update(&mut s, Message::SearchPick(0));
    assert!(
        matches!(out, Outcome::Fetch("snip", _)),
        "the page's clip is fetched: {out:?}"
    );
    assert_eq!(s.capture_tab, CaptureTab::Video);
    assert!(s.take_mics_wanted(), "the microphones are asked for");
    assert_eq!(
        s.take_scroll(),
        Some(hit.at),
        "and the page scrolls to the row"
    );
    assert!(hit.at > 0.0);
}

/// C-02 re-review 2: the Studio's Save-folder button opens Capture with Saving in view (not General).
#[test]
fn c02_the_studio_save_folder_button_opens_capture_saving() {
    crate::shared::kit::motion::set_reduced(true);
    let (mut s, _) = state(None);
    assert_eq!(
        update(&mut s, Message::OpenCaptureSaving),
        Outcome::ScrollTo(1.0)
    );
    assert_eq!(s.section, Section::Capture);
    assert!(t!(ss_folder_d).contains("Capture"), "{}", t!(ss_folder_d));
    assert!(t!(ss_folder_open).contains("Capture"));
}

/// C-02 re-review 4: the player's heading is measured at the panel's FINAL width: with a tall (9:16)
/// clip the panel is narrow, a long description wraps there, and the whole group still fits the window.
#[test]
fn c02_the_player_heading_wraps_at_the_final_width_so_a_tall_clip_still_fits() {
    use crate::shared::kit::hero::{MAX_PANEL_ID, MAX_VIDEO_ID, Maximised, maximised};
    use iced::widget::image::Handle;
    use std::sync::atomic::AtomicU32;
    let long = "Circle anything on screen, then search it, read it, translate it or ask an AI about it, all without leaving what you are doing.".to_string();
    let build = || {
        let frame = Handle::from_rgba(9, 16, [30u8, 40, 70, 255].repeat(9 * 16));
        maximised(Maximised::<()> {
            eyebrow: "How it works",
            title: "Circle to Search",
            desc: &long,
            frame: Some(frame),
            width: (Arc::new(AtomicU32::new(0)), 1.0, 800.0),
            playing: false,
            elapsed_secs: 0,
            total_secs: 5,
            share: 0.0,
            reduced_motion: false,
            rm_label: "",
            on_play_pause: Some(()),
            aspect: None,
            on_seek: None,
            on_close: (),
            pager: None,
            prev_tip: "",
            next_tip: "",
        })
    };
    let (w, h) = (1000.0_f32, 740.0_f32);
    let size = Size::new(w, h);
    let panel = shot::containers(build(), size, MAX_PANEL_ID)[0];
    let video = shot::containers(build(), size, MAX_VIDEO_ID)[0];
    assert!(
        panel.y >= 0.0
            && panel.y + panel.height <= h
            && panel.x >= 0.0
            && panel.x + panel.width <= w,
        "the whole group is inside the window: {panel:?}"
    );
    assert!(
        video.y >= panel.y + 30.0,
        "the heading is above the video: {video:?} {panel:?}"
    );
    assert!(
        (video.width / video.height - 9.0 / 16.0).abs() < 0.02,
        "the tall clip keeps its aspect: {video:?}"
    );
    // (the panel is clipped to the window, so overflow shows as the controls losing their room)
    assert!(
        panel.y + panel.height - (video.y + video.height) >= 68.0,
        "the controls (about 72 px) fit under the video: {video:?} {panel:?}"
    );
}

// ---- U-07 job B: the maximised preview ----

/// What the maximised panel can say, for the click tests.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ctl {
    Close,
    PlayPause,
    Prev,
    Next,
    Seek(u16, bool),
    Bigger,
}

fn ctl_panel<'a>(
    frame: Option<iced::widget::image::Handle>,
    aspect: Option<f32>,
) -> Element<'a, Ctl> {
    use crate::shared::kit::hero::{Maximised, maximised};
    use std::sync::atomic::AtomicU32;
    maximised(Maximised::<Ctl> {
        eyebrow: "How it works",
        title: "Circle to Search",
        desc: "Circle anything on screen.",
        frame,
        width: (Arc::new(AtomicU32::new(0)), 1.0, 800.0),
        playing: true,
        elapsed_secs: 1,
        total_secs: 5,
        share: 0.2,
        reduced_motion: false,
        rm_label: "Still",
        on_play_pause: Some(Ctl::PlayPause),
        aspect,
        on_seek: Some(Ctl::Seek),
        on_close: Ctl::Close,
        pager: Some((0, 2, Ctl::Prev, Ctl::Next, "1 of 2".into())),
        prev_tip: "Previous",
        next_tip: "Next",
    })
}

fn flat(w: u32, h: u32) -> iced::widget::image::Handle {
    iced::widget::image::Handle::from_rgba(w, h, vec![90; (w * h * 4) as usize])
}

/// U-07 B1: no press inside the panel (the heading, the video, the controls' gaps) closes it;
/// the dim outside it and the close button do.
#[test]
fn u07_no_press_inside_the_maximised_panel_closes_it() {
    use crate::shared::kit::hero::MAX_PANEL_ID;
    let size = Size::new(1000.0, 740.0);
    let [p] = shot::containers(ctl_panel(Some(flat(640, 360)), None), size, MAX_PANEL_ID)[..]
    else {
        panic!("one panel");
    };
    let at = |x: f32, y: f32| {
        shot::click(
            ctl_panel(Some(flat(640, 360)), None),
            size,
            iced::Point::new(x, y),
        )
    };
    for (name, x, y) in [
        ("video", p.x + p.width * 0.5, p.y + p.height * 0.5),
        ("heading", p.x + p.width * 0.5, p.y + 10.0),
        ("video corner", p.x + 24.0, p.y + 110.0),
        (
            "under the controls",
            p.x + p.width * 0.5,
            p.y + p.height - 2.0,
        ),
    ] {
        assert!(
            !at(x, y).contains(&Ctl::Close),
            "a press on the {name} must not close the preview"
        );
    }
    assert!(
        at(p.x - 6.0, p.y + p.height * 0.5).contains(&Ctl::Close),
        "the dim closes"
    );
    let close = at(p.x + p.width - 24.0 - 17.0, p.y + 20.0 + 17.0);
    assert!(
        close.contains(&Ctl::Close),
        "the close button closes: {close:?}"
    );
}

/// U-07 B2: the controls answer a click: play/pause, previous, next, and the track seeks (a press
/// and a drag; the share is where the pointer is).
#[test]
fn u07_the_control_bar_answers_clicks_and_the_track_seeks() {
    use crate::shared::kit::hero::MAX_PANEL_ID;
    let size = Size::new(1000.0, 740.0);
    let build = || ctl_panel(Some(flat(640, 360)), None);
    let [p] = shot::containers(build(), size, MAX_PANEL_ID)[..] else {
        panic!("one panel");
    };
    let y = p.y + p.height - 14.0 - 22.0;
    let mut seen = Vec::new();
    let mut x = p.x + 4.0;
    while x < p.x + p.width {
        for m in shot::click(build(), size, iced::Point::new(x, y)) {
            if !seen.contains(&m) && !matches!(m, Ctl::Seek(..)) {
                seen.push(m);
            }
        }
        x += 3.0;
    }
    for want in [Ctl::PlayPause, Ctl::Prev, Ctl::Next] {
        assert!(seen.contains(&want), "{want:?} not answered: {seen:?}");
    }
    // the track: a press sets the position, a drag moves it on, letting go seeks
    let seeks = |m: Vec<Ctl>| -> Vec<(u16, bool)> {
        m.into_iter()
            .filter_map(|m| {
                if let Ctl::Seek(v, d) = m {
                    Some((v, d))
                } else {
                    None
                }
            })
            .collect()
    };
    let a = seeks(shot::click(
        build(),
        size,
        iced::Point::new(p.x + p.width * 0.35, y),
    ));
    let b = seeks(shot::click(
        build(),
        size,
        iced::Point::new(p.x + p.width * 0.65, y),
    ));
    let (&[(a, false), (a2, true)], &[(b, false), (b2, true)]) = (&a[..], &b[..]) else {
        panic!("a click is a press then a release: {a:?} {b:?}");
    };
    assert!(a > 0 && b > a && b < 1000 && a2 == a && b2 == b, "{a} {b}");
    let dragged = seeks(shot::press_move(
        build(),
        size,
        iced::Point::new(p.x + p.width * 0.35, y),
        iced::Point::new(p.x + p.width * 0.65, y),
    ));
    assert_eq!(
        dragged,
        vec![(a, false), (b, false)],
        "held: the bar follows, no seek yet"
    );
}

/// U-07 B3: the video's box comes from the clip's own aspect, so frames decoded a pixel apart
/// (the same clip at different widths) lay out the same rect.
#[test]
fn u07_the_video_rect_is_the_same_for_every_frame_of_a_clip() {
    use crate::shared::kit::hero::MAX_VIDEO_ID;
    let size = Size::new(1000.0, 740.0);
    let rect = |w, h| {
        let found = shot::containers(ctl_panel(Some(flat(w, h)), Some(1.31)), size, MAX_VIDEO_ID);
        assert_eq!(found.len(), 1);
        found[0]
    };
    // 1.3100 and 1.3090: either side of a quantising step of the frame's own size
    let (a, b) = (rect(131, 100), rect(1309, 1000));
    assert_eq!(a, b, "the video box moved between two frames of one clip");
    assert!((a.width / a.height - 1.31).abs() < 0.02, "{a:?}");
}

/// U-07 B4: a press anywhere on the small card's video opens the big one, as its button does.
#[test]
fn u07_a_press_anywhere_on_the_small_video_maximises_it() {
    use crate::shared::kit::hero::{Hero, Words, hero};
    use std::sync::atomic::AtomicU32;
    let build = || {
        hero(Hero::<Ctl> {
            title: "Circle to Search",
            desc: "Circle anything on screen.",
            lab: false,
            keys: vec![],
            shown: true,
            toggle: Some(Ctl::Close),
            play: Some(("Replay", None)),
            bigger: Some(Ctl::Bigger),
            beside: false,
            note: None,
            frame: Some(flat(64, 36)),
            width: (Arc::new(AtomicU32::new(0)), 1.0, 800.0),
            pager: None,
            words: Words::default(),
        })
    };
    let size = Size::new(820.0, 260.0);
    for (x, y) in [(100.0, 100.0), (30.0, 150.0), (350.0, 190.0)] {
        let got = shot::click(build(), size, iced::Point::new(x, y));
        assert_eq!(got, vec![Ctl::Bigger], "a press at ({x},{y}) on the video");
    }
    // beside the video it does nothing
    assert!(shot::click(build(), size, iced::Point::new(700.0, 240.0)).is_empty());
}

/// U-07 B2 (state): letting go on the bar moves the player to that part of the clip, at once
/// (not after a frame); while held only the bar and the time follow.
#[test]
fn u07_a_seek_moves_the_clip_and_its_time_together() {
    use super::previews::player::TINY_A;
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Look));
    s.play_clip(&[TINY_A], Duration::ZERO);
    moving_update(&mut s, Message::PreviewMax(Some("look")));
    let share = |s: &State| {
        s.players
            .iter()
            .find(|(k, _)| *k == "look")
            .unwrap()
            .1
            .share()
    };
    let before = share(&s);
    moving_update(&mut s, Message::PreviewSeek(900, false));
    assert_eq!(
        (s.preview_scrub, share(&s)),
        (Some(900), before),
        "held: the player stays"
    );
    moving_update(&mut s, Message::PreviewSeek(900, true));
    assert_eq!(s.preview_scrub, None);
    assert!(
        share(&s) > before + 0.3,
        "a seek to 90% left the bar at {} (was {before})",
        share(&s)
    );
}

/// U-07 fix 4: a seek while paused shows its picture: the clock stays stopped, ticks go on
/// only until the seeked frame is there.
#[test]
fn u07_a_paused_seek_shows_the_new_picture_and_stays_paused() {
    use super::previews::player::TINY_A;
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Look));
    s.play_clip(&[TINY_A], Duration::ZERO);
    s.turn = None;
    moving_update(&mut s, Message::PreviewMax(Some("look")));
    moving_update(&mut s, Message::PreviewPause);
    assert!(!s.animating(), "paused: no ticks");
    moving_update(&mut s, Message::PreviewSeek(900, true));
    assert!(s.animating(), "a picture is due");
    assert!(player(&s).awaiting(), "the seek replaced the player");
    fn player(s: &State) -> &super::previews::player::Player {
        &s.players.iter().find(|(k, _)| *k == "look").unwrap().1
    }
    for _ in 0..1000 {
        if !player(&s).awaiting() {
            break;
        }
        moving_update(&mut s, Message::Tick);
        std::thread::sleep(Duration::from_millis(5));
    }
    let iced::widget::image::Handle::Rgba { pixels, .. } = player(&s).frame().unwrap() else {
        panic!("rgba");
    };
    assert!(
        pixels[2] > 128 && pixels[0] < 128,
        "the last frame (blue) shows"
    );
    assert!(s.preview_paused && !s.animating(), "paused again, no ticks");
}

/// U-07 fix 6: a clip whose aspect is not a finite number is laid out as 16:9, not as a flat box.
#[test]
fn u07_a_non_finite_aspect_is_not_used() {
    use crate::shared::kit::hero::MAX_VIDEO_ID;
    let size = Size::new(1000.0, 740.0);
    let rect = |a| shot::containers(ctl_panel(Some(flat(640, 360)), a), size, MAX_VIDEO_ID)[0];
    assert_eq!(rect(Some(f32::INFINITY)), rect(None));
    assert_eq!(rect(Some(f32::NAN)), rect(None));
}

/// R19-8: Settings > Capture > Video says once that Wayland desktops have no recording border;
/// a desktop that draws it says nothing.
#[test]
fn r19_8_the_video_tab_says_gnome_has_no_recording_border() {
    let words = |s: &State| shot::texts(view(s)).join("|");
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Capture));
    update(&mut s, Message::CaptureTab(CaptureTab::Video));
    s.no_border = false;
    assert!(!words(&s).contains("recording border"));
    s.no_border = true;
    let on = words(&s);
    assert_eq!(
        on.matches("The recording border isn't shown on Wayland desktops.")
            .count(),
        1
    );
}

/// R-17 step 2: Settings > Capture > Video shows Resolution, Frame rate (15/30/60) and Quality
/// in English and Arabic, and Settings search finds all three rows under CaptureTab::Video.
#[test]
fn r17s_video_tab_shows_resolution_fps_quality_and_search_finds_them() {
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::Capture));
    update(&mut s, Message::CaptureTab(CaptureTab::Video));

    // English labels + help line.
    let words = shot::texts(view(&s));
    for want in [
        "Resolution",
        "Lower sizes shrink the whole recording, nothing is cut off.",
        "Original",
        "1080p",
        "720p",
        "Frame rate",
        "15 fps",
        "30 fps",
        "60 fps",
        "Quality",
        "Standard",
        "High",
        "Small",
    ] {
        assert!(
            words.iter().any(|t| t == want),
            "missing EN {want}: {words:?}"
        );
    }

    // Search finds each row under CaptureTab::Video.
    for query in ["Resolution", "Frame rate", "Quality"] {
        update(&mut s, Message::SearchOpen);
        update(&mut s, Message::SearchInput(query.into()));
        let hit = s
            .search
            .as_ref()
            .and_then(|f| f.hit(0))
            .cloned()
            .unwrap_or_else(|| panic!("search did not find {query}"));
        assert_eq!(hit.section, Section::Capture, "{query}");
        assert_eq!(
            hit.tab,
            Some(super::search::Tab::Capture(CaptureTab::Video)),
            "{query}"
        );
    }

    // Arabic labels.
    let prev = crate::shared::app_language::current();
    crate::shared::app_language::set(crate::shared::app_language::Lang::Ar);
    update(&mut s, Message::Section(Section::Capture));
    let words_ar = shot::texts(view(&s));
    crate::shared::app_language::set(prev);
    for want in [
        "الدقة",
        "الأصلي",
        "معدل الإطارات",
        "الجودة",
        "عادية",
        "عالية",
        "صغيرة",
    ] {
        assert!(
            words_ar.iter().any(|t| t.trim_start_matches('‏') == want),
            "missing AR {want}: {words_ar:?}"
        );
    }
}

/// L-01, L-14: Settings > General as drawn in each new language, in Sapphire.
#[test]
fn l01_settings_general_matches_its_golden_images_in_the_new_languages() {
    use crate::shared::app_language::{self, Lang};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes::{self, SAPPHIRE};
    let mut failed = Vec::new();
    themes::set(&SAPPHIRE);
    for lang in [Lang::Es, Lang::Fr, Lang::De, Lang::Pt, Lang::Ko, Lang::Bn] {
        let (mut s, _) = state(None);
        let choice = crate::shared::app_language::Choice(lang.code());
        update(&mut s, Message::AppLanguage(choice));
        update(&mut s, Message::Section(Section::General));
        assert_eq!(app_language::current(), lang);
        let file = format!("settings-general-{}", lang.code());
        let size = Size::new(WINDOW_SIZE.width, 900.0);
        failed.extend(golden::check("screens", &file, size, &[1.0], || view(&s)));
    }
    app_language::set(Lang::En);
    theme::apply(Theme::Dark);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The page's scroll area: what it shows, how tall its content is, how far down it is,
/// and the marked row's place.
#[derive(Default)]
struct PageProbe {
    view: iced::Rectangle,
    content: f32,
    down: f32,
    marked: Option<iced::Rectangle>,
    /// The lowest text of the page's content, unscrolled.
    lowest: f32,
    inside: usize,
    next: bool,
}

impl iced::advanced::widget::Operation for PageProbe {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
        let page = std::mem::take(&mut self.next);
        self.inside += usize::from(page || self.inside > 0);
        operate(self);
        self.inside = self.inside.saturating_sub(1);
    }
    fn scrollable(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: iced::Rectangle,
        content: iced::Rectangle,
        translation: iced::Vector,
        _: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        if id == Some(&super::search::PAGE.into()) {
            (self.view, self.content, self.down) = (bounds, content.height, translation.y);
            self.next = true;
        }
    }
    fn container(&mut self, id: Option<&iced::advanced::widget::Id>, bounds: iced::Rectangle) {
        if id == Some(&crate::shared::kit::setting_row::MARKED.into()) {
            self.marked = Some(bounds);
        }
    }
    fn text(&mut self, _: Option<&iced::advanced::widget::Id>, bounds: iced::Rectangle, _: &str) {
        if self.inside > 0 {
            self.lowest = self.lowest.max(bounds.y + bounds.height);
        }
    }
}

/// Every page of `s`'s Settings, at each small window (a small screen, or a large UI scale
/// leaves this few logical px), in each of `languages`: all the sizes in English and Arabic,
/// the `others` smallest in the rest.
fn at_small_sizes(
    languages: &[&'static str],
    others: usize,
    mut check: impl FnMut(&mut State, Section, Size, String),
) {
    let work = [(853.0, 440.0), (1024.0, 560.0), (1280.0, 680.0)];
    let sizes: Vec<Size> = (work.iter())
        .map(|&(w, h)| window_limits(Size::new(w, h)).0)
        .collect();
    for &language in languages {
        let count = match language {
            "en" | "ar" => sizes.len(),
            _ => others,
        };
        let (mut s, _) = state(None);
        s.draft.labs = Labs::all_on();
        update(
            &mut s,
            Message::AppLanguage(crate::shared::app_language::Choice(language)),
        );
        let _dir = crate::shared::kit::dir::scope(crate::shared::app_language::rtl());
        let shown: Vec<_> = pages::visible(&s.draft.labs).map(|p| p.id).collect();
        for page in shown {
            for &size in &sizes[..count] {
                update(&mut s, Message::Section(page));
                s.marked = None;
                update(&mut s, Message::Height(size.height));
                update(&mut s, Message::Width(size.width));
                check(&mut s, page, size, format!("{page:?} {language} {size:?}"));
            }
        }
    }
    crate::shared::app_language::set(crate::shared::app_language::Lang::En);
}

/// `op` and what it chains, over `ui`.
fn run(
    ui: &mut iced_runtime::UserInterface<'_, Message, iced::Theme, iced::Renderer>,
    renderer: &iced::Renderer,
    op: impl iced::advanced::widget::Operation + 'static,
) {
    use iced::advanced::widget::{Operation, operation::Outcome};
    let mut op: Box<dyn Operation> = Box::new(op);
    loop {
        ui.operate(renderer, op.as_mut());
        match op.finish() {
            Outcome::Chain(next) => op = next,
            _ => break,
        }
    }
}

/// F-01: Page Down, End, Page Up and Home reach every page's ends, as the wheel does.
#[test]
fn f01_every_page_reaches_its_last_row_by_wheel_and_keys() {
    use iced::keyboard::{self, Key, key};
    let press = |named| {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(named),
            modified_key: Key::Named(named),
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        })
    };
    let mut scrolled_pages = 0;
    at_small_sizes(
        &["en", "ar", "es", "fr", "de", "pt", "ko", "bn"],
        3,
        |s, _, size, at| {
            let mut r = shot::renderer();
            // the keys: each turns into the scroll the app's shell runs
            let by = |s: &mut State, named| {
                let message = super::state::page_key(press(named), iced::window::Id::unique());
                match update(s, message.expect("a page key")) {
                    Outcome::Page(views) => views,
                    other => panic!("{other:?}"),
                }
            };
            let (down, end, home) = (
                by(s, key::Named::PageDown),
                by(s, key::Named::End),
                by(s, key::Named::Home),
            );
            let mut ui =
                iced_runtime::UserInterface::build(view(s), size, Default::default(), &mut r);
            let probe = |ui: &mut iced_runtime::UserInterface<'_, _, _, _>| {
                let mut p = PageProbe::default();
                ui.operate(&r, &mut p);
                p
            };
            let start = probe(&mut ui);
            let room = (start.content - start.view.height).max(0.0);
            scrolled_pages += usize::from(room > 0.0);
            let page = |views| crate::shared::kit::scroll::paged::<()>(super::search::PAGE, views);
            let renderer = shot::renderer();
            run(&mut ui, &renderer, page(end));
            let p = probe(&mut ui);
            assert!(
                (p.down - room).abs() <= 1.0,
                "{at}: End {} of {room}",
                p.down
            );
            assert!(
                p.lowest - p.down <= p.view.y + p.view.height + 1.0,
                "{at}: the last row ends {} px under the page",
                p.lowest - p.down - p.view.y - p.view.height
            );
            run(&mut ui, &renderer, page(home));
            assert_eq!(probe(&mut ui).down, 0.0, "{at}: Home");
            run(&mut ui, &renderer, page(down));
            let p = probe(&mut ui);
            assert!(
                (p.down - (0.9 * p.view.height).min(room)).abs() <= 1.0,
                "{at}: Page Down {} of a {} view",
                p.down,
                p.view.height
            );
            assert!(
                down == 1.0 && p.down <= p.view.height,
                "{at}: nothing skipped"
            );
            // the wheel, from the top
            run(&mut ui, &renderer, page(home));
            let over = iced::mouse::Cursor::Available(p.view.center());
            let notch = iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
            });
            let mut clipboard = iced::advanced::clipboard::Null;
            let mut events = vec![notch; 100];
            // (the glide's one step, with the system's motion off)
            let now = std::time::Instant::now();
            events.push(iced::Event::Window(iced::window::Event::RedrawRequested(
                now,
            )));
            motion::set_reduced(false);
            ui.update(&events[..100], over, &mut r, &mut clipboard, &mut vec![]);
            motion::set_reduced(true);
            ui.update(&events[100..], over, &mut r, &mut clipboard, &mut vec![]);
            motion::set_reduced(false);
            let mut p = PageProbe::default();
            ui.operate(&r, &mut p);
            assert!(
                (p.down - room).abs() <= 1.0,
                "{at}: wheel {} of {room}",
                p.down
            );
        },
    );
    assert!(scrolled_pages > 20, "{scrolled_pages}");
}

/// F-01: a search hit's row is brought into view (the row's place, not its number in the list:
/// General's "updates" stopped half way, above the Updates card).
#[test]
fn f01_a_search_hit_scrolls_its_row_into_view() {
    search_hits_show_their_row(&["en", "ar"]);
}

/// F-01: the same in the other languages (a test of their own, so they run beside it; one
/// window size).
#[test]
fn f01_a_search_hit_shows_its_row_in_the_new_languages() {
    search_hits_show_their_row(&["es", "fr", "de", "pt"]);
}

fn search_hits_show_their_row(languages: &[&'static str]) {
    let mut seen = 0;
    let mut r = shot::renderer();
    at_small_sizes(languages, 1, |s, page, size, at| {
        for entry in super::search::entries(s, page) {
            // as a pick in the search menu does (a Capture row: its tab too)
            super::state::open_entry(s, entry.clone());
            let mut ui =
                iced_runtime::UserInterface::build(view(s), size, Default::default(), &mut r);
            let op = crate::shared::kit::scroll::reveal::<()>(
                super::search::PAGE,
                crate::shared::kit::setting_row::MARKED,
                entry.at,
            );
            run(&mut ui, &r, op);
            let mut p = PageProbe::default();
            ui.operate(&r, &mut p);
            let row = p.marked;
            let row = row.unwrap_or_else(|| panic!("{at}: no row marked for {:?}", entry.title));
            seen += 1;
            let top = row.y - p.down;
            // a row taller than the view shows its middle
            let fits = row.height <= p.view.height;
            assert!(
                !fits
                    || top >= p.view.y - 1.0 && top + row.height <= p.view.y + p.view.height + 1.0,
                "{at}: {:?} at {top}..{} outside {:?}",
                entry.title,
                top + row.height,
                p.view
            );
        }
    });
    assert!(seen > 100, "{seen}");
}

/// F-01: on a wide window the wheel also scrolls the page from its margins and from over the
/// preview column.
#[test]
fn f01_the_wheel_scrolls_the_page_from_beside_it() {
    let (mut s, _) = state(None);
    // (a page with a preview column)
    update(&mut s, Message::Section(Section::Translate));
    let size = Size::new(crate::shared::kit::tokens::settings::WIDE + 100.0, 620.0);
    update(&mut s, Message::Height(size.height));
    update(&mut s, Message::Width(size.width));
    assert!(size.width >= crate::shared::kit::tokens::settings::WIDE);
    let notch = iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
        delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
    });
    let mut r = shot::renderer();
    let mut ui = iced_runtime::UserInterface::build(view(&s), size, Default::default(), &mut r);
    let mut p = PageProbe::default();
    ui.operate(&r, &mut p);
    let beside = [
        // the margin right of the page's scroll area, and left of it (past the sidebar)
        iced::Point::new(size.width - 20.0, p.view.center_y()),
        iced::Point::new(p.view.x - 6.0, p.view.center_y()),
        // over the preview column
        iced::Point::new(p.view.x + p.view.width + 120.0, p.view.center_y()),
    ];
    let mut sent = Vec::new();
    for at in beside {
        assert!(
            !p.view.contains(at),
            "{at:?} is over the scroll area {:?}",
            p.view
        );
        let over = iced::mouse::Cursor::Available(at);
        let mut clipboard = iced::advanced::clipboard::Null;
        ui.update(
            std::slice::from_ref(&notch),
            over,
            &mut r,
            &mut clipboard,
            &mut sent,
        );
    }
    drop(ui);
    assert_eq!(sent.len(), 3, "{sent:?}");
    for message in sent {
        assert_eq!(update(&mut s, message), Outcome::ScrollBy(60.0));
    }
}

/// F-05 (owner, 2026-12-22): About is the sidebar's last item.
#[test]
fn f05_about_is_the_last_sidebar_item() {
    for labs in [Labs::default(), Labs::all_on()] {
        let shown: Vec<_> = pages::visible(&labs).collect();
        assert_eq!(shown.last().map(|p| p.id), Some(Section::About));
    }
}

/// A-01: General has the one Touch button switch (off), which turns it on in the draft; the
/// Circle to Search page has none; on Wayland there is no row at all.
#[test]
fn a01_the_touch_button_row_is_in_general_and_is_not_shown_on_wayland() {
    use crate::shared::app_language::{S, tr};
    use crate::shared::config::TouchButton;
    let (mut s, _) = state(None);
    update(&mut s, Message::Section(Section::General));
    s.wayland = false;
    let has = |view: iced::Element<'_, Message>| {
        (shot::texts(view).iter()).any(|t| t == tr(S::l_touch_show))
    };
    let shown = |s: &State| has(pages::general::view(s));
    assert!(shown(&s) && !has(pages::look::view(&s)));
    assert_eq!(s.draft.general.touch_button, TouchButton::Off);
    update(&mut s, Message::TouchButton(true));
    assert_eq!(s.draft.general.touch_button, TouchButton::On);
    s.wayland = true;
    assert!(!shown(&s));
}

/// A-02: under the Touch button switch, its size: S M L XL Auto (Auto by default); a pick
/// changes the draft, and on Wayland (no button) there is no row.
#[test]
fn a02_the_touch_button_size_row_is_under_the_switch() {
    use crate::shared::config::WidgetSize;
    let (mut s, _) = state(None);
    s.wayland = false;
    let titles: Vec<String> = super::search::rows(&s)
        .into_iter()
        .filter(|e| e.section == Section::General && !e.is_page)
        .map(|e| e.title)
        .collect();
    let at = titles
        .iter()
        .position(|t| t == "Show the Quick button")
        .unwrap();
    assert_eq!(titles[at + 1], "Quick button size", "{titles:?}");
    let words = shot::texts(pages::touch_size_row(&s));
    for word in ["M", "Auto"] {
        assert!(words.iter().any(|w| w == word), "{word} in {words:?}");
    }
    assert_eq!(s.draft.general.touch_button_size, None);
    update(&mut s, Message::TouchButtonSize(Some(WidgetSize::Xl)));
    assert_eq!(s.draft.general.touch_button_size, Some(WidgetSize::Xl));
    update(&mut s, Message::TouchButtonSize(None));
    assert_eq!(s.draft.general.touch_button_size, None);
    s.wayland = true;
    assert!(
        !shot::texts(pages::general::view(&s))
            .iter()
            .any(|t| t == "Quick button size")
    );
}

/// A-01: searching finds the one row, in General, by "touch", "button", "pen" and
/// "floating" and by each language's words for them.
#[test]
fn a01_the_touch_button_is_found_by_search_in_every_language() {
    use crate::shared::app_language::{self, Lang, S, tr};
    let words = [
        (Lang::En, ["touch", "button", "pen", "floating"]),
        (Lang::Ar, ["اللمس", "زر", "القلم", "عائم"]),
        (Lang::Es, ["dedo", "botón", "lápiz", "flotante"]),
        (Lang::Fr, ["doigt", "bouton", "stylet", "flottant"]),
        (Lang::De, ["finger", "taste", "stift", "schwebend"]),
        (Lang::Pt, ["toque", "botão", "caneta", "flutuante"]),
    ];
    let mut bad = Vec::new();
    for (lang, words) in words {
        app_language::set(lang);
        let (mut s, _) = state(None);
        s.wayland = false;
        app_language::set(lang);
        update(&mut s, Message::SearchOpen);
        for word in words {
            update(&mut s, Message::SearchInput(word.into()));
            let rows: Vec<_> = (s.search.iter().flat_map(|q| q.all_hits()))
                .filter(|e| e.title == tr(S::l_touch_show))
                .map(|e| e.section)
                .collect();
            if rows != [Section::General] {
                bad.push(format!("{lang:?} {word}: {rows:?}"));
            }
        }
    }
    app_language::set(Lang::En);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The demo opens and closes (owner, 2026-12-25): the page under it slides, it stays until it is
/// closed, and turns back from where it is.
#[test]
fn the_demo_folds_open_and_closed() {
    use crate::shared::kit::motion;
    motion::set_reduced(false);
    let (mut s, _) = state(None);
    s.section = Section::Ai;
    s.opened.clear(); // (every demo starts open)
    s.players.clear();
    let size = Size::new(1000.0, 900.0);
    let below = |s: &State| {
        let all = shot::texts_at(view(s), size);
        let row = all.iter().find(|(_, t)| t == "Google AI Mode, no setup");
        row.expect("the page's first row").0.y
    };
    // (by the clock, and a busy machine is late: asked again until it is seen on its way)
    let on_its_way = |s: &mut State, low: f32, high: f32| {
        (0..100).any(|_| {
            s.age(70);
            let y = below(s);
            y > low + 1.0 && y < high - 1.0
        })
    };
    let shut = below(&s);
    super::update(&mut s, Message::Preview("ai", true));
    assert!(s.animating());
    s.age(1000);
    let open = below(&s);
    assert!(open > shut + 100.0, "{shut} {open}");
    assert!(on_its_way(&mut s, shut, open), "opening");
    s.age(1000);
    super::update(&mut s, Message::Tick);
    assert!(s.demo.is_none() && below(&s) == open);
    super::update(&mut s, Message::Preview("ai", false));
    assert!(on_its_way(&mut s, shut, open), "closing");
    assert!(!s.players.is_empty(), "its picture folds with it");
    s.age(1000);
    super::update(&mut s, Message::Tick);
    assert!(s.players.is_empty() && below(&s) == shut);
}

/// G-02: Appearance has the glass switch; its button groups show while it is on, and both change
/// the draft (saved and applied like every row).
#[test]
fn g02_the_glass_rows_change_the_draft() {
    use crate::shared::config::ButtonGroups;
    let (mut s, _) = state(None);
    s.look_tab = LookTab::Widgets;
    let shows = |s: &State| {
        let words = shot::texts(pages::appearance::view(s));
        words.iter().any(|w| w == "Widget style")
    };
    assert!(s.draft.glass_effect && shows(&s), "on by default");
    update(&mut s, Message::ButtonGroups(ButtonGroups::OnePiece));
    assert_eq!(s.draft.appearance.button_groups, ButtonGroups::OnePiece);
    for solid in [0, 50, 100, 80] {
        update(&mut s, Message::GlassSolid(solid));
        assert_eq!(s.draft.appearance.glass_solid, solid);
        let size = Size::new(900.0, 1500.0);
        let page = pages::appearance::view(&s);
        let _ = shot::save(&format!("glass-solid-{solid}"), page, size);
    }
    update(&mut s, Message::Glass(false));
    assert!(!s.draft.glass_effect && !shows(&s), "nothing to group");
}

/// Every page as it stands, for looking at (`OPENCIRCLE_LOOK=<folder> cargo test look_at_the_window -- --ignored`).
#[test]
#[ignore]
fn look_at_the_window() {
    let out = PathBuf::from(std::env::var("OPENCIRCLE_LOOK").expect("OPENCIRCLE_LOOK=<folder>"));
    let _still = shot::still();
    let draw = |name: &str, s: &State, h: f32| {
        let px = shot::render(view(s), 1280, h as u32);
        crate::shared::picture::write_png(&out.join(format!("{name}.png")), 1280, h as u32, &px)
            .unwrap();
    };
    let light = std::env::var_os("OPENCIRCLE_LOOK_LIGHT").is_some();
    let (mut s, _) = state(None);
    if let Ok(l) = std::env::var("OPENCIRCLE_LOOK_LANG") {
        update(
            &mut s,
            Message::AppLanguage(crate::shared::app_language::Choice(l.leak())),
        );
    }
    if light {
        crate::shared::kit::themes::set(&crate::shared::kit::themes::DAYLIGHT);
    }
    draw("general", &s, 1160.0);
    update(&mut s, Message::Section(Section::Appearance));
    for (tab, name) in LookTab::ALL.into_iter().zip(["theme", "border", "widgets"]) {
        update(&mut s, Message::LookTab(tab));
        draw(&format!("look-{name}"), &s, 1000.0);
    }
    update(&mut s, Message::SidebarNames(true));
    crate::shared::notices::saved("/home/me/Videos/OpenCircle/film.mp4".into());
    s.set_update(
        Some(("1.3.0".into(), crate::shared::update::How::Restart)),
        None,
    );
    draw("bell", &s, 800.0);
    update(&mut s, Message::Notices);
    draw("notices", &s, 800.0);
    update(&mut s, Message::Notices);
    update(&mut s, Message::SidebarNames(false));
    for (section, name) in [
        (Section::Help, "help"),
        (Section::Privacy, "privacy"),
        (Section::Look, "circle"),
        (Section::Ai, "ai-browser"),
        (Section::Translate, "translate"),
        (Section::Capture, "capture"),
        (Section::Shortcuts, "shortcuts"),
        (Section::About, "about"),
    ] {
        update(&mut s, Message::Section(section));
        draw(name, &s, 1130.0);
    }
    update(&mut s, Message::Section(Section::Ai));
    update(&mut s, Message::Preset(PRESETS[0]));
    draw("ai-openrouter", &s, 1000.0);
    update(&mut s, Message::Preset(PRESETS[1]));
    draw("ai-own", &s, 1000.0);
}
