//! A-01: the touch button's gestures, place and life. The screens are the test's own.
use iced::touch::{Event as Touch, Finger};
use iced::widget::button::Status;
use iced::{Event, Point, mouse, window};

use super::super::Msg as Windows_;
use super::*;
use crate::shared::kit::slices::Span;

thread_local! {
    pub(super) static FRONT: std::cell::Cell<Option<isize>> = const { std::cell::Cell::new(None) };
    pub(super) static ESCAPE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(super) static UP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(super) static POINTER: std::cell::Cell<Option<(i32, i32)>> = const { std::cell::Cell::new(None) };
    pub(super) static GIVEN: std::cell::RefCell<Vec<isize>> = const { std::cell::RefCell::new(Vec::new()) };
}
use crate::shared::config::{Config, TouchButton};
use crate::shared::platform::monitor::PLACED;
use crate::shared::platform::windows::{NO_ACTIVATED, RAISED};

const MAIN: Place = Place {
    origin: (0, 0),
    px: (1920, 1080),
    scale: 1.0,
};
const SECOND: Place = Place {
    origin: (1920, 0),
    px: (2560, 1440),
    scale: 2.0,
};

/// `body` with the button on, on these screens.
fn with(spot: Option<[i32; 4]>, places: &[Place], body: impl FnOnce(&mut Windows)) {
    let mut c = Config::default();
    c.general.touch_button = TouchButton::On;
    c.general.touch_button_spot = spot;
    screen::test_screens(places.to_vec(), None);
    config::with_test_config(c, || {
        let mut w = Windows::default();
        let _ = w.sync_touch(true, true, false);
        body(&mut w);
    });
    screen::test_screens(Vec::new(), None);
}

fn shown(w: &Windows) -> Shown {
    w.touch.shown.unwrap()
}

/// Where a window of the button's size belongs for `spot` on the screen `m`.
fn expected(m: Place, spot: (i32, i32)) -> Place {
    put(screen::work_area(m), spot, sized_on(Some(m), diameter))
}

fn event(w: &mut Windows, e: Event) {
    let _ = w.touch_message(Msg::Event(e));
}

fn down(w: &mut Windows, f: u64, x: f32, y: f32) {
    let (id, position) = (Finger(f), Point::new(x, y));
    event(w, Event::Touch(Touch::FingerPressed { id, position }));
}

fn to(w: &mut Windows, f: u64, x: f32, y: f32) {
    let (id, position) = (Finger(f), Point::new(x, y));
    event(w, Event::Touch(Touch::FingerMoved { id, position }));
}

fn lift(w: &mut Windows, f: u64) {
    let (id, position) = (Finger(f), Point::ORIGIN);
    event(w, Event::Touch(Touch::FingerLifted { id, position }));
}

fn lost(w: &mut Windows, f: u64) {
    let (id, position) = (Finger(f), Point::ORIGIN);
    event(w, Event::Touch(Touch::FingerLost { id, position }));
}

fn moved_to(w: &mut Windows, x: f32, y: f32) {
    let at = Point::new(x, y);
    event(w, Event::Window(window::Event::Moved(at)));
}

/// A-01: a contact is a drag only past 8 px; then the window follows it, keeping where it
/// was held, even as the window's own origin moves under it.
#[test]
fn a01_a_tap_or_a_drag_is_told_by_eight_px() {
    let (origin, grab) = (Point::new(100.0, 200.0), Point::new(20.0, 30.0));
    let now = |origin: Point, x: f32| on_screen(origin, Point::new(x, 30.0), 1.0, true);
    let mut p = Press::down(Some(Finger(1)), grab, now(origin, 20.0));
    assert_eq!(p.moved(now(origin, 28.0)), None, "8 px is a tap");
    assert!(!p.dragging);
    assert_eq!(p.moved(now(origin, 29.0)), Some(Point::new(109.0, 200.0)));
    // the window moved there: the same screen point reads as the grab again
    let moved = Point::new(109.0, 200.0);
    assert_eq!(p.moved(now(moved, 20.0)), Some(moved));
}

/// A-01: the first place is the main screen's right side, half way down.
#[test]
fn a01_it_starts_on_the_main_screens_right_side() {
    with(None, &[SECOND, MAIN], |w| {
        assert_eq!(shown(w).at, expected(MAIN, (RIGHT, 5000)));
        assert_eq!(shown(w).d, 52.0);
    });
}

/// The frames of a second go by: what moves has arrived.
fn play(w: &mut Windows) {
    let now = std::time::Instant::now();
    for at in [now, now + std::time::Duration::from_secs(1)] {
        let _ = w.update(Windows_::MenuTick(at));
    }
}

/// The touch menu's window, once it stands.
fn menu(w: &mut Windows) -> Option<window::Id> {
    play(w);
    (w.tray_menu.as_ref().filter(|(_, m)| m.is_touch())).map(|(id, _)| *id)
}

/// A-01: the slices move in the first picture their window draws.
#[test]
fn a01_the_slices_move_on_their_first_frame() {
    with(None, &[MAIN], |w| {
        tap(w, 1);
        let (_, menu) = w.tray_menu.as_ref().expect("the slices");
        assert!(menu.moving() && menu.first_out() > 0.0);
    });
}

fn tap(w: &mut Windows, f: u64) {
    down(w, f, 20.0, 20.0);
    lift(w, f);
}

