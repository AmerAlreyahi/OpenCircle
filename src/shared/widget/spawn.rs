//! THE way a floating widget's window opens: its `Behaviours` decide what the window
//! helper is asked (K1: its capture rule; placement and the rest follow in K2..K8).
use iced::Task;
use iced::window;

use super::Behaviours;
use crate::shared::platform::windows::{Motion, floating_as};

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
    )
}
