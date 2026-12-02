//! Whether a widget may take the keyboard. `Keys::Never`: Windows never activates it (a
//! click still reaches it; the user's app keeps its keys) from before it shows, and nothing
//! gives it the focus. `Keys::OnClick`: today's, it is activated like any window. A widget
//! that is both (the Steps strip: never while Snip's overlay is up, on click otherwise)
//! flips with `lock` / `unlock`.
use iced::{Task, window};

use super::{Behaviours, Keys};
use crate::shared::platform::windows::{activatable, no_activate};

/// Windows never activates the widget's window (asked at creation, `spawn`).
pub const fn never_activated(b: &Behaviours) -> bool {
    matches!(b.keys, Keys::Never)
}

/// The widget's window takes the focus now (a card that opens for the user's keys): not
/// one that never takes the keyboard.
pub fn gain<T: Send + 'static>(b: &Behaviours, id: window::Id) -> Task<T> {
    match never_activated(b) {
        true => Task::none(),
        false => window::gain_focus(id),
    }
}

/// A click on `id` no longer activates it (Snip's overlay is up: its keys stay there).
pub fn lock<T: Send + 'static>(id: window::Id) -> Task<T> {
    no_activate(id)
}

/// A click on `id` activates it again (it takes keys after a click).
pub fn unlock<T: Send + 'static>(id: window::Id) -> Task<T> {
    activatable(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_is_the_only_value_that_asks_for_no_activation() {
        let never = Behaviours {
            keys: Keys::Never,
            ..Behaviours::BASE
        };
        assert!(never_activated(&never));
        assert!(!never_activated(&Behaviours::BASE));
    }
}
