//! The capture widget (C-01): the Picture | Video | Audio switch (`pick::Mode`), its keys, Esc,
//! its spot, and the 3-2-1 every start goes through (the R1 record bar, the audio Record).
use iced::{Point, Rectangle};

use crate::app::App;
use crate::app::message::{Message, Purpose};
use crate::app::tests::overlay_key;
use crate::app::tests::snipping_on;
use crate::features::snip::record::state::State;
use crate::features::snip::screens::pick;
use crate::features::snip::screens::pick::{Mode, Next, Pick, Snip};
use crate::features::snip::screens::tools::Which;
use crate::shared::kit::testing::shot;
use crate::shared::kit::tooltip::tests_support;

const AREA: Rectangle = Rectangle {
    x: 100.0,
    y: 100.0,
    width: 300.0,
    height: 200.0,
};

fn app() -> App {
    snipping_on(1280, 720, AREA)
}

fn snip(app: &App) -> &Snip {
    match &app.o.purpose {
        Purpose::Snip(s) => s,
        _ => unreachable!(),
    }
}

fn widget_texts(mode: Mode) -> Vec<String> {
    use crate::features::snip::screens::capture_widget as w;
    let send = w::Send {
        grab: 0,
        close: 2,
        record: 3,
    };
    shot::texts(w::view(mode, send, |_| 9))
}

/// The audio countdown or recording started (a machine without the GStreamer plugins answers
/// Error(Encoder): the flow still reached `record_begin`).
fn assert_audio_started(app: &App) {
    assert!(
        matches!(
            app.rec.state,
            State::AudioCountdown(_) | State::Recording { audio_only: true } | State::Error(_)
        ),
        "{:?}",
        app.rec.state
    );
}

/// C01-1: the widget is up while picking and gone once something is picked, dragged, or the
/// pick is the recording bar's Hide / a live pin; it says Picture, Video and Audio.
#[test]
fn c01_1_the_widget_shows_only_while_picking() {
    let mut app = app();
    assert!(app.pick_switch_on(), "on the pick screen");
    let t = widget_texts(Mode::Picture);
    for word in ["Picture", "Video", "Audio"] {
        assert!(t.iter().any(|x| x == word), "{word} in {t:?}");
    }
    let mut picked = self::app();
    let _ = picked.snip_next(Some(Next::Edit(AREA)));
    assert!(!picked.pick_switch_on(), "gone once picked");
    let Purpose::Snip(s) = &mut app.o.purpose else {
        unreachable!()
    };
    s.hide = Some(false);
    assert!(!s.switch_shown(), "not for Hide's pick");
    s.hide = None;
    s.live_pin = true;
    assert!(!s.switch_shown(), "not for a live pin");
    s.live_pin = false;
    let _ = s.press(Point::new(10.0, 10.0));
    assert!(!s.switch_shown(), "not while dragging an area");
    let mut timed = self::app();
    let Purpose::Snip(s) = &mut timed.o.purpose else {
        unreachable!()
    };
    let _ = s.delay(3);
    assert!(!s.switch_shown(), "not during a countdown");
    let mut tooled = self::app();
    let _ = tooled.start_tool(Which::Picker);
    assert!(!tooled.pick_switch_on(), "not with a tool open");
}

/// C01-2: every pick starts on Picture (never remembered); the record-video key's pick on Video.
#[test]
fn c01_2_every_pick_starts_on_picture() {
    let place = app().place();
    let mut first = Snip::new(vec![Pick::window(AREA, "App", 1)], place, true, None);
    assert_eq!(first.mode(), Mode::Picture);
    first.set_mode(Mode::Video);
    assert_eq!(first.mode(), Mode::Video);
    first.set_mode(Mode::Audio);
    assert_eq!(first.mode(), Mode::Audio);
    let next = Snip::new(vec![Pick::window(AREA, "App", 1)], place, true, None);
    assert_eq!(next.mode(), Mode::Picture, "a new pick forgets it");
    let mut keyed = Snip::new(vec![], place, true, None);
    keyed.record = true; // what Alt+Shift+R sets
    assert_eq!(keyed.mode(), Mode::Video);
}

/// C01-3 (A4, owner's call 2026-12-04): Video, then the pick opens the bar READY: nothing runs,
/// no countdown; Record starts the 3-2-1.
#[test]
fn c01_3_video_then_pick_opens_the_ready_bar_and_record_counts_down() {
    let mut app = app();
    let _ = app.on_pick_mode(Mode::Video);
    assert!(snip(&app).record);
    let _ = app.snip_next(Some(Next::Edit(AREA)));
    assert_eq!(
        app.rec.state,
        State::Picking,
        "ready: not started by the pick"
    );
    let bar = app.windows.record_bar().expect("the bar is up");
    assert_eq!(bar.count, None);
    assert_eq!(bar.elapsed, std::time::Duration::ZERO);
    let _ = app.on_record_bar(crate::features::snip::screens::record_bar::Msg::Record);
    assert!(
        matches!(app.rec.state, State::Countdown(3)),
        "{:?}",
        app.rec.state
    );
    assert_eq!(app.windows.record_bar().expect("bar").count, Some(3));
}

