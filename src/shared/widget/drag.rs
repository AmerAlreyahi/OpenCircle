//! Dragging a floating widget: ONE drag start, ONE settle. The OS moves the window and reports
//! no release, so a drag has ended once the window has not moved for `SETTLE` (the timer is
//! `app::background::settle`); its scale then says which screen it is on (a mixed-DPI desktop
//! changes it as the window crosses over). A drag never pulls the widget back to the screen it
//! started on: it only has to stay on SOME screen (`spot::inside`).
use std::time::Duration;

use iced::{Point, Task, window};

/// A drag has stopped once the window has not moved for this long.
pub const SETTLE: Duration = Duration::from_millis(250);

/// The OS moves window `id` until the button is let go.
pub fn start<T>(id: window::Id) -> Task<T> {
    window::drag(id)
}

/// Where a drag ended: the window, its top-left in physical px and the scale of the screen it
/// is on (asked after it stopped).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settled {
    pub id: window::Id,
    pub at_physical: (i32, i32),
    pub scale: f32,
}

impl Settled {
    /// `at` (logical px, as the window reported it) read at `scale`.
    pub fn new(id: window::Id, at: Point, scale: f32) -> Self {
        Settled {
            id,
            at_physical: physical(at, scale),
            scale,
        }
    }
}

/// `at` (logical px) at `scale`, in physical px.
pub fn physical(at: Point, scale: f32) -> (i32, i32) {
    ((at.x * scale).round() as i32, (at.y * scale).round() as i32)
}

/// The moves of one widget's window since it was grabbed.
#[derive(Debug, Clone, Copy, Default)]
pub struct Drag {
    grabbed: bool,
    moves: u32,
    settled: u32,
    /// Where it last was (logical px, the window's own scale).
    pub at: Point,
}

impl Drag {
    /// The press: from now on its moves are the user's.
    pub fn grab(&mut self) {
        self.grabbed = true;
    }

    /// Back to nothing grabbed (the widget closed).
    pub fn release(&mut self) {
        // (the count goes on: a timer of the last bar must not settle the next one)
        let moves = self.moves;
        *self = Drag {
            moves,
            settled: moves,
            ..Drag::default()
        };
    }

    /// The window moved to `at`: `Some(n)` when it is the user's move (settle `n` after
    /// `SETTLE`: only the last one counts); `None` for the moves of opening and resizing.
    pub fn moved(&mut self, at: Point) -> Option<u32> {
        if !self.grabbed {
            return None;
        }
        self.at = at;
        self.moves = self.moves.wrapping_add(1);
        Some(self.moves)
    }

    /// `n` is the last move: the drag has stopped.
    pub fn settle(&mut self, n: u32) -> bool {
        let last = self.grabbed && n == self.moves;
        if last {
            self.settled = n;
        }
        last
    }

    /// Moving now: its window is the user's, not ours to put back.
    pub fn moving(&self) -> bool {
        self.grabbed && self.settled != self.moves
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// K3-7: only a grabbed window's moves are a drag; only the last move settles.
    #[test]
    fn k3_7_a_drag_settles_once_after_its_last_move() {
        let mut d = Drag::default();
        assert_eq!(d.moved(Point::new(1.0, 1.0)), None, "the OS's own move");
        d.grab();
        let first = d.moved(Point::new(5.0, 5.0)).unwrap();
        let last = d.moved(Point::new(9.0, 9.0)).unwrap();
        assert!(d.moving());
        assert!(!d.settle(first), "an earlier move's timer is stale");
        assert!(d.settle(last));
        assert!(!d.moving());
        assert_eq!(d.at, Point::new(9.0, 9.0));
    }

    /// K3-8: physical px are the logical ones at the window's scale.
    #[test]
    fn k3_8_the_settled_spot_is_physical() {
        assert_eq!(physical(Point::new(1400.0, 300.0), 1.5), (2100, 450));
    }
}
