use super::strings::KEYS;
use super::*;

/// L-01: every key has all six languages, the same `{}` values, and no bidi
/// control of its own (the table adds the one Arabic mark; isolates come from
/// `fmt`). Only Arabic starts with the mark.
#[test]
fn l01_every_key_has_every_language() {
    const CONTROLS: [char; 11] = [
        '\u{200E}', '\u{200F}', '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}',
        '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
    ];
    assert_eq!(TABLE.len(), KEYS.len());
    for (key, row) in KEYS.iter().zip(TABLE) {
        let en = row[Lang::En as usize];
        for lang in Lang::ALL {
            let mut s = row[lang as usize];
            if lang == Lang::Ar {
                s = (s.strip_prefix(RLM)).expect("the table leads Arabic with the mark");
            }
            assert!(!s.trim().is_empty(), "{key} {lang:?}: empty");
            assert!(!s.contains(CONTROLS), "{key}: a bidi control in {s:?}");
            // (the Arabic bio has no value of its own: the one exception)
            let bio = *key == "ab_bio" && lang == Lang::Ar;
            assert_eq!(
                en.matches("{}").count(),
                s.matches("{}").count().max(usize::from(bio)),
                "{key} {lang:?}: the values differ"
            );
        }
    }
}

/// Every key is used by the code (a dead string is deleted, not kept).
#[test]
fn every_key_is_used() {
    fn walk(dir: &std::path::Path, out: &mut String) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("strings.rs") {
                out.push_str(&std::fs::read_to_string(&p).unwrap());
            }
        }
    }
    let mut src = String::new();
    walk(std::path::Path::new("src"), &mut src);
    let unused: Vec<_> = (KEYS.iter())
        .filter(|k| !src.contains(&format!("S::{k}")) && !src.contains(&format!("t!({k})")))
        .collect();
    assert!(unused.is_empty(), "unused strings: {unused:?}");
}

#[test]
fn a_lookup_is_the_current_language() {
    set(Lang::En);
    assert_eq!(tr(S::nav_general), "General");
    assert!(!rtl());
    set(Lang::Ar);
    assert_eq!(bare(S::nav_general), "عام");
    assert!(rtl());
    assert_eq!(Lang::Ar.endonym(), "\u{200F}العربية");
    set(Lang::En);
    assert_eq!(
        Lang::Ar.endonym(),
        "\u{200F}العربية",
        "its own name in any UI"
    );
    assert_eq!(language_name("ar"), "Arabic");
}

/// In Arabic a value is isolated, so "Ctrl+Shift+Space." keeps its order
/// and the sentence's period stays at its end; English is untouched.
#[test]
fn values_are_isolated_in_arabic_only() {
    set(Lang::En);
    assert_eq!(fmt(S::k_used_by, &[&"Snagit"]), "Used by Snagit");
    set(Lang::Ar);
    assert_eq!(
        fmt(S::k_used_by, &[&"Snagit"]),
        "\u{200F}يستخدمه \u{2068}Snagit\u{2069}"
    );
    set(Lang::En);
}

#[test]
fn counts_take_arabics_plural_forms() {
    let forms = [
        S::win_pill_one,
        S::win_pill_two,
        S::win_pill_few,
        S::win_pill_many,
    ];
    set(Lang::En);
    assert_eq!(count(1, forms), "1 problem to fix before saving");
    assert_eq!(count(3, forms), "3 problems to fix before saving");
    set(Lang::Ar);
    let ar = |n| count(n, forms).replace(['\u{200F}', '\u{2068}', '\u{2069}'], "");
    assert!(ar(1).starts_with("مشكلة واحدة"));
    assert!(ar(2).starts_with("مشكلتان"));
    assert!(ar(3).starts_with("3 مشكلات"));
    assert!(ar(10).starts_with("10 مشكلات"));
    assert!(ar(11).starts_with("11 مشكلة"));
    assert!(ar(103).starts_with("103 مشكلات"));
    set(Lang::En);
}

/// Settings' choice wins, then the onboarding pick, then the OS language;
/// a language the app doesn't speak is English.
#[test]
fn the_ui_language_comes_from_the_config() {
    let g = |app: &str, picked: &str| crate::shared::config::GeneralConfig {
        app_language: app.into(),
        language: picked.into(),
        ..Default::default()
    };
    assert_eq!(of_config(&g("", "")), Lang::En, "the OS (English in tests)");
    assert_eq!(of_config(&g("", "ar")), Lang::Ar);
    assert_eq!(of_config(&g("", "it")), Lang::En);
    assert_eq!(of_config(&g("en", "ar")), Lang::En);
    assert_eq!(of_config(&g("ar", "it")), Lang::Ar);
    assert_eq!(Lang::of("ar-SA"), Some(Lang::Ar));
}