/// A4: in Ready the Hide pick opens and ends without starting, pausing or counting anything.
#[test]
fn a4_hide_in_ready_does_not_start_the_recording() {
    use crate::features::snip::screens::record_bar::Msg as B;
    let mut app = app();
    let _ = app.on_pick_mode(Mode::Video);
    let _ = app.snip_next(Some(Next::Edit(AREA)));
    let _ = app.on_record_bar(B::HideArea);
    assert_eq!(app.rec.state, State::Picking, "{:?}", app.rec.state);
    let _ = app.update(Message::Escape); // the hide pick is cancelled
    assert_eq!(app.rec.state, State::Picking);
    assert_eq!(
        app.windows.record_bar().expect("bar").elapsed,
        std::time::Duration::ZERO
    );
}

/// A3: a Hide pick opened during the countdown holds it: no tick, Record or skip starts the
/// recording under the pick's frozen overlay (it recorded as one dark grey picture); the
/// countdown goes on when the pick ends.
#[test]
fn a3_a_hide_pick_during_the_countdown_holds_it() {
    use crate::features::snip::screens::record_bar::Msg as B;
    let later = |s: u64| std::time::Instant::now() + std::time::Duration::from_secs(s);
    let mut app = app();
    let _ = app.on_pick_mode(Mode::Video);
    let _ = app.snip_next(Some(Next::Edit(AREA)));
    let _ = app.on_record_bar(B::Record);
    assert!(matches!(app.rec.state, State::Countdown(3)));
    let _ = app.on_record_bar(B::HideArea);
    assert!(app.capturing.is_some() || app.o.is_some(), "the pick is up");
    for s in [2, 4, 6] {
        let _ = app.on_record_tick(later(s));
    }
    let _ = app.on_record_bar(B::Record); // a press on Record (or the key) under the pick
    let _ = app.record_key(false, later(7));
    assert!(
        matches!(app.rec.state, State::Countdown(3)),
        "held while the pick is up: {:?}",
        app.rec.state
    );
    app.capturing = None;
    app.o = Default::default(); // the pick ended
    let _ = app.on_record_tick(later(9));
    let _ = app.on_record_tick(later(11));
    assert!(
        matches!(app.rec.state, State::Countdown(2 | 1)),
        "counting again: {:?}",
        app.rec.state
    );
}

/// A4: Esc in ANOTHER window of ours (the trim player, Settings) does not cancel Ready or the
/// countdown; Esc in the bar's own window does.
#[test]
fn a4_esc_in_an_unrelated_window_leaves_ready_alone() {
    let mut app = app();
    let _ = app.on_pick_mode(Mode::Video);
    let _ = app.snip_next(Some(Next::Edit(AREA)));
    assert_eq!(app.rec.state, State::Picking);
    let _ = app.update(Message::RecordEscape(iced::window::Id::unique()));
    assert_eq!(app.rec.state, State::Picking, "an unrelated window's Esc");
    let _ = app.on_record_bar(crate::features::snip::screens::record_bar::Msg::Record);
    let _ = app.update(Message::RecordEscape(iced::window::Id::unique()));
    assert!(
        matches!(app.rec.state, State::Countdown(_)),
        "not the countdown either"
    );
    let bar = app.windows.record_bar_window().expect("the bar's window");
    let _ = app.update(Message::RecordEscape(bar));
    assert_eq!(app.rec.state, State::Idle, "the bar's own Esc cancels");
}

/// C01-4: Audio only selects it and shows Record; the widget never grows; Record (or Enter)
/// closes the pick and starts the audio 3-2-1.
#[test]
fn c01_4_audio_waits_for_record() {
    let mut app = app();
    let _ = app.on_pick_mode(Mode::Audio);
    assert_eq!(snip(&app).mode(), Mode::Audio);
    assert!(app.pick_switch_on(), "the pick stays until Record");
    assert_eq!(app.rec.state, State::Idle);
    assert!(widget_texts(Mode::Audio).iter().any(|t| t == "Record"));
    assert!(!widget_texts(Mode::Picture).iter().any(|t| t == "Record"));
    let size = crate::features::snip::screens::capture_widget::size();
    assert_eq!(app.dock_size(), size, "one size in every mode");
    let _ = app.on_pick_record();
    assert_audio_started(&app);
    assert!(
        !matches!(app.o.purpose, Purpose::Snip(_)),
        "the pick is closed"
    );
}

/// C01-5: P / V / A pick a mode while picking (A does not start anything), Tab cycles, Enter
/// in Audio presses Record; with a pick made the letters are not the switch's.
#[test]
fn c01_5_keys_drive_the_switch() {
    let mut app = app();
    overlay_key(&mut app, "v");
    assert_eq!(snip(&app).mode(), Mode::Video);
    overlay_key(&mut app, "p");
    assert_eq!(snip(&app).mode(), Mode::Picture);
    overlay_key(&mut app, "tab");
    assert_eq!(snip(&app).mode(), Mode::Video);
    overlay_key(&mut app, "shift+tab");
    assert_eq!(snip(&app).mode(), Mode::Picture);
    overlay_key(&mut app, "a");
    assert_eq!(snip(&app).mode(), Mode::Audio);
    assert_eq!(app.rec.state, State::Idle, "A only chooses");
    overlay_key(&mut app, "enter");
    assert_audio_started(&app);
    assert_eq!(Mode::Audio.cycled(false), Mode::Picture, "Tab wraps");
}

