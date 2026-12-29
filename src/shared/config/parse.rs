//! Config text -> `Config`: validated field by field, a bad value takes its default
//! and adds a warning.

use serde::de::DeserializeOwned;
use toml::{Table, Value};

use super::*;

impl Config {
    /// Validate TOML text field by field.
    pub fn parse(text: &str) -> (Config, Vec<String>) {
        let mut w = Vec::new();
        let root: Table = match text.parse() {
            Ok(t) => t,
            Err(e) => {
                let line = e.to_string().lines().next().unwrap_or_default().to_string();
                return (
                    Self::unreadable(),
                    vec![format!(
                        "config is not valid TOML ({line}: {}); using defaults{AI_OFF}",
                        e.message()
                    )],
                );
            }
        };
        let d = Config::default();
        let mut c = Config {
            version: VERSION,
            ..d.clone()
        };

        if let Some(v) = root.get("version") {
            match v.as_integer() {
                Some(n) if (1..=VERSION as i64).contains(&n) => {}
                Some(n) if n > VERSION as i64 => w.push(format!(
                    "version: written by a newer OpenCircle (schema {n}); unknown keys are ignored and lost on save"
                )),
                _ => w.push(format!(
                    "version: expected 1 to {VERSION}; reading it as version {VERSION}"
                )),
            }
        }
        c.theme = get(&root, "", "theme", d.theme, &mut w);
        let widget_theme: WidgetTheme =
            get(&root, "", "widget_theme", WidgetTheme::Default, &mut w);
        c.glass_effect = get(&root, "", "glass_effect", d.glass_effect, &mut w);
        c.shortcut = get_checked(&root, "", "shortcut", d.shortcut, &mut w, |s: &String| {
            parse_shortcut(s).map(drop)
        });
        // The file's schema (missing = 1): older ones are carried forward below.
        let file_version = schema_of(&root);

        if let Some(t) = section(&root, "appearance", &mut w) {
            let (p, d) = ("appearance.", &d.appearance);
            let one_of = |ids: &'static [&str]| {
                move |s: &String| match ids.contains(&s.as_str()) {
                    true => Ok(()),
                    false => Err(format!("expected one of {}", ids.join(", "))),
                }
            };
            c.appearance.dark =
                get_checked(t, p, "dark", d.dark.clone(), &mut w, one_of(&DARK_THEMES));
            c.appearance.light = get_checked(
                t,
                p,
                "light",
                d.light.clone(),
                &mut w,
                one_of(&LIGHT_THEMES),
            );
            c.appearance.logo = get(t, p, "logo", d.logo, &mut w);
            c.appearance.hidden_previews = get(t, p, "hidden_previews", vec![], &mut w);
            c.appearance.button_groups = get(t, p, "button_groups", d.button_groups, &mut w);
            c.appearance.glass_solid = get_checked(
                t,
                p,
                "glass_solid",
                d.glass_solid,
                &mut w,
                within(GLASS_SOLID, " %"),
            );
            c.appearance.sidebar_names = get(t, p, "sidebar_names", d.sidebar_names, &mut w);
        } else if file_version < Some(4) {
            // Schema 4: the old widget theme becomes that mode's app theme.
            match widget_theme {
                WidgetTheme::Frost => c.appearance.light = "frost".into(),
                WidgetTheme::Graphite => c.appearance.dark = "graphite".into(),
                WidgetTheme::Default => {}
            }
        }