/// L-01: Spanish, French, German and Portuguese are picked like Arabic (by
/// Settings, "your language" or the OS's tag), written left to right, listed
/// in their own names, with one and many counts.
#[test]
fn l01_the_four_new_languages_are_app_languages() {
    let g = |picked: &str| crate::shared::config::GeneralConfig {
        language: picked.into(),
        ..Default::default()
    };
    let new = [
        ("es-MX", Lang::Es, "Español", "3 problemas"),
        ("fr-CA", Lang::Fr, "Français", "3 problèmes"),
        ("de-AT", Lang::De, "Deutsch", "3 Probleme"),
        ("pt-BR", Lang::Pt, "Português", "3 problemas"),
    ];
    let forms = [
        S::win_pill_one,
        S::win_pill_two,
        S::win_pill_few,
        S::win_pill_many,
    ];
    for (tag, lang, name, three) in new {
        assert_eq!(Lang::of(tag), Some(lang));
        assert_eq!(of_config(&g(lang.code())), lang);
        assert_eq!(lang.endonym(), name);
        assert!(!lang.rtl());
        set(lang);
        // (two is "many" everywhere but Arabic)
        assert!(count(3, forms).starts_with(three), "{}", count(3, forms));
        assert!(count(2, forms).starts_with('2'));
        assert!(count(1, forms).starts_with('1'));
        assert_ne!(count(1, forms)[1..], count(2, forms)[1..]);
    }
    set(Lang::En);
}

/// L-14: Korean and Bangla are app languages: picked, written left to right,
/// listed in their own names, with one and many counts.
#[test]
fn l14_korean_and_bangla_are_app_languages() {
    let g = |picked: &str| crate::shared::config::GeneralConfig {
        language: picked.into(),
        ..Default::default()
    };
    let forms = [
        S::win_pill_one,
        S::win_pill_two,
        S::win_pill_few,
        S::win_pill_many,
    ];
    for (tag, lang, name) in [("ko-KR", Lang::Ko, "한국어"), ("bn-BD", Lang::Bn, "বাংলা")]
    {
        assert_eq!(Lang::of(tag), Some(lang));
        assert_eq!(of_config(&g(lang.code())), lang);
        assert_eq!(lang.endonym(), name);
        assert!(!lang.rtl());
        assert!(CHOICES.contains(&Choice(lang.code())));
        set(lang);
        assert!(count(3, forms).contains('3'), "{}", count(3, forms));
        assert!(count(1, forms).contains('1'));
        assert_eq!(file_size(2_621_440), "2.5 MB");
        assert_eq!(
            crate::shared::config::Config::parse(&format!(
                "[general]\napp_language = \"{}\"\n",
                lang.code()
            ))
            .0
            .general
            .app_language,
            lang.code()
        );
    }
    set(Lang::En);
}

/// L-01: search ignores case and accents in every language.
#[test]
fn l01_folding_ignores_accents() {
    assert_eq!(fold("Réglages ÉCRAN"), "reglages ecran");
    assert_eq!(fold("Größe Über"), "grosse uber");
    assert_eq!(
        fold("Configurações Atalhos Español"),
        "configuracoes atalhos espanol"
    );
    assert_eq!(fold("Œuvre l’écran"), "oeuvre l'ecran");
    assert_eq!(fold("e\u{301}"), "e", "a decomposed accent");
    assert_eq!(fold("الإِعْدادات"), "الاعدادات");
}

/// The screens that speak the table write no words of their own: every
/// user-visible literal is in `strings.rs`. What remains is not UI text
/// (ids, URLs, key names, product names) or stays English on purpose
/// (About's legal credits).
#[test]
fn settings_and_onboarding_write_no_words_of_their_own() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("tests.rs")
                // (labs.rs is the Labs switches' logic, not a screen)
                && !p.ends_with("settings/labs.rs")
            {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(std::path::Path::new("src/features/settings"), &mut files);
    walk(std::path::Path::new("src/features/onboarding"), &mut files);
    let found = words_outside_the_table(&files);
    assert!(found.is_empty(), "words outside the table: {found:#?}");
}

