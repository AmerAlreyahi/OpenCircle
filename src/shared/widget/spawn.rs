//! THE way a floating widget's window opens: its `Behaviours` decide what the window
//! helper is asked (K1: its capture rule; placement and the rest follow in K2..K8).
use iced::Task;
use iced::window::{self, Position};

use super::Behaviours;
use crate::shared::platform::monitor::{Place, place_window};
use crate::shared::platform::windows::{Motion, appear, floating_as};

/// Opens a widget's window as `b` says: undecorated, on top, cut to `radius`, faded in by `how`.
pub fn open(
    settings: window::Settings,
    radius: f32,
    how: Motion,
    b: &Behaviours,
) -> (window::Id, Task<window::Id>) {
    floating_as(
        settings,
        radius,
        how,
        b.capture.seen(),
        b.capture.unpicked(),
        super::focus::never_activated(b),
        b.composed,
    )
}

/// Where a new window is asked to open: `place`'s logical origin, else `otherwise` (the desktop's
/// choice). Pair it with `visible: place.is_none()` and `placed`: iced reads a logical position
/// at the scale of the monitor the window opens on, so the exact move follows in physical px.
pub fn position(place: Option<Place>, otherwise: Position) -> Position {
    place.map_or(otherwise, |p| Position::Specific(p.logical_origin()))
}

/// The window `id`, opened by `open` (hidden when `place` is some), goes to `place` in physical
/// px, then fades in by `how`: iced places a new window at the scale of the monitor it opens on,
/// not the one it goes to (#149). With no place the desktop's choice is shown as it is.
pub fn placed<T: Send + 'static>(
    id: window::Id,
    open: Task<window::Id>,
    place: Option<Place>,
    how: Motion,
) -> Task<T> {
    match place {
        Some(place) => open
            .discard()
            .chain(place_window(id, place))
            .chain(appear(id, how)),
        None => open.discard(),
    }
}
