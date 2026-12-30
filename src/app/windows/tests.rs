use super::*;
use crate::shared::kit::motion;
use crate::shared::kit::testing::shot;
use crate::shared::secrets::{AiKey, Secret, SecretsError};

struct NoKeys;
impl crate::shared::secrets::KeyStore for NoKeys {
    fn is_set(&self, _: AiKey) -> Result<bool, SecretsError> {
        Ok(false)
    }
    fn read(&self, _: AiKey) -> Result<Option<Secret>, SecretsError> {
        Ok(None)
    }
    fn set(&self, _: AiKey, _: &Secret) -> Result<(), SecretsError> {
        Ok(())
    }
    fn delete(&self, _: AiKey) -> Result<(), SecretsError> {
        Ok(())
    }
}

/// No tray: a window opens (Settings; the onboarding while it is open, never both).
#[test]
fn with_no_tray_a_window_opens() {
    let mut windows = Windows::default();
    let _ = windows.open_main();
    assert!(windows.settings.is_some() && windows.onboarding.is_none());
    let mut first_run = Windows::default();
    let _ = first_run.open(Kind::Onboarding);
    let _ = first_run.open_main();
    assert!(first_run.onboarding.is_some() && first_run.settings.is_none());
}

fn settings_state() -> settings::State {
    settings::State::new(Config::default(), vec![], None, Box::new(NoKeys))
}

/// While a shortcut field records, the app's own shortcuts are held off
/// (Ctrl+Shift+X opened the overlay instead of being recorded); back on
/// when it stops: Esc, a key set, or the window closed mid-recording.
#[test]
fn global_shortcuts_are_held_off_while_a_shortcut_field_records() {
    use settings::{Chord, Slot};
    let key = |key: &str, ctrl: bool| {
        let chord = Chord {
            ctrl,
            alt: false,
            shift: ctrl,
            logo: false,
            key: key.into(),
        };
        Msg::Settings(settings::Message::Key(chord))
    };
    let record = Msg::Settings(settings::Message::Record(Slot::Capture));
    let mut windows = Windows::default();
    let id = window::Id::unique();
    windows.settings = Some((id, settings_state()));
    assert!(!crate::shared::platform::hotkey::suspended());
    let _ = windows.update(record.clone());
    assert!(
        crate::shared::platform::hotkey::suspended(),
        "recording: held off"
    );
    let _ = windows.update(key("Escape", false));
    assert!(
        !crate::shared::platform::hotkey::suspended(),
        "Esc: back on"
    );
    let _ = windows.update(record.clone());
    let _ = windows.update(key("KeyK", true));
    assert!(
        !crate::shared::platform::hotkey::suspended(),
        "a key set: back on"
    );
    let _ = windows.update(record);
    assert!(crate::shared::platform::hotkey::suspended());
    let _ = windows.update(Msg::Closed(id));
    assert!(
        !crate::shared::platform::hotkey::suspended(),
        "the window closed: back on"
    );
}

#[test]
fn a_saved_config_takes_effect_even_when_the_settings_window_is_gone() {
    let dir = std::env::temp_dir().join(format!("oc-win-write-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut state = settings::State::new(
        Config::default(),
        vec![],
        Some(dir.join("config.toml")),
        Box::new(NoKeys),
    );
    settings::update(
        &mut state,
        settings::Message::Theme(crate::shared::config::Theme::Dark),
    );
    let settings::Outcome::Write(w) = settings::update(&mut state, settings::Message::Save) else {
        panic!("no write")
    };
    let done = w.run();
    drop(state); // the window closed while the write ran
    let mut windows = Windows::default();
    let _ = windows.update(Msg::Settings(settings::Message::Written(done)));
    assert_eq!(config::current().theme, crate::shared::config::Theme::Dark);
    config::set_current(Config::default());
    theme::apply(crate::shared::config::Theme::System);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Another colour theme goes over softly (owner, 2026-12-25): a picture of Settings first, then the
/// change with the fade; its pictures are freed after it. A pick of the theme it has, and reduced
/// motion, change at once.
#[test]
fn another_theme_fades_settings_over() {
    use crate::shared::config::Theme;
    crate::shared::kit::motion::set_reduced(false);
    let mut windows = Windows::default();
    let id = window::Id::unique();
    windows.settings = Some((id, settings_state()));
    let has = |w: &Windows| w.settings.as_ref().unwrap().1.draft().theme;
    let (was, to) = (has(&windows), Theme::Light);
    assert_ne!(was, to);
    let msg = settings::Message::Theme(to);
    let _ = windows.update(Msg::Settings(msg.clone()));
    assert_eq!(has(&windows), was, "its picture first");
    let shot = window::Screenshot::new(vec![0u8; 4], Size::new(1, 1), 1.0);
    let _ = windows.update(Msg::Restyle(id, shot, Box::new(msg.clone())));
    assert!(has(&windows) == to && windows.restyle.is_some());
    assert!(!windows.fades(&msg), "the theme it has");
    let _ = windows.update(Msg::Restyled(windows.restyles - 1));
    assert!(windows.restyle.is_some(), "an earlier change's end");
    let _ = windows.update(Msg::Restyled(windows.restyles));
    assert!(windows.restyle.is_none());
    crate::shared::kit::motion::set_reduced(true);
    let _ = windows.update(Msg::Settings(settings::Message::Theme(was)));
    assert_eq!(has(&windows), was, "at once");
    crate::shared::kit::motion::set_reduced(false);
    theme::apply(Theme::System);
}

/// Closing Settings mid-preview drops its state: the clock (its
/// subscription) stops and the preview's memory is freed.
#[test]
fn closing_settings_stops_a_playing_preview() {
    let mut windows = Windows::default();
    let id = window::Id::unique();
    windows.settings = Some((id, settings_state()));
    let section = settings::Message::Section(settings::Section::Translate);
    let _ = windows.update(Msg::Settings(section.clone()));
    // (its picture first, then the page)
    let shot = window::Screenshot::new(vec![0u8; 4], Size::new(1, 1), 1.0);
    let _ = windows.update(Msg::Turn(shot, Box::new(section)));
    assert!(
        windows
            .settings
            .as_ref()
            .is_some_and(|(_, s)| s.animating())
    );
    let _ = windows.update(Msg::Closed(id));
    assert!(windows.settings.is_none());
}

/// F-03: About's glow texture does not outlive the Settings window.
#[test]
fn f03_closing_settings_frees_the_glow_picture() {
    use crate::shared::kit::glow;
    let mut windows = Windows::default();
    let id = window::Id::unique();
    windows.settings = Some((id, settings_state()));
    let _ = glow::glow::<()>(iced::Color::WHITE, iced::Color::BLACK);
    assert!(glow::cached());
    let _ = windows.update(Msg::Closed(id));
    assert!(!glow::cached());
}

#[test]
fn one_settings_window_at_a_time() {
    let mut windows = Windows::default();
    assert_eq!(windows.id(Kind::Settings), None);
    let id = window::Id::unique();
    windows.settings = Some((id, settings_state()));
    // A second request focuses the open window: same id, state kept.
    let _ = windows.open(Kind::Settings);
    assert_eq!(windows.id(Kind::Settings), Some(id));
    assert_eq!(windows.title(id), "OpenCircle");
    assert!(windows.view(id).is_some());
    assert!(windows.view(window::Id::unique()).is_none());
    assert_eq!(windows.id(Kind::Onboarding), None);
}

#[test]
fn the_permission_prompt_closes_once_allowed() {
    let mut windows = Windows::default();
    let _ = windows.open(Kind::Permission);
    let id = windows.id(Kind::Permission).unwrap();
    assert_eq!(windows.title(id), "OpenCircle needs screenshot permission");
    assert!(windows.view(id).is_some());
    let _ = windows.update(Msg::Permission(onboarding::Message::Allow));
    let refused = Err(crate::shared::platform::capture::CaptureError::Refused(
        "refused by the desktop".into(),
    ));
    let _ = windows.update(Msg::Permission(onboarding::Message::Allowed(refused)));
    assert_eq!(windows.id(Kind::Permission), Some(id), "stays to try again");
    let _ = windows.update(Msg::Permission(onboarding::Message::Allow));
    let _ = windows.update(Msg::Permission(onboarding::Message::Allowed(Ok(()))));
    assert_eq!(windows.id(Kind::Permission), None);
}

/// The four normal windows, opened: (Settings, onboarding, the permission prompt, the Studio).
fn normal_windows() -> (Windows, [window::Id; 4]) {
    let mut windows = Windows::default();
    let _ = windows.open(Kind::Settings);
    let _ = windows.open(Kind::Onboarding);
    let _ = windows.open(Kind::Permission);
    let _ = windows.open(Kind::Studio);
    let ids = [
        Kind::Settings,
        Kind::Onboarding,
        Kind::Permission,
        Kind::Studio,
    ]
    .map(|k| windows.id(k).expect("opened"));
    (windows, ids)
}

/// F2 (v0.6.3 review): every window that `normal_at` opens, not only Settings, is lifted off the
/// row Windows cuts; by 1 PHYSICAL px at the window's own scale (150 %, 200 %), 0 maximised, 0 off Windows.
#[test]
fn every_normal_window_is_lifted_one_physical_px_in_its_own_scale() {
    let (mut windows, ids) = normal_windows();
    for id in ids {
        for (scale, logical) in [(1.0, 1.0), (1.5, 2.0 / 3.0), (2.0, 0.5)] {
            let _ = windows.update(Msg::Rescaled(id, scale));
            assert!((windows.lift(id, true) - logical).abs() < 1e-6, "{scale}");
            assert_eq!(windows.lift(id, false), 0.0, "not on Windows");
        }
        let _ = windows.update(Msg::Maximised(id, true));
        assert_eq!(windows.lift(id, true), 0.0, "maximised");
    }
    // each window has its OWN scale (per-monitor DPI)
    for id in ids {
        let _ = windows.update(Msg::Maximised(id, false));
    }
    let _ = windows.update(Msg::Rescaled(ids[0], 2.0));
    let _ = windows.update(Msg::Rescaled(ids[1], 1.0));
    assert_eq!(windows.lift(ids[0], true), 0.5);
    assert_eq!(windows.lift(ids[1], true), 1.0);
    assert_eq!(
        windows.lift(window::Id::unique(), true),
        0.0,
        "not a normal window"
    );
}

/// F2: the view itself moves up (a window at scale 0.5 hangs 2 logical px: its last 2 rows differ).
#[test]
fn every_normal_window_view_is_drawn_above_the_cut_row() {
    let (mut windows, ids) = normal_windows();
    for id in ids {
        let _ = windows.update(Msg::Rescaled(id, 0.5));
        let draw = |on| shot::render(windows.view_cut(id, on).unwrap(), 300, 200);
        let (cut, whole) = (draw(true), draw(false));
        let last = 199 * 300 * 4..;
        assert_ne!(cut[last.clone()], whole[last], "{id:?}: nothing lifted");
    }
}

#[test]
fn closing_frees_the_state() {
    let mut windows = Windows::default();
    let (id, other) = (window::Id::unique(), window::Id::unique());
    windows.settings = Some((id, settings_state()));
    let _ = windows.update(Msg::Closed(other)); // the overlay or a stranger
    assert_eq!(windows.id(Kind::Settings), Some(id));
    let _ = windows.update(Msg::Closed(id));
    assert_eq!(windows.id(Kind::Settings), None);
    assert!(windows.view(id).is_none());
}

/// A `w`x`h` picture with a diagonal gradient and a dark frame (never the Active Look's colours), so a render shows it.
fn picture(w: u32, h: u32) -> Crop {
    let rgba = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let edge = x < 6 || y < 6 || x >= w - 6 || y >= h - 6;
            if edge {
                [20, 40, 120, 255]
            } else {
                [(x * 255 / w) as u8, (y * 255 / h) as u8, 160, 255]
            }
        })
        .collect();
    Crop {
        width: w,
        height: h,
        rgba,
    }
}

/// Our floating windows with a strip, a pin, a pill and the update card open.
fn floating_windows() -> (Windows, window::Id, window::Id) {
    let mut windows = Windows::default();
    let _ = windows.pin(picture(200, 100), None, 1.0);
    let monitor = platform::monitor::Place {
        origin: (0, 0),
        px: (1920, 1080),
        scale: 1.0,
    };
    let strip = window::Id::unique();
    windows.steps = Some((Some(strip), Strip::new(monitor, [0.0; 4], false)));
    let _ = windows.toast("Copied", true, None, 1000);
    let card = update_card::Card::preview("9.9.9", "notes", "https://example.invalid");
    let _ = windows.update_card(card);
    let pill = update_pill::Pill::new(update_pill::Kind::Updating);
    let _ = windows.update_pill(Some(pill));
    let pin = windows.pins[0].id;
    (windows, pin, strip)
}

/// Wayland can't hide a window: for a grab our floating windows close (their
/// state kept: an OS "closed" for them drops nothing) and open again after it,
/// the pill for good. Only for that capture's end, or any (`None`). The
/// update's card and pill stay: they show in captures (owner, 2026-11-10).
#[test]
fn where_windows_cant_hide_a_grab_closes_our_floating_ones_and_opens_them_again() {
    let (mut windows, pin, strip) = floating_windows();
    assert!(windows.leave_frame_as(7, false, false).is_some());
    assert!(windows.pins.is_empty() && windows.toasts.is_empty());
    assert!(windows.steps_window().is_none());
    assert!(windows.update_card.is_some() && windows.update_pill.is_some());
    let _ = windows.update(Msg::Closed(pin));
    let _ = windows.update(Msg::Closed(strip));
    assert!(windows.steps.is_some(), "the strip's steps stay");
    assert!(
        windows.leave_frame_as(8, false, false).is_none(),
        "out already"
    );
    let _ = windows.back_in_frame(Some(7));
    assert!(windows.out.is_some(), "capture 8's now");
    let _ = windows.back_in_frame(Some(8));
    assert!(windows.out.is_none());
    let back = pin_ids(&windows);
    assert_eq!(back.len(), 1);
    assert!(
        back[0] != pin && windows.view(back[0]).is_some(),
        "a new window"
    );
    assert!(windows.steps_window().is_some_and(|id| id != strip));
    assert!(windows.update_card.is_some());
    assert!(windows.toasts.is_empty(), "a pill doesn't come back");
    assert!(windows.leave_frame_as(9, false, false).is_some(), "again");
    let _ = windows.back_in_frame(None);
    assert_eq!(pin_ids(&windows).len(), 1);
}

/// Where windows hide (X11) they hide for the grab, and show again as they
/// are; with none open the grab doesn't wait.
#[test]
fn where_windows_hide_a_grab_hides_our_floating_ones() {
    let (mut windows, pin, strip) = floating_windows();
    assert!(windows.leave_frame_as(1, true, false).is_some());
    let hidden = &windows.out.as_ref().unwrap().hidden;
    for id in [pin, strip] {
        assert!(hidden.contains(&id));
    }
    assert_eq!(pin_ids(&windows), [pin], "kept as it is");
    assert!(windows.toasts.is_empty(), "the pill went");
    let _ = windows.back_in_frame(Some(1));
    assert!(windows.out.is_none());
    assert_eq!(windows.steps_window(), Some(strip));
    assert!(Windows::default().leave_frame_as(2, true, false).is_none());
    assert!(Windows::default().leave_frame_as(2, false, false).is_none());
}

/// K7-2 (G10): the failure card is out of a Linux grab like the pins: hidden where windows
/// hide, closed and opened again (its text and fold kept) where they can't.
#[test]
fn k7_2_the_failure_card_leaves_a_grab() {
    let mut w = Windows::default();
    let _ = w.failure(failure::capture_failed("no".into()));
    let _ = w.failure_details();
    let card = w.failure.as_ref().unwrap().0;
    assert!(w.leave_frame_as(1, true, false).is_some());
    assert!(w.out.as_ref().unwrap().hidden.contains(&card), "hidden");
    let _ = w.back_in_frame(Some(1));
    assert_eq!(w.failure_open().map(|(_, open)| open), Some(true));
    assert!(w.leave_frame_as(2, false, false).is_some());
    assert!(w.failure.is_none(), "closed for the grab");
    let _ = w.back_in_frame(Some(2));
    assert_eq!(w.failure_open().map(|(_, open)| open), Some(true), "back");
    assert!(w.failure.as_ref().is_some_and(|(id, ..)| *id != card));
}

/// K7-4: Wayland: a card a failed capture shows during the grab is not replaced by the stale one.
#[test]
fn k7_4_a_new_failure_card_survives_the_grab_end() {
    let mut w = Windows::default();
    let _ = w.failure(failure::capture_failed("old".into()));
    assert!(w.leave_frame_as(1, false, false).is_some());
    let _ = w.failure(failure::capture_failed("new".into()));
    let new = w.failure.as_ref().unwrap().0;
    let _ = w.back_in_frame(Some(1));
    assert_eq!(w.failure.as_ref().map(|(id, ..)| *id), Some(new));
    assert_eq!(
        w.failure_open().map(|(f, _)| f.detail.as_str()),
        Some("new")
    );
}