/// Part 2a's surfaces too: the tray menu, the update widgets, the pills and
/// toasts, the model download card and list, the translate pill and the
/// language picker. (The Linux-only AppIndicator labels come from the same
/// `Entry::label`; backend sentences are typed and worded in the UI.)
#[test]
fn the_part_2a_surfaces_write_no_words_of_their_own() {
    let files: Vec<std::path::PathBuf> = [
        "src/app/screens/tray_menu.rs",
        "src/app/screens/update_pill.rs",
        "src/app/screens/update_card.rs",
        "src/app/screens/toast.rs",
        "src/features/text_reading/screens/model_download.rs",
        "src/features/ask_ai/screens/model_list.rs",
        "src/features/translate/screens/pill/view.rs",
        "src/features/translate/screens/pill/mod.rs",
        "src/features/translate/screens/language_picker.rs",
    ]
    .iter()
    .map(std::path::PathBuf::from)
    .collect();
    let found = words_outside_the_table(&files);
    assert!(found.is_empty(), "words outside the table: {found:#?}");
}

/// The translate errors' two other files also hold the engine's, the logs' and
/// the model prompt's English (by how each starts); nothing else.
#[test]
fn l01_the_translate_error_files_write_no_new_words_of_their_own() {
    const ENGLISH_BY_DESIGN: &[&str] = &[
        " with {key}",
        // model folders, the engine's own failures and `Pair::label`
        "OptimaMT-",
        "{t} is not in the vocabulary",
        "the encoder gave",
        "the decoder gave",
        "no present.",
        "{} → {} local translation",
        // `unavailable` and `AiError`'s `Display`: logs (the card uses the table)
        "the text is already in",
        "there is no local model",
        "AI is not set up yet",
        "The AI provider",
        "The AI model",
        "The connection to the AI",
        "Could not reach the AI",
        "Local translation",
        "Already in {}",
        "HTTP",
        // setup reasons, the prompt and reply checks
        "Message",
        "this needs an AI provider",
        "the AI provider setting",
        "the settings file",
        " written in",
        "You translate on-screen",
        "the translation was not",
        "expected {expected}",
        "the endpoint",
    ];
    let files = [
        "src/features/translate/mt/mod.rs",
        "src/features/ask_ai/mod.rs",
    ]
    .map(std::path::PathBuf::from);
    let found: Vec<String> = words_outside_the_table(&files)
        .into_iter()
        .filter(|f| {
            let words = f.split_once(": \"").map_or("", |(_, w)| w);
            !ENGLISH_BY_DESIGN.iter().any(|e| words.starts_with(e))
        })
        .collect();
    assert!(found.is_empty(), "words outside the table: {found:#?}");
}

/// The whole UI (owner, 2026-11-11, part 2b): every file of `src/ui/` and
/// `src/actions/` writes no word of its own: what the user reads comes from
/// the table. The files below hold text that is not for the user (a prompt for
/// the model, a page for the browser, OS and font names, the key names a
/// shortcut is written in) or is listed in `UNCONVERTED`.
#[test]
fn the_whole_ui_writes_no_words_of_its_own() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            let name = p.to_string_lossy().replace('\\', "/");
            if p.is_dir() {
                if !name.ends_with("/testing") {
                    walk(&p, out);
                }
            } else if p.extension().is_some_and(|x| x == "rs")
                && !EXEMPT_FILES.iter().any(|f| name.ends_with(f))
            {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    for root in UI_SOURCES {
        let root = std::path::Path::new(root);
        if root.is_file() {
            files.push(root.to_path_buf());
        } else {
            walk(root, &mut files);
        }
    }
    files.retain(|p| {
        let name = p.to_string_lossy().replace('\\', "/");
        !EXEMPT_FILES.iter().any(|f| name.ends_with(f))
    });
    let found = words_outside_the_table(&files);
    assert!(found.is_empty(), "words outside the table: {found:#?}");
}