/// C01-6 (owner, 2026-12-24): Alt+A, hover, ONE Ctrl+C copies the outlined window and ends
/// Snip: no toolbar that waits for a second Ctrl+C.
#[test]
fn c01_6_one_ctrl_c_over_a_window_copies_and_ends_snip() {
    let mut app = app();
    app.can_hide = true; // (Windows, X11: the overlay goes at once)
    overlay_key(&mut app, "ctrl+c");
    assert!(app.o.edit.is_none(), "no toolbar");
    assert!(app.o.frame.is_none(), "the overlay is closed");
    // a video's or a sound's pick is no picture: the key does nothing there
    for mode in ["v", "a"] {
        let mut other = self::app();
        overlay_key(&mut other, mode);
        overlay_key(&mut other, "ctrl+c");
        assert!(other.o.frame.is_some() && other.o.edit.is_none(), "{mode}");
    }
}

/// C01-7: each segment's tooltip carries its key, and the keycaps show in the segments.
#[test]
fn c01_7_each_segment_shows_its_key() {
    let _ = tests_support::shown();
    let t = widget_texts(Mode::Picture);
    for key in ["P", "V", "A"] {
        assert!(t.iter().any(|x| x == key), "keycap {key} in {t:?}");
    }
    let tips = tests_support::shown();
    for want in ["Picture · P", "Video · V", "Audio · A"] {
        assert!(tips.iter().any(|t| t == want), "{want} in {tips:?}");
    }
}

/// C01-8: with an area picked, a countdown running or a tool open, P / V / A and Tab are not the
/// widget's (the editor, the timer and the tools keep their keys).
#[test]
fn c01_8_the_keys_are_the_widgets_only_while_picking() {
    let mut picked = app();
    let _ = picked.snip_next(Some(Next::Edit(AREA)));
    assert!(picked.o.edit.is_some(), "picked: the Snip toolbar");
    for key in ["v", "a", "tab"] {
        overlay_key(&mut picked, key);
    }
    assert_eq!(snip(&picked).mode(), Mode::Picture);
    assert_eq!(picked.rec.state, State::Idle, "no recording started");
    let mut tooled = app();
    let _ = tooled.start_tool(Which::Picker);
    overlay_key(&mut tooled, "a");
    assert_eq!(tooled.rec.state, State::Idle, "not with a tool open");
}

/// C01-9: Record while a recording runs does nothing: the pick stays, nothing is lost.
#[test]
fn c01_9_record_during_a_recording_keeps_the_pick() {
    let mut app = app();
    app.rec.state = State::Recording { audio_only: false };
    let _ = app.on_pick_mode(Mode::Audio);
    let _ = app.on_pick_record();
    assert!(matches!(app.o.purpose, Purpose::Snip(_)), "the pick stays");
    assert_eq!(app.rec.state, State::Recording { audio_only: false });
}

/// C01-10: Esc from the bar's Snip returns to the main bar; from Alt+A it cancels.
#[test]
fn c01_10_esc_goes_to_the_main_bar_or_cancels() {
    // from Alt+A: closes
    let mut alt = app();
    assert!(!snip(&alt).from_bar);
    let _ = alt.update(Message::Escape);
    assert!(alt.o.is_none(), "cancelled");
    // from the main bar's Snip: Esc is the main bar again, in place (no new capture)
    let mut barred = app();
    let Purpose::Snip(s) = &mut barred.o.purpose else {
        unreachable!()
    };
    s.from_bar = true;
    let _ = barred.update(Message::Escape);
    assert!(barred.o.frame.is_some(), "the same frozen screen");
    assert!(
        matches!(barred.o.purpose, Purpose::Search) && barred.bottom_bar_shown(),
        "the main bar is back"
    );
}

/// C01-11: the widget sits where the main bar sits, is dragged by its grip and the spot is
/// remembered (the bar's anchor).
#[test]
fn c01_11_the_widget_has_the_bars_spot_and_remembers_it() {
    let mut app = app();
    let size = crate::features::snip::screens::capture_widget::size();
    let at = app.bar_target();
    assert!(
        (at.x + size.width / 2.0 - 640.0).abs() < 1.5,
        "centred: {at:?}"
    );
    assert!(at.y > 720.0 / 2.0, "bottom: {at:?}");
    // drag it to the top and let go: it stays where it was dropped, the nearest spot is
    // remembered for the main bar
    let anchor_before = app.o.bar_anchor;
    let _ = app.update(Message::BarGrab);
    let _ = app.update(Message::BarMoved(Point::new(640.0, 400.0)));
    let _ = app.update(Message::BarMoved(Point::new(640.0, 20.0)));
    let _ = app.update(Message::BarReleased);
    assert!(
        app.bar_target().y < 400.0,
        "dropped high: {:?}",
        app.bar_target()
    );
    assert_ne!(app.o.bar_anchor, anchor_before, "the spot is remembered");
    assert!(app.pick_switch_on());
}