/// K7-3 (G11): Snip's grab has the Steps strip out of its picture (it is never a pick),
/// the error card (U-D) and our messages (B-12) leave too, the pins stay in (it may pick one); once the grab is over the rest leave,
/// and the strip stays out for the whole Snip (P-09).
#[test]
fn k7_3_snips_grab_drops_the_strip_and_keeps_the_pickable() {
    for can_hide in [true, false] {
        let (mut w, pin, strip) = floating_windows();
        let _ = w.failure(failure::capture_failed("no".into()));
        assert!(w.leave_frame_as(1, can_hide, true).is_some(), "the strip");
        assert!(w.steps_window() != Some(strip) || can_hide);
        let out = w.out.as_ref().unwrap();
        assert_eq!(out.hidden.contains(&strip), can_hide, "strip out");
        assert!(!out.hidden.contains(&pin) && out.pins.is_empty(), "pin in");
        assert_eq!(w.pins.len(), 1);
        assert!(w.toasts.is_empty(), "toast out");
        // U-D: the error card is out of Snip's picture too (closed where windows cannot hide)
        assert_eq!(
            w.failure.is_some(),
            can_hide,
            "error card out of Snip's grab"
        );
        // the grab is over: the others leave, the strip is not taken twice
        assert!(w.leave_frame_as(1, can_hide, false).is_some());
        assert!(w.toasts.is_empty() && w.failure.is_none() != can_hide);
        let out = w.out.as_ref().unwrap();
        assert_eq!(
            out.hidden.iter().filter(|i| **i == strip).count(),
            can_hide as usize
        );
        assert_eq!(out.steps, !can_hide);
        // (the overlay closes: all of it comes back)
        let _ = w.back_in_frame(None);
        assert!(w.out.is_none() && w.steps_window().is_some());
    }
}

/// The update pill sits above the tray: the main screen's bottom-right
/// corner, 16 px in and 12 px over the taskbar, scaled with the screen.
/// Before: the ready toast opened in the screen's middle.
#[test]
fn the_update_pill_docks_above_the_tray() {
    let monitor = platform::monitor::Place {
        origin: (0, 0),
        px: (1920, 1080),
        scale: 1.0,
    };
    let pill = |m, bar| {
        let work = screen::work_of(m, [0.0, 0.0, 0.0, bar]);
        Spot::Corner(Corner::BottomRight, 16.0, 12.0).place(work, Size::new(400.0, 64.0), false)
    };
    let p = pill(monitor, 40.0);
    assert_eq!(p.origin, (1920 - 16 - 400, 1080 - 40 - 12 - 64));
    let hidpi = platform::monitor::Place {
        scale: 2.0,
        px: (3840, 2160),
        ..monitor
    };
    let p = pill(hidpi, 40.0);
    assert_eq!(
        (p.origin, p.px),
        ((3840 - 32 - 800, 2160 - 104 - 128), (800, 128))
    );
    // Windows asks the pill's buttons of the App; closing it forgets it
    let mut windows = Windows::default();
    let _ = windows.update_pill(Some(update_pill::Pill::new(update_pill::Kind::Updating)));
    assert_eq!(windows.shown_pill(), Some(&update_pill::Kind::Updating));
    let id = windows.update_pill.as_ref().unwrap().0;
    let _ = windows.update(Msg::Closed(id));
    assert!(windows.shown_pill().is_none());
}

fn pin_ids(windows: &Windows) -> Vec<window::Id> {
    windows.pins.iter().map(|p| p.id).collect()
}

#[test]
fn several_pins_coexist_and_each_frees_its_image_on_close() {
    let mut windows = Windows::default();
    for n in 0..3 {
        let at = (100 * n as i32, 50);
        let _ = windows.pin(picture(200 + n * 10, 100), Some(at), 1.0);
    }
    let ids = pin_ids(&windows);
    assert_eq!(ids.len(), 3);
    assert!(ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2]);
    for id in &ids {
        assert!(windows.view(*id).is_some());
        assert_eq!(windows.title(*id), "OpenCircle pin");
    }
    assert_eq!(windows.pins[1].size(), Size::new(210.0, 100.0));
    // The pixels are held by the pin only.
    assert!(
        windows.pins[0]
            .crop()
            .is_some_and(|c| c.rgba.len() == 200 * 100 * 4)
    );

    // Esc / double-click / the close button: that pin goes, the others
    // stay. It fades out first: shown until its window has closed.
    let _ = windows.update(Msg::Pin(ids[1], PinMsg::Close));
    assert!(windows.view(ids[1]).is_some(), "fading out");
    let _ = windows.update(Msg::Closed(ids[1]));
    assert_eq!(pin_ids(&windows), [ids[0], ids[2]]);
    assert!(
        windows.view(ids[1]).is_none(),
        "its view and pixels are gone"
    );
    // The OS closing a window (Alt+F4) frees it too.
    let _ = windows.update(Msg::Closed(ids[0]));
    assert_eq!(pin_ids(&windows), [ids[2]]);
    // A key aimed at another window (or a closed pin) does nothing.
    let _ = windows.update(Msg::Pin(window::Id::unique(), PinMsg::Close));
    let _ = windows.update(Msg::Pin(ids[1], PinMsg::Close));
    assert_eq!(pin_ids(&windows), [ids[2]]);
    let _ = windows.update(Msg::Pin(ids[2], PinMsg::Close));
    let _ = windows.update(Msg::Closed(ids[2]));
    assert!(windows.pins.is_empty());
}

#[test]
fn a_pin_keeps_its_on_screen_size_and_big_ones_shrink_to_fit() {
    let mut windows = Windows::default();
    // 150 % scaling: 600x300 physical = 400x200 logical.
    let _ = windows.pin(picture(600, 300), None, 1.5);
    assert_eq!(windows.pins[0].size(), Size::new(400.0, 200.0));
    // A tall scrolling capture starts reduced to fit.
    let _ = windows.pin(picture(780, 6000), None, 1.0);
    let tall = windows.pins[1].size();
    assert!(
        tall.height <= PIN_MAX.height + 0.01 && tall.width < 780.0,
        "{tall:?}"
    );
    assert!(
        (tall.width / tall.height - 780.0 / 6000.0).abs() < 1e-4,
        "same shape"
    );
}

#[test]
fn scrolling_zooms_within_limits() {
    let lines = |y| mouse::ScrollDelta::Lines { x: 0.0, y };
    assert!(zoom_after(1.0, lines(1.0)) > 1.0);
    assert!(zoom_after(1.0, lines(-1.0)) < 1.0);
    assert!((zoom_after(zoom_after(1.0, lines(1.0)), lines(-1.0)) - 1.0).abs() < 1e-5);
    let pixels = mouse::ScrollDelta::Pixels {
        x: 0.0,
        y: PIXELS_PER_NOTCH,
    };
    assert!((zoom_after(1.0, pixels) - zoom_after(1.0, lines(1.0))).abs() < 1e-6);
    assert_eq!(zoom_after(7.9, lines(50.0)), 8.0, "upper limit");
    assert_eq!(zoom_after(0.11, lines(-50.0)), 0.1, "lower limit");

    let mut windows = Windows::default();
    let _ = windows.pin(picture(200, 100), None, 1.0);
    let id = windows.pins[0].id;
    let _ = windows.update(Msg::Pin(id, PinMsg::Zoom(lines(3.0))));
    let size = windows.pins[0].size();
    assert!(
        (size.width / 200.0 - 1.1_f32.powi(3)).abs() < 1e-4,
        "{size:?}"
    );
    assert!((size.width / size.height - 2.0).abs() < 1e-4, "shape kept");
}

#[test]
fn hover_shows_the_bar_only_when_it_fits() {
    let mut windows = Windows::default();
    let _ = windows.pin(picture(300, 200), None, 1.0);
    let _ = windows.pin(picture(60, 40), None, 1.0);
    let (big, small) = (windows.pins[0].id, windows.pins[1].id);
    let draw = |windows: &Windows, id, w, h| shot::render(windows.view(id).unwrap(), w, h);
    let (calm_big, calm_small) = (draw(&windows, big, 300, 200), draw(&windows, small, 60, 40));
    for id in [big, small] {
        let _ = windows.update(Msg::Pin(id, PinMsg::Hover(true)));
    }
    assert!(draw(&windows, big, 300, 200) != calm_big, "the bar shows");
    assert!(
        draw(&windows, small, 60, 40) == calm_small,
        "no room for it"
    );
}

#[test]
fn renders_a_pinned_image() {
    let mut windows = Windows::default();
    let _ = windows.pin(picture(420, 260), None, 1.0);
    let id = windows.pins[0].id;
    for (name, hover) in [("pin", false), ("pin-hover", true)] {
        let _ = windows.update(Msg::Pin(id, PinMsg::Hover(hover)));
        let px = shot::save(name, windows.view(id).unwrap(), Size::new(420.0, 260.0));
        // The picture fills the window: no window-colour background shows.
        let bg = crate::shared::kit::themes::c().bg;
        let bg = [bg.r, bg.g, bg.b].map(|c| (c * 255.0).round() as u8);
        let background = px.chunks(4).filter(|p| p[..3] == bg).count();
        assert!(background < 100, "{name}: {background} background pixels");
    }
    // Hover adds the bar: the two renders differ.
    let calm = shot::render(windows.view(id).unwrap(), 420, 260);
    let _ = windows.update(Msg::Pin(id, PinMsg::Hover(false)));
    let still = shot::render(windows.view(id).unwrap(), 420, 260);
    assert!(calm != still);
}

#[test]
fn the_pin_bar_adds_the_shortcuts_to_its_icons() {
    use crate::shared::kit::tooltip::tests_support::{assert_tips_add_something, shown};
    let mut windows = Windows::default();
    let _ = windows.pin(picture(300, 200), None, 1.0);
    let id = windows.pins[0].id;
    let _ = windows.update(Msg::Pin(id, PinMsg::Hover(true)));
    let _ = windows.view(id).unwrap();
    // Drag-out (Windows only) is the editor's Drag chip: its word says it, no tooltip.
    assert_eq!(shown(), ["Copy · Ctrl+C", "Save · Ctrl+S", "Close · Esc"]);
    assert_tips_add_something("pin bar");
}

/// A pin made live by hand (no window capture in tests): its source never runs.
fn live(windows: &mut Windows, w: u32, h: u32, scale: f32) -> window::Id {
    let _ = windows.open_pin(picture(w, h), None, scale, 0.0);
    let pick = live::Pick {
        x: 0,
        y: 0,
        w,
        h,
        dpi: 96,
    };
    let (source, _never_run) = live::source(0, pick, |_| true);
    let pin = windows.pins.last_mut().unwrap();
    pin.live = Some(Live {
        _source: source,
        scale,
        opacity: 0,
        through: false,
        auto: false,
        hint: false,
    });
    pin.reshape();
    pin.id
}

#[test]
fn a_live_pin_shows_each_frame_and_keeps_the_crops_shape() {
    let mut windows = Windows::default();
    let id = live(&mut windows, 300, 200, 1.5);
    assert_eq!(
        windows.pins[0].size(),
        Size::new(300.0, 200.0) * (1.0 / 1.5)
    );
    // a new frame of the same size: only the picture changes
    let mut frame = picture(300, 200);
    frame.rgba[0] = 7;
    let _ = windows.update(Msg::Pin(id, PinMsg::Live(live::Event::Frame(frame))));
    assert_eq!(windows.pins[0].crop().unwrap().rgba[0], 7);
    assert_eq!(windows.pins[0].base, Size::new(300.0, 200.0) * (1.0 / 1.5));
    // the source window got narrower (or changed DPI): the pin follows the crop
    let _ = windows.update(Msg::Pin(
        id,
        PinMsg::Live(live::Event::Frame(picture(150, 200))),
    ));
    assert_eq!(
        windows.pins[0].size(),
        Size::new(150.0, 200.0) * (1.0 / 1.5)
    );
    // a still pin ignores frames (a late one after the source failed)
    let _ = windows.update(Msg::Pin(id, PinMsg::Live(live::Event::Failed("x".into()))));
    assert!(windows.pins[0].live.is_none(), "a still pin from here");
    assert_eq!(
        windows.toasts(),
        [(
            "Can't follow this window: the pin stays still".into(),
            false
        )]
    );
    let _ = windows.update(Msg::Pin(
        id,
        PinMsg::Live(live::Event::Frame(picture(10, 10))),
    ));
    assert_eq!(windows.pins[0].crop().unwrap().width, 150);
}

#[test]
fn a_live_pin_closes_with_its_window_and_says_so() {
    let mut windows = Windows::default();
    let id = live(&mut windows, 300, 200, 1.0);
    let _ = windows.update(Msg::Pin(id, PinMsg::Live(live::Event::Gone)));
    assert_eq!(
        windows.toasts(),
        [("The pinned window closed".into(), false)]
    );
    // the pin goes once its window has (it fades out first): the capture stops with it
    let _ = windows.update(Msg::Closed(id));
    assert!(windows.pins.is_empty());
}

#[test]
fn a_live_pin_steps_its_opacity_and_lets_clicks_through_until_the_tray_says() {
    let mut windows = Windows::default();
    let id = live(&mut windows, 400, 200, 1.0);
    let still = windows.pin(picture(400, 200), None, 1.0);
    drop(still);
    let step = |w: &Windows| w.pins[0].live.as_ref().unwrap().opacity;
    let seen: Vec<f32> = (0..5)
        .map(|_| {
            let _ = windows.update(Msg::Pin(id, PinMsg::Opacity));
            OPACITY[step(&windows)].0
        })
        .collect();
    assert_eq!(seen, [0.8, 0.6, 0.4, 1.0, 0.8], "round the steps");
    // a still pin has neither control
    let other = windows.pins[1].id;
    let _ = windows.update(Msg::Pin(other, PinMsg::ClickThrough));
    assert!(!windows.pins_through());
    // click-through: the tray menu offers the way back, above Settings
    let _ = windows.update(Msg::Pin(id, PinMsg::Hover(true)));
    let _ = windows.update(Msg::Pin(id, PinMsg::ClickThrough));
    assert!(windows.pins_through() && !windows.pins[0].hover);
    let cfg = Config::default();
    let menu = tray_menu::Menu::new(&cfg.labs, &cfg, false);
    let rows = menu.clone().with_click_pins().entries();
    let at = rows
        .iter()
        .position(|e| *e == platform::tray::Entry::ClickPins);
    assert_eq!(at, Some(rows.len() - 3), "{rows:?}");
    assert!(!menu.entries().contains(&platform::tray::Entry::ClickPins));
    let _ = windows.clickable_pins();
    assert!(!windows.pins_through());
}

#[test]
fn live_pins_are_limited() {
    let mut windows = Windows::default();
    for _ in 0..MAX_LIVE {
        live(&mut windows, 100, 100, 1.0);
    }
    let _ = windows.live_pin(1, (0, 0, 10, 10), picture(10, 10), None, 1.0);
    assert_eq!(windows.pins.len(), MAX_LIVE, "no fifth");
    assert_eq!(
        windows.toasts(),
        [("Up to 4 live pins: close one first".into(), false)]
    );
}

#[test]
fn the_live_pin_bar_and_its_glyphs() {
    use crate::shared::kit::tooltip::tests_support::{assert_tips_add_something, shown};
    let script = include_str!("../../../assets/lucide/subset.sh");
    for glyph in [OPACITY_GLYPH, THROUGH] {
        let code = format!("U+{:04X}", glyph as u32);
        assert!(script.contains(&code), "add {code} to subset.sh");
    }
    let mut windows = Windows::default();
    let id = live(&mut windows, 420, 260, 1.0);
    let _ = windows.update(Msg::Pin(id, PinMsg::Hover(true)));
    let _ = shown();
    let _ = windows.view(id).unwrap();
    assert_eq!(
        shown(),
        [
            "Opacity: 100 %",
            "Let clicks pass through (back: tray menu)",
            "Copy · Ctrl+C",
            "Save · Ctrl+S",
            "Close · Esc"
        ]
    );
    assert_tips_add_something("live pin bar");
    // too narrow for its two more buttons: no bar (as a small still pin)
    let id = live(&mut windows, 260, 200, 1.0);
    let _ = windows.update(Msg::Pin(id, PinMsg::Hover(true)));
    let bare = shot::render(windows.view(id).unwrap(), 260, 200);
    let _ = windows.update(Msg::Pin(id, PinMsg::Hover(false)));
    assert_eq!(bare, shot::render(windows.view(id).unwrap(), 260, 200));
}