/// The UI's files (what was `src/ui/` and `src/actions/` before the feature
/// folders): folders and single files.
const UI_SOURCES: &[&str] = &[
    "src/app",
    "src/features/circle/actions",
    "src/features/circle/screens",
    "src/features/circle/app",
    "src/shared/kit",
    "src/shared/theme.rs",
    "src/shared/touch.rs",
    "src/shared/platform/mod.rs",
    "src/shared/platform/monitor.rs",
    "src/shared/platform/shape.rs",
    "src/shared/platform/tray.rs",
    "src/shared/platform/windows.rs",
    "src/features/song/screens",
    "src/features/onboarding",
    "src/features/settings/mod.rs",
    "src/features/settings/model_list.rs",
    "src/features/settings/pages",
    "src/features/settings/previews",
    "src/features/settings/state.rs",
    "src/features/settings/window.rs",
    "src/features/ask_ai/screens",
    "src/features/ask_ai/app",
    "src/features/ask_ai/ask.rs",
    "src/features/text_reading/screens",
    "src/features/text_reading/app",
    "src/features/text_reading/text.rs",
    "src/features/live_translate/screens",
    "src/features/translate/screens",
    "src/features/translate/action.rs",
    "src/features/snip/screens",
    "src/features/snip/app",
    "src/features/snip/action.rs",
    "src/features/snip/snip_more.rs",
];

/// Files of the UI that hold no user-visible words, and why.
const EXEMPT_FILES: &[&str] = &[
    "kit/formula.rs", // font files
    // tests and their harness
    "/tests.rs",
    "/arch_tests.rs",
    "/frame_times.rs",
    "/snip_shots.rs",
    // the model's own prompts (English, sent to the provider), the AI setup steps
    "src/features/ask_ai/ask.rs",
    // the page the browser posts the picture from (no words), QR content tests
    "src/features/circle/actions/search_in_browser/page.rs",
    "src/features/circle/actions/qr.rs",
    // OS, window-class and font names; the tray icon's decode checks
    "src/shared/platform/shape.rs",
    "src/shared/platform/tray.rs",
    "src/shared/platform/mod.rs",
    "src/shared/platform/monitor.rs",
    "src/shared/platform/windows.rs",
    "src/shared/kit/text.rs",
    // TextMate scope names (syntax kinds, never shown)
    "src/shared/kit/code_colors.rs",
    // the look and theme names: ids and English fallbacks; Settings shows them from the table
    "src/shared/kit/looks.rs",
    "src/shared/kit/themes.rs",
    // the kit's English default words (tests): Settings always passes its own
    "src/shared/kit/hero.rs",
    // the installer's own window (its words are the Setup block of the table)
    "src/app/screens/setup/mod.rs",
];

/// The user-visible-looking literals of `files` (production code) that are
/// not in `NOT_UI`: two words or more, or one capitalised word.
fn words_outside_the_table(files: &[std::path::PathBuf]) -> Vec<String> {
    let words = |s: &str| {
        let letters = s.chars().filter(|c| c.is_alphabetic()).count();
        letters >= 2
            && (s
                .split(' ')
                .filter(|w| w.chars().any(char::is_alphabetic))
                .count()
                >= 2
                || s.starts_with(|c: char| c.is_uppercase()))
    };
    let mut found = Vec::new();
    for f in files {
        let name = f.to_string_lossy().replace('\\', "/");
        if name.ends_with("about.rs") {
            continue; // the credits stay English (legal attribution)
        }
        // (a Windows checkout has CRLF line ends: the split below must still find the test module)
        let src = std::fs::read_to_string(f).unwrap().replace("\r\n", "\n");
        // production code only: up to an inline test module
        let src = src
            .split("#[cfg(test)]\nmod tests {")
            .next()
            .unwrap()
            .split("#[cfg(test)]\npub(crate) mod tests {")
            .next()
            .unwrap()
            .split("#[cfg(test)]\npub(crate) mod tests {")
            .next()
            .unwrap()
            .split("\n#[test]\n")
            .next()
            .unwrap();
        for line in src.lines() {
            let l = line.trim_start();
            if l.starts_with("//") || l.starts_with("#[") || l.contains("log!(") {
                continue;
            }
            for lit in literals(l.split(" // ").next().unwrap_or(l)) {
                if words(&lit)
                    && !NOT_UI.contains(&lit.as_str())
                    && !UI_NOT_WORDS.contains(&lit.as_str())
                    && !is_key_chord(&lit)
                    && !UNCONVERTED.contains(&lit.as_str())
                    && !lit.starts_with("[opencircle]")
                {
                    found.push(format!("{name}: {lit:?}"));
                }
            }
        }
    }
    found
}

/// The string literals of a line.
/// A key-cap literal: key names and symbols joined by `+` (`Ctrl+Shift+S`, `Ctrl+=`,
/// `Shift+←↑→↓`): the only words a screen may write itself (Latin in every language).
fn is_key_chord(lit: &str) -> bool {
    const NAMES: [&str; 8] = [
        "Ctrl", "Shift", "Alt", "Delete", "Esc", "Enter", "Space", "Tab",
    ];
    lit.contains('+')
        && lit.split('+').all(|p| {
            NAMES.contains(&p) || p.chars().count() == 1 || p.chars().all(|c| "←↑→↓".contains(c))
        })
}