/// U-06 item 7: the widget's grip drags it for real: the bar's drag is listened for while the
/// widget is up (before, only the bar and the editor had it), and its spot is remembered.
#[test]
fn u06_7_the_widgets_grip_drags_it_and_remembers_the_spot() {
    let mut app = app();
    assert!(
        app.pick_switch_on() && app.hears_bar_drag(),
        "the drag is heard"
    );
    let first = app.bar_target();
    let _ = app.update(Message::BarGrab);
    let _ = app.update(Message::BarMoved(Point::new(300.0, 400.0)));
    let _ = app.update(Message::BarMoved(Point::new(300.0, 30.0)));
    let _ = app.update(Message::BarReleased);
    assert!(app.bar_target().y < first.y, "it moved to the top");
    let docked = app.o.bar_anchor;
    // Esc to the main bar: the bar sits where the widget was left (one remembered spot)
    let Purpose::Snip(s) = &mut app.o.purpose else {
        unreachable!()
    };
    s.from_bar = true;
    let _ = app.update(Message::Escape);
    assert!(app.bottom_bar_shown());
    assert_eq!(app.o.bar_anchor, docked);
}

/// U-06 item 7: the real route: the main bar's Snip opens the widget, Esc brings the
/// main bar back over the same screen.
#[test]
fn u06_7_esc_from_the_main_bars_snip_reopens_the_bar() {
    let mut app = crate::app::tests::open_app(1280, 800, 1.0);
    assert!(app.bottom_bar_shown());
    let _ = app.snip_here(None);
    assert!(app.pick_switch_on() && !app.bottom_bar_shown());
    let _ = app.update(Message::Escape);
    assert!(app.o.frame.is_some(), "still the frozen screen");
    assert!(app.bottom_bar_shown() && !app.pick_switch_on());
}

/// U-06 item 10: the end slot always holds a start button: Capture in Picture, Record in Video
/// and Audio; the widget keeps one size; Capture takes the whole screen (the editor opens),
/// Video's Record starts the whole-screen video's 3-2-1.
#[test]
fn u06_10_the_end_slot_always_has_a_start_button() {
    assert!(widget_texts(Mode::Picture).iter().any(|t| t == "Capture"));
    for mode in [Mode::Video, Mode::Audio] {
        assert!(widget_texts(mode).iter().any(|t| t == "Record"), "{mode:?}");
    }
    let _ = shot::save(
        "u06-10-widget",
        crate::features::snip::screens::capture_widget::view(
            Mode::Picture,
            crate::features::snip::screens::capture_widget::Send {
                grab: 0,
                close: 2,
                record: 3,
            },
            |_| 9,
        ),
        crate::features::snip::screens::capture_widget::size(),
    );
    let screen = Rectangle::new(Point::ORIGIN, iced::Size::new(1280.0, 720.0));
    let with_screen = || {
        let mut a = app();
        if let Purpose::Snip(s) = &mut a.o.purpose {
            s.set_monitors(vec![screen]);
        }
        a
    };
    let mut picture = with_screen();
    assert_eq!(snip(&picture).mode(), Mode::Picture);
    let _ = picture.on_pick_record();
    assert!(
        picture.o.edit.is_some(),
        "Capture: the whole screen, in the editor"
    );
    let mut video = with_screen();
    let _ = video.on_pick_mode(Mode::Video);
    let _ = video.on_pick_record();
    assert!(
        video.rec.state == State::Picking,
        "Record: a whole-screen video opens Ready (Record counts 3-2-1): {:?}",
        video.rec.state
    );
}

/// U-06 item 7 (VM): a press on the widget's grip is the widget's, never the pick's: through the
/// overlay's real press, move and release messages the widget follows the pointer, no pick
/// starts under it (its switch stays up), and the spot is remembered on release.
#[test]
fn u06_7_a_press_on_the_grip_moves_the_widget_and_never_starts_the_pick() {
    use crate::app::tests::overlay_pointer as ov;
    let mut app = app();
    let size = crate::features::snip::screens::capture_widget::size();
    let from = app.bar_at();
    let grip = Point::new(from.x + 10.0, from.y + size.height / 2.0);
    ov(&mut app, "press", grip);
    assert!(app.pick_switch_on(), "the press did not start a pick");
    let _ = app.update(Message::BarGrab); // what the grip publishes
    let to = Point::new(grip.x - 300.0, 5.0);
    for p in [Point::new(grip.x - 150.0, grip.y - 300.0), to] {
        ov(&mut app, "move", p);
        let _ = app.update(Message::BarMoved(p));
    }
    assert!(app.pick_switch_on(), "the move did not start a pick either");
    assert!(
        app.bar_target().y < from.y - 100.0 && app.bar_target().x < from.x - 100.0,
        "the widget follows the pointer: {:?}",
        app.bar_target()
    );
    let anchor = app.o.bar_anchor;
    ov(&mut app, "release", grip);
    let _ = app.update(Message::BarReleased);
    assert!(app.pick_switch_on());
    assert_ne!(app.o.bar_anchor, anchor, "the new spot is remembered");
}