        if let Some(t) = section(&root, "general", &mut w) {
            c.general.default_action = get(
                t,
                "general.",
                "default_action",
                d.general.default_action,
                &mut w,
            );
            c.general.save_folder = get_checked(
                t,
                "general.",
                "save_folder",
                d.general.save_folder,
                &mut w,
                |s: &String| check_folder(s),
            );
            c.general.autostart = get(t, "general.", "autostart", d.general.autostart, &mut w);
            c.general.language = get_checked(
                t,
                "general.",
                "language",
                d.general.language,
                &mut w,
                |s: &String| match s.is_empty() {
                    true => Ok(()),
                    false => check_lang(s),
                },
            );
            c.general.app_language = get_checked(
                t,
                "general.",
                "app_language",
                d.general.app_language,
                &mut w,
                |s: &String| match s.as_str() {
                    "" | "en" | "ar" | "es" | "fr" | "de" | "pt" | "ko" | "bn" => Ok(()),
                    _ => Err("expected \"en\", \"ar\", \"es\", \"fr\", \"de\" or \"pt\"".into()),
                },
            );
            c.general.widget_size =
                get(t, "general.", "widget_size", d.general.widget_size, &mut w);
            c.general.touch_button = get(
                t,
                "general.",
                "touch_button",
                d.general.touch_button,
                &mut w,
            );
            c.general.touch_button_size = get(t, "general.", "touch_button_size", None, &mut w);
            c.general.touch_button_spot = get(t, "general.", "touch_button_spot", None, &mut w);
            c.general.shortcuts_taken_shown =
                get(t, "general.", "shortcuts_taken_shown", vec![], &mut w);
            c.general.pin_hint_seen = get(t, "general.", "pin_hint_seen", false, &mut w);
            c.general.ctrl_hint_seen = get(t, "general.", "ctrl_hint_seen", false, &mut w);
            c.general.onboarding_pending = get(t, "general.", "onboarding_pending", false, &mut w);
            c.general.folder_note = get(t, "general.", "folder_note", String::new(), &mut w);
        }
        // `[results]` (schema 1-2: the web view card's side and size) is ignored.
        if let Some(t) = section(&root, "bar", &mut w) {
            c.bar.anchor = get(t, "bar.", "anchor", d.bar.anchor, &mut w);
        }
        if let Some(t) = section(&root, "selection", &mut w) {
            let (p, d) = ("selection.", d.selection);
            c.selection.style = get(t, p, "style", d.style, &mut w);
            // `after` / `search_with` (schemas 1-10; nothing reads them) are
            // ignored like unknown keys: an old file loads without a warning.
            c.selection.text_reader = get(t, p, "text_reader", d.text_reader, &mut w);
        }
        if let Some(t) = section(&root, "look", &mut w) {
            c.look.theme = get(t, "look.", "theme", d.look.theme, &mut w);
            if let Some(custom) = sub_section(t, "look.", "custom", &mut w) {
                c.look.custom = read_look(custom, d.look.custom, &mut w);
            }
        }
        if let Some(t) = section(&root, "editor", &mut w) {
            let p = "editor.";
            c.editor.line_assist = get(t, p, "line_assist", d.editor.line_assist, &mut w);
            c.editor.tool = get_checked(t, p, "tool", None, &mut w, |t| match t {
                Some(crate::features::snip::annotate::Tool::Crop) => {
                    Err("crop is never remembered".into())
                }
                _ => Ok(()),
            });
            c.editor.colour =
                get_checked(t, p, "colour", None, &mut w, |s: &Option<String>| {
                    match s
                        .as_deref()
                        .is_none_or(|s| crate::features::snip::annotate::parse_hex(s).is_some())
                    {
                        true => Ok(()),
                        false => Err("expected #RRGGBB".into()),
                    }
                });
            // a bad entry is warned about and skipped; the others stay
            c.editor.recent = get::<Option<Vec<String>>>(t, p, "recent", None, &mut w).map(|l| {
                (l.into_iter())
                    .filter(|s| {
                        let ok = crate::features::snip::annotate::parse_hex(s).is_some();
                        if !ok {
                            w.push(format!("{p}recent: \"{s}\" is not #RRGGBB; skipped"));
                        }
                        ok
                    })
                    .collect()
            });
            c.editor.size = get(t, p, "size", None, &mut w);
            let in_range = within(TEXT_SIZE, " px");
            c.editor.text_size = get_checked(t, p, "text_size", None, &mut w, |n| {
                n.as_ref().map_or(Ok(()), &in_range)
            });
            c.editor.outline = get(t, p, "outline", None, &mut w);
            c.editor.fill = get(t, p, "fill", None, &mut w);
            c.editor.blur_size = get(t, p, "blur_size", None, &mut w);
            c.editor.blur_cell = get(t, p, "blur_cell", None, &mut w);
            c.editor.blur_style = get(t, p, "blur_style", None, &mut w);
            c.editor.blur_shape = get(t, p, "blur_shape", None, &mut w);
            c.editor.blur_custom = get(t, p, "blur_custom", None, &mut w);
            // Schema 14: the old written default (thin) is Medium now; other values stay.
            if file_version < Some(14)
                && c.editor.blur_cell == Some(crate::features::snip::annotate::Width::Thin)
            {
                c.editor.blur_cell = Some(crate::features::snip::annotate::Width::Medium);
            }
            let in_range = within(STROKE, " px");
            c.editor.stroke = get_checked(t, p, "stroke", None, &mut w, |n| {
                n.as_ref().map_or(Ok(()), &in_range)
            });
            c.editor.text_font = get(t, p, "text_font", None, &mut w);
            c.editor.text_bold = get(t, p, "text_bold", None, &mut w);
            c.editor.text_back = get(t, p, "text_back", None, &mut w);
            c.editor.group_tools = get_checked(t, p, "group_tools", None, &mut w, |g| {
                match g
                    .as_deref()
                    .is_none_or(crate::features::snip::annotate::Group::valid)
                {
                    true => Ok(()),
                    false => Err("expected one tool per toolbar group, in order".into()),
                }
            });
            c.editor.eraser = get_checked(t, p, "eraser", None, &mut w, |n: &Option<u8>| {
                n.map_or(Ok(()), |n| within(1..=64, " px")(&n))
            });
            c.editor.eraser_whole = get(t, p, "eraser_whole", None, &mut w);
            c.editor.pin_live = get(t, p, "pin_live", None, &mut w);
            c.editor.magnifier_outline = get(t, p, "magnifier_outline", None, &mut w);
            c.editor.magnifier_zoom = get_checked(
                t,
                p,
                "magnifier_zoom",
                None,
                &mut w,
                |n: &Option<u8>| match n
                    .is_none_or(crate::features::snip::annotate::magnifier::has_zoom)
                {
                    true => Ok(()),
                    false => Err("expected 2, 3 or 4".into()),
                },
            );
            c.editor.magnifier_shape = get(t, p, "magnifier_shape", None, &mut w);
        }
        if root.get("ai").is_some_and(|v| !v.is_table()) {
            w.push(format!("ai: expected a table; using defaults{AI_OFF}"));
            c.ai.provider = Provider::Unreadable;
        } else if let Some(t) = section(&root, "ai", &mut w) {
            c.ai.provider = Provider::read(t, &mut w);
            c.ai.base_url =
                get_checked(t, "ai.", "base_url", d.ai.base_url, &mut w, |s: &String| {
                    check_base_url(s)
                });
            c.ai.model = get_checked(t, "ai.", "model", d.ai.model, &mut w, |s: &String| {
                check_model(s)
            });
            c.ai.chat_zoom = get_checked(
                t,
                "ai.",
                "chat_zoom",
                d.ai.chat_zoom,
                &mut w,
                |z: &u16| match CHAT_ZOOM.contains(z) {
                    true => Ok(()),
                    false => Err(format!("expected one of {:?} (percent)", CHAT_ZOOM)),
                },
            );
            c.ai.web_search = get(t, "ai.", "web_search", d.ai.web_search, &mut w);
        }
        if let Some(t) = section(&root, "translate", &mut w) {
            c.translate.source = get_checked(
                t,
                "translate.",
                "source",
                d.translate.source,
                &mut w,
                |s: &String| match s.as_str() {
                    crate::features::translate::lang::AUTO => Ok(()),
                    s => check_lang(s).map_err(|e| format!("{e}, or \"auto\"")),
                },
            );
            c.translate.target = get_checked(
                t,
                "translate.",
                "target",
                d.translate.target,
                &mut w,
                |s: &String| check_lang(s),
            );
            c.translate.engine = get(t, "translate.", "engine", d.translate.engine, &mut w);
            c.translate.live_interval_ms = get_checked(
                t,
                "translate.",
                "live_interval_ms",
                d.translate.live_interval_ms,
                &mut w,
                |n: &u32| {
                    LIVE_INTERVAL_MS.contains(n).then_some(()).ok_or_else(|| {
                        format!(
                            "expected {} to {} milliseconds",
                            LIVE_INTERVAL_MS.start(),
                            LIVE_INTERVAL_MS.end()
                        )
                    })
                },
            );
            c.translate.live_note_shown = get(t, "translate.", "live_note_shown", false, &mut w);
            c.translate.whole_screen = get(t, "translate.", "whole_screen", false, &mut w);
            c.translate.glossary = get(t, "translate.", "glossary", String::new(), &mut w);
            for (key, slot) in [
                ("recent_sources", &mut c.translate.recent_sources),
                ("recent_targets", &mut c.translate.recent_targets),
            ] {
                *slot = get_checked(t, "translate.", key, vec![], &mut w, |v: &Vec<String>| {
                    v.iter().try_for_each(|s| check_lang(s))
                });
            }
        }
        if let Some(t) = section(&root, "song", &mut w) {
            c.song.source = get(t, "song.", "source", d.song.source, &mut w);
            c.song.history = get(t, "song.", "history", d.song.history, &mut w);
        }
        if let Some(t) = section(&root, "tips", &mut w) {
            c.tips.show = get(t, "tips.", "show", d.tips.show, &mut w);
            c.tips.seen = get(t, "tips.", "seen", d.tips.seen.clone(), &mut w);
        }
        if let Some(t) = section(&root, "chat", &mut w) {
            c.chat.stays_open = get(t, "chat.", "stays_open", d.chat.stays_open, &mut w);
            c.chat.keep_history = get(t, "chat.", "keep_history", d.chat.keep_history, &mut w);
        }
        if let Some(t) = section(&root, "studio", &mut w) {
            let (p, d) = ("studio.", &d.studio);
            let s = &mut c.studio;
            s.open_in = get(t, p, "open_in", d.open_in, &mut w);
            s.reopen_last = get(t, p, "reopen_last", d.reopen_last, &mut w);
            s.ask_unsaved = get(t, p, "ask_unsaved", d.ask_unsaved, &mut w);
            s.keep_unsaved = get(t, p, "keep_unsaved", d.keep_unsaved, &mut w);
            s.recent_files = get_checked(t, p, "recent_files", d.recent_files, &mut w, |n: &u8| {
                STUDIO_RECENT
                    .contains(n)
                    .then_some(())
                    .ok_or_else(|| "expected 0, 10 or 20".to_string())
            });
            s.folder = get_checked(t, p, "folder", d.folder.clone(), &mut w, |f: &String| {
                check_folder(f)
            });
            s.file_name = get_checked(
                t,
                p,
                "file_name",
                d.file_name.clone(),
                &mut w,
                |n: &String| check_file_name(n),
            );
            s.format = get(t, p, "format", d.format, &mut w);
            s.quality = get_checked(t, p, "quality", d.quality, &mut w, |n: &u8| {
                STUDIO_QUALITY
                    .contains(n)
                    .then_some(())
                    .ok_or_else(|| "expected 50 to 100".to_string())
            });
            s.ask_where = get(t, p, "ask_where", d.ask_where, &mut w);
            s.copy_path = get(t, p, "copy_path", d.copy_path, &mut w);
            s.ctrl_c_picture = get(t, p, "ctrl_c_picture", d.ctrl_c_picture, &mut w);
            s.paste_movable = get(t, p, "paste_movable", d.paste_movable, &mut w);
            s.grow_canvas = get(t, p, "grow_canvas", d.grow_canvas, &mut w);
            s.drag_type = get(t, p, "drag_type", d.drag_type, &mut w);
            s.snap = get(t, p, "snap", d.snap, &mut w);
            s.pixel_grid = get(t, p, "pixel_grid", d.pixel_grid, &mut w);
            s.background = get(t, p, "background", d.background, &mut w);
            s.zoom_on_open = get(t, p, "zoom_on_open", d.zoom_on_open, &mut w);
            s.wheel = get(t, p, "wheel", d.wheel, &mut w);
            s.theme = get_checked(t, p, "theme", d.theme.clone(), &mut w, |id: &String| {
                (id == STUDIO_THEME_FOLLOW
                    || DARK_THEMES.contains(&id.as_str())
                    || LIGHT_THEMES.contains(&id.as_str()))
                .then_some(())
                .ok_or_else(|| "expected \"follow\" or a theme id".to_string())
            });
            s.steps_side = get(t, p, "steps_side", d.steps_side, &mut w);
            s.steps_on_start = get(t, p, "steps_on_start", d.steps_on_start, &mut w);
            s.start_screen = get(t, p, "start_screen", d.start_screen, &mut w);
            // the user's own keys: a chord that is none is dropped (the default stays)
            let mut keys: std::collections::BTreeMap<String, String> =
                get(t, p, "shortcuts", Default::default(), &mut w);
            keys.retain(|id, chord| match canonical_chord(chord) {
                Some(c) => {
                    *chord = c;
                    true
                }
                None => {
                    w.push(format!("{p}shortcuts.{id}: \"{chord}\" is not a key chord"));
                    false
                }
            });
            s.shortcuts = keys;
        }
        if let Some(t) = section(&root, "update", &mut w) {
            c.update.auto = get(t, "update.", "auto", None, &mut w);
        }
        if let Some(t) = section(&root, "snip", &mut w) {
            let p = "snip.";
            c.snip.after = get(t, p, "after", d.snip.after, &mut w);
            c.snip.max_edge = get_checked(t, p, "max_edge", d.snip.max_edge, &mut w, |n: &u32| {
                (*n == 0 || MAX_EDGE.contains(n))
                    .then_some(())
                    .ok_or_else(|| {
                        format!(
                            "expected 0 (original) or {} to {} px",
                            MAX_EDGE.start(),
                            MAX_EDGE.end()
                        )
                    })
            });
            c.snip.format = get(t, p, "format", d.snip.format, &mut w);
            c.snip.save_original = get(t, p, "save_original", false, &mut w);
            c.snip.cursor = get(t, p, "cursor", false, &mut w);
            c.snip.history = get(t, p, "history", false, &mut w);
            c.snip.delay = get_checked(t, p, "delay", 0, &mut w, |n: &u8| {
                [0, 3, 5, 10]
                    .contains(n)
                    .then_some(())
                    .ok_or_else(|| "expected 0 (off), 3, 5 or 10 seconds".to_string())
            });
            c.snip.steps_spot = get(t, p, "steps_spot", None, &mut w);
            c.snip.long_max = get_checked(t, p, "long_max", d.snip.long_max, &mut w, |n: &u32| {
                (LONG_MAX.contains(n))
                    .then_some(())
                    .ok_or_else(|| "expected 5000 to 100000 px".to_string())
            });
            if let Some(r) = sub_section(t, p, "recording", &mut w) {
                let (p, d) = ("snip.recording.", d.snip.recording);
                c.snip.recording.sound_on = get(r, p, "sound_on", d.sound_on, &mut w);
                c.snip.recording.mic_on = get(r, p, "mic_on", d.mic_on, &mut w);
                c.snip.recording.mic_device = get(r, p, "mic_device", d.mic_device.clone(), &mut w);
                c.snip.recording.resolution = get(r, p, "resolution", d.resolution, &mut w);
                c.snip.recording.fps = get_checked(r, p, "fps", d.fps, &mut w, |n: &u32| {
                    [15, 24, 30, 60]
                        .contains(n)
                        .then_some(())
                        .ok_or_else(|| "expected 15, 24, 30 or 60 fps".to_string())
                });
                c.snip.recording.quality = get(r, p, "quality", d.quality, &mut w);
                c.snip.recording.show_cursor = get(r, p, "show_cursor", d.show_cursor, &mut w);
                c.snip.recording.countdown =
                    get_checked(r, p, "countdown", d.countdown, &mut w, |n: &u8| {
                        [0, 3, 5, 10]
                            .contains(n)
                            .then_some(())
                            .ok_or_else(|| "expected 0 (off), 3, 5 or 10 seconds".to_string())
                    });
                c.snip.recording.save_on_stop = get(r, p, "save_on_stop", d.save_on_stop, &mut w);
                c.snip.recording.video_folder = get(r, p, "video_folder", d.video_folder, &mut w);
                c.snip.recording.audio_folder = get(r, p, "audio_folder", d.audio_folder, &mut w);
            }
            if let Some(s) = sub_section(t, p, "studio", &mut w) {
                let (p, d) = ("snip.studio.", d.snip.studio);
                c.snip.studio.library = get(s, p, "library", d.library, &mut w);
                c.snip.studio.pinned = get(s, p, "pinned", d.pinned, &mut w);
                c.snip.studio.options = get(s, p, "options", d.options, &mut w);
                c.snip.studio.walk_transition = get_checked(
                    s,
                    p,
                    "walk_transition",
                    d.walk_transition,
                    &mut w,
                    |v| match *v < 6 {
                        true => Ok(()),
                        false => Err("0 to 5".into()),
                    },
                );
                c.snip.studio.walk_ms = get_checked(s, p, "walk_ms", d.walk_ms, &mut w, |v| {
                    WALK_MS
                        .contains(v)
                        .then_some(())
                        .ok_or_else(|| "300, 500 or 1000".to_string())
                });
                c.snip.studio.hint_seen = get(s, p, "hint_seen", d.hint_seen, &mut w);
                c.snip.studio.walk_format =
                    get_checked(s, p, "walk_format", d.walk_format, &mut w, |v| {
                        match *v < 3 {
                            true => Ok(()),
                            false => Err("0, 1 or 2".into()),
                        }
                    });
                c.snip.studio.ui_zoom = get_checked(
                    s,
                    p,
                    "ui_zoom",
                    d.ui_zoom,
                    &mut w,
                    |z: &u16| match CHAT_ZOOM.contains(z) {
                        true => Ok(()),
                        false => Err(format!("expected one of {:?} (percent)", CHAT_ZOOM)),
                    },
                );
            }
        }
        // `[labs] online`: read only for schema 13's engine step
        let mut labs_online = false;
        if let Some(t) = section(&root, "labs", &mut w) {
            let (p, d) = ("labs.", d.labs);
            // `snip` / `editor` (Snip's switches until 0.1.2) are ignored since schema 9.
            c.labs.song = get(t, p, "song", d.song, &mut w);
            // `pins` (Live pin's switch) too, since schema 19: on for everyone (S-13).
            c.labs.live = get(t, p, "live", d.live, &mut w);
            // `online` (Online translation's switch until 0.3.0): the engine is a
            // normal choice now; the switch only decides schema 13's step below.
            labs_online = get(t, p, "online", false, &mut w);
        }
        // Schema 6: "copy" (copy and close, a toast) is gone; a pick always shows
        // the Snip toolbar, so it reads as "both" (`SnipAfter`'s alias).
        // Schema 10: a pick copies nothing by default; every stored "both" (0.1.3
        // wrote the old default, so a choice can't be told apart) moves to "editor".
        if file_version < Some(10) && c.snip.after == SnipAfter::Both {
            c.snip.after = SnipAfter::Editor;
        }
        // Schema 7: Copy and Save keep the original size by default; the old
        // default (1568) moves to Original once, any other choice stays.
        if file_version < Some(7) && c.snip.max_edge == 1568 {
            c.snip.max_edge = 0;
        }
        if let Some(v) = root.get("quick_actions") {
            c.quick_actions = parse_quick_actions(v, &mut w);
            // Schema 9: Snip has one shortcut (owner, 2026-10-31); the window and
            // full-screen snip entries (never shown nor bound since) are dropped.
            c.quick_actions.retain(|q| {
                !(q.action == "snip" && matches!(q.target, Target::Window | Target::FullScreen))
            });
            // Schema 8: Snip's old default key (Print Screen) moves to Alt+A, once,
            // unless Alt+A is already someone's; a user's own key stays.
            let taken = |k: &str| {
                c.quick_actions
                    .iter()
                    .any(|q| q.shortcut.eq_ignore_ascii_case(k))
            };
            if file_version < Some(8) && !taken("Alt+A") && c.shortcut != "Alt+A" {
                for q in &mut c.quick_actions {
                    if q.action == "snip"
                        && q.target == Target::Circle
                        && q.shortcut == "PrintScreen"
                    {
                        q.shortcut = "Alt+A".into();
                    }
                }
            }
        }
        // Schema 13: Online left Labs. With its switch off the file translated
        // locally, so it stays Local (no text goes to Google unasked).
        if file_version < Some(13) && c.translate.engine == Engine::Online && !labs_online {
            c.translate.engine = Engine::Offline;
        }
        // Schema 12: Translate / Live translate leave the browsers' Ctrl+Shift+T / L for
        // Alt+Shift+T / L (owner, 2026-11-14), once, unless the new key is taken;
        // a user's own key stays.
        if file_version < Some(12) {
            for (old, new, live) in [
                ("Ctrl+Shift+T", "Alt+Shift+T", false),
                ("Ctrl+Shift+L", "Alt+Shift+L", true),
            ] {
                if c.quick_actions
                    .iter()
                    .any(|q| q.shortcut.eq_ignore_ascii_case(new))
                {
                    continue;
                }
                for q in &mut c.quick_actions {
                    if q.action == "translate"
                        && q.target == Target::FullScreen
                        && q.live == live
                        && q.shortcut == old
                    {
                        q.shortcut = new.into();
                    }
                }
            }
        }
        // Schema 15 (F11): one Picture size (Save followed `save_original`; it
        // now follows `max_edge` like Copy: an Original Save makes both Original)
        // and one Save folder (General's; Studio's own moves there if General's
        // is empty).
        if file_version < Some(15) {
            if c.snip.save_original {
                c.snip.max_edge = 0;
            }
            c.snip.save_original = false;
            let studio = std::mem::take(&mut c.studio.folder);
            if c.general.save_folder.is_empty() {
                c.general.save_folder = studio;
            } else if !studio.is_empty() && studio != c.general.save_folder {
                // Studio's own folder is replaced: Settings > General says so once
                c.general.folder_note = studio;
            }
        }
        // Schema 16 (W123): the Studio's Steps panel is a slider, closed by default. The old
        // default `steps_on_start = true` (written whole with the [studio] section by any
        // change of a preference) would open it over the canvas at every start: it moves to
        // false once. A user who wants it open now pins it (remembered).
        if file_version < Some(16) {
            c.studio.steps_on_start = false;
        }
        // Schema 17: the recording keys (v0.6.0) join a file that has none, by the one place that
        // adds new actions (`add_quick_actions`; a chord someone else holds is not taken).
        if file_version < Some(17) {
            c.add_quick_actions(|a| matches!(a, QuickId::RecordVideo | QuickId::RecordAudio));
        }
        // Schema 18: "Save full screen" (#171) joins the same way.
        if file_version < Some(18) {
            c.add_quick_actions(|a| *a == QuickId::Save);
        }
        // Schema 19: the Quick button's shortcut (S-08), the same way.
        if file_version < Some(19) {
            c.add_quick_actions(|a| *a == QuickId::QuickButton);
        }
        // Schema 4: translate is on-device unless the user chose AI for it.
        // Before, "ai" was the default and only ever ran with an API provider
        // (the browser one fell back to on-device); kept that way, picking a
        // chat provider later would start sending page text to it.
        if file_version < Some(4)
            && !matches!(
                c.ai.provider,
                Provider::Anthropic | Provider::OpenaiCompatible
            )
        {
            c.translate.engine = Engine::Offline;
        }