fn literals(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    let mut prev = ' ';
    while let Some(c) = chars.next() {
        if c == '"' && prev != '\'' {
            let mut s = String::new();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => {
                        chars.next();
                    }
                    '"' => break,
                    c => s.push(c),
                }
            }
            out.push(s);
        }
        prev = c;
    }
    out
}

/// Literals in the two screens that are not words for the user.
const NOT_UI: &[&str] = &[
    // D-Bus names the desktop's animation setting is asked by (`kit::motion`)
    "Read",
    "AnimationDurationFactor",
    // the OCR recognizers' ids (`ocr::models`), mapped to table keys
    "Arabic",
    "Cyrillic",
    "Chinese and Japanese",
    // build values, OS names, file magic, panics
    "CARGO_PKG_VERSION",
    "LANG",
    "OUT_DIR",
    "Windows",
    "Linux",
    "DKIF",
    "AV01",
    "KeyJob({})",
    "every section has a page",
    "every step has a page",
    "keep editing",
    // key names (a shortcut is written in Latin key names in every language)
    "Control",
    "Shift",
    "Alt",
    "Meta",
    "Super",
    "Fn",
    "CapsLock",
    "Key",
    "Digit",
    "Ctrl",
    "PrintScreen",
    "PrtSc",
    "Escape",
    "Esc",
    "Delete",
    "Backspace",
    "Space",
    // the CLI (frozen contract)
    "opencircle capture",
    "opencircle run {}",
    // "key: reason" problems: the reason shows under its row. They mirror the
    // config's own checks (src/config, English): translated with them, later
    "ai.provider: Choose a provider (the settings file couldn't be read)",
    "config: {e}",
    "ai.model: choose a model",
    "ai.base_url: enter your server's URL",
    "ai.base_url: {why}",
    // part 2a: service names, the file's formats and the window titles' ids
    "GitHub",
    "Hugging Face",
    "OpenRouter",
    "OpenCircle",
    "Ollama",
    "LM Studio",
    "Google",
    "language-search",
    "model-search",
    "auto",
    "detect language",
    "png",
    "jpg",
    "OpenCircle-{stamp}{suffix}.{ext}",
    "OpenCircle-{stamp}.{ext}",
    "OpenCircle-{infix}{stamp}",
    // numbers with their unit; a panic message; a test-only label
    "{done:.1} / {} MB",
    "ModelsJob({:?})",
    "just checked",
    "Auto",
];