/// The press that is down is now `HOLD` old.
fn hold(w: &mut Windows) {
    let n = w.touch.holds;
    let _ = w.touch_message(Msg::Held(n));
}

/// A-01: a tap opens the menu (and the next closes it), a long press Circle to Search at
/// the button's place; a drag or an older press is no long press; a second finger is
/// ignored, a cancelled touch opens nothing.
#[test]
fn a01_tap_hold_and_drag_are_told_apart() {
    with(None, &[MAIN], |w| {
        let at = shown(w).at;
        down(w, 1, 20.0, 20.0);
        down(w, 2, 30.0, 30.0);
        lift(w, 2);
        assert_eq!(menu(w), None, "the second finger does nothing");
        lift(w, 1);
        assert!(menu(w).is_some());
        assert_eq!(w.take_tap(), None, "a tap captures nothing");
        tap(w, 3);
        assert_eq!(menu(w), None, "tapped again");

        down(w, 4, 20.0, 20.0);
        hold(w);
        assert_eq!(w.take_tap(), Some((at.origin.0 + 26, at.origin.1 + 26)));
        lift(w, 4);
        assert_eq!(menu(w), None, "the lift after a long press does nothing");

        down(w, 5, 20.0, 20.0);
        let old = w.touch.holds.wrapping_sub(1);
        let _ = w.touch_message(Msg::Held(old));
        assert!(w.touch.press.is_some(), "an older press's timer");
        to(w, 5, 200.0, 20.0);
        hold(w);
        assert_eq!(w.take_tap(), None, "a drag is no long press");
        lift(w, 5);

        down(w, 6, 20.0, 20.0);
        lost(w, 6);
        hold(w);
        assert_eq!((menu(w), w.take_tap()), (None, None), "cancelled");
    });
}

/// A-01: the button's picture (Windows' smooth face) is painted as it opens and again only
/// when what it shows changes.
#[test]
fn a01_the_button_picture_follows_its_state() {
    with(None, &[MAIN], |w| {
        let state = |w: &Windows| w.touch.painted.map(|(s, px, _)| (s, px));
        assert_eq!(state(w), Some((Status::Active, 52)));
        assert!(
            w.touch_face().is_none(),
            "nothing changed: not painted again"
        );
        down(w, 1, 20.0, 20.0);
        let (_, px, face) = w.touch_face().expect("pressed: painted again");
        assert_eq!(state(w), Some((Status::Pressed, 52)));
        // a smooth edge: the corner is clear, the rim partly so
        assert_eq!((face.len() as u32, face[3]), (px * px * 4, 0));
        assert!(
            face.as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[3] > 0 && p[3] < 255)
        );
    });
}

/// A-01: the bloom is the only motion: the slices' window itself doesn't fade over it.
#[test]
fn a01_the_slices_window_does_not_fade_over_the_bloom() {
    with(None, &[MAIN], |w| {
        tap(w, 1);
        menu(w).expect("the slices");
        let how = w.tray_menu.as_ref().map(|(_, m)| m.motion()).expect("up");
        assert_eq!(how.pace.open.0, std::time::Duration::ZERO);
    });
}

/// A-01: the slices are centred on the button and stay inside the work area: a half in the
/// middle of the screen, a quarter near its top or bottom, mirrored on the left.
#[test]
fn a01_the_slices_are_centred_on_the_button_inside_the_work_area() {
    // a top bar and a taskbar taken off; and a screen at 200 %
    let works = [
        Place {
            origin: (0, 29),
            px: (1920, 1011),
            scale: 1.0,
        },
        SECOND,
    ];
    // the Widget sizes S and XL
    for percent in [85, 130] {
        crate::shared::kit::scale::scoped(percent, || {
            for work in works {
                for side in [LEFT, RIGHT] {
                    for (share, span) in
                        [(0, Span::Down), (WHOLE / 2, Span::Half), (WHOLE, Span::Up)]
                    {
                        let button = put(work, (side, share), diameter());
                        let (fan, m) = fan_place(button, work);
                        let case = format!("{percent} {side} {share}: {button:?} {m:?}");
                        assert_eq!((fan.left, fan.span), (side == LEFT, span), "{case}");
                        let at = fan.centre();
                        for (axis, centre) in [(m.origin.0, at.x), (m.origin.1, at.y)]
                            .into_iter()
                            .zip([
                                button.origin.0 + button.px.0 as i32 / 2,
                                button.origin.1 + button.px.1 as i32 / 2,
                            ])
                            .map(|((o, c), b)| (o + (c * work.scale).round() as i32, b))
                        {
                            assert!((axis - centre).abs() <= 2, "{case}");
                        }
                        let end = |o: i32, len: u32| o + len as i32;
                        assert!(
                            m.origin.0 >= work.origin.0
                                && m.origin.1 >= work.origin.1
                                && end(m.origin.0, m.px.0) <= end(work.origin.0, work.px.0)
                                && end(m.origin.1, m.px.1) <= end(work.origin.1, work.px.1),
                            "{case}"
                        );
                    }
                }
            }
        });
    }
}