/// U-06 item 7 (VM, 2556x1195): dragged to (700, 500) in 24 steps, the widget is drawn there
/// (not snapped to the top centre), and the main bar's remembered spot follows.
#[test]
fn u06_7_the_widget_lands_where_the_pointer_was_released() {
    use crate::app::tests::overlay_pointer as ov;
    let mut app = crate::app::tests::snipping_on(2556, 1195, AREA);
    let size = crate::features::snip::screens::capture_widget::size();
    let from = app.bar_at();
    let grip = Point::new(from.x + 10.0, from.y + size.height / 2.0);
    ov(&mut app, "press", grip);
    let _ = app.update(Message::BarGrab);
    let end = Point::new(700.0, 500.0);
    for n in 0..=24 {
        let t = n as f32 / 24.0;
        let p = Point::new(grip.x + (end.x - grip.x) * t, grip.y + (end.y - grip.y) * t);
        ov(&mut app, "move", p);
        let _ = app.update(Message::BarMoved(p));
    }
    ov(&mut app, "release", end);
    let _ = app.update(Message::BarReleased);
    let t0 = std::time::Instant::now();
    for k in 1..=90u64 {
        let _ = app.update(Message::Frame(
            t0 + std::time::Duration::from_millis(16 * k),
        ));
    }
    let want = Point::new(end.x - 10.0, end.y - size.height / 2.0);
    let at = app.bar_at();
    assert!(
        (at.x - want.x).abs() < 3.0 && (at.y - want.y).abs() < 3.0,
        "{at:?} vs {want:?}"
    );
    assert!(app.pick_switch_on());
    // Esc: the main bar sits at the remembered (nearest) spot
    let Purpose::Snip(s) = &mut app.o.purpose else {
        unreachable!()
    };
    s.from_bar = true;
    let _ = app.update(Message::Escape);
    assert!(app.bottom_bar_shown() && app.o.bar_left.is_none());
}

/// U-06 item 13: with Audio chosen, a click on the screen (outside the widget) starts the
/// recording like Record (3-2-1); in Picture it starts a pick, a click on the widget does nothing.
#[test]
fn u06_13_a_click_on_the_screen_starts_audio() {
    use crate::app::tests::overlay_pointer as ov;
    let mut app = app();
    let _ = app.on_pick_mode(Mode::Audio);
    let w = app.bar_at();
    ov(&mut app, "press", Point::new(w.x + 20.0, w.y + 20.0));
    assert!(app.pick_switch_on(), "a click on the widget starts nothing");
    assert_eq!(app.rec.state, State::Idle);
    let away = Point::new(300.0, 200.0);
    ov(&mut app, "press", away);
    ov(&mut app, "release", away);
    assert_audio_started(&app);
    let mut picture = self::app();
    ov(&mut picture, "press", away);
    assert_eq!(picture.rec.state, State::Idle, "Picture: a press picks");
}

/// U-06 (owner rule): Esc steps back ONE level; before a pick is confirmed the widget is always
/// there; only plain select mode closes capture. Every path through the real messages.
#[test]
fn u06_esc_steps_back_one_level_and_keeps_the_widget() {
    let esc = |app: &mut App| {
        let _ = app.update(Message::Escape);
    };
    let open_with_widget = |app: &App| app.o.is_some() && app.pick_switch_on();
    // Alt+A, V, Esc: select mode again (plain), widget up; the next Esc closes
    let mut a = app();
    overlay_key(&mut a, "v");
    assert_eq!(snip(&a).mode(), Mode::Video);
    esc(&mut a);
    assert!(
        open_with_widget(&a),
        "V then Esc: capture stays open with the widget"
    );
    assert_eq!(snip(&a).mode(), Mode::Picture, "back to plain select mode");
    esc(&mut a);
    assert!(a.o.is_none(), "plain select mode: Esc closes capture");
    // Alt+A, A, Esc
    let mut a = app();
    overlay_key(&mut a, "a");
    esc(&mut a);
    assert!(open_with_widget(&a), "A then Esc");
    // Alt+A, P (already the mode; a click on it as well), Esc: plain select mode, Esc closes
    let mut a = app();
    let _ = a.on_pick_mode(Mode::Picture);
    assert!(open_with_widget(&a));
    esc(&mut a);
    assert!(
        a.o.is_none(),
        "P is the plain mode: the first Esc closes capture"
    );
    // Alt+A, P, drag an area, Esc (the editor's Esc is its Back): the pick with the widget
    let mut a = app();
    overlay_key(&mut a, "p");
    let _ = a.snip_next(Some(Next::Edit(AREA)));
    assert!(a.o.edit.is_some() && !a.pick_switch_on());
    let _ = a.update(Message::Annotate(
        crate::features::snip::annotate::Message::Back,
    ));
    assert!(
        open_with_widget(&a),
        "picked area, Esc: the select mode with the widget"
    );
    // Alt+A, V, drag an area (Ready), Esc: the select mode again (a new pick opens), no recording
    let mut a = app();
    overlay_key(&mut a, "v");
    let _ = a.snip_next(Some(Next::Edit(AREA)));
    assert_eq!(a.rec.state, State::Picking);
    esc(&mut a);
    assert_eq!(a.rec.state, State::Idle, "nothing recorded");
    assert!(
        a.capturing.is_some() && a.record_next,
        "the video pick opens again, with its widget"
    );
    // finish that reopened capture through `open` (the record flag becomes the pick's Video mode):
    // Esc is plain select mode with the widget, the next Esc closes
    let place = a.place();
    let frame = iced::widget::image::Handle::from_rgba(1280, 720, vec![0u8; 1280 * 720 * 4]);
    let mut shot = crate::app::message::Shot::plain(
        frame.clone(),
        1.0,
        Point::ORIGIN,
        iced::Size::new(1280.0, 720.0),
    );
    shot.snip = Some((
        pick::Kind::Region,
        vec![Pick::window(AREA, "App", 1)],
        None,
        vec![(place, frame)],
    ));
    let _ = a.open(std::time::Instant::now(), Ok(shot));
    assert_eq!(
        snip(&a).mode(),
        Mode::Video,
        "the reopened pick is a video pick"
    );
    esc(&mut a);
    assert!(
        open_with_widget(&a),
        "video pick, Esc: select mode + widget"
    );
    assert_eq!(snip(&a).mode(), Mode::Picture);
    esc(&mut a);
    assert!(a.o.is_none(), "then Esc closes");
    // V then P (back on the plain mode): ONE Esc closes, no empty step in between
    let mut a = app();
    overlay_key(&mut a, "v");
    overlay_key(&mut a, "p");
    esc(&mut a);
    assert!(a.o.is_none(), "V, P, Esc: plain select mode closes at once");
    // a picked area's editor after V then P: Back = select mode with widget, Esc closes
    let mut a = app();
    overlay_key(&mut a, "v");
    overlay_key(&mut a, "p");
    let _ = a.snip_next(Some(Next::Edit(AREA)));
    let _ = a.update(Message::Annotate(
        crate::features::snip::annotate::Message::Back,
    ));
    assert!(open_with_widget(&a));
    esc(&mut a);
    assert!(a.o.is_none(), "the widget at plain mode: Esc closes");
    // a pick from the main bar still returns to it
    let mut a = app();
    if let Purpose::Snip(s) = &mut a.o.purpose {
        s.from_bar = true;
    }
    overlay_key(&mut a, "v");
    esc(&mut a);
    assert!(open_with_widget(&a));
    esc(&mut a);
    assert!(
        matches!(a.o.purpose, Purpose::Search),
        "Esc from plain select mode returns to the main bar"
    );
}