        // One physical shortcut = one job: the first user of a combination keeps it.
        let mut taken: HashSet<HotKey> = HashSet::new();
        taken.insert(parse_shortcut(&c.shortcut).expect("validated above"));
        for qa in &mut c.quick_actions {
            if let Ok(hk) = parse_shortcut(&qa.shortcut)
                && !taken.insert(hk)
            {
                w.push(format!(
                    "quick_actions: \"{}\" is already used; \"{}\" is left unbound",
                    qa.shortcut, qa.action
                ));
                qa.shortcut.clear();
            }
        }
        (c, w)
    }
}

pub(super) fn section<'a>(root: &'a Table, name: &str, w: &mut Vec<String>) -> Option<&'a Table> {
    sub_section(root, "", name, w)
}

pub(super) fn sub_section<'a>(
    t: &'a Table,
    prefix: &str,
    name: &str,
    w: &mut Vec<String>,
) -> Option<&'a Table> {
    match t.get(name)? {
        Value::Table(t) => Some(t),
        _ => {
            w.push(format!("{prefix}{name}: expected a table; using defaults"));
            None
        }
    }
}

/// `n` is in `range` (`unit` names it in the warning).
pub(super) fn within(
    range: std::ops::RangeInclusive<u8>,
    unit: &'static str,
) -> impl Fn(&u8) -> Result<(), String> {
    move |n| {
        (range.contains(n))
            .then_some(())
            .ok_or_else(|| format!("expected {} to {}{unit}", range.start(), range.end()))
    }
}

