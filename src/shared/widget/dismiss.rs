//! A widget that goes away by itself: the rule (`Dismiss`) and the count (`Countdown`),
//! stepped by the app's one slow beat (`motion::beats`), never by a sleeping thread per
//! widget. The result widget, the toasts, the Steps strip's Undo and the one-time tips use
//! it. Hover, drag and playing hold the count where the rule says so.
use std::time::{Duration, Instant};

/// Goes away by itself after `after` (a registry value, `Behaviours::dismiss`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dismiss {
    pub after: Duration,
    pub pause_on_hover: bool,
    pub pause_on_drag: bool,
}

/// What the user is doing to the widget right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hold {
    pub hover: bool,
    pub drag: bool,
    /// Playing a recording in it: always holds (no rule needed).
    pub play: bool,
}

/// The recording result widget (saved by hand or not at all): 10 s, held while hovered,
/// dragged or playing.
pub const RESULT: Dismiss = Dismiss {
    after: Duration::from_secs(10),
    pause_on_hover: true,
    pause_on_drag: true,
};

/// The same after an AUTOMATIC save ("Save recordings when they stop"): it stays longer
/// (owner, 2026-12-03; lead default 20 s).
pub const RESULT_SAVED: Dismiss = Dismiss {
    after: Duration::from_secs(20),
    ..RESULT
};

impl Dismiss {
    /// Goes after `ms` whatever the pointer does (a toast, an Undo, a tip).
    pub const fn once(ms: u64) -> Dismiss {
        Dismiss {
            after: Duration::from_millis(ms),
            pause_on_hover: false,
            pause_on_drag: false,
        }
    }

    /// `dt` passed: `shown` grows unless held; `true` once `after` is reached.
    pub fn advance(&self, shown: &mut Duration, dt: Duration, hold: Hold) -> bool {
        let held =
            hold.play || (self.pause_on_hover && hold.hover) || (self.pause_on_drag && hold.drag);
        if !held {
            *shown += dt;
        }
        *shown >= self.after
    }

    /// What is left of `shown`, 1..0 (a timer line).
    pub fn left(&self, shown: Duration) -> f32 {
        (1.0 - shown.as_secs_f32() / self.after.as_secs_f32()).clamp(0.0, 1.0)
    }
}

/// One running count, stepped with the beat's instants.
#[derive(Debug, Clone, Copy)]
pub struct Countdown {
    rule: Dismiss,
    shown: Duration,
    last: Instant,
}

impl Countdown {
    pub fn new(rule: Dismiss, now: Instant) -> Countdown {
        Countdown {
            rule,
            shown: Duration::ZERO,
            last: now,
        }
    }

    /// When it began (tests).
    #[cfg(test)]
    pub fn started(&self) -> Instant {
        self.last - self.shown
    }

    /// The beat came at `now`: `true` once the time is up.
    pub fn tick(&mut self, now: Instant, hold: Hold) -> bool {
        let dt = now.saturating_duration_since(self.last);
        self.last = now;
        self.rule.advance(&mut self.shown, dt, hold)
    }

    /// The same in milliseconds.
    pub fn ms_left(&self, now: Instant) -> u64 {
        (self.left_at(now) * self.rule.after.as_millis() as f32).round() as u64
    }

    /// What is left at `now`, for a smooth timer line between beats (never held).
    pub fn left_at(&self, now: Instant) -> f32 {
        self.rule
            .left(self.shown + now.saturating_duration_since(self.last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEC: Duration = Duration::from_secs(1);

    fn holds() -> [(&'static str, Hold); 3] {
        let none = Hold::default();
        [
            (
                "hover",
                Hold {
                    hover: true,
                    ..none
                },
            ),
            ("drag", Hold { drag: true, ..none }),
            ("play", Hold { play: true, ..none }),
        ]
    }

    /// K6-1: hover, drag and play each hold the count of every rule that asks for them
    /// (play holds every rule); a free hand does not.
    #[test]
    fn k6_1_hover_drag_and_play_hold_the_count() {
        let rule = Dismiss::once(2000);
        let asks = Dismiss {
            pause_on_hover: true,
            pause_on_drag: true,
            ..rule
        };
        for (what, hold) in holds() {
            let mut shown = Duration::ZERO;
            assert!(!asks.advance(&mut shown, SEC * 60, hold), "{what}");
            assert_eq!(shown, Duration::ZERO, "{what} holds");
        }
        let mut shown = Duration::ZERO;
        assert!(!rule.advance(
            &mut shown,
            SEC * 60,
            Hold {
                play: true,
                ..Hold::default()
            }
        ));
        // a rule that does not ask to wait for the pointer does not
        assert!(rule.advance(
            &mut shown,
            SEC * 3,
            Hold {
                hover: true,
                drag: true,
                play: false
            }
        ));
        let mut shown = Duration::ZERO;
        assert!(!asks.advance(&mut shown, SEC, Hold::default()));
        assert!(
            asks.advance(&mut shown, SEC, Hold::default()),
            "then it goes"
        );
    }

    /// K6-2: the count follows the beat's instants (a fake clock: no sleeping).
    #[test]
    fn k6_2_the_countdown_follows_the_clock_it_is_given() {
        let t0 = Instant::now();
        let mut c = Countdown::new(RESULT, t0);
        assert!(!c.tick(t0 + SEC * 9, Hold::default()), "still there at 9 s");
        assert!(c.tick(t0 + SEC * 10, Hold::default()), "gone at 10 s");
        let mut c = Countdown::new(RESULT, t0);
        let hover = Hold {
            hover: true,
            ..Hold::default()
        };
        assert!(!c.tick(t0 + SEC * 30, hover), "hovered: stays");
        assert!(!c.tick(t0 + SEC * 39, Hold::default()));
        assert!(c.tick(t0 + SEC * 40, Hold::default()));
        assert!((Countdown::new(RESULT, t0).left_at(t0 + SEC * 5) - 0.5).abs() < 1e-3);
    }
}
