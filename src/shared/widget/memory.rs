//! Where a widget was left, per screen. `Remember` (a widget's line in `WIDGETS`) says how
//! long: `No`, `Session` (till the app quits) or `Saved(key)` (also in the next run). A spot
//! is kept under the origin of the screen it was left on, so a spot on screen 2 is never used
//! on screen 1. Units are the widget's own: the recording bar and the result widget keep
//! physical desktop px, the Steps strip its offset from the screen's corner (logical px).
use std::collections::HashMap;

use super::Remember;

type Px = (i32, i32);
use crate::shared::config;

/// The spots left in this run, by widget key and screen origin.
#[derive(Debug, Default, Clone)]
pub struct Memory {
    spots: HashMap<(&'static str, Px), Px>,
}

impl Memory {
    /// Where `key` was left on the screen at `origin`: this run's, else (`Saved`) the last run's.
    pub fn get(&self, key: &'static str, how: Remember, origin: (i32, i32)) -> Option<(i32, i32)> {
        let here = self.spots.get(&(key, origin)).copied();
        here.or_else(|| match how {
            Remember::Saved(saved) => saved_spot(saved, origin),
            _ => None,
        })
    }

    /// `key` was left at `at` on the screen at `origin`; `No` forgets at once.
    pub fn set(&mut self, key: &'static str, how: Remember, origin: (i32, i32), at: (i32, i32)) {
        if how == Remember::No {
            return;
        }
        // (the touch button keeps only its last screen: saved even where it has not moved)
        if (self.spots.insert((key, origin), at) != Some(at) || key == TOUCH)
            && let Remember::Saved(saved) = how
        {
            save(saved, origin, at);
        }
    }
}

/// What a `Saved` key reads from the config (`snip.steps_spot` is the strip's, as before).
fn saved_spot(key: &str, origin: (i32, i32)) -> Option<(i32, i32)> {
    match key {
        STEPS => {
            let [sx, sy, x, y] = config::current().snip.steps_spot?;
            ((sx, sy) == origin).then_some((x, y))
        }
        TOUCH => {
            let [sx, sy, side, share] = config::current().general.touch_button_spot?;
            ((sx, sy) == origin).then_some((side, share))
        }
        _ => None,
    }
}

/// ... and writes there.
// ponytail: two Saved widgets, each in its own old key; an additive `[widgets.spots]`
// (key -> [sx, sy, x, y], default empty) if a third is saved.
fn save(key: &str, origin: (i32, i32), at: (i32, i32)) {
    let spot = [origin.0, origin.1, at.0, at.1];
    match key {
        STEPS => config::update_in_background(move |c| c.snip.steps_spot = Some(spot)),
        TOUCH => config::update_in_background(move |c| c.general.touch_button_spot = Some(spot)),
        _ => {}
    }
}

/// The Steps strip's key.
pub const STEPS: &str = "steps";
pub const RECORD_BAR: &str = "record_bar";
pub const RESULT: &str = "result";
/// The touch button's: its units are (side, share of the height), not pixels.
pub const TOUCH: &str = "touch";

#[cfg(test)]
mod tests {
    use super::*;

    /// K3-5: per screen; `No` forgets; `Session` keeps.
    #[test]
    fn k3_5_a_spot_is_kept_per_screen_and_only_when_asked() {
        let mut m = Memory::default();
        m.set(RESULT, Remember::Session, (1920, 0), (2100, 450));
        assert_eq!(
            m.get(RESULT, Remember::Session, (1920, 0)),
            Some((2100, 450))
        );
        assert_eq!(m.get(RESULT, Remember::Session, (0, 0)), None);
        m.set(RESULT, Remember::No, (0, 0), (5, 5));
        assert_eq!(m.get(RESULT, Remember::No, (0, 0)), None);
    }

    /// K3-6: the strip's old `snip.steps_spot` is still read, on its screen only.
    #[test]
    fn k3_6_the_strips_old_config_spot_is_still_read() {
        let mut c = config::Config::default();
        c.snip.steps_spot = Some([1920, 0, 100, 200]);
        config::with_test_config(c, || {
            let how = Remember::Saved(STEPS);
            let m = Memory::default();
            assert_eq!(m.get(STEPS, how, (1920, 0)), Some((100, 200)));
            assert_eq!(m.get(STEPS, how, (0, 0)), None);
            // a spot left in this run wins, and is saved for the next
            let mut m = m;
            m.set(STEPS, how, (1920, 0), (7, 8));
            assert_eq!(m.get(STEPS, how, (1920, 0)), Some((7, 8)));
            assert_eq!(config::current().snip.steps_spot, Some([1920, 0, 7, 8]));
        });
    }
}