/// D03-4: a live pin has the design's thin ring in the Active Look's colour (not
/// the thick frame), 3 px wide and only on a live pin; D03-5: its hover bar is ONE
/// tray of the design's five icons (no drag chip beside it).
#[test]
fn d03_4_the_live_pin_has_a_thin_look_coloured_ring() {
    let ring = crate::shared::theme::accent_of(&crate::shared::config::look())
        .0
        .into_rgba8();
    let px = |view| shot::render(view, 420, 260);
    let is_ring = |px: &[u8], y: usize| {
        let at = (y * 420 + 210) * 4;
        (0..3).all(|k| px[at + k].abs_diff(ring[k]) <= 3)
    };
    let mut windows = Windows::default();
    let id = live(&mut windows, 420, 260, 1.0);
    let seen = px(windows.view(id).unwrap());
    assert!(is_ring(&seen, 0) && is_ring(&seen, 2), "3 px of ring");
    assert!(!is_ring(&seen, 3) && !is_ring(&seen, 5), "no thicker");
    let mut other = Windows::default();
    let _ = other.pin(picture(420, 260), None, 1.0);
    let still = other.pins[0].id;
    assert!(
        !is_ring(&px(other.view(still).unwrap()), 0),
        "a still pin has none"
    );
}

#[test]
fn d03_5_the_live_pin_bar_is_one_tray_of_five_icons() {
    let mut windows = Windows::default();
    let id = live(&mut windows, 420, 260, 1.0);
    let _ = windows.update(Msg::Pin(id, PinMsg::Hover(true)));
    // no raised `widget` segment behind any icons: the bar's inside is the tray's
    let widget = crate::shared::kit::themes::c().widget.into_rgba8();
    let px = shot::render(windows.view(id).unwrap(), 420, 260);
    let row = (10 + 22) * 420;
    let raised = (200..410)
        .filter(|x| (0..3).all(|k| px[(row + x) * 4 + k].abs_diff(widget[k]) <= 3))
        .count();
    assert!(raised < 20, "{raised} raised pixels across the bar");
}

/// The live pin keeps the drag-out: the chip is the tray's sixth item and sends `DragOut`.
#[test]
fn d03_6_a_live_pin_can_still_drag_its_picture_out() {
    use crate::shared::kit::testing::shot;
    let mut windows = Windows::default();
    let id = live(&mut windows, 420, 260, 1.0);
    let _ = windows.update(Msg::Pin(id, PinMsg::Hover(true)));
    let pin = windows.pins.iter().find(|p| p.id == id).unwrap();
    let size = Size::new(420.0, 260.0);
    let chip = shot::texts_at(pin_view_with(pin, true), size)
        .into_iter()
        .find(|(_, t)| t == "Drag")
        .expect("the Drag chip is in the live pin's bar")
        .0;
    let sent = shot::click(pin_view_with(pin, true), size, chip.center());
    assert!(
        sent.iter().any(|m| matches!(m, PinMsg::DragOut)),
        "{sent:?}"
    );
}

/// The live picture is clipped to the frame's corners (nothing outside the ring).
#[test]
fn d03_7_the_live_picture_is_clipped_to_the_rounded_corners() {
    let mut windows = Windows::default();
    let id = live(&mut windows, 420, 260, 1.0);
    let pin = windows.pins.iter().find(|p| p.id == id).unwrap();
    let image::Handle::Rgba { pixels, width, .. } = &pin.shown else {
        panic!("rgba")
    };
    assert_eq!(pixels[3], 0, "the corner pixel is transparent");
    let mid = ((130 * *width + 210) * 4 + 3) as usize;
    assert_eq!(pixels[mid], 255);
}

/// The live pin's hover bar, Sapphire and Daylight.
#[test]
fn the_live_pin_matches_its_golden_images() {
    use crate::shared::kit::testing::golden;
    let mut windows = Windows::default();
    let id = live(&mut windows, 420, 260, 1.0);
    // click-through shown in its active state, as the design draws it
    windows.pins[0].live.as_mut().unwrap().through = true;
    let _ = windows.update(Msg::Pin(id, PinMsg::Hover(true)));
    golden::each_theme(|theme, failed| {
        let name = format!("live-pin-hover-{}", theme.id);
        failed.extend(golden::check(
            "screens",
            &name,
            Size::new(420.0, 260.0),
            &[1.0],
            || windows.view(id).unwrap(),
        ));
    });
}

#[test]
fn normal_windows_draw_their_own_header() {
    let mut windows = Windows::default();
    let (id, other) = (window::Id::unique(), window::Id::unique());
    windows.settings = Some((id, settings_state()));
    let texts = shot::texts(windows.view(id).unwrap());
    assert!(texts.iter().any(|t| t == "OpenCircle"), "{texts:?}");
    assert!(windows.mode(id).resizable && !windows.mode(id).maximised);
    // Maximised once the OS says so; edges are gone, restore shows.
    windows.chrome.insert(id, Chrome::default());
    let _ = windows.update(Msg::Maximised(id, true));
    assert!(windows.mode(id).maximised);
    // Onboarding has the design's fixed size, its own header; nor can the
    // permission prompt be maximised.
    windows.onboarding = Some((other, onboarding::State::open()));
    assert!(!windows.mode(other).resizable);
    let texts = shot::texts(windows.view(other).unwrap());
    assert!(
        texts.iter().any(|t| t == "Welcome to OpenCircle"),
        "{texts:?}"
    );
    let prompt = window::Id::unique();
    windows.permission = Some((prompt, onboarding::Access::Unasked));
    assert!(!windows.mode(prompt).resizable);
}

#[test]
fn renders_the_header_in_both_themes() {
    let mut windows = Windows::default();
    let (id, other) = (window::Id::unique(), window::Id::unique());
    windows.settings = Some((id, settings_state()));
    windows.onboarding = Some((other, onboarding::State::open()));
    for (name, choice) in [("dark", Theme::Dark), ("light", Theme::Light)] {
        theme::apply(choice);
        for (what, id, size) in [
            ("settings", id, settings::WINDOW_SIZE),
            ("onboarding", other, onboarding::WINDOW_SIZE),
        ] {
            let px = shot::save(
                &format!("{what}-header-{name}"),
                windows.view(id).unwrap(),
                size,
            );
            // The header is the window's own colour all the way across (no gray strip).
            let w = size.width as usize;
            // (Settings round 2: the title bar is on the calm pane)
            let bg = match what {
                "settings" => crate::shared::kit::themes::c().sidebar,
                _ => crate::shared::kit::themes::c().bg,
            };
            let bg = [bg.r, bg.g, bg.b].map(|c| (c * 255.0).round() as u8);
            let row = &px[(3 * w) * 4..(4 * w) * 4];
            let plain = row.chunks(4).filter(|p| p[..3] == bg).count();
            assert!(plain > w * 6 / 10, "{what} {name}: {plain} of {w}");
        }
    }
    theme::apply(Theme::Dark);
}

#[test]
fn two_quick_presses_on_the_header_are_a_double_click() {
    let t = Instant::now();
    assert!(!is_double_click(None, t));
    assert!(is_double_click(Some(t), t + Duration::from_millis(200)));
    assert!(!is_double_click(Some(t), t + Duration::from_millis(900)));
}

#[test]
fn floating_windows_are_known_until_they_close() {
    let (id, _open) = host::open(WidgetKind::Pin, window::Settings::default(), 20.0, POPUP);
    assert!(is_floating(id));
    assert!(!is_floating(window::Id::unique()));
    let mut windows = Windows::default();
    let _ = windows.update(Msg::Closed(id));
    assert!(!is_floating(id));
}

/// K5: Esc is ONE message (`Msg::Esc`) routed by the window's id to the kind's `esc` value:
/// a pin closes (it fades, so its window stays until the OS says closed), a window that is no
/// widget's does nothing, and kinds that ignore Esc (the strip, toasts) do nothing.
#[test]
fn k5_esc_closes_a_pin_and_nothing_else() {
    let acts = |t: Task<Msg>| iced_runtime::task::into_stream(t).is_some();
    let (mut windows, pin, strip) = floating_windows();
    assert!(!acts(windows.update(Msg::Esc(window::Id::unique()))));
    assert!(
        !acts(windows.update(Msg::Esc(strip))),
        "the strip ignores it"
    );
    let toast = windows.toasts[0].0;
    assert!(!acts(windows.update(Msg::Esc(toast))), "a toast ignores it");
    assert!(acts(windows.update(Msg::Esc(pin))), "a pin closes");
    assert!(
        windows.pins[0].id == pin,
        "(it fades out: gone at the OS's closed)"
    );
}

/// K5 (G4): a widget that never takes the keys is created no-activate (the window helper's
/// `record()` hook on Windows), one that takes them on a click is not.
#[test]
fn k5_a_never_widget_is_created_no_activate() {
    use crate::shared::platform::windows::NO_ACTIVATED;
    let open = |kind| host::open(kind, window::Settings::default(), 12.0, POPUP).0;
    let never = [
        WidgetKind::Toast,
        WidgetKind::RecordBar,
        WidgetKind::ResultWidget,
        WidgetKind::UpdatePill,
    ];
    for kind in never {
        let id = open(kind);
        assert!(NO_ACTIVATED.with(|s| s.borrow().contains(&id)), "{kind:?}");
    }
    for kind in [WidgetKind::Failure, WidgetKind::Pin, WidgetKind::UpdateCard] {
        let id = open(kind);
        assert!(!NO_ACTIVATED.with(|s| s.borrow().contains(&id)), "{kind:?}");
    }
    // and the real opener of a toast (a live toast of the app) asks it too
    let mut w = Windows::default();
    let _ = w.toast("Copied", true, None, 1000);
    let id = w.toasts[0].0;
    assert!(NO_ACTIVATED.with(|s| s.borrow().contains(&id)));
}

/// K1-4: the real openers keep today's capture rules, written out here as literals (not read
/// from `WIDGETS`): a pin is never in captures; a toast (B-12) and the strip are out of
/// them and never picked (`no_pick` asked).
#[test]
fn k1_4_real_openers_keep_todays_capture_flags() {
    let mut w = Windows::default();
    let _ = w.toast("Copied", true, None, 1000);
    let toast = w.toasts[0].0;
    let _ = w.pin(picture(200, 100), None, 1.0);
    let pin = w.pins[0].id;
    // (seen, unpicked)
    assert_eq!(flags(toast), (false, true), "toast");
    assert_eq!(flags(pin), (false, false), "pin");
    let (_, strip) = p09_strip::opened(None);
    assert_eq!(flags(strip), (false, true), "strip");
    assert!(platform::windows::NO_PICKED.with(|s| s.borrow().contains(&strip)));
    assert!(!platform::windows::NO_PICKED.with(|s| s.borrow().contains(&pin)));
}

fn flags(id: window::Id) -> (bool, bool) {
    (
        platform::windows::in_captures(id),
        platform::windows::unpicked(id),
    )
}

#[test]
fn a_taken_shortcut_is_told_once() {
    let keys = |k: &[&str]| k.iter().map(|k| k.to_string()).collect::<Vec<_>>();
    assert_eq!(
        taken_notice(&keys(&["Alt+A"]), &[]).as_deref(),
        Some("Alt+A is taken by another app: pick another key in Settings")
    );
    // the next start, the same key: nothing
    assert_eq!(taken_notice(&keys(&["Alt+A"]), &keys(&["Alt+A"])), None);
    assert_eq!(taken_notice(&[], &keys(&["Alt+A"])), None, "none taken");
    // another key taken since: both named
    let both = taken_notice(&keys(&["Alt+A", "Ctrl+Shift+Space"]), &keys(&["Alt+A"]));
    assert!(
        both.unwrap()
            .starts_with("Alt+A, Ctrl+Shift+Space are taken")
    );
}

#[test]
fn the_tray_notice_names_the_configured_shortcut() {
    assert_eq!(
        tray_notice("Ctrl+Shift+Space"),
        "OpenCircle is running in the tray. Press Ctrl+Shift+Space."
    );
    assert!(tray_notice("Alt+PrintScreen").ends_with("Alt+PrtSc."));
}

/// Popups come and go by the design's motion (`motion`): the toast pill
/// fades with an 8 px rise in 200 ms each way (#52), the others like
/// every widget (210 ms open eased out, 150 ms close eased in). Where the
/// OS composites a window's opacity it starts clear and fades in; the
/// toast's fade by the clock: clear and 8 px low, then there.
#[test]
fn popups_come_and_go_by_the_design_motion() {
    let motion_of = |id| {
        let floating = platform::windows::FLOATING.lock().unwrap();
        floating.iter().find(|(f, ..)| *f == id).map(|(.., m)| *m)
    };
    let mut windows = Windows::default();
    let _ = windows.toast("Copied", true, None, TOAST_MS);
    let toast = windows.toasts.last().unwrap().0;
    assert_eq!(motion_of(toast), Some(TOAST));
    assert_eq!((TOAST.pace, TOAST.rise), (motion::TOAST_PACE, 8.0));
    let _ = windows.pin(picture(20, 10), None, 1.0);
    assert_eq!(motion_of(windows.pins[0].id), Some(POPUP));
    assert_eq!((POPUP.pace, POPUP.rise), (motion::WIDGET, 0.0));
    let t0 = Instant::now();
    let shown = motion::Shown::opening(TOAST.pace, t0);
    let at = |ms| shown.at(t0 + Duration::from_millis(ms));
    let low = |a: f32| (1.0 - a) * TOAST.rise;
    assert_eq!((at(0), low(at(0))), (0.0, 8.0));
    assert!(at(100) > 0.5 && at(100) < 1.0);
    assert_eq!((at(200), low(at(200))), (1.0, 0.0));
    let gone = motion::Shown::closing(TOAST.pace, t0);
    assert_eq!(gone.at(t0 + motion::TOAST), 0.0);
    let _ = windows.update(Msg::Closed(toast));
    assert!(motion_of(toast).is_none());
}

#[test]
fn os_theme_message_reaches_the_palette() {
    let mut windows = Windows::default();
    theme::apply(Theme::System);
    let _ = windows.update(Msg::OsTheme(iced::theme::Mode::Light));
    let light = crate::shared::kit::themes::c().text;
    let _ = windows.update(Msg::OsTheme(iced::theme::Mode::Dark));
    assert_ne!(crate::shared::kit::themes::c().text, light);
}

mod studio_window {
    use super::*;
    use crate::features::snip::annotate::{Message, Tool};
    use crate::features::snip::screens::studio as st;

    fn crop() -> Crop {
        Crop {
            width: 40,
            height: 30,
            rgba: vec![255; 40 * 30 * 4],
        }
    }

    fn open() -> Windows {
        let mut w = Windows::default();
        let _ = w.open_studio(Some(st::Picture::Crop(crop())));
        w
    }

    fn draw(w: &mut Windows) {
        let _ = w.on_studio(st::Msg::Editor(Message::Tool(Tool::Pen)));
        for m in [
            Message::Press(iced::Point::new(2.0, 2.0)),
            Message::Move(iced::Point::new(30.0, 20.0)),
            Message::Release,
        ] {
            let _ = w.on_studio(st::Msg::Editor(m));
        }
    }

    fn size(w: &Windows) -> (u32, u32) {
        let s = w.studio.as_ref().unwrap().1.probe().0.unwrap();
        (s.width as u32, s.height as u32)
    }

    /// W123: the Studio opens inside the pointer's work area (the root cause was a fixed
    /// 1280x800 centred on the primary monitor): `open_studio` asks for the exact physical
    /// rect of the fitted window on the pointer's monitor, at that monitor's scale.
    #[test]
    fn w123_open_studio_places_the_fitted_rect_in_the_pointers_work_area() {
        use crate::shared::platform::monitor::{PLACED, Place, can_hide_windows};
        if !can_hide_windows() {
            return; // Wayland: the compositor places the window (only its size is fitted)
        }
        // a 150 % monitor right of the first: 1280x720 logical, a 40 px taskbar at the bottom
        super::super::TEST_SCREEN.with(|s| {
            s.set(Some(super::super::PointerWork {
                at: iced::Point::new(1280.0, 0.0),
                work: iced::Size::new(1280.0, 680.0),
                scale: 1.5,
            }))
        });
        PLACED.with(|p| p.borrow_mut().clear());
        let w = open();
        super::super::TEST_SCREEN.with(|s| s.set(None));
        let id = w.studio_window().unwrap();
        let placed: Vec<Place> = PLACED.with(|p| {
            (p.borrow().iter())
                .filter(|(i, _)| *i == id)
                .map(|(_, pl)| *pl)
                .collect()
        });
        // 1232x632 logical (the work area less the 24 px margin), centred: (1304, 24) logical
        assert_eq!(
            placed,
            [Place {
                origin: (1956, 36),
                px: (1848, 948),
                scale: 1.5
            }]
        );
    }