/// A-01: the slices open on a tap; a tap
/// outside them (it loses the focus) closes it, as does a drag of the button or a capture.
#[test]
fn a01_the_menu_opens_towards_the_middle_and_closes() {
    with(None, &[MAIN], |w| {
        tap(w, 1);
        let id = menu(w).unwrap();
        // X11 says so to a new window that never had the focus
        let _ = w.update(Windows_::Unfocused(id));
        assert_eq!(menu(w), Some(id), "not lost: never had");
        let _ = w.update(Windows_::Focused(id));
        let _ = w.update(Windows_::Unfocused(id));
        assert_eq!(menu(w), None, "a tap outside");
        // that was the button itself (Windows: the focus goes before the tap arrives)
        tap(w, 9);
        assert_eq!(menu(w), None, "tapped again: it stays closed");
        tap(w, 2);
        down(w, 3, 20.0, 20.0);
        to(w, 3, -300.0, 20.0);
        assert_eq!(menu(w), None, "the button dragged away");
        lift(w, 3);
        tap(w, 4);
        let _ = w.sync_touch(true, true, true);
        assert_eq!((menu(w), w.touch_window()), (None, None), "a capture");
    });
}

/// A-01: closing slices stay until they are back in the button, and a tap on the way brings
/// them out again; a slice picked runs only once they are back.
#[test]
fn a01_closing_slices_are_played_out_and_a_new_tap_turns_them_round() {
    with(None, &[MAIN], |w| {
        tap(w, 1);
        let id = menu(w).unwrap();
        let up = |w: &Windows| w.tray_menu.as_ref().map(|(id, m)| (*id, m.closing()));
        tap(w, 2);
        assert_eq!(up(w), Some((id, true)), "still there, going back");
        tap(w, 3);
        assert_eq!(up(w), Some((id, false)), "out again");
        assert_eq!(menu(w), Some(id));
        let _ = w.update(Windows_::TrayMenu(tray_menu::Msg::Pick(2)));
        assert_eq!(up(w), Some((id, true)), "the pick waits for them");
        assert_eq!(menu(w), None);
    });
}

/// A-01: every slice does its action: a capturing one on the button's screen.
#[test]
fn a01_every_menu_row_acts_on_the_buttons_screen() {
    with(None, &[MAIN], |w| {
        let at = shown(w).at;
        let middle = (at.origin.0 + 26, at.origin.1 + 26);
        tap(w, 1);
        let rows = w.tray_menu.as_ref().unwrap().1.entries();
        assert_eq!(rows.len(), 6);
        let _ = w.update(Windows_::TrayMenu(tray_menu::Msg::Key(
            tray_menu::Key::Escape,
        )));
        assert_eq!(menu(w), None, "Esc");
        for (i, entry) in rows.iter().enumerate() {
            tap(w, 2 + i as u64);
            assert!(menu(w).is_some(), "{entry:?}");
            let _ = w.update(Windows_::TrayMenu(tray_menu::Msg::Pick(i)));
            assert_eq!(menu(w), None, "{entry:?}");
            let want = entry.captures().then_some(middle);
            assert_eq!(w.take_tap(), want, "{entry:?}");
        }
    });
}

/// S-08: the shortcut opens the slices at the pointer, with the button on or off, and on the
/// pointer's screen; pressed again they close; a pick acts on that screen.
#[test]
fn s08_the_shortcut_opens_the_tools_at_the_pointer() {
    let at = (2400, 700);
    let go = |w: &mut Windows| {
        POINTER.set(Some(at));
        let on = w.touch_window().is_some();
        let _ = w.quick_tools();
        // (what the app does after every message)
        let _ = w.sync_touch(on, true, false);
        assert!(menu(w).is_some(), "open, and it stays");
        let place = PLACED.with(|p| p.borrow().last().map(|(_, p)| *p)).unwrap();
        assert!(place.origin.0 >= SECOND.origin.0, "{place:?}");
        let _ = w.update(Windows_::TrayMenu(tray_menu::Msg::Pick(0)));
        assert_eq!(menu(w), None, "picked");
        let near = |(x, y): (i32, i32)| (x - at.0).abs() <= 1 && (y - at.1).abs() <= 1;
        let tap = w.take_tap();
        assert!(tap.is_some_and(near), "on the pointer's screen: {tap:?}");
    };
    with(None, &[MAIN, SECOND], go);
    screen::test_screens(vec![MAIN, SECOND], None);
    config::with_test_config(Config::default(), || {
        let mut w = Windows::default();
        assert_eq!(w.touch_window(), None, "the button is off");
        go(&mut w);
        let mut w = Windows::default();
        let _ = w.quick_tools();
        let _ = w.quick_tools();
        assert_eq!(menu(&mut w), None, "again: they close");
        let _ = w.quick_tools();
        assert!(menu(&mut w).is_some(), "and once more: open");
        let _ = w.sync_touch(false, true, true);
        assert_eq!(menu(&mut w), None, "a capture");
    });
    POINTER.set(None);
    screen::test_screens(Vec::new(), None);
}

/// A-01: the mouse drags and taps too.
#[test]
fn a01_the_mouse_taps_and_drags() {
    with(None, &[MAIN], |w| {
        let left = mouse::Button::Left;
        let cursor = |x, y| {
            Event::Mouse(mouse::Event::CursorMoved {
                position: Point::new(x, y),
            })
        };
        event(w, cursor(10.0, 10.0));
        event(w, Event::Mouse(mouse::Event::ButtonPressed(left)));
        event(w, Event::Mouse(mouse::Event::ButtonReleased(left)));
        assert!(menu(w).is_some(), "a click");
        event(w, Event::Mouse(mouse::Event::ButtonPressed(left)));
        event(w, cursor(-1500.0, 10.0));
        assert!(w.touch.press.is_some_and(|p| p.dragging));
        moved_to(w, 300.0, 500.0);
        event(w, Event::Mouse(mouse::Event::ButtonReleased(left)));
        assert_eq!(w.take_tap(), None);
        assert_eq!(shown(w).at.origin, (300, 500));
    });
}

