//! The one host of floating widgets: `WIDGETS` lists every kind with what it opts into
//! (`shared::widget::Behaviours`, today's values), and `open` is the only way a widget's
//! window opens. A new widget is one line here. Nothing below `WIDGETS` names a kind.
use iced::Task;
use iced::window;

use crate::shared::platform::windows::Motion;
use crate::shared::widget::{
    Behaviours as B, Capture, Dock, Esc, Keys, OpenAt, Remember, dismiss, memory, spawn,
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
    WhatCard,
    UpdateCard,
    UpdatePill,
    TrayMenu,
    AiChat,
    LiveController,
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
            ..B::BASE
        },
    ),
    (
        WidgetKind::TrimPlayer,
        B {
            open_at: OpenAt::Centre,
            esc: Esc::Ask,
            capture: Capture::In,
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
            leaves_grab: true,
            // never activated while Snip's overlay is up, on a click otherwise (`focus::lock`)
            keys: Keys::OnClick,
            over_snip: true,
            after_hand_off: true,
            ..B::BASE
        },
    ),
    (
        WidgetKind::Pin,
        B {
            drag: true,
            esc: Esc::Close,
            leaves_grab: true,
            ..B::BASE
        },
    ),
    // (a toast's time is per call: its own `Dismiss::once(ms)`, counted by `toast_clock`)
    (
        WidgetKind::Toast,
        B {
            capture: Capture::In,
            leaves_grab: true,
            keys: Keys::Never,
            ..B::BASE
        },
    ),
    (
        WidgetKind::Failure,
        B {
            open_at: OpenAt::Centre,
            esc: Esc::Close,
            ..B::BASE
        },
    ),
    (
        WidgetKind::WhatCard,
        B {
            open_at: OpenAt::Centre,
            esc: Esc::Close,
            capture: Capture::In,
            ..B::BASE
        },
    ),
    (
        WidgetKind::UpdateCard,
        B {
            open_at: OpenAt::Centre,
            capture: Capture::In,
            ..B::BASE
        },
    ),
    (
        WidgetKind::UpdatePill,
        B {
            open_at: OpenAt::Corner,
            capture: Capture::In,
            keys: Keys::Never,
            ..B::BASE
        },
    ),
    (
        WidgetKind::TrayMenu,
        B {
            esc: Esc::Close,
            leaves_grab: true,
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
            ..B::BASE
        },
    ),
    (
        WidgetKind::LiveController,
        B {
            open_at: OpenAt::Corner,
            drag: true,
            keys: Keys::Never,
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

/// Opens `kind`'s window (undecorated, on top, cut to `radius`, faded in by `how`):
/// THE way a floating widget opens (`arch_tests::only_the_host_opens_widgets`).
pub fn open(
    kind: WidgetKind,
    settings: window::Settings,
    radius: f32,
    how: Motion,
) -> (window::Id, Task<window::Id>) {
    spawn::open(settings, radius, how, behaviours(kind))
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
            WhatCard,
            UpdateCard,
            UpdatePill,
            TrayMenu,
            AiChat,
            LiveController,
        ] {
            match k {
                RecordBar | ResultWidget | TrimPlayer | ZoneOutline | AreaBorder | StepsStrip
                | Pin | Toast | Failure | WhatCard | UpdateCard | UpdatePill | TrayMenu
                | AiChat | LiveController => v.push(k),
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
        for k in [
            Pin,
            Failure,
            TrayMenu,
            AiChat,
            LiveController,
            RecordBar,
            AreaBorder,
        ] {
            assert_eq!(behaviours(k).capture, Capture::Out, "{k:?}");
        }
        for k in [
            Toast,
            WhatCard,
            UpdateCard,
            UpdatePill,
            ResultWidget,
            TrimPlayer,
        ] {
            assert_eq!(behaviours(k).capture, Capture::In, "{k:?}");
        }
        for k in [StepsStrip, ZoneOutline] {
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
        ] {
            assert_eq!(behaviours(k).keys, Keys::Never, "{k:?}");
        }
        for k in [
            TrimPlayer, StepsStrip, Pin, Failure, WhatCard, UpdateCard, TrayMenu, AiChat,
        ] {
            assert_eq!(behaviours(k).keys, Keys::OnClick, "{k:?}");
        }
    }

    /// K5-2: Esc per kind is today's: pins, the cards and the tray menu close, the trim player
    /// asks, the rest ignore it (the chat's Esc is its own).
    #[test]
    fn k5_2_esc_per_kind_is_todays() {
        use WidgetKind::*;
        for k in [Pin, Failure, WhatCard, TrayMenu] {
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

    /// K1-3: the windows Linux's `leave_frame` takes out of a grab.
    #[test]
    fn k1_3_leave_frame_list_is_todays() {
        let left: Vec<_> = WIDGETS
            .iter()
            .filter(|(_, b)| b.leaves_grab)
            .map(|(k, _)| *k)
            .collect();
        assert_eq!(
            left,
            [
                WidgetKind::StepsStrip,
                WidgetKind::Pin,
                WidgetKind::Toast,
                WidgetKind::TrayMenu
            ]
        );
    }
}
