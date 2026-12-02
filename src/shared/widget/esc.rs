//! Esc in a widget's window: ONE listener for every widget window (`pressed`), routed by the
//! window's id to the kind's `Behaviours::esc` by the host (`Windows::on_esc`): Close (fade
//! out), Ask (the widget's own question), Ignore. `Back` is the overlay's own one-level step.
use iced::{Event, Subscription, keyboard, window};

/// Is `event` the Esc key going down?
pub fn is_esc(event: &Event) -> bool {
    matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Escape),
            ..
        })
    )
}

/// The window an Esc was pressed in (every window has the one listener; the host drops ids
/// that are no widget's).
pub fn pressed() -> Subscription<window::Id> {
    iced::event::listen_with(|event, _, id| is_esc(&event).then_some(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: keyboard::key::Named) -> Event {
        let key = keyboard::Key::Named(k);
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        })
    }

    #[test]
    fn only_escape_is_heard() {
        assert!(is_esc(&key(keyboard::key::Named::Escape)));
        assert!(!is_esc(&key(keyboard::key::Named::Enter)));
    }
}