/// A-01: let go, it stays where it was dropped, on the screen it was left on, and that is
/// written.
#[test]
fn a01_a_drag_stays_where_it_is_dropped_and_is_remembered() {
    with(None, &[MAIN, SECOND], |w| {
        down(w, 1, 26.0, 26.0);
        to(w, 1, -300.0, 26.0);
        // over to the second screen, at its 200 %: logical 2000 is physical 4000
        event(w, Event::Window(window::Event::Rescaled(2.0)));
        moved_to(w, 2000.0, 100.0);
        PLACED.with(|p| p.borrow_mut().clear());
        lift(w, 1);
        assert_eq!(w.take_tap(), None);
        let at = shown(w).at;
        assert_eq!(at.origin, (4000, 200), "{at:?}");
        assert_eq!(PLACED.with(|p| p.borrow().last().map(|l| l.1)), Some(at));
        let spot = config::current().general.touch_button_spot.unwrap();
        assert_eq!(&spot[..2], &[1920, 0]);
        assert_eq!(expected(SECOND, (spot[2], spot[3])), at);
    });
}

/// A-01: a click or a tap on it never takes the keyboard: asked at creation, and again once
/// it is shown (showing rewrites the window's style on Windows).
#[test]
fn a01_it_never_takes_the_keyboard() {
    with(None, &[MAIN], |w| {
        let id = shown(w).id;
        let asked = NO_ACTIVATED.with(|n| n.borrow().iter().filter(|&&i| i == id).count());
        assert_eq!(asked, 2);
    });
}

/// A-01: the saved screen, side and share; a screen turned or scaled keeps the share; a
/// screen gone: the main one.
#[test]
fn a01_its_place_survives_rotation_scale_and_a_lost_screen() {
    let spot = Some([1920, 0, LEFT, 2500]);
    with(spot, &[MAIN, SECOND], |w| {
        assert_eq!(shown(w).at, expected(SECOND, (LEFT, 2500)));
        for (now, want) in [
            // turned
            (
                Place {
                    px: (1440, 2560),
                    ..SECOND
                },
                None,
            ),
            // 100 % instead of 200 %
            (
                Place {
                    scale: 1.0,
                    ..SECOND
                },
                None,
            ),
            // gone
            (MAIN, Some(expected(MAIN, (RIGHT, 5000)))),
        ] {
            screen::test_screens(vec![MAIN, now], None);
            let _ = w.touch_message(Msg::Watch);
            let want = want.unwrap_or_else(|| expected(now, (LEFT, 2500)));
            assert_eq!(shown(w).at, want, "{now:?}");
        }
    });
}

/// A-01: away during a capture and over a full-screen app on its screen, then back.
#[test]
fn a01_it_leaves_for_a_capture_and_a_full_screen_app_and_comes_back() {
    with(None, &[MAIN, SECOND], |w| {
        let _ = w.sync_touch(true, true, true);
        assert_eq!(w.touch_window(), None, "capturing");
        let _ = w.sync_touch(true, true, false);
        assert!(w.touch_window().is_some());
        w.touch.full = Some((2500, 500));
        let _ = w.sync_touch(true, true, false);
        assert!(w.touch_window().is_some(), "a game on the other screen");
        w.touch.full = Some((500, 500));
        let _ = w.sync_touch(true, true, false);
        assert_eq!(w.touch_window(), None, "a game on its screen");
        w.touch.full = None;
        let _ = w.sync_touch(true, true, false);
        assert!(w.touch_window().is_some());
    });
}

/// A-01: off, or where windows can't be placed (Wayland): no window and nothing watched.
#[test]
fn a01_off_or_on_wayland_there_is_no_window_and_no_watch() {
    with(None, &[MAIN], |w| {
        for (on, placeable) in [(false, true), (true, false)] {
            let _ = w.sync_touch(on, placeable, false);
            assert_eq!(w.touch_window(), None, "{on} {placeable}");
            assert!(!w.touch.on);
        }
    });
}

/// A-02: a new size opens it again at that size.
#[test]
fn a02_a_new_size_reopens_it_at_the_size() {
    with(None, &[MAIN], |w| {
        let first = shown(w).id;
        let mut c = config::current();
        c.general.touch_button_size = Some(WidgetSize::S);
        config::set_current(c);
        let _ = w.sync_touch(true, true, false);
        assert_eq!(shown(w).d, 44.0);
        assert_ne!(shown(w).id, first);
        assert_eq!(shown(w).at.px, (44, 44));
    });
}

