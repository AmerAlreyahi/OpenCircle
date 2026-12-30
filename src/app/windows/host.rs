//! The one host of floating widgets: `WIDGETS` lists every kind with what it opts into
//! (`shared::widget::Behaviours`, today's values), and `open` is the only way a widget's
//! window opens. A new widget is one line here. Nothing below `WIDGETS` names a kind.
use iced::Task;
use iced::window;

use crate::shared::kit::glass;
use crate::shared::platform::windows::{Motion, system_glass};
use crate::shared::widget::{
    Behaviours as B, Capture, Dock, Esc, Keys, OpenAt, Remember, dismiss, memory, scale, spawn,
};

/// Every floating widget window of ours. (Normal windows and the Linux long-capture
/// popup, `x11_popup`, are no widgets of this host.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetKind {
    RecordBar,
    ResultWidget,
    TrimPlayer,
    ZoneOutline,
    /// R-19: the ring around the recorded area.
    AreaBorder,
    StepsStrip,
    /// A picture pin and a live pin.
    Pin,
    /// The toast pill, "Saved to", "Copied", the Exported card.
    Toast,
    Failure,
    UpdateCard,
    UpdatePill,
    TrayMenu,
    AiChat,
    LiveController,
    /// A-01: the floating button that opens Circle to Search.
    TouchButton,
    /// ... and where it is dropped to be put away, while it is dragged.
    TouchBin,
}

/// The registry: kind -> behaviours, one line each (values are today's, per the W-01 audit).
pub const WIDGETS: &[(WidgetKind, B)] = &[
    (
        WidgetKind::RecordBar,
        B {
            open_at: OpenAt::BesideArea,
            drag: true,
            remember: Remember::Session,
            dock: Dock::BesideArea,
            keys: Keys::Never,
            sized: true,
            glass: true,
            ..B::BASE
        },
    ),
    (
        WidgetKind::ResultWidget,
        B {
            open_at: OpenAt::Corner,
            drag: true,
            remember: Remember::Session,
            capture: Capture::In,
            keys: Keys::Never,
            dismiss: Some(dismiss::RESULT),
            sized: true,
            glass: true,
            ..B::BASE
        },
    ),
    (
        WidgetKind::TrimPlayer,
        B {
            open_at: OpenAt::Centre,
            esc: Esc::Ask,
            capture: Capture::In,
            sized: true,
            glass: true,
            ..B::BASE
        },
    ),
    (
        WidgetKind::ZoneOutline,
        B {
            capture: Capture::OutUnpicked,
            keys: Keys::Never,
            click_through: true,
            ..B::BASE
        },
    ),
    // (no drag, no dismiss: `B::BASE`; it is only ever closed when the recording stops)
    (
        WidgetKind::AreaBorder,
        B {
            capture: Capture::Out,
            keys: Keys::Never,
            click_through: true,
            // its DirectComposition window drew nothing on Windows (W-F2): a cut window shows
            composed: false,
            ..B::BASE
        },
    ),
    (
        WidgetKind::StepsStrip,
        B {
            drag: true,
            remember: Remember::Saved(memory::STEPS),
            dock: Dock::Sides,
            capture: Capture::OutUnpicked,
            // never activated while Snip's overlay is up, on a click otherwise (`focus::lock`)
            keys: Keys::OnClick,
            over_snip: true,
            after_hand_off: true,
            sized: true,
            glass: true,
            ..B::BASE
        },
    ),
    (
        WidgetKind::Pin,
        B {
            drag: true,
            esc: Esc::Close,
            sized: true,
            ..B::BASE
        },
    ),
    // (a toast's time is per call: its own `Dismiss::once(ms)`, counted by `toast_clock`)
    (
        WidgetKind::Toast,
        B {
            // never in a picture (B-12): `windows::hush` where the system can't see to it
            capture: Capture::OutUnpicked,
            keys: Keys::Never,
            sized: true,
            glass: true,
            ..B::BASE
        },
    ),
    (
        WidgetKind::Failure,
        B {
            open_at: OpenAt::Centre,
            esc: Esc::Close,
            // a transient message nobody snips: never in Snip's frozen picture either (U-D)
            capture: Capture::OutUnpicked,
            sized: true,
            glass: true,
            ..B::BASE
        },
    ),
    (
        WidgetKind::UpdateCard,
        B {
            open_at: OpenAt::Centre,
            capture: Capture::In,
            sized: true,
            glass: true,
            ..B::BASE
        },
    ),
    (
        WidgetKind::UpdatePill,
        B {
            open_at: OpenAt::Corner,
            capture: Capture::In,
            keys: Keys::Never,
            sized: true,
            glass: true,
            ..B::BASE
        },
    ),
    (
        WidgetKind::TrayMenu,
        B {
            esc: Esc::Close,
            sized: true,
            glass: true,
            ..B::BASE
        },
    ),
    (
        WidgetKind::AiChat,
        B {
            drag: true,
            dock: Dock::Sides,
            // (the chat's Esc is its own: it leaves a field first, `app::keys`)
            esc: Esc::Ignore,
            over_snip: true,
            after_hand_off: true,
            sized: true,
            glass: true,
            ..B::BASE
        },
    ),
    (
        WidgetKind::LiveController,
        B {
            open_at: OpenAt::Corner,
            drag: true,
            keys: Keys::Never,
            sized: true,
            glass: true,
            ..B::BASE
        },
    ),
    // (`windows::touch_button` drags it from the finger's own events, not the system's drag)
    (
        WidgetKind::TouchButton,
        B {
            remember: Remember::Saved(memory::TOUCH),
            capture: Capture::OutUnpicked,
            keys: Keys::Never,
            sized: true,
            // (DirectComposition cost ~10 MB for one still 52 px window; a cut window ~1 MB)
            composed: false,
            ..B::BASE
        },
    ),
    (
        WidgetKind::TouchBin,
        B {
            capture: Capture::OutUnpicked,
            keys: Keys::Never,
            sized: true,
            // (a still circle, as the button: no DirectComposition)
            composed: false,
            ..B::BASE
        },
    ),
];