    #[test]
    fn opening_twice_keeps_one_studio_and_loads_the_new_picture() {
        let mut w = open();
        let id = w.studio_window().unwrap();
        let _ = w.open_studio(Some(st::Picture::Crop(Crop {
            width: 80,
            height: 20,
            rgba: vec![0; 80 * 20 * 4],
        })));
        assert_eq!(w.studio_window(), Some(id), "the same window");
        assert_eq!(size(&w), (80, 20));
    }

    #[test]
    fn save_then_continue_opens_what_waited() {
        let mut w = open();
        draw(&mut w);
        assert!(w.studio_dirty());
        let _ = w.open_studio(Some(st::Picture::Crop(Crop {
            width: 80,
            height: 20,
            rgba: vec![0; 80 * 20 * 4],
        })));
        assert_eq!(size(&w), (40, 30), "asks first: the old one stays");
        let mark = w.studio().unwrap().mark();
        let _ = w.studio_saved(Ok("Saved".into()), mark, true);
        assert_eq!(size(&w), (80, 20));
        assert!(!w.studio_dirty());
        // a failed Save goes nowhere
        let mut w = open();
        draw(&mut w);
        let _ = w.close_studio();
        let _ = w.studio_saved(Err("disk full".into()), (0, 0), true);
        assert!(w.studio_dirty() && w.studio.as_ref().unwrap().1.asking());
    }

    #[test]
    fn a_close_request_asks_when_unsaved() {
        let mut w = open();
        let id = w.studio_window().unwrap();
        let _ = w.update(Msg::CloseRequest(id));
        assert!(!w.studio.as_ref().unwrap().1.asking(), "clean: no question");
        draw(&mut w);
        let _ = w.update(Msg::CloseRequest(id));
        assert!(w.studio.as_ref().unwrap().1.asking());
        assert!(w.busy());
    }

    #[test]
    fn quit_asks_while_dirty_and_goes_when_clean() {
        let mut w = open();
        assert!(w.quit_studio().is_none(), "clean: the app may quit");
        draw(&mut w);
        assert!(w.quit_studio().is_some());
        assert!(w.studio.as_ref().unwrap().1.asking());
        let _ = w.on_studio(st::Msg::Cancel);
        assert!(!w.studio.as_ref().unwrap().1.asking() && w.studio_dirty());
        let _ = w.quit_studio();
        let _ = w.on_studio(st::Msg::DontSave);
        assert!(w.quit_studio().is_none(), "answered: nothing left to ask");
    }

    /// H2: Restart now with unsaved drawings asks first; only the answer lets it go on.
    #[test]
    fn restart_now_asks_about_unsaved_drawings_first() {
        let mut w = open();
        assert!(w.restart_studio().is_none(), "clean: restart at once");
        draw(&mut w);
        assert!(w.restart_studio().is_some());
        assert!(w.studio.as_ref().unwrap().1.asking(), "the question shows");
        // Cancel: no restart, and a later plain quit is not a restart
        let mut w = open();
        draw(&mut w);
        let _ = w.restart_studio();
        let _ = w.on_studio(st::Msg::Cancel);
        assert!(!w.take_restart(), "cancelled: no restart");
        // Don't save: the Studio sends Quit and the restart is still wanted, once
        let _ = w.restart_studio();
        let _ = w.on_studio(st::Msg::DontSave);
        assert!(w.take_restart());
        assert!(!w.take_restart());
    }

    #[test]
    fn an_unreadable_file_says_so_and_changes_nothing() {
        let mut w = open();
        let _ = w.studio_read(Err("bad".into()));
        assert_eq!(size(&w), (40, 30));
        assert!(!w.toasts.is_empty(), "the error pill");
    }

    #[test]
    fn ctrl_is_cleared_when_the_studio_loses_focus() {
        let mut w = open();
        let id = w.studio_window().unwrap();
        let _ = w.update(Msg::StudioEvent(window::Id::unique(), st::Msg::Ctrl(true)));
        assert!(
            w.studio.as_ref().unwrap().1.probe().1,
            "any window's Ctrl counts"
        );
        let _ = w.update(Msg::Unfocused(id));
        assert!(!w.studio.as_ref().unwrap().1.probe().1);
    }
}

/// F12-2: a failure card window: folded at first, Show details opens it (one
/// window replaces the other), the fix closes it and runs its trigger, Esc closes it.
#[test]
fn f12_the_failure_card_folds_its_details_and_its_fix_runs_then_closes_it() {
    use super::failure::Failure;
    let failure = Failure {
        headline: "A step could not be added".into(),
        hint: "Capture it again; your other steps are safe.".into(),
        detail: "no pixels".into(),
        fix: Some(("Capture again", crate::Trigger::Quit)),
    };
    let mut windows = Windows::default();
    let _ = windows.failure(failure.clone());
    let (_, open) = windows.failure_open().unwrap();
    assert!(!open, "folded at first");
    assert!(
        failure.size(true).height > failure.size(false).height,
        "the open card is taller"
    );
    let _ = windows.update(Msg::FailureDetails);
    assert!(windows.failure_open().unwrap().1, "details open");
    let _ = windows.update(Msg::FailureDetails);
    assert!(!windows.failure_open().unwrap().1, "and folded again");
    // the fix: the card goes
    let _ = windows.update(Msg::FailureFix);
    assert!(windows.failure_open().is_none());
    // a new failure replaces an open one; Esc closes it
    let _ = windows.failure(failure.clone());
    let _ = windows.failure(failure);
    // (Esc in ANY of our windows closes an open failure card, as before the router)
    let _ = windows.update(Msg::Esc(window::Id::unique()));
    assert!(windows.failure_open().is_none());
}

/// F12-3: a step that could not be made stays as a red placeholder in the
/// strip (its window grows by one place) and says so on the one error card;
/// the next step added, or a click on the placeholder, takes it away.
#[test]
fn f12_a_failed_step_stays_as_a_placeholder_with_the_error_card() {
    use crate::features::snip::screens::steps::Msg as S;
    let (mut windows, _, _) = floating_windows();
    let step = crate::features::snip::screens::steps::Step::new(&picture(200, 100)).unwrap();
    assert!(
        windows
            .steps
            .as_mut()
            .unwrap()
            .1
            .push(std::sync::Arc::new(step))
    );
    let before = windows.steps.as_ref().unwrap().1.size();
    let _ = windows.update(Msg::Steps(S::Failed("no pixels".into())));
    let strip = &windows.steps.as_ref().unwrap().1;
    assert!(strip.failed, "the placeholder stays");
    assert!(strip.size().height > before.height, "one more place");
    let (card, open) = windows.failure_open().expect("the error card");
    assert_eq!(card.headline, "A step could not be added");
    assert_eq!(card.detail, "no pixels");
    assert!(!open);
    // a click on the placeholder takes it away
    let _ = windows.update(Msg::Steps(S::FailedSeen));
    assert!(!windows.steps.as_ref().unwrap().1.failed);
}

/// F5-6: an action toast ("Snip closed . Undo") has a timer line (a clock that runs
/// while it shows); a plain toast has none; the clock goes with the window.
#[test]
fn f5_an_action_toast_has_a_timer_line_that_goes_with_it() {
    let mut windows = Windows::default();
    let _ = windows.toast("Copied", true, None, 1000);
    assert!(!windows.timer_lines(), "a plain toast draws no line");
    let _ = windows.toast_with("Snip closed", true, None, 8000, Some("Undo"));
    assert!(windows.timer_lines());
    let _ = windows.toast("Copied", true, None, 1000);
    let id = windows.toast_clock[0].0;
    let _ = windows.update(Msg::Closed(id));
    assert!(!windows.timer_lines(), "the line goes with its window");
    assert_eq!(windows.toast_clock.len(), 1, "the plain toast still counts");
}

/// K6-6: toasts go on the beat, by the instants it gives (a fake clock, no sleeping): a toast
/// of 1 s is there at 0.9 s and gone at 1 s, and an action toast of 8 s outlives it.
#[test]
fn k6_6_toasts_go_when_the_beat_says_their_time_is_up() {
    let mut windows = Windows::default();
    let _ = windows.toast_with("Snip closed", true, None, 8000, Some("Undo"));
    let _ = windows.toast("Copied", true, None, 1000);
    assert!(windows.counting(), "the beat must run");
    let t0 = windows.toast_clock[1].1.started();
    let _ = windows.expire(t0 + std::time::Duration::from_millis(900));
    assert_eq!(windows.toast_clock.len(), 2, "still there at 0.9 s");
    let _ = windows.expire(t0 + std::time::Duration::from_millis(1000));
    assert_eq!(windows.toast_clock.len(), 1, "the 1 s toast is gone");
    let _ = windows.expire(t0 + std::time::Duration::from_secs(9));
    assert!(!windows.counting(), "all gone: the beat can stop");
}

/// K6-7: the strip's Undo after Clear all runs out on the same beat (5 s), not on a thread.
#[test]
fn k6_7_the_strips_undo_runs_out_on_the_beat() {
    let mut windows = Windows::default();
    let t0 = Instant::now();
    windows.strip_undo = Some((
        3,
        Countdown::new(
            Dismiss::once(crate::features::snip::screens::steps::UNDO_MS),
            t0,
        ),
    ));
    assert!(windows.counting());
    let _ = windows.expire(t0 + std::time::Duration::from_millis(4900));
    assert!(windows.strip_undo.is_some(), "still there at 4.9 s");
    let _ = windows.expire(t0 + std::time::Duration::from_secs(5));
    assert!(windows.strip_undo.is_none(), "gone at 5 s");
}

/// F6-5: the Try it step holds the global shortcuts off (so a press ticks its row and
/// opens nothing); leaving the step, going back and closing the window give them back.
#[test]
fn f6_the_try_it_step_holds_the_global_shortcuts_off_and_gives_them_back() {
    use crate::features::onboarding::{Message as O, State};
    use crate::shared::platform::hotkey::suspended;
    let mut windows = Windows::default();
    let id = window::Id::unique();
    let state = State::new(
        crate::shared::config::Config::default(),
        None,
        Box::new(crate::shared::secrets::MemoryStore::default()),
    );
    windows.onboarding = Some((id, state));
    let go = |windows: &mut Windows, m: O| {
        let _ = windows.update(Msg::Onboarding(m));
    };
    go(&mut windows, O::Back); // (no step before the first)
    assert!(!suspended(), "the Language step: shortcuts work");
    go(&mut windows, O::Next);
    go(&mut windows, O::Next);
    assert!(suspended(), "Try it: held off");
    go(&mut windows, O::Next);
    assert!(!suspended(), "leaving the step gives them back");
    go(&mut windows, O::Back);
    assert!(suspended(), "back on Try it");
    let _ = windows.update(Msg::Closed(id));
    assert!(
        windows.onboarding.is_none() || !suspended(),
        "closing the window"
    );
    assert!(!suspended(), "closed: back on");
}

/// W108 (owner round 3): the Studio's steps are never lost by the strip's x or by the
/// strip going away; once the Studio holds the steps the strip's window is gone.
mod studio_steps {
    use super::*;
    use crate::features::snip::screens::steps::{Msg as S, Step};
    use std::sync::Arc;

    fn with_steps(n: usize) -> (Windows, window::Id) {
        let (mut w, _, strip) = floating_windows();
        for _ in 0..n {
            let step = Arc::new(Step::new(&picture(60, 40)).unwrap());
            assert!(w.steps.as_mut().unwrap().1.push(step));
        }
        (w, strip)
    }

    /// B2: the tray's Studio (`open_studio_file(None)`) opens step 1 too: its batch holds the
    /// step's read, one more task than the same opening with a picture given.
    #[test]
    fn b2_the_trays_studio_reads_step_one() {
        use crate::features::snip::screens::studio as st;
        let (mut w, _) = with_steps(2);
        let tray = w.open_studio_file(None).units();
        let (mut w, _) = with_steps(2);
        let given = w
            .open_studio(Some(st::Picture::Crop(super::picture(4, 4))))
            .units();
        assert_eq!(tray, given + 1, "tray {tray}, with a picture {given}");
        let (mut w, _) = with_steps(2);
        let _ = w.open_studio_file(None);
        let _ = w.studio_read(Ok(super::picture(4, 4))); // step 1's read arrives
        assert_eq!(w.studio.as_ref().unwrap().1.step_selected(), Some(0));
    }

    fn held(w: &Windows) -> usize {
        w.steps.as_ref().map_or(0, |(_, s)| s.steps().len())
    }

    #[test]
    fn opening_the_studio_closes_the_strip_and_keeps_its_steps() {
        let (mut w, strip) = with_steps(2);
        let _ = w.open_studio(None);
        let _ = w.update(Msg::Closed(strip)); // the window we asked to close is gone
        assert_eq!(w.steps_window(), None, "no strip window beside the Studio");
        assert_eq!(held(&w), 2, "the Studio's sidebar still has both steps");
    }

    #[test]
    fn the_strips_x_never_wipes_an_open_studios_steps() {
        let (mut w, _) = with_steps(2);
        let _ = w.open_studio(None);
        let _ = w.update(Msg::Steps(S::Clear));
        assert_eq!(held(&w), 2);
        assert!(!w.steps.as_ref().unwrap().1.cleared);
    }

    /// L7: a step past the twelfth is told, never dropped silently.
    #[test]
    fn a_thirteenth_step_says_the_steps_are_full() {
        let (mut w, _) = with_steps(12);
        w.clear_toasts();
        let step = Arc::new(Step::new(&picture(60, 40)).unwrap());
        let _ = w.update(Msg::Steps(S::Ready(step, None)));
        assert_eq!(held(&w), 12, "nothing was added");
        assert_eq!(w.toasts.len(), 1, "the pill says why");
        // replacing a step of a full strip is not a refusal
        let (mut w, _) = with_steps(12);
        let before = w.toasts.len();
        let step = Arc::new(Step::new(&picture(60, 40)).unwrap());
        let _ = w.update(Msg::Steps(S::Ready(step, Some(3))));
        assert_eq!(w.toasts.len(), before);
    }

    #[test]
    fn a_later_step_joins_the_open_studio_and_no_strip_comes_back() {
        let (mut w, strip) = with_steps(1);
        let _ = w.open_studio(None);
        let _ = w.update(Msg::Closed(strip));
        let step = Arc::new(Step::new(&picture(60, 40)).unwrap());
        let _ = w.update(Msg::Steps(S::Ready(step, None)));
        assert_eq!(held(&w), 2);
        assert_eq!(w.steps_window(), None);
    }

    #[test]
    fn closing_the_studio_that_held_the_steps_drops_them() {
        let (mut w, strip) = with_steps(2);
        let _ = w.open_studio(None);
        let studio = w.studio_window().unwrap();
        let _ = w.update(Msg::Closed(strip));
        assert_eq!(held(&w), 2, "kept while the Studio is open");
        let _ = w.update(Msg::Closed(studio));
        assert!(w.steps.is_none());
        w.pins.clear(); // (the helper's pin is not what this is about)
        assert!(!w.busy(), "nothing of ours is left open");
        assert_eq!(w.steps(), None, "Snip no longer offers Add step N");
    }

    #[test]
    fn the_cleared_pill_open_while_the_studio_opens_ends_with_nothing_kept() {
        let (mut w, _) = with_steps(2);
        let _ = w.update(Msg::Steps(S::Clear)); // the pill: Steps cleared . Undo
        let pill = w.steps_window().unwrap(); // (where windows can't resize, a new one)
        let _ = w.open_studio(None);
        let studio = w.studio_window().unwrap();
        let _ = w.update(Msg::Closed(pill)); // the pill's time is over
        let _ = w.update(Msg::Closed(studio));
        assert!(w.steps.is_none());
        w.pins.clear();
        assert!(!w.busy());
    }

    /// The strip's "+" makes Windows start the Snip (the tray's one: a quick action "snip").
    #[test]
    fn the_strips_plus_starts_a_snip() {
        let (mut w, _) = with_steps(1);
        let task = w.update(Msg::Steps(S::AddStep));
        let sent: Vec<Msg> = iced_runtime::task::into_stream(task)
            .map(iced::futures::executor::block_on_stream)
            .into_iter()
            .flatten()
            .filter_map(|a| match a {
                iced_runtime::Action::Output(m) => Some(m),
                _ => None,
            })
            .collect();
        let snip =
            |m: &Msg| matches!(m, Msg::Run(crate::Trigger::Quick(_, q)) if q.action == "snip");
        assert!(
            sent.iter().any(snip),
            "{} messages, none starts a Snip",
            sent.len()
        );
    }

    #[test]
    fn closing_the_strip_without_a_studio_still_drops_the_steps() {
        let (mut w, strip) = with_steps(2);
        let _ = w.update(Msg::Closed(strip));
        assert!(w.steps.is_none());
    }
}