/// Review fix 1: Esc in the middle of a drag cancels the drag (select mode, widget, no selection),
/// it never closes capture.
#[test]
fn u06_esc_in_the_middle_of_a_drag_returns_to_select_mode_with_the_widget() {
    use crate::app::tests::overlay_pointer as ov;
    let mut a = app();
    let from = Point::new(600.0, 200.0);
    ov(&mut a, "press", from);
    ov(&mut a, "move", Point::new(700.0, 260.0));
    ov(&mut a, "move", Point::new(800.0, 300.0));
    assert!(!a.pick_switch_on(), "the widget hides while dragging");
    let _ = a.update(Message::Escape);
    assert!(a.o.is_some(), "capture stays open");
    assert!(a.pick_switch_on(), "the widget is back");
    assert!(a.o.selection.is_none(), "nothing is selected");
}

/// C01-12: in Ready and during 3-2-1 Esc cancels (nothing recorded); in Ready the video key is
/// Record, during 3-2-1 it skips; the audio 3-2-1 works the same way.
#[test]
fn c01_12_esc_cancels_and_the_same_key_skips_the_countdown() {
    let mut app = app();
    let _ = app.on_pick_mode(Mode::Video);
    let _ = app.snip_next(Some(Next::Edit(AREA)));
    assert_eq!(app.rec.state, State::Picking, "Ready");
    let _ = app.update(Message::Escape);
    assert_eq!(app.rec.state, State::Idle, "Esc cancelled Ready");
    assert!(app.windows.record_bar().is_none(), "the bar is gone");
    // Record, then Esc in the countdown
    let mut app = self::app();
    let _ = app.on_pick_mode(Mode::Video);
    let _ = app.snip_next(Some(Next::Edit(AREA)));
    let _ = app.record_key(false, std::time::Instant::now()); // the record key in Ready = Record
    assert!(matches!(app.rec.state, State::Countdown(_)));
    let _ = app.update(Message::Escape);
    assert_eq!(app.rec.state, State::Idle, "Esc cancelled the countdown");
    // the video key skips
    let mut app = self::app();
    let _ = app.on_pick_mode(Mode::Video);
    let _ = app.snip_next(Some(Next::Edit(AREA)));
    let _ = app.record_key(false, std::time::Instant::now());
    assert!(matches!(app.rec.state, State::Countdown(_)));
    let _ = app.record_key(false, std::time::Instant::now());
    assert!(
        matches!(
            app.rec.state,
            State::Recording { audio_only: false } | State::Error(_)
        ),
        "{:?}",
        app.rec.state
    );
    // audio: the video key does nothing, Esc cancels, the audio key skips
    let mut app = self::app();
    let _ = app.on_pick_mode(Mode::Audio);
    let _ = app.on_pick_record();
    // (the audio countdown is up even where the encoder is missing: its error comes at the start)
    assert!(
        matches!(app.rec.state, State::AudioCountdown(3)),
        "{:?}",
        app.rec.state
    );
    let _ = app.record_key(false, std::time::Instant::now());
    assert!(
        matches!(app.rec.state, State::AudioCountdown(3)),
        "video key: nothing"
    );
    let _ = app.update(Message::Escape);
    assert_eq!(app.rec.state, State::Idle, "Esc cancelled the audio 3-2-1");
    let mut app = self::app();
    let _ = app.on_pick_mode(Mode::Audio);
    let _ = app.on_pick_record();
    let _ = app.record_key(true, std::time::Instant::now());
    assert!(
        matches!(
            app.rec.state,
            State::Recording { audio_only: true } | State::Error(_)
        ),
        "{:?}",
        app.rec.state
    );
}