/// What `kind` opts into (every kind is in `WIDGETS`: a test).
pub fn behaviours(kind: WidgetKind) -> &'static B {
    WIDGETS
        .iter()
        .find_map(|(k, b)| (*k == kind).then_some(b))
        .expect("listed")
}

/// `build` (a view's parts, or its window size) at the Widget size when `kind` is `sized`:
/// the window and its view always read the same factor (`widget::scale`).
pub fn sized<T>(kind: WidgetKind, build: impl FnOnce() -> T) -> T {
    match behaviours(kind).sized {
        true => scale::sized(build),
        false => build(),
    }
}

/// `build`'s view at the Widget size when `kind` is `sized`, drawn at it too; glass over other
/// apps when `kind` is `glass` and the system can.
pub fn sized_view<'a, M: 'a>(
    kind: WidgetKind,
    build: impl FnOnce() -> iced::Element<'a, M>,
) -> iced::Element<'a, M> {
    let b = behaviours(kind);
    let sized = || match b.sized {
        true => scale::sized_view(build),
        false => build(),
    };
    match b.glass {
        true => glass::over_system(sized),
        false => sized(),
    }
}

/// Opens `kind`'s window (undecorated, on top, cut to `radius`, faded in by `how`):
/// THE way a floating widget opens (`arch_tests::only_the_host_opens_widgets`).
pub fn open(
    kind: WidgetKind,
    settings: window::Settings,
    radius: f32,
    how: Motion,
) -> (window::Id, Task<window::Id>) {
    let b = behaviours(kind);
    if b.glass {
        crate::shared::theme::apply_system_glass(&crate::shared::config::current());
    }
    let (id, open) = spawn::open(settings, radius, how, b);
    match b.glass {
        true => (id, open.then(|id| system_glass(id).chain(Task::done(id)))),
        false => (id, open),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kind, by an exhaustive match: a new kind that is not listed here fails to compile.
    fn all() -> Vec<WidgetKind> {
        use WidgetKind::*;
        let mut v = Vec::new();
        for k in [
            RecordBar,
            ResultWidget,
            TrimPlayer,
            ZoneOutline,
            AreaBorder,
            StepsStrip,
            Pin,
            Toast,
            Failure,
            UpdateCard,
            UpdatePill,
            TrayMenu,
            AiChat,
            LiveController,
            TouchButton,
            TouchBin,
        ] {
            match k {
                RecordBar | ResultWidget | TrimPlayer | ZoneOutline | AreaBorder | StepsStrip
                | Pin | Toast | Failure | UpdateCard | UpdatePill | TrayMenu | AiChat
                | LiveController | TouchButton | TouchBin => v.push(k),
            }
        }
        v
    }

    /// K1-1: every kind is listed exactly once.
    #[test]
    fn k1_1_every_kind_is_listed_once() {
        let kinds = all();
        assert_eq!(WIDGETS.len(), kinds.len());
        for k in kinds {
            assert_eq!(WIDGETS.iter().filter(|(w, _)| *w == k).count(), 1, "{k:?}");
        }
    }

    /// K1-2: a kind opens out of captures, in them or unpicked as it did before the host.
    #[test]
    fn k1_2_capture_is_todays_per_kind() {
        use WidgetKind::*;
        for k in [Pin, TrayMenu, AiChat, LiveController, RecordBar, AreaBorder] {
            assert_eq!(behaviours(k).capture, Capture::Out, "{k:?}");
        }
        for k in [UpdateCard, UpdatePill, ResultWidget, TrimPlayer] {
            assert_eq!(behaviours(k).capture, Capture::In, "{k:?}");
        }
        for k in [
            StepsStrip,
            ZoneOutline,
            Failure,
            Toast,
            TouchButton,
            TouchBin,
        ] {
            assert_eq!(behaviours(k).capture, Capture::OutUnpicked, "{k:?}");
        }
    }

    /// K5-1: the widgets that must never take the user's keys (G4) say so; the cards, pins,
    /// the tray menu and the chat take them on a click.
    #[test]
    fn k5_1_keys_per_kind() {
        use WidgetKind::*;
        for k in [
            RecordBar,
            ResultWidget,
            ZoneOutline,
            AreaBorder,
            Toast,
            UpdatePill,
            LiveController,
            TouchButton,
        ] {
            assert_eq!(behaviours(k).keys, Keys::Never, "{k:?}");
        }
        for k in [
            TrimPlayer, StepsStrip, Pin, Failure, UpdateCard, TrayMenu, AiChat,
        ] {
            assert_eq!(behaviours(k).keys, Keys::OnClick, "{k:?}");
        }
    }

    /// K5-2: Esc per kind is today's: pins, the cards and the tray menu close, the trim player
    /// asks, the rest ignore it (the chat's Esc is its own).
    #[test]
    fn k5_2_esc_per_kind_is_todays() {
        use WidgetKind::*;
        for k in [Pin, Failure, TrayMenu] {
            assert_eq!(behaviours(k).esc, Esc::Close, "{k:?}");
        }
        assert_eq!(behaviours(TrimPlayer).esc, Esc::Ask);
        for k in [
            RecordBar,
            ResultWidget,
            ZoneOutline,
            AreaBorder,
            StepsStrip,
            Toast,
            UpdateCard,
            UpdatePill,
            AiChat,
            LiveController,
            TouchButton,
        ] {
            assert_eq!(behaviours(k).esc, Esc::Ignore, "{k:?}");
        }
    }

    /// R19-6: the border ring is out of captures, never takes keys, lets clicks through, and has
    /// no drag, dismiss, Esc or remembered spot.
    #[test]
    fn r19_6_the_area_border_is_a_click_through_ring() {
        let b = behaviours(WidgetKind::AreaBorder);
        assert_eq!(b.capture, Capture::Out);
        assert_eq!(b.keys, Keys::Never);
        assert!(b.click_through);
        assert!(!b.drag && b.dismiss.is_none() && b.esc == Esc::Ignore);
        assert_eq!(b.remember, Remember::No);
    }

    /// W-F2 (VM retest): the ring is a plain cut window, never DirectComposition (on Windows its
    /// DirectComposition window drew nothing); every other widget keeps DirectComposition.
    #[test]
    fn w_f2_only_the_area_border_and_the_touch_button_opt_out_of_direct_composition() {
        let plain: Vec<_> = WIDGETS
            .iter()
            .filter(|(_, b)| !b.composed)
            .map(|(k, _)| *k)
            .collect();
        assert_eq!(
            plain,
            [
                WidgetKind::AreaBorder,
                WidgetKind::TouchButton,
                WidgetKind::TouchBin
            ]
        );
    }

    /// W-F2: the choice is per window: the bar and the ring opened in one update (before any of
    /// them is created) are not decided together by one global flag.
    #[test]
    fn w_f2_a_bar_and_a_ring_opened_together_are_decided_each() {
        use crate::shared::platform::windows::plain;
        let s = || iced::window::Settings::default();
        let (bar, _) = open(
            WidgetKind::RecordBar,
            s(),
            0.0,
            crate::shared::platform::windows::POPUP,
        );
        let (ring, _) = open(
            WidgetKind::AreaBorder,
            s(),
            0.0,
            crate::shared::platform::windows::POPUP,
        );
        let (zone, _) = open(
            WidgetKind::ZoneOutline,
            s(),
            0.0,
            crate::shared::platform::windows::POPUP,
        );
        assert!(!plain(bar) && plain(ring) && !plain(zone));
    }

    /// W02-10: the widgets that follow the Widget size, and only those (the others are the next
    /// kinds to take it; Settings, Studio and the overlay are no host widgets at all).
    #[test]
    fn w02_10_the_sized_widgets_are_listed() {
        let sized: Vec<_> = WIDGETS
            .iter()
            .filter(|(_, b)| b.sized)
            .map(|(k, _)| *k)
            .collect();
        // every floating widget but the tray menu (an OS-style menu: it keeps the system's size) and
        // the zone outlines and the area border (a line and a 2 px ring, no chrome)
        let all: Vec<_> = WIDGETS
            .iter()
            .filter(|(k, _)| !matches!(k, WidgetKind::ZoneOutline | WidgetKind::AreaBorder))
            .map(|(k, _)| *k)
            .collect();
        assert_eq!(sized, all);
        assert!(behaviours(WidgetKind::TrayMenu).sized);
        assert!(
            !behaviours(WidgetKind::AreaBorder).sized,
            "a 2 px ring: nothing to size"
        );
        // `sized` reads the setting for a sized kind and leaves any other kind at M
        let mut c = crate::shared::config::Config::default();
        c.general.widget_size = crate::shared::config::WidgetSize::Xl;
        crate::shared::config::with_test_config(c, || {
            let len = |k| sized_len(k);
            assert_eq!(len(WidgetKind::RecordBar), 44.0);
            assert_eq!(len(WidgetKind::Toast), 44.0);
            assert_eq!(len(WidgetKind::TrayMenu), 44.0);
        });
    }

    fn sized_len(kind: WidgetKind) -> f32 {
        sized(kind, || crate::shared::kit::scale::len(34.0))
    }

    /// Owner, 2026-12-30: every widget with a tray is glass over other apps (G-04 had five). Not: a
    /// pin (a picture), the outlines and the ring, the Quick button and its bin.
    #[test]
    fn the_glass_widgets() {
        use WidgetKind::*;
        let glass: Vec<_> = (WIDGETS.iter())
            .filter(|(_, b)| b.glass)
            .map(|(k, _)| *k)
            .collect();
        assert_eq!(
            glass,
            [
                RecordBar,
                ResultWidget,
                TrimPlayer,
                StepsStrip,
                Toast,
                Failure,
                UpdateCard,
                UpdatePill,
                TrayMenu,
                AiChat,
                LiveController
            ]
        );
    }

    /// K7-1: what leaves a grab comes from `capture`: a new
    /// `Out` kind is in the list with no edit. Snip's grab drops the unpicked only.
    #[test]
    fn k7_1_leave_list_is_driven_by_capture() {
        let list = |snip| -> Vec<_> {
            WIDGETS
                .iter()
                .filter(|(_, b)| b.leaves(snip))
                .map(|(k, _)| *k)
                .collect()
        };
        for (kind, b) in WIDGETS {
            let out = !b.capture.seen();
            assert_eq!(list(false).contains(kind), out, "{kind:?}");
            assert_eq!(list(true).contains(kind), b.capture.unpicked(), "{kind:?}");
        }
        use WidgetKind::*;
        assert!(list(false).contains(&Failure), "G10");
        // U-D: the error card is out of Snip's frozen picture too
        // B-12: our messages are in no picture
        assert!(list(false).contains(&Toast) && list(true).contains(&Toast));
        assert_eq!(
            list(true),
            [
                ZoneOutline,
                StepsStrip,
                Toast,
                Failure,
                TouchButton,
                TouchBin
            ]
        );
    }
}