pub(super) fn get<T: DeserializeOwned>(
    t: &Table,
    prefix: &str,
    key: &str,
    default: T,
    w: &mut Vec<String>,
) -> T {
    get_checked(t, prefix, key, default, w, |_| Ok(()))
}

pub(super) fn get_checked<T: DeserializeOwned>(
    t: &Table,
    prefix: &str,
    key: &str,
    default: T,
    w: &mut Vec<String>,
    check: impl Fn(&T) -> Result<(), String>,
) -> T {
    let Some(v) = t.get(key) else { return default };
    match v
        .clone()
        .try_into::<T>()
        .map_err(|e| e.message().to_string())
        .and_then(|x| check(&x).map(|()| x))
    {
        Ok(x) => x,
        Err(why) => {
            w.push(format!("{prefix}{key}: {why}; using the default"));
            default
        }
    }
}

pub(super) fn check_base_url(s: &str) -> Result<(), String> {
    let ok = s.is_empty()
        || ((s.starts_with("http://") || s.starts_with("https://"))
            && !s.contains(char::is_whitespace));
    ok.then_some(())
        .ok_or_else(|| "expected empty or an http(s):// URL".into())
}

/// Empty (system choice) or an absolute path; it need not exist (checked on use).
pub(super) fn check_folder(s: &str) -> Result<(), String> {
    (s.is_empty() || Path::new(s).is_absolute())
        .then_some(())
        .ok_or_else(|| "expected empty or an absolute folder path".into())
}