/// A-01: with nothing picked, the keyboard goes back to the app that had it: Esc, a tap on
/// the button (Windows takes the menu's focus first) or beside a slice; not when the user
/// went elsewhere.
#[test]
fn a01_the_keyboard_goes_back_to_where_it_was() {
    with(None, &[MAIN], |w| {
        FRONT.set(Some(7));
        let given = || GIVEN.with(|g| std::mem::take(&mut *g.borrow_mut()));
        let escape = || Windows_::TrayMenu(tray_menu::Msg::Key(tray_menu::Key::Escape));
        let focus = |w: &mut Windows| {
            let id = menu(w).unwrap();
            let _ = w.update(Windows_::Focused(id));
            id
        };
        given();
        tap(w, 1);
        focus(w);
        let _ = w.update(escape());
        play(w);
        assert_eq!(given(), [7], "Esc");
        tap(w, 2);
        focus(w);
        tap(w, 3);
        play(w);
        assert_eq!(given(), [7], "the button");
        tap(w, 4);
        focus(w);
        let _ = w.update(Windows_::TrayMenu(tray_menu::Msg::Outside));
        play(w);
        assert_eq!(given(), [7], "beside the slices");
        tap(w, 5);
        let id = focus(w);
        let _ = w.update(Windows_::Unfocused(id));
        play(w);
        assert!(given().is_empty(), "went elsewhere");
    });
}

/// A-01: the tap that took the menu's focus does not bring it back on its way out.
#[test]
fn a01_the_tap_that_closed_the_slices_does_not_turn_them_round() {
    with(None, &[MAIN], |w| {
        tap(w, 1);
        let id = menu(w).unwrap();
        let _ = w.update(Windows_::Focused(id));
        let _ = w.update(Windows_::Unfocused(id));
        tap(w, 2);
        assert_eq!(menu(w), None);
    });
}

/// A-01: where the system can't keep our windows out of a capture, the button and its
/// slices leave with the messages, so the grab waits for them.
#[cfg(not(windows))] // (Windows keeps them out by itself: nothing to wait for)
#[test]
fn a01_the_button_and_slices_leave_before_a_grab_that_would_show_them() {
    with(None, &[MAIN], |w| {
        tap(w, 1);
        assert!(menu(w).is_some());
        assert!(w.clear_for_picture().is_some(), "something to wait for");
        assert_eq!((menu(w), w.touch_window()), (None, None));
    });
}

/// A-02: the slices are at the button's own size, whatever the Widget size is.
#[test]
fn a02_the_slices_follow_the_buttons_size() {
    for size in [WidgetSize::S, WidgetSize::Xl] {
        let mut c = Config::default();
        c.general.touch_button = TouchButton::On;
        c.general.touch_button_size = Some(size);
        c.general.widget_size = WidgetSize::L;
        screen::test_screens(vec![MAIN], None);
        config::with_test_config(c, || {
            let mut w = Windows::default();
            let _ = w.sync_touch(true, true, false);
            let k = crate::shared::widget::scale::percent(size) as f32 / 100.0;
            PLACED.with(|p| p.borrow_mut().clear());
            tap(&mut w, 1);
            let placed = PLACED.with(|p| p.borrow().last().map(|l| l.1)).unwrap();
            let id = menu(&mut w).unwrap();
            // the half's window: (reach + hub) x (2 x reach), reach = 197.5 at M
            let want = (223.5 * k, 395.0 * k);
            let (width, height) = (placed.px.0 as f32, placed.px.1 as f32);
            assert!(
                (width - want.0).abs() < 3.0 && (height - want.1).abs() < 3.0,
                "{placed:?}"
            );
            // and drawn so: the button among them reaches its radius, no further
            let view = w.view(id);
            let px = (width as u32, height as u32);
            let face = crate::app::offscreen::alone(view.expect("a view"), px, 1.0);
            let (x, y) = (width - 26.0 * k, height / 2.0);
            let alpha = |dy: f32| face[((y + dy) as u32 * px.0 + x as u32) as usize * 4 + 3];
            assert!(
                alpha(26.0 * k - 2.0) > 0 && alpha(26.0 * k + 3.0) == 0,
                "{size:?}"
            );
        });
        screen::test_screens(Vec::new(), None);
    }
}

/// A-01: the window is named after the slice the keyboard is on.
#[test]
fn a01_the_window_title_names_the_focused_slice() {
    with(None, &[MAIN], |w| {
        tap(w, 1);
        let id = menu(w).unwrap();
        let _ = w.update(Windows_::TrayMenu(tray_menu::Msg::Key(
            tray_menu::Key::Down,
        )));
        assert_eq!(w.title(id), "Circle");
    });
}

/// A-01: a release that never came does not leave the button dead.
#[test]
fn a01_a_lost_release_drops_the_press() {
    with(None, &[MAIN], |w| {
        let left = mouse::Button::Left;
        down(w, 1, 26.0, 26.0);
        to(w, 1, -300.0, 26.0);
        // (its lift is lost: the mouse is next)
        event(w, Event::Mouse(mouse::Event::ButtonPressed(left)));
        event(w, Event::Mouse(mouse::Event::ButtonReleased(left)));
        assert!(menu(w).is_some());
    });
}

/// A-01 (free placement): a button left anywhere is put back exactly there, one dragged past
/// the work area is kept inside it, and a spot saved before (a side) still reads.
#[test]
fn a01_every_dropped_place_is_kept_to_the_pixel_inside_the_work_area() {
    let work = Place {
        origin: (-2880, 40),
        px: (2880, 1716),
        scale: 2.0,
    };
    for x in (0..=2776).step_by(7) {
        for y in [0, 1, 333, 806, 1611, 1612] {
            let at = (work.origin.0 + x, work.origin.1 + y);
            assert_eq!(put(work, spot_of(work, at, 104), SIZE).origin, at);
        }
    }
    let past = spot_of(work, (-9000, 9000), 104);
    assert_eq!(put(work, past, SIZE).origin, (-2880, 40 + 1716 - 104));
    assert_eq!(put(work, (LEFT, 0), SIZE).origin, (-2864, 40));
    assert_eq!(put(work, (RIGHT, 0), SIZE).origin, (-120, 40));
}