/// Literals of the rest of the UI that are not words for the user: key names
/// and shortcuts (written in Latin key names in every language), the targets
/// of a hover chip (`Snip`'s ladder ids), the labels frame-time measurements
/// print, environment names, test-hook content, the model's prompts (English,
/// sent to the provider) and numbers with their unit.
const UI_NOT_WORDS: &[&str] = &[
    // key names and shortcuts
    "Enter",
    "Shift+Enter",
    "Ctrl+C",
    "Ctrl+S",
    "Ctrl+P",
    "Ctrl+Z",
    "Ctrl+Y",
    "Ctrl+O",
    "Ctrl+V",
    "Ctrl+[",
    "Ctrl+]",
    "Ctrl+-",
    "Ctrl+=",
    "Ctrl+0",
    "Ctrl+Enter",
    "Ctrl+Shift+Space",
    "RGB",
    // Latin technical / product names on a badge or chip
    "AI",
    "UI",
    "Google AI Mode",
    "OpenCircle AI",
    // measurements and format-only text
    "{px} px",
    "{w}×{h} px",
    "x {}  y {}",
    "{label} · {keys}",
    "rgb({r}, {g}, {b})",
    "{dx} × {dy} px",
    "{dx} × {dy} px · {} × {} at {at} %",
    "{len} px · Δx {dx} · Δy {dy}",
    "{n} px",
    "{n} px · {} at {at} %",
    " · {} at {at} %",
    "Step({} B)",
    "Crop({}x{})",
    // the info chip's target ids (the words drawn come from the table)
    "Element",
    "Window",
    "Screen",
    "Window: {t}",
    "Element: {what}",
    // frame-time measurement labels and internal states (logs, never drawn)
    "bar drag",
    "bar glide",
    "card drag",
    "card resize",
    "chat drag",
    "chat glide",
    "toolbar drag",
    "ruler drag",
    "snip drag",
    "snip area drag",
    "drag, screen at {:?}",
    "drag, starting screen",
    "colour picker",
    "a tool runs",
    "opening animation",
    "screen text ready",
    "first screen text",
    "still waiting",
    "live layer",
    "live pin",
    "beside the area",
    "moved beside the area",
    "over the area (kept out of captures)",
    "in the area's corner (left out: {cover:?})",
    "none (tray only)",
    "Ctrl+{letter}",
    // errors and panics that only reach the log
    "capture failed: no screenshot after {} s; try again",
    "no text found",
    "no monitor found",
    "an empty band",
    "no reader in tests",
    "the overlay's state changed while closed",
    "Windows OCR: a right-to-left language",
    "a Crop's buffer is width * height * 4 bytes",
    "a bundled PNG decodes",
    "the bundled tones decode",
    // OCR noise the screen-text reader filters out (Windows' activation watermark)
    "Activate Windows",
    "Go to Settings, now!",
    // environment variables and the pop-up helper's wire format
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "WAYLAND_SOCKET",
    "OPENCIRCLE_TEST_SHOT",
    "OPENCIRCLE_TEST_LIVE_SHOT",
    "OPENCIRCLE_TEST_DIR",
    "OPENCIRCLE_TEST_OPEN",
    "frame {} {} {} {} {} {} {} {height} {} {} {pw} {ph} {lw} {lh}",
    // test-hook content (`OPENCIRCLE_TEST_OPEN`)
    "Copied",
    "Couldn't save the picture",
    "## Fixes- [A crash](https://example.com) when the screen sleeps- Text selection on a second screen",
    // the model's prompts for a game-scene explanation (sent to the provider)
    "In this game scene, {} was translated as {}. Answer in the language ",
    "{target}: the meaning of the words, then ONE line on what they ",
];

/// Text in the UI's files that looks like words but is not for the user (it
/// is only logged, or is the settings file's own lines). The translate and
/// live backend's sentences, the share sheet's title, the model names in a
/// download question and the AI setup steps are all in the table now.
const UNCONVERTED: &[&str] = &[
    // logged only (`share::start`'s errors go to the log)
    "share: no share sheet on this platform yet",
    "share: no window",
    "share: {what}: {err}",
];

/// Every character the table's strings use has a glyph in the bundled fonts
/// (Noto Sans Arabic, KR and Bengali for their scripts, Inter for the Latin, the
/// accents and signs): a
/// missing one would fall to whatever face the OS has, unjoined or boxed.
#[test]
fn every_character_of_the_table_has_a_bundled_glyph() {
    let noto = ttf_parser::Face::parse(
        include_bytes!("../../../assets/fonts/NotoSansArabic.ttf"),
        0,
    )
    .unwrap();
    let inter =
        ttf_parser::Face::parse(include_bytes!("../../../assets/fonts/Inter.ttf"), 0).unwrap();
    let kr =
        ttf_parser::Face::parse(include_bytes!("../../../assets/fonts/NotoSansKR.ttf"), 0).unwrap();
    let bengali = ttf_parser::Face::parse(
        include_bytes!("../../../assets/fonts/NotoSansBengali.ttf"),
        0,
    )
    .unwrap();
    let mut missing = std::collections::BTreeSet::new();
    for text in TABLE.iter().flatten() {
        for c in text.chars() {
            let control = matches!(c, '\u{200F}' | '\u{2066}'..='\u{2069}') || c == '\n';
            let has = |f: &ttf_parser::Face| f.glyph_index(c).is_some();
            if !control && ![&noto, &inter, &kr, &bengali].into_iter().any(has) {
                missing.insert(c);
            }
        }
    }
    assert!(missing.is_empty(), "no glyph for {missing:?}");
}