/// A file name pattern: not empty, none of the characters Windows refuses in a name.
pub(super) fn check_file_name(s: &str) -> Result<(), String> {
    (!s.trim().is_empty() && !s.contains([':', '*', '?', '"', '<', '>', '|', '/', '\\']))
        .then_some(())
        .ok_or_else(|| {
            "expected a file name that is not empty and has none of : * ? \" < > | / \\".into()
        })
}

pub(super) fn check_model(s: &str) -> Result<(), String> {
    let ok = s.len() <= 200 && !s.contains(char::is_whitespace);
    ok.then_some(())
        .ok_or_else(|| "expected a model id without spaces".into())
}

/// "ar", "en", "pt-BR", "zh-Hant": 2-3 letters, then `-` parts of 2-8 alphanumerics.
pub(super) fn check_lang(s: &str) -> Result<(), String> {
    let mut parts = s.split('-');
    let first = parts.next().unwrap_or_default();
    let ok = (2..=3).contains(&first.len())
        && first.chars().all(|c| c.is_ascii_alphabetic())
        && parts
            .all(|p| (2..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()));
    ok.then_some(())
        .ok_or_else(|| "expected a language code like \"ar\" or \"pt-BR\"".into())
}

pub(super) fn parse_quick_actions(v: &Value, w: &mut Vec<String>) -> Vec<QuickAction> {
    let Some(items) = v.as_array() else {
        w.push("quick_actions: expected a list of tables; using the defaults".into());
        return Config::default().quick_actions;
    };
    let mut out = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let Some(t) = item.as_table() else {
            w.push(format!(
                "quick_actions[{i}]: expected a table; entry skipped"
            ));
            continue;
        };
        let prefix = format!("quick_actions[{i}].");
        let action: String = get_checked(t, &prefix, "action", String::new(), w, |s: &String| {
            let ok = !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
            ok.then_some(())
                .ok_or_else(|| "expected an action id like \"ai_explain\"".into())
        });
        if action.is_empty() {
            w.push(format!(
                "quick_actions[{i}]: no valid action; entry skipped"
            ));
            continue;
        }
        // Empty or invalid shortcut = unbound (never guess a binding).
        let shortcut = get_checked(t, &prefix, "shortcut", String::new(), w, |s: &String| {
            if s.is_empty() {
                Ok(())
            } else {
                parse_shortcut(s).map(drop)
            }
        });
        out.push(QuickAction {
            action: QuickId::from_name(&action),
            shortcut,
            target: get(t, &prefix, "target", Target::FullScreen, w),
            live: get(t, &prefix, "live", false, w),
        });
    }
    out
}