/// C01-13: the recording bar docks next to the picked area, outside its pixels; a whole screen
/// keeps the top centre.
#[test]
fn c01_13_the_recording_bar_docks_beside_the_area() {
    use crate::app::windows::bar_spot;
    use iced::Size;
    let screen = Rectangle::new(Point::ORIGIN, Size::new(1280.0, 720.0));
    let bar = Size::new(590.0, 52.0);
    let at = bar_spot(bar, screen, 1.0, Some(AREA), None);
    assert!(
        !Rectangle::new(at, bar).intersects(&AREA),
        "{at:?} outside {AREA:?}"
    );
    let whole = bar_spot(bar, screen, 1.0, None, None);
    assert_eq!(
        (whole.x + bar.width / 2.0, whole.y),
        (640.0, 14.0),
        "top centre"
    );
    // the picked area is what the app gives it
    let mut app = app();
    let _ = app.on_pick_mode(Mode::Video);
    let _ = app.snip_next(Some(Next::Edit(AREA)));
    assert!(app.rec.area.is_some(), "an area, not a whole screen");
}

/// K4-2: the recording bar beside the area never covers the Steps strip's window.
#[test]
fn k4_2_the_recording_bar_keeps_off_the_steps_strip() {
    use crate::app::windows::bar_spot;
    use iced::Size;
    let screen = Rectangle::new(Point::ORIGIN, Size::new(1280.0, 720.0));
    let bar = Size::new(590.0, 52.0);
    let free = bar_spot(bar, screen, 1.0, Some(AREA), None);
    let strip = Rectangle::new(free, Size::new(112.0, 300.0));
    let at = bar_spot(bar, screen, 1.0, Some(AREA), Some(strip));
    assert_ne!(at, free, "it moved");
    assert!(
        !Rectangle::new(at, bar).intersects(&strip),
        "{at:?} {strip:?}"
    );
    assert!(!Rectangle::new(at, bar).intersects(&AREA));
}

/// C01-14: Alt+A, pick, Esc (back to picking): the widget comes back, at the bar's spot.
#[test]
fn c01_14_esc_back_to_the_pick_brings_the_widget_back() {
    let mut app = app();
    let spot = app.bar_target();
    let _ = app.snip_next(Some(Next::Edit(AREA)));
    assert!(app.o.edit.is_some() && !app.pick_switch_on());
    // Esc on the editor's toolbar: back to picking an area
    let _ = app.update(Message::Annotate(
        crate::features::snip::annotate::Message::Back,
    ));
    assert!(app.pick_switch_on(), "the widget is back");
    assert_eq!(app.bar_at(), spot, "at the bar's spot");
}

/// The bar's window spot the way `show_record_bar` computes it for the current recording.
fn expected_bar_spot(app: &App) -> iced::Point {
    let bar = app.windows.record_bar().expect("the bar is up");
    crate::app::windows::bar_spot(
        bar.size(),
        app.rec.screen,
        app.rec.place.scale,
        app.rec.area,
        app.windows.steps_rect(),
    )
}

/// C01-17: the bar's WINDOW opens beside the area just picked (not the last one's, not the top
/// centre), also for a second video.
#[test]
fn c01_17_the_bar_window_is_where_the_picked_area_docks_it() {
    let mut app = app();
    let _ = app.on_pick_mode(Mode::Video);
    let _ = app.snip_next(Some(Next::Edit(AREA)));
    let at = app.windows.record_bar_at().expect("placed");
    assert_eq!(at, expected_bar_spot(&app));
    let bar = app.windows.record_bar().unwrap().size();
    assert!(
        !Rectangle::new(at, bar).intersects(&AREA),
        "{at:?} outside the area"
    );
    // cancel, then another video on another area: the window follows the NEW area
    let _ = app.update(Message::Escape);
    let _ = app.windows.close_record_bar();
    let second = Rectangle::new(Point::new(700.0, 60.0), iced::Size::new(300.0, 200.0));
    let mut again = self::app();
    again.windows = std::mem::take(&mut app.windows);
    let _ = again.on_pick_mode(Mode::Video);
    let _ = again.snip_next(Some(Next::Edit(second)));
    assert_eq!(
        again.windows.record_bar_opened_at(),
        Some(expected_bar_spot(&again)),
        "the second bar opens beside the second area"
    );
    let at2 = again.windows.record_bar_at().expect("placed");
    assert_eq!(at2, expected_bar_spot(&again));
    assert_ne!(at2, at, "not beside the old area");
}