/// The language names the pickers show (each language's own name and its
/// name in English and Arabic): which of them the bundled fonts (Noto Sans
/// Arabic, Inter) cover. A language not covered is drawn from the system's
/// fallback face in the app (and as a "missing glyph" box in the goldens, which
/// never read system fonts), so this list is a decision, not an accident:
/// adding a bundled face (or a language) changes it on purpose.
#[test]
fn the_language_names_the_pickers_show_are_covered_or_listed() {
    let noto = ttf_parser::Face::parse(
        include_bytes!("../../../assets/fonts/NotoSansArabic.ttf"),
        0,
    )
    .unwrap();
    let inter =
        ttf_parser::Face::parse(include_bytes!("../../../assets/fonts/Inter.ttf"), 0).unwrap();
    let kr =
        ttf_parser::Face::parse(include_bytes!("../../../assets/fonts/NotoSansKR.ttf"), 0).unwrap();
    let bengali = ttf_parser::Face::parse(
        include_bytes!("../../../assets/fonts/NotoSansBengali.ttf"),
        0,
    )
    .unwrap();
    let covered = |s: &str| {
        s.chars().all(|c| {
            matches!(c, '\u{200F}' | '\u{2066}'..='\u{2069}')
                || ([&noto, &inter, &kr, &bengali].iter()).any(|f| f.glyph_index(c).is_some())
        })
    };
    let mut uncovered = Vec::new();
    for l in crate::features::translate::lang::LANGUAGES {
        let names = [l.native, l.name, language_name_in(l.code, Lang::Ar)];
        if !names.iter().all(|n| covered(n)) {
            uncovered.push(l.code);
        }
    }
    uncovered.sort_unstable();
    // Latin, Arabic-script (Urdu, Persian included), Korean and Bangla names are
    // bundled; these
    // draw from the system's own fonts until a face is bundled for them
    assert_eq!(
        uncovered, UNCOVERED,
        "the bundled fonts' coverage of the language names changed"
    );
}

/// `code`'s name in `lang` (the table; the app's current language is restored).
fn language_name_in(code: &str, lang: Lang) -> &'static str {
    let was = current();
    set(lang);
    let name = language_name(code);
    set(was);
    name
}

/// Languages whose native name the bundled fonts don't cover (see above).
const UNCOVERED: &[&str] = &["he", "hi", "ja", "ru", "th", "uk", "vi", "zh", "zh-Hant"];

/// L-01: a config written by 1.0.0 (no App language) follows the language picked
/// at setup after the upgrade; an explicit App language stays.
#[test]
fn l01_an_upgraded_config_follows_its_language() {
    let picked = |code: &str| format!("[general]\nlanguage = \"{code}\"\n");
    let kept = "[general]\nlanguage = \"fr\"\napp_language = \"en\"\n";
    for (text, want) in [
        (picked("fr"), Lang::Fr),
        (picked("de"), Lang::De),
        (picked("pt"), Lang::Pt),
        (picked("es"), Lang::Es),
        (picked("ar"), Lang::Ar),
        (String::new(), Lang::En), // none picked: the OS's, English in tests
        (kept.into(), Lang::En),
    ] {
        let (config, _) = crate::shared::config::Config::parse(&text);
        assert_eq!(of_config(&config.general), want, "{text:?}");
    }
}

/// L-01: the OS's locale tag gives the app's language.
#[test]
fn l01_the_os_tag_gives_the_app_language() {
    for (raw, want) in [
        ("es_419.UTF-8", Lang::Es),
        ("de_AT.UTF-8", Lang::De),
        ("fr_CA", Lang::Fr),
        ("pt_PT.UTF-8", Lang::Pt),
        ("C", Lang::En),
        ("POSIX", Lang::En),
    ] {
        let tag = crate::shared::platform::sys::locale::clean(raw);
        let code = crate::features::translate::lang::yours(&tag);
        assert_eq!(Lang::of(code), Some(want), "{raw}");
    }
}