/// The schema a file says it has (missing = 1). A version that is no number from 1 is
/// unknown: read as the current schema, so no migration runs over values the user chose
/// (`load_from` keeps a copy of the file).
fn schema_of(root: &Table) -> Option<i64> {
    match root.get("version").map(Value::as_integer) {
        None => Some(1),
        Some(Some(n)) if n >= 1 => Some(n),
        Some(_) => Some(VERSION as i64),
    }
}

/// fuzz064: hostile config text never panics, and what `parse` returns survives the writer.
#[cfg(test)]
mod fuzz064 {
    use super::*;
    use crate::shared::fuzz_kit::fuzz;

    fn seed() -> String {
        toml::to_string_pretty(&Config::default()).unwrap()
    }

    #[test]
    fn fuzz_config_parse_never_panics_and_round_trips() {
        let s = seed();
        let old = "version = 1\n[general]\nlanguage = \"ar\"\n[hotkeys]\ncapture = \"Ctrl+Shift+Space\"\n";
        fuzz(
            "config",
            &[s.as_bytes(), old.as_bytes()],
            &[
                b"version = ",
                b"[ai]\n",
                b"= 1e999\n",
                b"= -9223372036854775808\n",
                b"= [[]]\n",
                b"= {}\n",
                b"= \"\"\n",
                b"= nan\n",
                b"= inf\n",
            ],
            |b| {
                let (c, w) = Config::parse(&String::from_utf8_lossy(b));
                // not TOML at all: `unreadable()` refuses to be written on purpose
                if w.first()
                    .is_some_and(|w| w.starts_with("config is not valid TOML"))
                {
                    return;
                }
                let text = toml::to_string_pretty(&c).expect("a parsed config always writes");
                // (a refused provider is kept and warns again on purpose: AI stays off)
                let (back, _) = Config::parse(&text);
                assert_eq!(back, c, "written config reads back different");
            },
        );
    }
}