/// A-01 (free placement): from anywhere on the screen the slices open towards the side with
/// more room, a half where it fits, a quarter near the top or bottom, never off the screen.
#[test]
fn a01_the_slices_never_leave_the_screen_from_anywhere() {
    for percent in [85, 100, 130] {
        crate::shared::kit::scale::scoped(percent, || {
            for work in [MAIN, SECOND] {
                for x in (0..=WHOLE).step_by(250) {
                    for y in (0..=WHOLE).step_by(250) {
                        let button = put(work, (ACROSS + x, y), diameter());
                        let (fan, m) = fan_place(button, work);
                        let case = format!("{percent} {x} {y}: {fan:?} {m:?}");
                        let middle = work.origin.0 + work.px.0 as i32 / 2;
                        let centre = button.origin.0 + button.px.0 as i32 / 2;
                        assert_eq!(fan.left, centre < middle, "{case}");
                        let end = |o: i32, len: u32| o + len as i32;
                        assert!(
                            m.origin.0 >= work.origin.0 - 1
                                && m.origin.1 >= work.origin.1 - 1
                                && end(m.origin.0, m.px.0) <= end(work.origin.0, work.px.0) + 1
                                && end(m.origin.1, m.px.1) <= end(work.origin.1, work.px.1) + 1,
                            "{case}"
                        );
                        let reach = ((197.5 + MARGIN) * percent as f32 / 100.0 * work.scale) as i32;
                        let cy = button.origin.1 + button.px.1 as i32 / 2;
                        let fits = cy - reach >= work.origin.1
                            && cy + reach <= end(work.origin.1, work.px.1);
                        assert_eq!(fan.span == Span::Half, fits, "{case}");
                    }
                }
            }
        });
    }
}

/// The button on `MAIN` (at its right side) held with a finger and taken to `centre` (px).
fn carry(w: &mut Windows, centre: (f32, f32)) {
    let at = shown(w).origin;
    down(w, 1, 26.0, 26.0);
    to(w, 1, centre.0 - at.x, centre.1 - at.y);
}

/// The top centre target of `MAIN`: 76 px when drawn to, 16 px under the top.
const TARGET: (f32, f32) = (960.0, 54.0);

fn said(w: &Windows) -> Vec<String> {
    w.toasts().into_iter().map(|t| t.0).collect()
}

/// A-01 (put away): a drag shows a target at the top centre of the screen, out of captures and
/// never taking the keyboard, with the button on top; near it the button is drawn onto it and
/// it grows; away again it lets go.
#[test]
fn a01_a_drag_shows_the_target_which_draws_the_button_to_it() {
    with(None, &[MAIN], |w| {
        assert!(w.touch.bin.is_none());
        PLACED.with(|p| p.borrow_mut().clear());
        carry(w, (600.0, 500.0));
        let bin = w.touch.bin.expect("the target");
        assert!(!bin.near);
        assert!(NO_ACTIVATED.with(|n| n.borrow().contains(&bin.id)));
        assert!(RAISED.with(|r| r.borrow().contains(&shown(w).id)));
        let view = w.view(bin.id).expect("drawn");
        drop(view);
        moved_to(w, 574.0, 474.0);
        // 40 px off the target's centre: drawn onto it
        to(w, 1, TARGET.0 + 40.0 - 574.0, TARGET.1 - 474.0);
        assert!(w.touch.bin.is_some_and(|b| b.near), "drawn");
        let grown = PLACED.with(|p| p.borrow().iter().rfind(|l| l.0 == bin.id).map(|l| l.1));
        assert_eq!(grown.map(|g| (g.origin, g.px)), Some(((922, 16), (76, 76))));
        moved_to(w, 934.0, 28.0);
        to(w, 1, 500.0, 26.0);
        assert!(w.touch.bin.is_some_and(|b| !b.near), "let go");
    });
}

/// A-01 (put away): dropped on the target the button goes, the setting is off and the pill
/// says so with Undo, which brings it back where it was.
#[test]
fn a01_dropped_on_the_target_it_is_switched_off_with_undo() {
    with(None, &[MAIN], |w| {
        let was = shown(w).at;
        carry(w, TARGET);
        assert!(w.touch.bin.is_some_and(|b| b.near));
        lift(w, 1);
        assert_eq!((w.touch_window(), w.touch.bin.map(|b| b.id)), (None, None));
        assert_eq!(config::current().general.touch_button, TouchButton::Off);
        assert_eq!(
            config::current().general.touch_button_spot,
            None,
            "not moved"
        );
        assert_eq!(
            said(w),
            ["Quick button is off. Turn it on again in General"]
        );
        assert!(w.touch_undo_pending());
        let _ = w.touch_undo();
        assert_eq!(config::current().general.touch_button, TouchButton::On);
        assert!(!w.touch_undo_pending() && said(w).is_empty());
        let _ = w.sync_touch(true, true, false);
        assert_eq!(shown(w).at, was);
    });
}