/// C01-18: audio starts (the widget's Record, Alt+Shift+M, the tray) never dock to the last
/// video's area: the area is reset and the bar is at the top centre.
#[test]
fn c01_18_an_audio_start_forgets_the_last_videos_area() {
    let mut app = app();
    let _ = app.on_pick_mode(Mode::Video);
    let _ = app.snip_next(Some(Next::Edit(AREA)));
    assert!(app.rec.area.is_some());
    let _ = app.update(Message::Escape); // Ready cancelled
    let _ = app.windows.close_record_bar();
    let _ = app.record_key(true, std::time::Instant::now()); // Alt+Shift+M / the tray
    assert!(app.rec.area.is_none(), "no area for audio");
    // where this OS keeps the bar out of the recording (elsewhere the tray shows it)
    if crate::shared::platform::CAN_KEEP_WINDOWS_OUT_OF_CAPTURE {
        let at = app.windows.record_bar_at().expect("placed");
        assert_eq!(at, expected_bar_spot(&app));
        let bar = app.windows.record_bar().unwrap().size();
        assert!(
            (at.x + bar.width / 2.0 - app.rec.screen.center_x()).abs() < 2.0,
            "centred at the top: {at:?}"
        );
    }
}

/// VM A1: a real drag (press, move, release) leaves no stale press: the editor's Back shows the
/// select mode WITH the widget, and the next Esc closes (it was a hidden widget and a second Esc).
#[test]
fn u07_a_dragged_area_then_esc_shows_the_widget_at_once() {
    use crate::app::tests::overlay_pointer as ov;
    let mut a = app();
    ov(&mut a, "press", Point::new(600.0, 200.0));
    ov(&mut a, "move", Point::new(700.0, 260.0));
    ov(&mut a, "move", Point::new(800.0, 300.0));
    ov(&mut a, "release", Point::new(800.0, 300.0));
    assert!(!snip(&a).pressing(), "the drag is over");
    let _ = a.snip_next(Some(Next::Edit(Rectangle::new(
        Point::new(600.0, 200.0),
        iced::Size::new(200.0, 100.0),
    ))));
    let _ = a.update(Message::Annotate(
        crate::features::snip::annotate::Message::Back,
    ));
    assert!(a.pick_switch_on(), "the widget is shown after one Esc");
    let _ = a.update(Message::Escape);
    assert!(a.o.is_none(), "the next Esc closes");
}

/// VM A4: with the overlay gone, the Ready bar and the 3, 2, 1 still hear Esc.
#[test]
fn u07_esc_is_heard_during_the_countdown_without_an_overlay() {
    let mut a = app();
    let _ = a.on_pick_mode(Mode::Video);
    let _ = a.snip_next(Some(Next::Edit(AREA)));
    assert_eq!(a.rec.state, State::Picking);
    assert!(a.o.is_none() && a.hears_escape_without_overlay());
    let _ = a.record_key(false, std::time::Instant::now());
    assert!(matches!(a.rec.state, State::Countdown(_)));
    assert!(a.hears_escape_without_overlay());
    let idle = App::idle(iced::window::Id::unique());
    assert!(!idle.hears_escape_without_overlay());
}

/// The Snip bar arrives where the main bar was (and the main bar where it was): it starts low and
/// small, only ever moves on, is in place after 0.2 s and asks for no more frames; at once with
/// reduced motion.
#[test]
fn a_bar_that_takes_anothers_place_arrives() {
    use crate::shared::kit::motion;
    let run = |reduced: bool| {
        motion::set_reduced(reduced);
        let mut app = crate::app::tests::open_app(1280, 800, 1.0);
        let t0 = std::time::Instant::now();
        let ms = std::time::Duration::from_millis;
        for i in 0..40 {
            let _ = app.update(Message::Frame(t0 + ms(16 * i)));
        }
        assert_eq!(app.arrival(), 1.0, "it slid in with the opening");
        let mut at = t0 + ms(1000);
        [true, false].map(|to_snip| {
            let _ = match to_snip {
                true => app.snip_here(None),
                false => app.update(Message::Escape),
            };
            assert_eq!(app.pick_switch_on(), to_snip);
            let mut steps = vec![app.arrival()];
            for _ in 0..16 {
                let _ = app.update(Message::Frame(at));
                steps.push(app.arrival());
                assert_eq!(
                    app.bar_at(),
                    app.bar_target(),
                    "straight up, at its own place"
                );
                at += ms(16);
            }
            assert!(!app.animating(), "still: {steps:?}");
            steps
        })
    };
    for steps in run(false) {
        assert_eq!((steps[0], steps[1]), (0.0, 0.0), "{steps:?}");
        assert!(steps.windows(2).all(|w| w[0] <= w[1]), "{steps:?}");
        assert!(
            steps[6] > 0.3 && steps[6] < 0.95,
            "seen on its way: {steps:?}"
        );
        assert_eq!(steps[16], 1.0);
    }
    for steps in run(true) {
        assert!(steps.iter().all(|&s| s == 1.0), "{steps:?}");
    }
    motion::set_reduced(false);
}