#[test]
fn w108_the_strip_opens_where_the_user_left_it_on_that_screen() {
    let mut w = Windows::default();
    let how = host::behaviours(WidgetKind::StepsStrip).remember;
    w.memory.set(memory::STEPS, how, (0, 0), (640, 200));
    let place = platform::monitor::Place {
        origin: (0, 0),
        px: (1920, 1080),
        scale: 1.0,
    };
    let _ = w.add_step(picture(60, 40), None, place);
    assert_eq!(w.steps.as_ref().unwrap().1.place().origin, (640, 200));
}

/// W108 (owner round 3): after an export a small card "Exported · name" with Open and
/// Show in folder; it is the kit toast with two actions and goes by itself.
mod exported_card {
    use super::*;
    use crate::shared::platform::sys::open::launched;

    fn card() -> (Windows, std::path::PathBuf) {
        let mut w = Windows::default();
        let path = std::env::temp_dir().join("oc-w108-steps-1.md");
        let _ = w.update(Msg::StudioExported(Ok(path.clone())));
        (w, path)
    }

    #[test]
    fn an_export_shows_the_card_with_its_name() {
        let (w, _) = card();
        let want = vec![("Exported · oc-w108-steps-1.md".to_string(), true)];
        assert_eq!(w.toasts(), want);
        assert!(w.exported.is_some());
    }

    #[test]
    fn open_runs_the_default_app_and_the_card_goes() {
        let (mut w, path) = card();
        let _ = w.update(Msg::ExportedOpen);
        assert!(launched().contains(&path.to_string_lossy().into_owned()));
        assert!(w.exported.is_none());
    }

    #[test]
    fn show_in_folder_opens_the_folder_that_holds_it() {
        let (mut w, path) = card();
        let _ = w.update(Msg::ExportedShow);
        let dir = path.parent().unwrap().to_string_lossy().into_owned();
        assert!(launched().contains(&dir));
    }

    #[test]
    fn a_failed_export_is_the_plain_error_pill() {
        let mut w = Windows::default();
        let _ = w.update(Msg::StudioExported(Err("Not saved".into())));
        assert_eq!(w.toasts(), vec![("Not saved".to_string(), false)]);
        assert!(w.exported.is_none());
    }

    #[test]
    fn a_new_export_replaces_the_card() {
        let (mut w, _) = card();
        let first = w.exported.as_ref().unwrap().0;
        let _ = w.update(Msg::StudioExported(Ok("export-b.png".into())));
        assert_ne!(w.exported.as_ref().unwrap().0, first);
    }
}

/// W108: the strip opens where it was left in the last run (`snip.steps_spot`), on that
/// screen only; one left past a smaller screen's edge is kept inside it.
#[test]
fn w108_the_strip_opens_at_its_saved_spot_on_that_screen_and_stays_on_screen() {
    let screen = |origin: (i32, i32)| platform::monitor::Place {
        origin,
        px: (1920, 1080),
        scale: 1.0,
    };
    let mut cfg = crate::shared::config::Config::default();
    cfg.snip.steps_spot = Some([0, 0, 640, 200]);
    let origin_of = |cfg: &crate::shared::config::Config, monitor| {
        crate::shared::config::with_test_config(cfg.clone(), || {
            let mut w = Windows::default();
            let _ = w.add_step(picture(60, 40), None, monitor);
            w.steps.as_ref().unwrap().1.place().origin
        })
    };
    assert_eq!(origin_of(&cfg, screen((0, 0))), (640, 200));
    // another screen setup: docked at its edge as before
    assert_eq!(origin_of(&cfg, screen((1920, 0))).0, 1920 + 1920 - 12 - 112);
    // a spot past the edge (a smaller screen now): kept on it
    cfg.snip.steps_spot = Some([0, 0, 9000, 9000]);
    let p = origin_of(&cfg, screen((0, 0)));
    assert!(p.0 <= 1920 - 112 && p.1 <= 1080 - 200, "{p:?}");
}

/// F-04 (design `.pinbar`): the live pin's hover bar is 188 x 44 px (rim included; F-04: the x is a full 34 px
/// round button and the room at the ends equals the room above and below), 10 px from the
/// picture's top-end corner (the five icons; the Windows-only Drag chip widens it, so it is left out).
#[test]
fn f04_the_live_pin_hover_bar_is_188_by_44() {
    let mut windows = Windows::default();
    let id = live(&mut windows, 420, 260, 1.0);
    let _ = windows.update(Msg::Pin(id, PinMsg::Hover(true)));
    // without the Windows-only Drag chip (a sixth item, D03-6): the same 188 px bar on both OSes
    let pin = windows.pins.iter().find(|p| p.id == id).unwrap();
    let px = shot::render(pin_view_with(pin, false), 420, 260);
    let track = crate::shared::kit::themes::c().track.into_rgba8();
    let at = |x: usize, y: usize| {
        let i = (y * 420 + x) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    };
    // down the gap between two buttons: the tray's own fill, rim to rim
    let col = 222 + 5 + 34 + 1; // the gap between the first two buttons
    let rows = (0..260).filter(|&y| at(col, y) == track).count();
    assert_eq!(rows, 42, "44 with the rim");
    // along the middle row: first and last pure tray pixel
    let on: Vec<usize> = (0..420).filter(|&x| at(x, 32) == track).collect();
    assert_eq!(
        (on[0], *on.last().unwrap()),
        (224, 407),
        "188 wide: the rounded ends are anti-aliased one pixel in"
    );
}

fn rule(through: bool, hint: bool) -> PinMsg {
    PinMsg::Rule(click::Verdict { through, hint })
}

/// R12-2: a pin on the Ctrl rule takes what the watch decides; a pin without the rule (not
/// Windows) or latched clickable ignores it; the tray row latches.
#[test]
fn r12_2_a_live_pin_takes_the_watchs_verdicts() {
    let mut windows = Windows::default();
    let id = live(&mut windows, 400, 200, 1.0);
    let _ = windows.update(Msg::Pin(id, rule(false, false)));
    assert_eq!(
        windows.rule_state(),
        (false, false, false),
        "no rule: untouched"
    );
    {
        let live = windows.pins[0].live.as_mut().unwrap();
        (live.auto, live.through) = (true, true);
    }
    let _ = windows.update(Msg::Pin(id, rule(true, true)));
    assert_eq!(windows.rule_state(), (true, true, true), "rested: hint");
    let _ = windows.update(Msg::Pin(id, rule(false, false)));
    assert_eq!(
        windows.rule_state(),
        (true, false, false),
        "Ctrl over it: clickable"
    );
    let _ = windows.update(Msg::Pin(id, rule(true, false)));
    assert_eq!(windows.rule_state(), (true, true, false), "through again");
    let _ = windows.clickable_pins();
    assert_eq!(
        windows.rule_state(),
        (false, false, false),
        "latched, no rule"
    );
    let _ = windows.update(Msg::Pin(id, rule(true, true)));
    assert_eq!(
        windows.rule_state(),
        (false, false, false),
        "a late verdict is ignored"
    );
}

/// R12-3: the faint mark shows while clicks pass through (not while clickable); the hint too.
#[test]
fn r12_3_the_mark_and_the_hint_show_only_while_clicks_pass() {
    let mut windows = Windows::default();
    let id = live(&mut windows, 420, 260, 1.0);
    let ink = |w: &Windows| {
        let px = shot::render(w.view(id).unwrap(), 420, 260);
        // the corner box where the mark sits (right, below the ring)
        let diff =
            |a: &[u8], b: &[u8]| a.iter().zip(b).filter(|(x, y)| x.abs_diff(**y) > 8).count();
        (px, diff)
    };
    let (plain, diff) = ink(&windows);
    {
        let live = windows.pins[0].live.as_mut().unwrap();
        (live.auto, live.through) = (true, true);
    }
    let (marked, _) = ink(&windows);
    assert!(diff(&plain, &marked) > 100, "the mark is drawn");
    windows.pins[0].live.as_mut().unwrap().hint = true;
    let texts = shot::texts(windows.view(id).unwrap());
    assert!(
        texts.iter().any(|t| t == "Hold Ctrl to move or close"),
        "{texts:?}"
    );
}

/// R12-3: the mark and the hint, English and Arabic, Sapphire and Daylight.
#[test]
fn r12_3_the_click_through_look_matches_its_golden_images() {
    use crate::shared::app_language::{self, Lang};
    use crate::shared::kit::testing::golden;
    let mut windows = Windows::default();
    let id = live(&mut windows, 420, 260, 1.0);
    {
        let live = windows.pins[0].live.as_mut().unwrap();
        (live.auto, live.through, live.hint) = (true, true, true);
    }
    for lang in [Lang::En, Lang::Ar] {
        app_language::set(lang);
        golden::each_theme(|theme, failed| {
            let name = format!("live-pin-through-{}-{}", lang.code(), theme.id);
            failed.extend(golden::check(
                "screens",
                &name,
                Size::new(420.0, 260.0),
                &[1.0],
                || windows.view(id).unwrap(),
            ));
        });
    }
    app_language::set(Lang::En);
}

/// U-06 item 8: only the recording bar, the zone outlines and the countdown (on the bar) are out
/// of captures; the result widgets, the trim player and the pills show in them (and can be
/// snipped).
#[test]
fn u06_8_only_the_bar_and_outlines_stay_out_of_captures() {
    use crate::features::snip::screens::record_bar::Bar;
    use crate::features::snip::screens::record_result::Thumb;
    use crate::features::snip::screens::trim_player::TrimPlayer;
    let screen = Rectangle::new(Point::ORIGIN, Size::new(1280.0, 720.0));
    let secs = std::time::Duration::from_secs(5);
    let mut w = Windows::default();
    let _ = w.show_record_bar(Bar::new(false), screen, None);
    let _ = w.show_zone_outlines(&[platform::monitor::Place {
        origin: (10, 10),
        px: (100, 80),
        scale: 1.0,
    }]);
    let _ = w.show_record_thumb(Thumb::new(false, secs), screen);
    let _ = w.show_trim_player(TrimPlayer::new(false, secs), screen);
    let _ = w.toast(
        "Copied",
        crate::shared::kit::toast::Tone::Neutral,
        None,
        2000,
    );
    let seen = platform::windows::in_captures;
    assert!(!seen(w.record_bar_window().unwrap()), "the recording bar");
    assert!(!seen(w.zone_outlines[0].0), "a zone outline");
    assert!(seen(w.record_thumb_window().unwrap()), "the result widget");
    assert!(seen(w.trim_player_window().unwrap()), "the trim player");
    assert!(!seen(w.toasts.last().unwrap().0), "a pill");
}

/// W02-9: a widget's window is as big as the Widget size says, and a new size resizes the open
/// ones at once: the recording bar (SPEC B: 44 / 52 / 60 / 68 high) and the result widget (323 /
/// 380 / 437 / 494 wide).
#[test]
fn w02_9_a_widgets_window_follows_the_setting_and_resizes_at_once() {
    use crate::features::snip::screens::record_bar::Bar;
    use crate::features::snip::screens::record_result::Thumb;
    use crate::shared::config::WidgetSize::{self, L, M, S, Xl};
    let screen = Rectangle::new(Point::ORIGIN, Size::new(1920.0, 1080.0));
    let secs = std::time::Duration::from_secs(5);
    let with = |size: WidgetSize, body: &mut dyn FnMut()| {
        let mut c = Config::default();
        c.general.widget_size = size;
        config::with_test_config(c, body);
    };
    let last = |id: window::Id| {
        platform::monitor::PLACED
            .with(|p| p.borrow().iter().rev().find(|(w, _)| *w == id).copied())
            .map(|(_, place)| place.px)
    };
    for (size, bar_h, thumb_w) in [(S, 44, 323), (M, 52, 380), (L, 60, 437), (Xl, 68, 494)] {
        with(size, &mut || {
            let mut w = Windows::default();
            let _ = w.show_record_bar(Bar::new(false), screen, None);
            let _ = w.show_record_thumb(Thumb::new(false, secs), screen);
            let bar = last(w.record_bar_window().unwrap()).unwrap();
            let thumb = last(w.record_thumb_window().unwrap()).unwrap();
            assert_eq!((bar.1, thumb.0), (bar_h, thumb_w), "{size:?}");
        });
    }
    // a new size, picked in Settings, resizes what is open: no reopening, no waiting for a beat
    let mut c = Config::default();
    c.general.widget_size = M;
    config::with_test_config(c, || {
        let mut w = Windows::default();
        let _ = w.show_record_bar(Bar::new(false), screen, None);
        let _ = w.show_record_thumb(Thumb::new(false, secs), screen);
        let (bar, thumb) = (
            w.record_bar_window().unwrap(),
            w.record_thumb_window().unwrap(),
        );
        assert_eq!((last(bar).unwrap().1, last(thumb).unwrap().0), (52, 380));
        let _ = w.update(Msg::Settings(settings::Message::WidgetSize(Xl)));
        assert_eq!(config::widget_size(), Xl);
        assert_eq!(last(bar).unwrap().1, 68);
        // (the result widget's window is resized in place, which `place_window` does not record)
        let now = host::sized(host::WidgetKind::ResultWidget, || {
            w.record_thumb().unwrap().size()
        });
        assert_eq!(now.width, 494.0);
        assert_eq!(w.record_bar_window(), Some(bar), "the same window");
    });
}

/// W02-16: every other sized widget grows with the setting, S < M < L < XL, and M is today's:
/// the capture widget, the trim player, the translate pill (and its list), the what card, the
/// update pill and card, the toast, the tray menu.
#[test]
fn w02_16_every_sized_widget_grows_with_the_setting() {
    use crate::features::snip::screens::{capture_widget, trim_player::TrimPlayer};
    use crate::features::translate::screens::language_picker::scaled;
    use crate::shared::config::WidgetSize::{self, L, M, S, Xl};
    use crate::shared::kit::scale;
    let secs = std::time::Duration::from_secs(5);
    let grows = |name: &str, measure: &dyn Fn() -> f32| {
        let at = |size: WidgetSize| {
            let mut c = Config::default();
            c.general.widget_size = size;
            let mut got = 0.0;
            config::with_test_config(c, || got = measure());
            got
        };
        let all = [S, M, L, Xl].map(at);
        assert!(all.windows(2).all(|w| w[0] < w[1]), "{name}: {all:?}");
        all
    };
    let m = |all: [f32; 4]| all[1];
    assert_eq!(
        m(grows("capture widget", &|| capture_widget::size().width)),
        { capture_widget::size().width }
    );
    grows("trim player", &|| TrimPlayer::new(false, secs).size().width);
    grows("translate pill", &|| {
        scale::scoped(percent_now(), || scaled::pill().width)
    });
    grows("translate list", &|| {
        scale::scoped(percent_now(), || scaled::list().height)
    });
    grows("toast", &|| toast_size("Copied").width);
    grows("update pill", &|| {
        host::sized(host::WidgetKind::UpdatePill, || {
            use crate::app::screens::update_pill::{Kind, Pill};
            Pill::new(Kind::Updating).size().width
        })
    });
    grows("tray menu", &|| {
        host::sized(host::WidgetKind::TrayMenu, || {
            use crate::app::screens::tray_menu::Menu;
            let labs = crate::features::settings::labs::Labs::default();
            Menu::new(&labs, &Config::default(), false).size().height
        })
    });
}

/// The percent the setting asks for now (the test reads it where `sized` would).
fn percent_now() -> u32 {
    crate::shared::widget::scale::percent(config::widget_size())
}