/// A-01 (put away): Escape, a drop elsewhere and a contact the system took back leave it on.
#[test]
fn a01_escape_or_a_drop_elsewhere_keeps_the_button() {
    with(None, &[MAIN], |w| {
        let was = shown(w).at;
        carry(w, TARGET);
        ESCAPE.set(true);
        let _ = w.touch_message(Msg::DragTick);
        ESCAPE.set(false);
        assert!(w.touch.bin.is_none() && w.touch.press.is_none());
        lift(w, 1);
        assert_eq!((shown(w).at, menu(w)), (was, None), "nothing happens");
        carry(w, TARGET);
        lost(w, 1);
        assert_eq!(shown(w).at, was, "taken back");
        carry(w, (600.0, 500.0));
        moved_to(w, 574.0, 474.0);
        lift(w, 1);
        assert!(w.touch.bin.is_none() && said(w).is_empty());
        assert_eq!(shown(w).at.origin, (574, 474));
        assert_eq!(config::current().general.touch_button, TouchButton::On);
    });
}

/// A-01: the tray menu's switch turns the setting off and takes the button away at once;
/// the menu stays.
#[test]
fn a01_the_tray_switch_takes_the_button_away_and_keeps_the_menu() {
    use crate::app::screens::tray_menu as list;
    with(None, &[MAIN], |w| {
        let _ = w.tray_menu([0, 0, 24, 24], false);
        let (_, menu) = w.tray_menu.as_ref().expect("the tray menu");
        let row = (menu.entries().iter())
            .position(|e| *e == crate::shared::platform::tray::Entry::TouchButton)
            .expect("its row");
        let _ = w.update(Windows_::TrayMenu(list::Msg::Pick(row)));
        assert_eq!(config::current().general.touch_button, TouchButton::Off);
        // (what the app does after every message)
        let _ = w.sync_touch(config::touch_button(), true, false);
        assert!(w.tray_menu.is_some() && w.touch.shown.is_none());
    });
}

fn mouse_at(w: &mut Windows, x: f32, y: f32) {
    let position = Point::new(x, y);
    event(w, Event::Mouse(mouse::Event::CursorMoved { position }));
}

/// The left button goes down on the button, the pointer at its middle.
fn mouse_down(w: &mut Windows) {
    let at = shown(w).origin;
    POINTER.set(Some((at.x as i32 + 26, at.y as i32 + 26))); // (MAIN is at 100 %)
    mouse_at(w, 26.0, 26.0);
    event(
        w,
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
    );
}

fn mouse_up(w: &mut Windows) {
    event(
        w,
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    );
    POINTER.set(None);
}

/// A-01: a button dragged with the mouse lands where the pointer is, also when the place the
/// window gives for it is from before the window moved.
#[test]
fn a01_a_dragged_button_lands_under_the_pointer() {
    with(None, &[MAIN], |w| {
        mouse_down(w);
        for (x, y) in [(600, 500), (400, 300)] {
            POINTER.set(Some((x, y)));
            mouse_at(w, 26.0, 26.0); // (a stale place in the window)
        }
        mouse_up(w);
        assert_eq!(shown(w).at.origin, (374, 274));
    });
}

/// A-01: the drop is where the pointer is at the release, even when no move told of it.
#[test]
fn a01_the_drop_is_where_the_pointer_is_let_go() {
    with(None, &[MAIN], |w| {
        mouse_down(w);
        POINTER.set(Some((400, 300)));
        mouse_up(w);
        assert_eq!(shown(w).at.origin, (374, 274));
        assert_eq!(menu(w), None, "a drag, not a tap");
    });
}

/// A-01: a finger leaves the Windows pointer where it was, so its drag is read from the
/// window; X11's pointer follows the finger.
#[test]
fn a01_a_finger_drags_without_the_windows_pointer() {
    with(None, &[MAIN], |w| {
        POINTER.set((!cfg!(target_os = "linux")).then_some((900, 600)));
        let at = shown(w).origin;
        down(w, 1, 26.0, 26.0);
        to(w, 1, 400.0 - at.x, 300.0 - at.y);
        moved_to(w, 374.0, 274.0); // (Windows says where it went)
        lift(w, 1);
        POINTER.set(None);
        assert_eq!(shown(w).at.origin, (374, 274));
    });
}

/// A-01: the "is off" pill takes an older Undo's place, so a click can't be taken for it.
#[test]
fn a01_the_off_pill_takes_an_older_undos_place() {
    with(None, &[MAIN], |w| {
        let _ = w.toast_with("discarded", true, None, 5000, Some("Undo"));
        carry(w, TARGET);
        lift(w, 1);
        assert_eq!(said(w).len(), 1, "{:?}", said(w));
        assert!(w.touch_undo_pending());
    });
}

/// A-01: a capture by shortcut in the middle of a drag takes the target off the screen too.
#[test]
fn a01_a_capture_during_a_drag_takes_the_target_too() {
    with(None, &[MAIN], |w| {
        carry(w, (600.0, 500.0));
        assert!(w.touch.bin.is_some());
        let both = w.leave_frame_as(1, false, false).expect("to close").units();
        assert!(w.touch.bin.is_none() && w.touch.shown.is_none());
        let _ = w.sync_touch(true, true, false);
        let button = w.leave_frame_as(2, false, false).expect("to close").units();
        assert_eq!(both, button + 1, "the target's window too");
    });
}

