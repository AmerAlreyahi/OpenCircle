//! Whether a widget lets the pointer through to what is under it. A widget whose
//! `Behaviours::click_through` is set gets it when it opens (`on_open`); the live pin's
//! Ctrl rule (`app::windows::click`) keeps its own logic and flips it here (`set`).
use iced::{Task, window};

use super::Behaviours;

/// Clicks pass through `id` (`on`) or land on it again.
pub fn set<M: 'static>(id: window::Id, on: bool) -> Task<M> {
    match on {
        true => window::enable_mouse_passthrough(id),
        false => window::disable_mouse_passthrough(id),
    }
}

/// At open: through, if the widget asks for it.
pub fn on_open<M: 'static>(b: &Behaviours, id: window::Id) -> Task<M> {
    match b.click_through {
        true => set(id, true),
        false => Task::none(),
    }
}