/// W02-19: picking a Widget size in a REAL Settings window (auto-save on) is saved to config.toml,
/// and a later change in the same window still saves (the pick used to drop Settings' write, so
/// nothing was ever saved again from that window).
#[test]
fn w02_19_the_widget_size_is_saved_and_later_changes_still_save() {
    use crate::shared::config::WidgetSize;
    let dir = crate::shared::paths::test_dir("w02-widget-size-save");
    let path = dir.join("config.toml");
    let mut w = Windows {
        settings: Some((window::Id::unique(), settings::State::open_at(path.clone()))),
        ..Windows::default()
    };
    let land = |w: &mut Windows| {
        let writes: Vec<_> = PENDING_WRITES.with(|p| p.borrow_mut().drain(..).collect());
        assert_eq!(writes.len(), 1, "one write asked");
        for write in writes {
            let done = write.run();
            let _ = w.update(Msg::Settings(settings::Message::Written(done)));
        }
    };
    config::with_test_config(Config::default(), || {
        let _ = w.update(Msg::Settings(settings::Message::WidgetSize(WidgetSize::Xl)));
        land(&mut w);
    });
    assert_eq!(
        Config::load_from(&path).0.general.widget_size,
        WidgetSize::Xl
    );
    // a later change, same window
    config::with_test_config(Config::default(), || {
        let _ = w.update(Msg::Settings(settings::Message::AutoUpdate(true)));
        land(&mut w);
    });
    let (saved, _) = Config::load_from(&path);
    assert_eq!(saved.update.auto, Some(true));
    assert_eq!(
        saved.general.widget_size,
        WidgetSize::Xl,
        "and the size is still there"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// W02-20: a new Widget size resizes every open sized window from the one list, not only the bar,
/// the result widget and the strip: here the result widget and the failure card.
#[test]
fn w02_20_a_new_size_resizes_every_open_sized_window() {
    use crate::features::snip::screens::record_result::Thumb;
    use crate::shared::config::WidgetSize::{M, Xl};
    let screen = Rectangle::new(Point::ORIGIN, Size::new(1920.0, 1080.0));
    let secs = std::time::Duration::from_secs(5);
    let mut c = Config::default();
    c.general.widget_size = M;
    config::with_test_config(c, || {
        let mut w = Windows::default();
        let _ = w.show_record_thumb(Thumb::new(false, secs), screen);
        let _ = w.failure(failure::step_failed("why".into()));
        let thumb = w.record_thumb_window().unwrap();
        let (card, card_m) = {
            let (id, f, open) = w.failure.as_ref().unwrap();
            (*id, spoken_as(WidgetKind::Failure, || f.size(*open)))
        };
        platform::monitor::PLACED.with(|r| r.borrow_mut().clear());
        let _ = w.update(Msg::Settings(settings::Message::WidgetSize(Xl)));
        let got = |id| {
            platform::monitor::PLACED.with(|r| {
                r.borrow()
                    .iter()
                    .rev()
                    .find(|(i, _)| *i == id)
                    .map(|(_, p)| p.size())
            })
        };
        // each is put back at its spot at its new size (a docked one grows from its corner)
        assert_eq!(got(thumb).map(|s| s.width), Some(494.0));
        let now = got(card).expect("the failure card was resized");
        assert!(
            now.width > card_m.width && now.height > card_m.height,
            "{now:?}"
        );
        let corner = |id| {
            platform::monitor::PLACED.with(|r| {
                r.borrow()
                    .iter()
                    .rev()
                    .find(|(i, _)| *i == id)
                    .map(|(_, p)| (p.origin.0 + p.px.0 as i32, p.origin.1 + p.px.1 as i32))
            })
        };
        // the result widget's bottom-end corner is where it was (16 px in from the work area)
        assert_eq!(corner(thumb), Some((1920 - 16, 1080 - 16)));
    });
}

/// U-06 item 15: the trim player hides the result widget (never two widgets at once); closing
/// it brings the widget back with what it holds now. Its header has no Esc keycap any more.
#[test]
fn u06_15_the_trim_player_hides_the_result_widget_and_gives_it_back() {
    use crate::features::snip::screens::record_result::Thumb;
    use crate::features::snip::screens::trim_player::TrimPlayer;
    let screen = Rectangle::new(Point::ORIGIN, Size::new(1280.0, 720.0));
    let secs = std::time::Duration::from_secs(5);
    let mut w = Windows::default();
    let _ = w.show_record_thumb(Thumb::new(false, secs), screen);
    assert!(w.record_thumb_shown());
    let _ = w.show_trim_player(TrimPlayer::new(false, secs), screen);
    assert!(
        w.trim_player().is_some() && !w.record_thumb_shown(),
        "one widget at a time"
    );
    // a saved trim changes what the widget holds meanwhile
    w.record_thumb_mut().unwrap().duration = std::time::Duration::from_secs(2);
    let _ = w.close_trim_player();
    assert!(w.record_thumb_shown(), "back after the player closes");
    assert_eq!(
        w.record_thumb().unwrap().duration,
        std::time::Duration::from_secs(2)
    );
    let texts = crate::shared::kit::testing::shot::texts(
        TrimPlayer::new(false, secs).view(8.0).map(|_| ()),
    );
    assert!(
        !texts.iter().any(|t| t == "Esc"),
        "no Esc keycap: {texts:?}"
    );
}

/// U-06 item 18: the recording bar's list opens on the side with room, and its window stays
/// inside the work area: under a bar at the top, above a bar at the bottom.
#[test]
fn u06_18_the_bars_lists_open_where_there_is_room_inside_the_work_area() {
    use crate::features::snip::screens::record_bar::{Bar, Menu};
    let screen = Rectangle::new(Point::ORIGIN, Size::new(1280.0, 720.0));
    let work = Rectangle::new(Point::ORIGIN, Size::new(1280.0, 680.0)); // a taskbar under it
    let open = |spot: Point| {
        let mut w = Windows {
            record_work: work,
            record_spot: Some((spot.x as i32, spot.y as i32)),
            ..Windows::default()
        };
        let mut bar = Bar::new(false);
        bar.menu = Menu::Hide;
        let size = bar.size();
        let _ = w.show_record_bar(bar, screen, None);
        (
            w.record_bar().unwrap().above,
            w.record_bar_at().unwrap(),
            size,
        )
    };
    let (above, at, size) = open(Point::new(400.0, 84.0));
    assert!(
        !above && at == Point::new(400.0, 84.0),
        "top: under the bar {at:?}"
    );
    let (above, at, size2) = open(Point::new(400.0, 600.0));
    assert!(above, "bottom: above the bar");
    assert!(
        at.y >= work.y && at.y + size2.height <= work.y + work.height,
        "inside: {at:?}"
    );
    assert!(
        (at.y + size2.height - 600.0 - crate::shared::kit::recording::BAR_H).abs() < 1.0,
        "the bar stays where it was: {at:?}"
    );
    assert_eq!(size, size2);
}

/// Review fix 1: the window-closed event of the result widget's own window (sent after the trim
/// player hid it) does not lose the widget: it is back when the player closes.
#[test]
fn the_hidden_result_widget_survives_its_windows_close_event() {
    use crate::features::snip::screens::record_result::Thumb;
    use crate::features::snip::screens::trim_player::TrimPlayer;
    let screen = Rectangle::new(Point::ORIGIN, Size::new(1280.0, 720.0));
    let secs = std::time::Duration::from_secs(5);
    let mut w = Windows::default();
    let _ = w.show_record_thumb(Thumb::new(false, secs), screen);
    let old = w.record_thumb_window().unwrap();
    let _ = w.show_trim_player(TrimPlayer::new(false, secs), screen);
    let _ = w.update(Msg::Closed(old));
    let _ = w.close_trim_player();
    assert!(w.record_thumb_shown(), "the widget is back");
}

/// Review fix 2: a bar dragged while a list is open (above it, at the bottom) keeps the drop
/// point: when the list closes the bar is where it was dropped.
#[test]
fn a_bar_dragged_with_a_list_open_stays_where_it_was_dropped() {
    use crate::features::snip::screens::record_bar::{Bar, Menu};
    let screen = Rectangle::new(Point::ORIGIN, Size::new(1280.0, 720.0));
    let mut w = Windows {
        record_work: Rectangle::new(Point::ORIGIN, Size::new(1280.0, 680.0)),
        record_spot: Some((400, 600)),
        ..Windows::default()
    };
    let mut bar = Bar::new(false);
    bar.menu = Menu::Hide;
    let _ = w.show_record_bar(bar, screen, None);
    assert!(w.record_bar().unwrap().above);
    let _ = w.grab_record_bar();
    // dropped: the window's top (the list is above the bar) is 200 above the bar's
    let under = w.record_bar().unwrap().size().height - crate::shared::kit::recording::BAR_H;
    let drop = Point::new(500.0, 450.0 - under);
    let _ = w.bar_moved(drop);
    let _ = w.show_record_bar(Bar::new(false), screen, None); // the list closed
    assert_eq!(w.record_bar_at(), Some(Point::new(500.0, 450.0)));
}

/// F-04: the bar is as wide as what it shows; a dragged one keeps its centre when that changes
/// (ready to recording and back), so it does not jump.
#[test]
fn f04_a_dragged_recording_bar_keeps_its_centre_as_its_width_follows_what_it_shows() {
    use crate::features::snip::screens::record_bar::{Bar, Phase};
    let screen = Rectangle::new(Point::ORIGIN, Size::new(1280.0, 720.0));
    let mut w = Windows {
        record_work: screen,
        record_spot: Some((300, 200)),
        ..Windows::default()
    };
    let shows = |w: &mut Windows, phase| {
        let mut bar = Bar::new(false);
        bar.phase = phase;
        let width = bar.size().width;
        let _ = w.show_record_bar(bar, screen, None);
        (width, w.record_bar_at().unwrap().x + width / 2.0)
    };
    let (ready, centre) = shows(&mut w, Phase::Ready);
    let (live, after) = shows(&mut w, Phase::Recording);
    assert!(live > ready, "{ready} {live}");
    assert!((after - centre).abs() <= 1.0, "{centre} {after}");
    let (_, back) = shows(&mut w, Phase::Ready);
    assert!((back - centre).abs() <= 1.0, "{centre} {back}");
}

/// C-01: the recording bar docks beside its area only until the user drags it; a dragged spot
/// is kept for the session, through closing and opening the bar again.
#[test]
fn c01_19_a_dragged_recording_bar_keeps_its_spot_and_an_undragged_one_docks() {
    use crate::features::snip::screens::record_bar::Bar;
    let screen = Rectangle::new(Point::ORIGIN, Size::new(1280.0, 720.0));
    let area = |x| Rectangle::new(Point::new(x, 100.0), Size::new(300.0, 200.0));
    let mut w = Windows::default();
    let _ = w.show_record_bar(Bar::new(false), screen, Some(area(100.0)));
    let first = w.record_bar_at().expect("placed");
    let _ = w.close_record_bar();
    // not dragged: the next recording docks by its own area
    let _ = w.show_record_bar(Bar::new(false), screen, Some(area(800.0)));
    let second = w.record_bar_at().expect("placed");
    assert_ne!(first, second, "docked beside the new area");
    // dragged: the spot stays for the session
    let _ = w.grab_record_bar();
    let at = Point::new(33.0, 44.0);
    let _ = w.bar_moved(at);
    let id = w.record_bar_window().unwrap();
    let _ = w.update(Msg::BarSettled(drag::Settled::new(id, at, 1.0)));
    let _ = w.close_record_bar();
    let _ = w.show_record_bar(Bar::new(false), screen, Some(area(400.0)));
    assert_eq!(w.record_bar_at(), Some(Point::new(33.0, 44.0)));
}

/// U05-6: Default position of both result widgets is the bottom-end corner of the monitor's
/// work area (bottom right in LTR, bottom left in Arabic/RTL), above the taskbar with a margin;
/// dragging moves and remembers the position.
#[test]
fn u05_6_result_widget_default_position_ltr_rtl_and_drag_memory() {
    use crate::features::snip::screens::record_result::{CHIP, THUMB, Thumb};
    let work = iced::Rectangle::new(Point::new(100.0, 20.0), Size::new(1920.0, 1032.0));
    for sz in [THUMB, CHIP] {
        for (rtl, x) in [
            (false, work.x + work.width - sz.width - 16.0),
            (true, work.x + 16.0),
        ] {
            let _guard = crate::shared::kit::dir::scope(rtl);
            platform::monitor::PLACED.with(|p| p.borrow_mut().clear());
            let mut w = Windows::default();
            let _ = w.show_record_thumb(
                Thumb::new(sz == CHIP, std::time::Duration::from_secs(5)),
                work,
            );
            let placed = platform::monitor::PLACED
                .with(|p| p.borrow().last().copied())
                .unwrap()
                .1;
            assert_eq!(
                placed.logical_origin(),
                Point::new(x, work.y + work.height - sz.height - 16.0)
            );
        }
    }

    // Dragging remembers the spot (once it settles); an un-grabbed move (the OS's own, at
    // opening) is no drag.
    let mut windows = Windows::default();
    let _ = windows.show_record_thumb(Thumb::new(false, std::time::Duration::from_secs(5)), work);
    let id = windows.record_thumb_window().expect("result window open");
    let _ = windows.update(Msg::Moved(id, Point::new(10.0, 10.0)));
    assert_eq!(windows.thumb_drag.moved(Point::ORIGIN), None);
    let _ = windows.grab_record_thumb();
    let dragged = Point::new(420.0, 310.0);
    let _ = windows.update(Msg::Moved(id, dragged));
    let _ = windows.update(Msg::ThumbSettled(drag::Settled::new(id, dragged, 1.0)));
    let _ = windows.close_record_thumb();
    let _ = windows.show_record_thumb(Thumb::new(false, std::time::Duration::from_secs(5)), work);
    let p = platform::monitor::PLACED
        .with(|p| p.borrow().last().copied())
        .unwrap()
        .1;
    assert_eq!(p.origin, (420, 310));
}

/// P-09 (owner 2026-12-02): the Steps strip is always there while steps exist and Snip
/// neither captures it nor covers it.
mod p09_strip {
    use super::*;
    use crate::features::snip::screens::steps::{Msg as S, Step};
    use std::sync::Arc;

    fn screen() -> platform::monitor::Place {
        platform::monitor::Place {
            origin: (0, 0),
            px: (1920, 1080),
            scale: 1.0,
        }
    }

    /// Windows with a strip whose first step has just been packed (so `open_steps` runs).
    pub(super) fn opened(overlay: Option<window::Id>) -> (Windows, window::Id) {
        let mut w = Windows {
            overlay,
            steps: Some((None, Strip::new(screen(), [0.0; 4], false))),
            ..Windows::default()
        };
        let step = Arc::new(Step::new(&picture(60, 40)).unwrap());
        let _ = w.update(Msg::Steps(S::Ready(step, None)));
        let id = w.steps_window().expect("the strip's window opens");
        (w, id)
    }

    /// P09-1: the strip is never a Snip target and never lifted into Snip's grab
    /// (`widgets_in_grab` lifted it: the frozen picture held the strip, and a snip over it
    /// captured it); `no_pick` is really asked of its window.
    #[test]
    fn p09_1_the_strip_is_never_in_snips_grab_nor_a_target() {
        let (_, id) = opened(None);
        assert!(platform::windows::unpicked(id));
        assert!(!platform::windows::in_captures(id));
        assert!(platform::windows::NO_PICKED.with(|s| s.borrow().contains(&id)));
    }

    /// P09-2 (Windows): while the overlay is up the strip stacks above it (owned by it) and a
    /// click never activates it, so its buttons get their own clicks and the keys stay with
    /// the overlay. Without an overlay (Linux, tests) nothing is stacked.
    #[test]
    fn p09_2_the_strip_stacks_above_the_overlay_and_never_takes_the_keys() {
        let overlay = window::Id::unique();
        let (mut w, id) = opened(Some(overlay));
        let stacked = platform::windows::STACKED.with(|s| s.borrow().clone());
        assert!(stacked.contains(&(id, overlay)), "{stacked:?}");
        assert!(platform::windows::STAY_TOP.with(|s| s.borrow().contains(&id)));
        // (the overlay is not up yet: nothing locks it)
        assert!(!platform::windows::NO_ACTIVATED.with(|s| s.borrow().contains(&id)));
        let _ = w.overlay_up(true);
        assert!(platform::windows::NO_ACTIVATED.with(|s| s.borrow().contains(&id)));
        let (w, other) = opened(None);
        let stacked = platform::windows::STACKED.with(|s| s.borrow().clone());
        assert!(!stacked.iter().any(|(s, _)| *s == other));
        assert!(!platform::windows::NO_ACTIVATED.with(|s| s.borrow().contains(&other)));
        // a screen's overlay window opening later re-raises it
        let _ = w.raise_strip();
        assert!(platform::windows::RAISED.with(|s| s.borrow().contains(&other)));
    }

    /// K5 (G7): a strip opened while Snip's overlay is up is never activated from its first
    /// frame; one opened with no overlay up is not.
    #[test]
    fn k5_a_strip_opened_during_snip_is_locked_at_creation() {
        let overlay = window::Id::unique();
        let mut w = Windows {
            overlay: Some(overlay),
            overlay_up: true,
            steps: Some((None, Strip::new(screen(), [0.0; 4], false))),
            ..Windows::default()
        };
        let step = Arc::new(Step::new(&picture(60, 40)).unwrap());
        let _ = w.update(Msg::Steps(S::Ready(step, None)));
        let id = w.steps_window().unwrap();
        assert!(platform::windows::NO_ACTIVATED.with(|s| s.borrow().contains(&id)));
    }

    /// K5 (G7): outside Snip the strip takes keys after a click: when the overlay goes, the
    /// no-activate bit is cleared (Windows; the overlay's window is `overlay`).
    #[test]
    fn k5_outside_snip_a_click_on_the_strip_lets_it_take_keys() {
        let overlay = window::Id::unique();
        let (mut w, id) = opened(Some(overlay));
        let _ = w.overlay_up(true);
        assert!(!platform::windows::ACTIVATABLE.with(|s| s.borrow().contains(&id)));
        let _ = w.overlay_up(false);
        assert!(platform::windows::ACTIVATABLE.with(|s| s.borrow().contains(&id)));
        // and Linux (no overlay window of ours): nothing to toggle
        let (mut w, other) = opened(None);
        let _ = w.overlay_up(true);
        let _ = w.overlay_up(false);
        assert!(!platform::windows::ACTIVATABLE.with(|s| s.borrow().contains(&other)));
    }

    /// P09-3: the strip outside Snip: still there after a grab out and back (Linux); the
    /// Studio holding the steps is the one thing that closes it (its steps stay).
    #[test]
    fn p09_3_steps_keep_their_strip_until_closed_or_the_studio_holds_them() {
        let (mut w, strip) = floating_windows_with_strip();
        let _ = w.leave_frame_as(1, true, false);
        let _ = w.back_in_frame(Some(1));
        assert_eq!(w.steps_window(), Some(strip));
        assert_eq!(w.steps(), Some(1));
        let _ = w.open_studio(None);
        let _ = w.update(Msg::Closed(strip));
        assert_eq!(w.steps_window(), None, "the Studio holds them: no strip");
        assert!(w.steps.is_some());
    }

    fn floating_windows_with_strip() -> (Windows, window::Id) {
        let (mut w, _, strip) = floating_windows();
        let step = Arc::new(Step::new(&picture(60, 40)).unwrap());
        assert!(w.steps.as_mut().unwrap().1.push(step));
        w.pins.clear();
        (w, strip)
    }
}

/// VM W-A: the trim view (860x624) opens fully inside the work area of the ACTIVE screen, whatever
/// screen the recording was made on; a screen smaller than the view shrinks it; mixed DPI keeps
/// the view on the screen it opens on, at that screen's scale.
#[test]
fn w_a_the_trim_view_opens_inside_the_active_screen() {
    use crate::features::snip::screens::trim_player::TrimPlayer;
    use crate::shared::platform::monitor::{PLACED, Place};
    use crate::shared::widget::screen::test_screens;
    let secs = std::time::Duration::from_secs(5);
    let small = Place {
        origin: (0, 0),
        px: (956, 835),
        scale: 1.0,
    };
    let tiny = Place {
        origin: (0, 0),
        px: (700, 500),
        scale: 1.0,
    };
    let right = Place {
        origin: (1920, 0),
        px: (2880, 1620),
        scale: 1.5,
    };
    let left = Place {
        origin: (0, 0),
        px: (1920, 1080),
        scale: 1.0,
    };
    // (screens, pointer, the screen the recording thinks it was on)
    let stale = Rectangle::new(Point::ORIGIN, Size::new(1920.0, 1080.0));
    for (screens, pointer, on) in [
        (vec![small], Some((100, 100)), small),
        (vec![tiny], Some((100, 100)), tiny),
        (vec![left, right], Some((2500, 300)), right),
        (vec![left, right], Some((100, 100)), left),
    ] {
        test_screens(screens, pointer);
        PLACED.with(|p| p.borrow_mut().clear());
        let mut w = Windows::default();
        let _ = w.show_trim_player(TrimPlayer::new(false, secs), stale);
        let id = w.trim_player_window().unwrap();
        let at = PLACED.with(|p| {
            p.borrow()
                .iter()
                .rev()
                .find(|(i, _)| *i == id)
                .map(|(_, p)| *p)
        });
        let at = at.expect("placed");
        let work = crate::shared::widget::screen::work_area(on);
        assert_eq!(at.scale, on.scale, "{on:?}");
        let (x, y) = at.origin;
        assert!(
            x >= work.origin.0
                && y >= work.origin.1
                && x + at.px.0 as i32 <= work.origin.0 + work.px.0 as i32
                && y + at.px.1 as i32 <= work.origin.1 + work.px.1 as i32,
            "{on:?}: the view {at:?} is inside {work:?}"
        );
    }
    test_screens(vec![], None);
}

/// W-01 K2 (G9, G3): every widget opens on the ACTIVE screen, in physical px at that screen's
/// own scale. Two screens, 1.0 and 1.5; the pointer (the action) is on the second.
mod k2_active_screen {
    use super::*;
    use crate::shared::platform::monitor::{PLACED, Place};
    use crate::shared::widget::screen::test_screens;

    const A: Place = Place {
        origin: (0, 0),
        px: (1920, 1080),
        scale: 1.0,
    };
    const B: Place = Place {
        origin: (1920, 0),
        px: (2880, 1620),
        scale: 1.5,
    };

    fn placed(id: window::Id) -> Vec<Place> {
        PLACED.with(|p| {
            (p.borrow().iter())
                .filter(|(i, _)| *i == id)
                .map(|(_, pl)| *pl)
                .collect()
        })
    }

    fn inside(p: Place, screen: Place) -> bool {
        let (x, y) = p.origin;
        x >= screen.origin.0
            && y >= screen.origin.1
            && x + p.px.0 as i32 <= screen.origin.0 + screen.px.0 as i32
            && y + p.px.1 as i32 <= screen.origin.1 + screen.px.1 as i32
    }

    /// The update card, the failure card and a toast with no place go to the
    /// pointer's screen (before: the primary one), centred, at that screen's scale.
    #[test]
    fn k2_a_card_opened_by_an_action_on_screen_2_lands_on_screen_2() {
        for (pointer, screen) in [((2500, 300), B), ((100, 100), A)] {
            test_screens(vec![A, B], Some(pointer));
            PLACED.with(|p| p.borrow_mut().clear());
            let mut w = Windows::default();
            let _ = w.update_card(update_card::Card::preview(
                "0.6.2",
                "Notes",
                "https://example.invalid",
            ));
            let _ = w.failure(super::super::failure::Failure {
                headline: "Title".into(),
                hint: "Hint".into(),
                detail: String::new(),
                fix: None,
            });
            let _ = w.toast(
                "Saved",
                crate::shared::kit::toast::Tone::Neutral,
                None,
                2000,
            );
            let ids = [
                w.update_card.as_ref().unwrap().0,
                w.failure.as_ref().unwrap().0,
                w.toasts.last().unwrap().0,
            ];
            for id in ids {
                let p = placed(id);
                assert_eq!(p.len(), 1, "placed once: {p:?}");
                assert_eq!(p[0].scale, screen.scale);
                assert!(inside(p[0], screen), "{:?} on {screen:?}", p[0]);
                // centred
                let mid = p[0].origin.0 + p[0].px.0 as i32 / 2;
                assert!((mid - (screen.origin.0 + screen.px.0 as i32 / 2)).abs() <= 1);
            }
        }
    }

    /// The recording widgets: physical px at the recording's scale (before: the logical px
    /// of the monitor the window happened to open on).
    #[test]
    fn k2_the_recording_widgets_are_placed_in_physical_px_at_the_screens_scale() {
        use crate::features::snip::screens::record_bar::Bar;
        use crate::features::snip::screens::record_result::Thumb;
        use crate::features::snip::screens::trim_player::TrimPlayer;
        let screen = Rectangle::new(B.logical_origin(), B.size());
        let secs = std::time::Duration::from_secs(5);
        PLACED.with(|p| p.borrow_mut().clear());
        let mut w = Windows {
            record_place: B,
            ..Windows::default()
        };
        let _ = w.show_record_bar(Bar::new(false), screen, None);
        let _ = w.show_record_thumb(Thumb::new(false, secs), screen);
        let _ = w.show_trim_player(TrimPlayer::new(false, secs), screen);
        let _ = w.show_zone_outlines(&[Place {
            origin: (2000, 200),
            px: (300, 200),
            scale: 1.5,
        }]);
        let ids = [
            w.record_bar_window().unwrap(),
            w.record_thumb_window().unwrap(),
            w.trim_player_window().unwrap(),
            w.zone_outlines[0].0,
        ];
        for id in ids {
            let p = placed(id);
            assert_eq!(p.len(), 1, "{p:?}");
            assert_eq!(p[0].scale, 1.5);
            assert!(inside(p[0], B), "{:?} on screen 2", p[0]);
        }
        // the zone outline is exactly where the zone is
        assert_eq!(placed(ids[3])[0].origin, (2000, 200));
        // a move of the bar is physical too (a spot it was left at)
        w.record_spot = Some((2100, 120));
        PLACED.with(|p| p.borrow_mut().clear());
        let _ = w.show_record_bar(Bar::new(false), screen, None);
        assert_eq!(placed(ids[0])[0].origin, (2100, 120));
    }
}

/// W-01 K3 (G1, G2, G5): a dragged widget stays where it was dropped, on any screen, and is
/// remembered per screen in physical px. Two screens, 1.0 and 1.5.
mod k3_drag_and_memory {
    use super::*;
    use crate::features::snip::screens::record_bar::Bar;
    use crate::features::snip::screens::record_result::Thumb;
    use crate::shared::platform::monitor::{PLACED, Place};
    use crate::shared::widget::screen::test_screens;

    const A: Place = Place {
        origin: (0, 0),
        px: (1920, 1080),
        scale: 1.0,
    };
    const B: Place = Place {
        origin: (1920, 0),
        px: (2880, 1620),
        scale: 1.5,
    };

    fn last(id: window::Id) -> Place {
        PLACED.with(|p| {
            (p.borrow().iter().rev())
                .find(|(i, _)| *i == id)
                .map(|(_, pl)| *pl)
                .unwrap()
        })
    }

    /// A recording on `rec`, the bar open there.
    fn recording(rec: Place) -> (Windows, Rectangle) {
        test_screens(vec![A, B], None);
        let screen = Rectangle::new(rec.logical_origin(), rec.size());
        let mut w = Windows {
            record_place: rec,
            record_work: crate::app::windows::work_rect(rec),
            ..Windows::default()
        };
        let _ = w.show_record_bar(Bar::new(false), screen, None);
        (w, screen)
    }

    /// Drags the open bar to `at` (logical px at screen 2's 1.5) and lets it settle there.
    fn drag_bar(w: &mut Windows, at: Point, scale: f32) {
        let id = w.record_bar_window().unwrap();
        let _ = w.grab_record_bar();
        let _ = w.update(Msg::Moved(id, at));
        let _ = w.update(Msg::BarSettle(1));
        let _ = w.update(Msg::BarSettled(drag::Settled::new(id, at, scale)));
    }

    /// K3-1 (G1): the bar dragged to screen 2 while recording on screen 1 stays on screen 2
    /// through ten beats (before: every beat clamped it back into the recording's screen).
    #[test]
    fn k3_1_a_bar_dragged_to_screen_2_stays_there_while_recording_on_screen_1() {
        let (mut w, screen) = recording(A);
        let id = w.record_bar_window().unwrap();
        drag_bar(&mut w, Point::new(1500.0, 100.0), 1.5);
        let before = PLACED.with(|p| p.borrow().len());
        for beat in 0..10 {
            let _ = w.show_record_bar(Bar::new(false), screen, None);
            assert_eq!(
                w.record_bar_at(),
                Some(Point::new(1500.0, 100.0)),
                "beat {beat}"
            );
        }
        // the window is the user's: no beat put it back (nor anywhere)
        assert_eq!(PLACED.with(|p| p.borrow().len()), before);
        assert_eq!(w.record_spot, Some((2250, 150)));
        let _ = id;
    }

    /// K3-2 (G5): a result widget dropped on the 1.5x screen reopens at the same physical spot.
    #[test]
    fn k3_2_a_result_widget_dropped_on_a_1_5x_screen_reopens_at_the_same_physical_spot() {
        test_screens(vec![A, B], None);
        let screen = Rectangle::new(B.logical_origin(), B.size());
        let secs = std::time::Duration::from_secs(5);
        let mut w = Windows {
            record_place: B,
            ..Windows::default()
        };
        let _ = w.show_record_thumb(Thumb::new(false, secs), screen);
        let id = w.record_thumb_window().unwrap();
        let at = Point::new(1400.0, 300.0);
        let _ = w.grab_record_thumb();
        let _ = w.update(Msg::Moved(id, at));
        let _ = w.update(Msg::ThumbSettled(drag::Settled::new(id, at, 1.5)));
        let _ = w.close_record_thumb();
        let _ = w.show_record_thumb(Thumb::new(false, secs), screen);
        let p = last(w.record_thumb_window().unwrap());
        assert_eq!((p.origin, p.scale), ((2100, 450), 1.5), "{p:?}");
    }

    /// K3-3 (G2): what was left on screen 2 is not used on screen 1, and is used on screen 2.
    #[test]
    fn k3_3_a_spot_left_on_screen_2_is_not_used_on_screen_1() {
        let (mut w, screen_a) = recording(A);
        let docked = last(w.record_bar_window().unwrap());
        drag_bar(&mut w, Point::new(1500.0, 100.0), 1.5);
        let _ = w.close_record_bar();
        // the next recording, on screen 1: the docked default again (nothing of the drag's path)
        let _ = w.show_record_bar(Bar::new(false), screen_a, None);
        let on_1 = last(w.record_bar_window().unwrap());
        assert_eq!(on_1.origin, docked.origin, "{on_1:?}");
        let _ = w.close_record_bar();
        // on screen 2: where it was left
        w.record_place = B;
        w.record_work = crate::app::windows::work_rect(B);
        let screen_b = Rectangle::new(B.logical_origin(), B.size());
        let _ = w.show_record_bar(Bar::new(false), screen_b, None);
        let on_2 = last(w.record_bar_window().unwrap());
        assert_eq!((on_2.origin, on_2.scale), ((2250, 150), 1.5), "{on_2:?}");
    }

    /// K3-4: a bar left past every screen's edge comes back onto SOME screen, not the recording's.
    #[test]
    fn k3_4_a_spot_past_every_edge_is_kept_on_some_screen() {
        // (the bar is as wide as its words: at some of these scales it ends on a part of a px)
        for scale in [1.1, 1.25, 1.3, 1.35, 1.5, 1.7, 1.75] {
            let (mut w, screen) = recording(A);
            test_screens(vec![A, Place { scale, ..B }], None);
            w.record_spot = Some((9000, 9000));
            let _ = w.show_record_bar(Bar::new(false), screen, None);
            let p = last(w.record_bar_window().unwrap());
            assert!(p.origin.0 + (p.px.0 as i32) <= 1920 + 2880, "{p:?}");
            assert!(p.origin.1 + (p.px.1 as i32) <= 1620, "{p:?}");
        }
    }
}

/// W-G: at XL on a 956 x 835 screen the result widget opens clear of the shown Steps strip (it
/// opened over its lower half and over the "Saved" toast), inside the screen.
#[test]
fn w_g_the_result_widget_keeps_off_the_steps_strip_at_xl() {
    use crate::features::snip::screens::record_result::Thumb;
    use crate::shared::config::WidgetSize::Xl;
    let screen = Rectangle::new(Point::ORIGIN, Size::new(956.0, 835.0));
    let monitor = platform::monitor::Place {
        origin: (0, 0),
        px: (956, 835),
        scale: 1.0,
    };
    let secs = std::time::Duration::from_secs(5);
    let mut c = Config::default();
    c.general.widget_size = Xl;
    config::with_test_config(c, || {
        let mut w = Windows {
            record_place: monitor,
            ..Windows::default()
        };
        w.show_steps_at(monitor, Point::new(798.0, 268.0));
        let strip = w.steps_rect().expect("the strip is up");
        platform::monitor::PLACED.with(|r| r.borrow_mut().clear());
        let _ = w.show_record_thumb(Thumb::new(false, secs), screen);
        let id = w.record_thumb_window().unwrap();
        let at = platform::monitor::PLACED.with(|r| {
            r.borrow()
                .iter()
                .rev()
                .find(|(i, _)| *i == id)
                .map(|(_, p)| p.rect())
        });
        let at = at.expect("the widget was placed");
        assert_eq!(at.width, 494.0, "XL");
        assert!(!at.intersects(&strip), "{at:?} over {strip:?}");
        assert!(
            at.x >= 0.0 && at.y >= 0.0 && at.x + at.width <= 956.0 && at.y + at.height <= 835.0
        );
    });
}

/// W-G: the strip's window closing while it is hidden under the toolbar clears that state (a
/// strip opened again is not born hidden).
#[test]
fn w_g_a_closed_strip_is_no_longer_covered() {
    let monitor = platform::monitor::Place {
        origin: (0, 0),
        px: (956, 835),
        scale: 1.0,
    };
    let mut w = Windows::default();
    w.show_steps_at(monitor, Point::new(798.0, 268.0));
    let _ = w.cover_strip(true);
    assert!(w.strip_covered());
    let id = w.steps_window().unwrap();
    let _ = w.update(Msg::Closed(id));
    assert!(!w.strip_covered());
}

/// P2 item 3: the Steps strip's Copy and Copy all decode, encode and write off the UI thread.
mod p2_steps_copy {
    use super::*;
    use crate::features::snip::screens::steps::{DECODES, Key, Msg as S, Step};
    use std::sync::Arc;

    fn strip_of(n: usize) -> Windows {
        let (mut w, _, strip) = floating_windows();
        let _ = strip;
        for _ in 0..n {
            let step = Arc::new(Step::new(&picture(60, 40)).unwrap());
            assert!(w.steps.as_mut().unwrap().1.push(step));
        }
        w
    }

    /// What the task's background work sends, waited for.
    fn sent(task: Task<Msg>) -> Vec<Msg> {
        iced_runtime::task::into_stream(task)
            .map(iced::futures::executor::block_on_stream)
            .into_iter()
            .flatten()
            .filter_map(|a| match a {
                iced_runtime::Action::Output(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    fn copied(msgs: &[Msg]) -> bool {
        msgs.iter()
            .any(|m| matches!(m, Msg::Steps(S::Copied(true))))
    }

    #[test]
    fn p2_3_copy_all_never_decodes_on_the_ui_thread() {
        let mut w = strip_of(4);
        DECODES.with(|n| n.set(0));
        let task = w.update(Msg::Steps(S::Key(Key::CopyAll)));
        assert_eq!(DECODES.with(|n| n.get()), 0, "the UI thread decoded a step");
        assert!(copied(&sent(task)), "Copy all still copies");
        assert_eq!(
            crate::features::circle::actions::copy::copied::image().map(|(w, _)| w),
            Some(40 + 44 + 16 + 60 + 40)
        );
    }

    #[test]
    fn p2_3_copy_never_decodes_on_the_ui_thread() {
        let mut w = strip_of(3);
        let _ = w.update(Msg::Steps(S::Key(Key::Down))); // a step is picked
        DECODES.with(|n| n.set(0));
        let task = w.update(Msg::Steps(S::Key(Key::Copy)));
        assert_eq!(DECODES.with(|n| n.get()), 0, "the UI thread decoded a step");
        assert!(copied(&sent(task)), "Copy still copies");
        assert_eq!(
            crate::features::circle::actions::copy::copied::image(),
            Some((60, 40))
        );
    }
}

/// P2 item 4: a pin's Copy, Save and drag-out copy the pixels and write the file off the UI thread.
mod p2_pins {
    use super::*;

    fn sent(task: Task<Msg>) -> Vec<Msg> {
        iced_runtime::task::into_stream(task)
            .map(iced::futures::executor::block_on_stream)
            .into_iter()
            .flatten()
            .filter_map(|a| match a {
                iced_runtime::Action::Output(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn p2_4_pin_copy_copies_the_pixels_off_the_ui_thread() {
        let (mut w, pin, _) = floating_windows();
        PIXEL_COPIES.with(|n| n.set(0));
        let task = w.on_pin(pin, PinMsg::Copy);
        assert_eq!(PIXEL_COPIES.with(|n| n.get()), 0, "the UI thread copied");
        let _ = sent(task); // waits for the background work
        assert_eq!(
            crate::features::circle::actions::copy::copied::image(),
            Some((200, 100))
        );
    }

    #[test]
    fn p2_4_pin_drag_out_writes_its_file_off_the_ui_thread() {
        let (mut w, pin, _) = floating_windows();
        PIXEL_COPIES.with(|n| n.set(0));
        let task = w.on_pin(pin, PinMsg::DragOut);
        assert_eq!(PIXEL_COPIES.with(|n| n.get()), 0, "the UI thread copied");
        assert!(
            w.pins[0].dragged.is_none(),
            "nothing yet: the file is being written"
        );
        let msgs = sent(task);
        crate::features::snip::annotate::dragout::TEST_DROP.set(Some(true));
        for m in msgs {
            let _ = w.update(m);
        }
        assert!(
            w.pins[0]
                .dragged
                .as_ref()
                .is_some_and(|f| f.path().exists())
        );
    }
}

/// L-01: onboarding's save makes the new config current before the windows hear of it; the
/// tray is still rebuilt in the picked language.
#[test]
fn l01_a_language_picked_in_onboarding_is_followed() {
    use crate::features::translate::screens::language_picker as picker;
    use crate::shared::app_language::{Lang, current, restore, snapshot};
    use crate::shared::config;
    use crate::shared::platform::tray::REFRESHES;
    use crate::shared::secrets::MemoryStore;
    let language = snapshot();
    let path = std::env::temp_dir().join(format!("oc-l01-onboard-{}.toml", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut saved = Config::default();
    saved.general.language = "fr".into();
    // the running config is already the new one, as after the real save
    config::with_test_config(saved, || {
        let mut state = onboarding::State::new(
            Config::default(),
            Some(path.clone()),
            Box::new(MemoryStore::default()),
        );
        let mut pick = |m| onboarding::update(&mut state, onboarding::Message::Language(m));
        pick(picker::Msg::Query("fren".into()));
        pick(picker::Msg::First);
        restore((Lang::En, Lang::En));
        let mut windows = Windows {
            onboarding: Some((window::Id::unique(), state)),
            ..Default::default()
        };
        let refreshed = REFRESHES.get();
        let _ = windows.update(Msg::Onboarding(onboarding::Message::Finish));
        assert!(windows.onboarding.is_none(), "finished");
        assert_eq!(current(), Lang::Fr);
        assert_eq!(REFRESHES.get(), refreshed + 1, "the tray is rebuilt");
    });
    let _ = std::fs::remove_file(&path);
    restore(language);
}

fn said(windows: &Windows) -> Vec<String> {
    windows.toasts().into_iter().map(|(t, _)| t).collect()
}

/// B-12: a new message replaces the old one at once, so they never pile up; one with an
/// action word (Undo) stays beside it, and the new one is placed off it.
#[test]
fn b12_a_new_message_replaces_the_old_one_and_keeps_an_action() {
    let mut w = Windows::default();
    let at = Some(platform::monitor::Place::default());
    let _ = w.toast("Saved", true, at, 1800);
    let _ = w.toast("Copied", true, at, 1800);
    assert_eq!(said(&w), ["Copied"]);
    let _ = w.toast_with("Snip closed", true, at, 5000, Some("Undo"));
    assert_eq!(said(&w), ["Snip closed"], "a new one with an action too");
    let _ = w.toast("Saved", true, at, 1800);
    let _ = w.toast("Copied", true, at, 1800);
    assert_eq!(said(&w), ["Snip closed", "Copied"], "Undo is not lost");
    assert_eq!(w.toast_clock.len(), 2);
    let rects: Vec<_> = w.toast_at.iter().map(|(_, p)| p.rect()).collect();
    assert!(!rects[0].intersects(&rects[1]), "{rects:?}");
}

/// B-12: while a picture is taken (where the system can't keep a window out of it) no
/// message is on screen: an open one leaves, a new one waits, and they come back after.
#[test]
fn b12_no_message_is_on_screen_while_a_picture_is_taken() {
    let mut w = Windows::default();
    let _ = w.toast_with("Snip closed", true, None, 60_000, Some("Undo"));
    let _ = w.toast("Pinned", true, None, 1800);
    let _ = w.hush_as(true);
    assert!(said(&w).is_empty(), "{:?}", said(&w));
    let _ = w.toast("Saved", true, None, 1800);
    let _ = w.toast("Copied", true, None, 1800);
    let _ = w.exported("/tmp/a.png".into());
    assert!(
        said(&w).is_empty(),
        "nothing opens meanwhile: {:?}",
        said(&w)
    );
    let _ = w.hush_as(false);
    let back = said(&w);
    assert_eq!(back.len(), 3, "{back:?}");
    assert!(back.contains(&"Snip closed".into()) && back.contains(&"Copied".into()));
    assert!(
        !back.contains(&"Pinned".into()),
        "one already read stays away"
    );
    assert!(w.exported.is_some(), "the card too");
    // an action that was called off while waiting stays away
    let _ = w.hush_as(true);
    let _ = w.close_action_toasts();
    let _ = w.hush_as(false);
    assert!(!said(&w).contains(&"Snip closed".into()), "{:?}", said(&w));
}

/// B-12: an error is never lost: one on screen comes back after the picture, a waiting one
/// is not replaced by what follows (the recording's end), and only a newer error takes its
/// place.
#[test]
fn b12_an_error_is_never_lost() {
    let mut w = Windows::default();
    let _ = w.toast("Mic lost", false, None, 60_000);
    let _ = w.hush_as(true);
    assert!(said(&w).is_empty());
    let _ = w.toast("Saved", true, None, 1800);
    let _ = w.hush_as(false);
    assert_eq!(said(&w), ["Mic lost", "Saved"], "both, the error first");
    let _ = w.toast("Copied", true, None, 1800);
    assert_eq!(said(&w), ["Mic lost", "Copied"], "a later one keeps it too");
    let _ = w.hush_as(true);
    let _ = w.toast("Could not save", false, None, 6000);
    let _ = w.toast("Saved", true, None, 1800);
    let _ = w.hush_as(false);
    assert_eq!(said(&w), ["Could not save", "Saved"], "the newest error");
    let _ = w.toast("Export failed", false, None, 6000);
    assert_eq!(said(&w), ["Export failed"]);
}

/// B-12: an action's time runs from when it was said: once its Undo has run out it is not
/// shown. A plain message never seen keeps its whole time.
#[test]
fn b12_a_run_out_undo_is_not_shown() {
    let mut w = Windows::default();
    let _ = w.toast_with("Discarded", true, None, 20, Some("Undo"));
    let _ = w.hush_as(true);
    let _ = w.toast_with("Snip closed", true, None, 20, Some("Undo"));
    let _ = w.toast("Saved", true, None, 20);
    std::thread::sleep(std::time::Duration::from_millis(40));
    let _ = w.hush_as(false);
    assert_eq!(said(&w), ["Saved"]);
}

/// B-12: the grab of a capture takes a message off the screen (and waits for it); with no
/// message it waits for nothing.
#[test]
fn b12_a_grab_waits_only_when_a_message_is_up() {
    let mut w = Windows::default();
    assert!(w.leave_frame_as(1, true, true).is_none(), "no wait");
    let _ = w.toast("Saved", true, None, 1800);
    assert!(w.leave_frame_as(2, true, true).is_some(), "Snip's grab too");
    assert!(said(&w).is_empty());
}

/// The page of the Settings window `id` after `task`'s widget operations: its view's top and
/// height, how far down it is, and the marked row.
fn scrolled(
    windows: &Windows,
    id: window::Id,
    task: Task<Msg>,
) -> (Rectangle, f32, Option<Rectangle>) {
    use crate::features::settings::search::PAGE;
    use iced::advanced::widget::{Id, Operation, operation};
    use iced::futures::{FutureExt, StreamExt};
    #[derive(Default)]
    struct Probe {
        view: Rectangle,
        down: f32,
        marked: Option<Rectangle>,
    }
    impl Operation for Probe {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn scrollable(
            &mut self,
            id: Option<&Id>,
            bounds: Rectangle,
            _: Rectangle,
            translation: iced::Vector,
            _: &mut dyn operation::Scrollable,
        ) {
            if id == Some(&PAGE.into()) {
                (self.view, self.down) = (bounds, translation.y);
            }
        }
        fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
            if id == Some(&crate::shared::kit::setting_row::MARKED.into()) {
                self.marked = Some(bounds);
            }
        }
    }
    let mut r = crate::shared::kit::testing::shot::renderer();
    let size = Size::new(900.0, 500.0);
    let mut ui =
        iced_runtime::UserInterface::build(windows.view(id), size, Default::default(), &mut r);
    // (what is ready now: the widget operations; background work never is)
    let mut actions = iced_runtime::task::into_stream(task);
    while let Some(Some(action)) = actions.as_mut().and_then(|a| a.next().now_or_never()) {
        if let iced_runtime::Action::Widget(mut op) = action {
            loop {
                ui.operate(&r, op.as_mut());
                match op.finish() {
                    operation::Outcome::Chain(next) => op = next,
                    _ => break,
                }
            }
        }
    }
    // (a glide's one step, with the system's motion off)
    crate::shared::kit::motion::set_reduced(true);
    let now = [iced::Event::Window(window::Event::RedrawRequested(
        Instant::now(),
    ))];
    let mut clipboard = iced::advanced::clipboard::Null;
    let away = iced::mouse::Cursor::Unavailable;
    let _ = ui.update(&now, away, &mut r, &mut clipboard, &mut Vec::new());
    crate::shared::kit::motion::set_reduced(false);
    let mut probe = Probe::default();
    ui.operate(&r, &mut probe);
    (probe.view, probe.down, probe.marked)
}

fn settings_window() -> (Windows, window::Id) {
    use crate::features::settings::Message as S;
    let mut windows = Windows::default();
    let _ = windows.open(Kind::Settings);
    let _ = windows.update(Msg::Settings(S::Height(500.0)));
    let _ = windows.update(Msg::Settings(S::Width(900.0)));
    let id = windows.id(Kind::Settings).unwrap();
    (windows, id)
}

/// F-01, through the window's messages: a search pick brings its row into view.
#[test]
fn f01_a_pick_in_the_window_scrolls_to_the_row() {
    use crate::features::settings::Message as S;
    let (mut windows, id) = settings_window();
    let _ = windows.update(Msg::Settings(S::SearchInput("updates".into())));
    let task = windows.update(Msg::Settings(S::SearchPick(0)));
    let (view, down, marked) = scrolled(&windows, id, task);
    let row = marked.expect("the hit's row");
    assert!(
        row.y - down >= view.y - 0.5 && row.y - down + row.height <= view.y + view.height + 0.5,
        "{row:?} scrolled {down} outside {view:?}"
    );
}

/// F-01, through the window's key subscription: End reaches the end, and only Settings'
/// window's keys do.
#[test]
fn f01_end_in_the_window_scrolls_its_page() {
    use iced::advanced::subscription::{Event as E, into_recipes};
    use iced::futures::{FutureExt, StreamExt};
    use iced::keyboard::{self, Key, key};
    let (mut windows, id) = settings_window();
    let end = |at: window::Id, windows: &Windows| -> Vec<Msg> {
        let event = iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(key::Named::End),
            modified_key: Key::Named(key::Named::End),
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        });
        let mut sent = Vec::new();
        for recipe in into_recipes(windows.subscription()) {
            let input = iced::futures::stream::iter([E::Interaction {
                window: at,
                event: event.clone(),
                status: iced::event::Status::Ignored,
            }]);
            let mut out = recipe.stream(input.boxed());
            while let Some(Some(msg)) = out.next().now_or_never() {
                if matches!(msg, Msg::Settings(_)) {
                    sent.push(msg);
                }
            }
        }
        sent
    };
    let elsewhere = end(window::Id::unique(), &windows);
    for msg in elsewhere {
        let task = windows.update(msg);
        assert_eq!(scrolled(&windows, id, task).1, 0.0, "another window's End");
    }
    let sent = end(id, &windows);
    assert!(!sent.is_empty(), "End is heard");
    let mut down = 0.0;
    for msg in sent {
        let task = windows.update(msg);
        down = f32::max(down, scrolled(&windows, id, task).1);
    }
    assert!(down > 0.0, "the page scrolled");
    // ... and the wheel passed on from beside the scroll area moves it too
    let notch = iced::mouse::ScrollDelta::Lines { x: 0.0, y: -3.0 };
    let wheel = crate::features::settings::Message::Wheel(notch);
    let task = windows.update(Msg::Settings(wheel));
    assert_eq!(scrolled(&windows, id, task).1, 180.0, "the wheel");
}

/// B-12: a plain message that waited too long is old news and stays away; an error never is.
#[test]
fn b12_a_stale_plain_message_is_dropped_and_an_error_is_not() {
    for (waited, shown) in [
        (9, &["Couldn't save", "Copied"][..]),
        (11, &["Couldn't save"]),
    ] {
        let mut w = Windows::default();
        let _ = w.hush_as(true);
        let _ = w.toast("Copied", true, None, 1800);
        let _ = w.toast("Couldn't save", false, None, 1800);
        w.age_held(std::time::Duration::from_secs(waited));
        let _ = w.hush_as(false);
        assert_eq!(said(&w), shown, "after {waited} s");
    }
}

/// U-2, U-3: a message window is told it takes no keyboard and goes at once (the calls, so
/// this needs no display).
#[cfg(target_os = "linux")]
#[test]
fn u3_u2_a_message_is_told_no_keys_and_no_close_fade() {
    use crate::shared::platform::windows::{AT_ONCE, KEYS_TOLD};
    let mut w = Windows::default();
    let _ = w.toast("Saved", true, None, 60_000);
    let id = w.toasts.last().expect("the toast").0;
    assert!(KEYS_TOLD.with(|s| s.borrow().contains(&id)));
    assert!(AT_ONCE.with(|s| s.borrow().contains(&id)));
}