/// A-01: a drag whose release is lost ends: at the next press, or when the mouse's button is
/// found up twice.
#[test]
fn a01_a_lost_release_ends_the_drag() {
    with(None, &[MAIN], |w| {
        carry(w, (600.0, 500.0));
        down(w, 1, 26.0, 26.0);
        assert!(w.touch.bin.is_none() && w.touch.press.is_some_and(|p| !p.dragging));
        lift(w, 1);
        mouse_down(w);
        POINTER.set(Some((600, 500)));
        mouse_at(w, 26.0, 26.0);
        UP.set(true);
        let _ = w.touch_message(Msg::DragTick);
        assert!(w.touch.bin.is_some(), "the release may still be on its way");
        let _ = w.touch_message(Msg::DragTick);
        UP.set(false);
        POINTER.set(None);
        assert!(w.touch.bin.is_none() && w.touch.press.is_none());
    });
}

/// A-01: a short drag that starts beside the x does not switch the button off; dragged away
/// and back, it does.
#[test]
fn a01_the_target_takes_only_a_drag_that_came_from_outside() {
    let spot = {
        // (resting on the target's place: the middle of the top edge)
        let work = screen::work_area(MAIN);
        let at = (
            (TARGET.0 - SIZE / 2.0) as i32,
            (TARGET.1 - SIZE / 2.0) as i32,
        );
        let s = spot_of(work, at, SIZE as u32);
        [0, 0, s.0, s.1]
    };
    with(Some(spot), &[MAIN], |w| {
        carry(w, (TARGET.0 + 30.0, TARGET.1));
        assert!(w.touch.bin.is_some_and(|b| !b.near));
        lift(w, 1);
        assert_eq!(config::current().general.touch_button, TouchButton::On);
        carry(w, (600.0, 500.0));
        moved_to(w, 574.0, 474.0);
        to(w, 1, TARGET.0 - 574.0, TARGET.1 - 474.0);
        assert!(w.touch.bin.is_some_and(|b| b.near));
    });
}

/// A-02: the size table, the button and the x it is dropped on; the Widget size has no say.
#[test]
fn a02_the_size_table() {
    use WidgetSize::{L, M, S, Xl};
    let table = [
        (S, 44.0, 51.0),
        (M, 52.0, 60.0),
        (L, 60.0, 69.0),
        (Xl, 68.0, 78.0),
    ];
    for (size, button, bin) in table {
        let mut c = Config::default();
        c.general.touch_button_size = Some(size);
        c.general.widget_size = Xl;
        config::with_test_config(c, || {
            let got = sized_on(Some(MAIN), || (diameter(), bin_diameter(false)));
            assert_eq!(got, (button, bin), "{size:?}");
        });
    }
}

/// A-02: Auto by the screen's size and scale: laptops and 1080p as before, big desktops larger.
#[test]
fn a02_auto_picks_by_the_screens_size_and_scale() {
    use WidgetSize::{L, M, Xl};
    for (w, h, scale, want) in [
        (1366, 768, 1.0, M),
        (1920, 1080, 1.0, M),
        (1920, 1080, 1.25, M),
        (1920, 1080, 1.5, M),
        (1080, 1920, 1.0, M),
        (2560, 1440, 1.0, L),
        (3440, 1440, 1.0, L),
        (3840, 2160, 1.5, L),
        (3840, 2160, 2.0, M),
        (3840, 2160, 1.0, Xl),
    ] {
        let screen = Place {
            origin: (0, 0),
            px: (w, h),
            scale,
        };
        assert_eq!(auto_size(screen), want, "{w}x{h} at {scale}");
    }
}

/// A-02: Auto follows the button to another screen: dropped there, it opens at that size.
#[test]
fn a02_auto_follows_the_button_to_a_bigger_screen() {
    let big = Place {
        origin: (1920, 0),
        px: (2560, 1440),
        scale: 1.0,
    };
    with(None, &[MAIN, big], |w| {
        assert_eq!(shown(w).d, 52.0);
        down(w, 1, 20.0, 20.0);
        to(w, 1, 600.0, 300.0);
        moved_to(w, 2400.0, 300.0); // (Windows says where the window went)
        lift(w, 1);
        let _ = w.sync_touch(true, true, false);
        assert_eq!(w.touch.screen, Some(big.origin));
        assert_eq!((shown(w).d, shown(w).at.px), (60.0, (60, 60)));
    });
}

/// A-02: at XL the slices stay on screen with the button in every corner and side, on each
/// of the typical screens.
#[test]
fn a02_the_slices_stay_on_screen_at_xl_in_every_corner() {
    for (w, h, scale) in [
        (1366, 768, 1.0),
        (1920, 1080, 1.0),
        (1920, 1080, 1.25),
        (1920, 1080, 1.5),
        (2560, 1440, 1.0),
        (3440, 1440, 1.0),
        (3840, 2160, 1.5),
        (3840, 2160, 2.0),
    ] {
        let work = Place {
            origin: (0, 0),
            px: (w, h),
            scale,
        };
        widget_scale::with(WidgetSize::Xl, || {
            for x in [LEFT, RIGHT] {
                for y in [0, WHOLE / 2, WHOLE] {
                    let (_, m) = fan_place(put(work, (x, y), diameter()), work);
                    assert!(
                        m.origin.0 >= -1
                            && m.origin.1 >= -1
                            && m.origin.0 + m.px.0 as i32 <= w as i32 + 1
                            && m.origin.1 + m.px.1 as i32 <= h as i32 + 1,
                        "{w}x{h} at {scale}, {x} {y}: {m:?}"
                    );
                }
            }
        });
    }
}
