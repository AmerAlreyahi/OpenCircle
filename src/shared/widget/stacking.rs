//! Where a widget's window stands in the stack. `over_snip`: stacked above Snip's overlay
//! (owned by it, so it stays clickable there) and raised again when another overlay window
//! opens over a second screen. `after_hand_off`: marked to go back to the topmost band when
//! a hand-off to the browser drops the overlay and what it owns out of it.
use iced::{Task, window};

use super::Behaviours;
use crate::shared::platform::windows::{keep_above, raise, stay_topmost};

/// A new widget window `id`, stacked as `b` asks over `overlay` (Windows: the overlay lives
/// for good; elsewhere there is none and nothing is stacked).
pub fn on_open<T: Send + 'static>(
    b: &Behaviours,
    id: window::Id,
    overlay: Option<window::Id>,
) -> Task<T> {
    let Some(overlay) = overlay else {
        return Task::none();
    };
    let above = match b.over_snip {
        true => keep_above(id, overlay),
        false => Task::none(),
    };
    let hand_off = match b.after_hand_off {
        true => stay_topmost(id),
        false => Task::none(),
    };
    above.chain(hand_off)
}

/// Another overlay window opened: `id` goes above it again (topmost, not activated), if it
/// stays above Snip.
pub fn reraise<T: Send + 'static>(b: &Behaviours, id: window::Id) -> Task<T> {
    match b.over_snip {
        true => raise(id),
        false => Task::none(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::platform::windows::{RAISED, STACKED, STAY_TOP};

    fn with(over_snip: bool, after_hand_off: bool) -> Behaviours {
        Behaviours {
            over_snip,
            after_hand_off,
            ..Behaviours::BASE
        }
    }

    /// K5: `over_snip` stacks over the overlay and re-raises; `after_hand_off` marks it; a
    /// widget with neither is left alone; with no overlay nothing is stacked.
    #[test]
    fn each_value_asks_for_its_own_window_call() {
        let (a, b, c, d) = (
            window::Id::unique(),
            window::Id::unique(),
            window::Id::unique(),
            window::Id::unique(),
        );
        let overlay = window::Id::unique();
        let _ = on_open::<()>(&with(true, true), a, Some(overlay));
        let _ = on_open::<()>(&with(false, true), b, Some(overlay));
        let _ = on_open::<()>(&with(false, false), c, Some(overlay));
        let _ = on_open::<()>(&with(true, true), d, None);
        let stacked = STACKED.with(|s| s.borrow().clone());
        assert!(stacked.contains(&(a, overlay)));
        assert!(!stacked.iter().any(|(w, _)| [b, c, d].contains(w)));
        let top = STAY_TOP.with(|s| s.borrow().clone());
        assert!(top.contains(&a) && top.contains(&b));
        assert!(!top.contains(&c) && !top.contains(&d));
        let _ = reraise::<()>(&with(true, false), a);
        let _ = reraise::<()>(&with(false, true), b);
        let raised = RAISED.with(|s| s.borrow().clone());
        assert!(raised.contains(&a) && !raised.contains(&b));
    }
}