/// L-01: a translation keeps English's key names, named values (in order) and
/// line breaks.
#[test]
fn l01_key_names_and_line_breaks_match_english() {
    let shape = |s: &str| {
        // (Arabic glues "and", Korean its particles, onto a Latin key name:
        // their letters split words too, and so do Bengali's)
        let glued = |c| matches!(c, '\u{600}'..='\u{6FF}' | '\u{980}'..='\u{9FF}' | '\u{AC00}'..='\u{D7A3}');
        let words: Vec<&str> = s.split(|c: char| !c.is_alphabetic() || glued(c)).collect();
        let keys = ["Ctrl", "Shift", "Alt", "Esc", "PaddleOCR"]
            .map(|k| words.iter().filter(|w| **w == k).count());
        let named: Vec<&str> = (s.match_indices('{'))
            .filter_map(|(i, _)| {
                ["{date}", "{time}"]
                    .into_iter()
                    .find(|n| s[i..].starts_with(n))
            })
            .collect();
        (
            keys,
            named,
            s.matches('\n').count(),
            s.matches("Print Screen").count(),
        )
    };
    let mut bad = Vec::new();
    for (key, row) in KEYS.iter().zip(TABLE) {
        for lang in Lang::ALL {
            let (en, s) = (row[Lang::En as usize], row[lang as usize]);
            if shape(en) != shape(s) {
                bad.push(format!("{key} {}: {s:?}", lang.code()));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// L-01: the translate card's and "Already in" sentences are in every language,
/// with the language names written as that language writes them.
#[test]
fn l01_translate_errors_speak_the_app_language() {
    use crate::features::ask_ai::AiError;
    use crate::features::translate::screens::pill::failure_text;
    let errors = [
        AiError::AlreadyIn("en"),
        AiError::NoModel {
            source: "auto",
            target: "tr",
        },
        AiError::NoModel {
            source: "fr",
            target: "ja",
        },
        AiError::NotDownloaded {
            source: "en",
            target: "fr",
        },
    ];
    set(Lang::En);
    let english = errors.each_ref().map(failure_text);
    assert_eq!(english[0], "Already in English");
    assert!(english[1].starts_with("There is no local model into Turkish yet ("));
    for lang in Lang::ALL.into_iter().filter(|l| *l != Lang::En) {
        set(lang);
        for (e, en) in errors.iter().zip(&english) {
            let s = failure_text(e);
            assert_ne!(&s, en, "{lang:?}");
            assert!(!s.contains("local model") && !s.contains("English"), "{s}");
        }
    }
    set(Lang::Es);
    assert!(failure_text(&errors[0]).ends_with("inglés"));
    set(Lang::De);
    assert!(failure_text(&errors[0]).ends_with("Englisch"));
    set(Lang::En);
}

/// L-01: sizes use the language's unit and decimal mark.
#[test]
fn l01_sizes_are_written_as_the_language_writes_them() {
    for (lang, big, small) in [
        (Lang::En, "2.5 MB", "2 KB"),
        (Lang::Es, "2.5 MB", "2 KB"),
        (Lang::Fr, "2,5 Mo", "2 Ko"),
        (Lang::De, "2,5 MB", "2 KB"),
        (Lang::Pt, "2,5 MB", "2 KB"),
    ] {
        set(lang);
        assert_eq!(file_size(2_621_440), big, "{lang:?}");
        assert_eq!(file_size(1_500), small, "{lang:?}");
    }
    set(Lang::En);
}

/// L-01: a missing model names the user's own Translate key, or none.
#[test]
fn l01_the_download_hint_names_the_users_key() {
    use crate::features::ask_ai::AiError;
    use crate::shared::config::{Config, with_test_config};
    let missing = AiError::NotDownloaded {
        source: "en",
        target: "fr",
    };
    let mut cfg = Config::default();
    for q in cfg.quick_actions.iter_mut().filter(|q| !q.live) {
        if q.action == "translate" {
            q.shortcut = "Ctrl+Alt+Y".into();
        }
    }
    for lang in Lang::ALL {
        set(lang);
        let said = with_test_config(cfg.clone(), || missing.detail());
        assert!(said.contains("Ctrl+Alt+Y"), "{said}");
        let mut none = cfg.clone();
        none.quick_actions.clear();
        let said = with_test_config(none, || missing.detail());
        assert!(!said.contains("Alt+") && !said.contains("{}"), "{said}");
    }
    set(Lang::En);
}

/// L-01: Ask AI's own reasons are said in the app's language; a provider's words stay.
#[test]
fn l01_ask_ai_reasons_speak_the_app_language() {
    use crate::features::ask_ai::AiError;
    let ours = |s: S| AiError::NotConfigured(english(s).replace("{}", "xyz"));
    let reasons = [
        S::ai_why_browser,
        S::ai_why_invalid,
        S::ai_why_unreadable,
        S::ai_why_url,
        S::ai_why_plain,
        S::ai_why_server,
        S::ai_why_model,
        S::ai_why_provider,
        S::ai_why_key,
    ];
    for lang in Lang::ALL.into_iter().filter(|l| *l != Lang::En) {
        set(lang);
        for s in reasons {
            assert_ne!(
                ours(s).detail(),
                english(s).replace("{}", "xyz"),
                "{lang:?}"
            );
            assert!(!ours(s).detail().contains("{}"), "{lang:?}");
        }
        assert!(ours(S::ai_why_invalid).detail().contains("xyz"));
        let theirs = AiError::NotConfigured("model overloaded".into());
        assert_eq!(theirs.detail(), "model overloaded");
    }
    set(Lang::En);
}
