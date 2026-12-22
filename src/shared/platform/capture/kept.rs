//! A screen-frame source that is made again when it is lost (H-01): a UAC prompt, the lock
//! screen, a mode change or a full-screen app ends a duplication. Before, every frame after
//! that was an ordinary grab, washed out on an HDR screen; now it is opened again about once
//! a second, and the screen is looked at again, so HDR switched on or off is followed. The
//! OS calls are the caller's (`frames.rs`), so this runs in the tests anywhere.
#![cfg_attr(not(windows), allow(dead_code))]
use std::time::{Duration, Instant};

use super::hdr::Screen;

/// How often the screen is looked at, and a source that would not open is tried again.
const RETRY: Duration = Duration::from_secs(1);
/// On an HDR screen a lost source is tried again this often at first...
const QUICK: Duration = Duration::from_millis(100);
/// ...for this long, the last frame standing: an ordinary grab would jump to washed-out colours.
const HOLD: Duration = Duration::from_secs(2);

pub struct Kept<S> {
    source: Option<S>,
    screen: Screen,
    look_at: Instant,
    try_at: Instant,
    lost: Option<Instant>,
}

impl<S> Kept<S> {
    pub fn new(now: Instant, screen: Screen, source: Option<S>) -> Kept<S> {
        Kept {
            source,
            screen,
            look_at: now + RETRY,
            try_at: now + RETRY,
            lost: None,
        }
    }

    pub fn get(&self) -> Option<&S> {
        self.source.as_ref()
    }

    /// The screen as last looked at is not in HDR.
    pub fn sdr(&self) -> bool {
        self.screen == Screen::Sdr
    }

    /// The source to read now: the screen is looked at (`look`) at most every `RETRY`, and
    /// a source made for what it was is replaced; a missing one is opened when it is due.
    pub fn source(
        &mut self,
        now: Instant,
        look: impl FnOnce() -> Screen,
        open: impl FnOnce(Screen) -> Option<S>,
    ) -> Option<&mut S> {
        if now >= self.look_at {
            self.look_at = now + RETRY;
            let screen = look();
            if screen != self.screen {
                self.lost(now);
                (self.screen, self.look_at) = (screen, now + RETRY);
            }
        }
        if self.source.is_none() && now >= self.try_at {
            self.source = open(self.screen);
            match self.source {
                Some(_) => self.lost = None,
                None => self.try_at = now + if self.hold(now) { QUICK } else { RETRY },
            }
        }
        self.source.as_mut()
    }

    /// The source failed: it is dropped now, opened again (and the screen looked at) at the
    /// next call.
    pub fn lost(&mut self, now: Instant) {
        if self.source.take().is_some() {
            self.lost = Some(now);
        }
        (self.try_at, self.look_at) = (now, now);
    }

    /// Lost just now on an HDR screen: rather no new frame than a washed-out one.
    pub fn hold(&self, now: Instant) -> bool {
        !self.sdr()
            && self.source.is_none()
            && self
                .lost
                .is_some_and(|at| now.saturating_duration_since(at) < HOLD)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HDR: Screen = Screen::Hdr(200.0);

    /// One call: what the screen is now, whether opening works; returns the source and what
    /// it was opened for.
    fn call(
        k: &mut Kept<(u32, Screen)>,
        at: Instant,
        screen: Screen,
        works: bool,
        opens: &mut u32,
    ) -> Option<(u32, Screen)> {
        k.source(
            at,
            || screen,
            |s| {
                *opens += 1;
                works.then_some((*opens, s))
            },
        )
        .copied()
    }

    /// H-01-AC7: a lost source is made again at once, then about once a second while it
    /// won't open; on an HDR screen the last frame stands meanwhile.
    #[test]
    fn h_01_ac7_a_lost_source_is_made_again() {
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        let mut opens = 0;
        let mut k = Kept::new(t, HDR, Some((0, HDR)));
        assert_eq!(call(&mut k, ms(10), HDR, true, &mut opens), Some((0, HDR)));
        k.lost(ms(20));
        assert!(k.hold(ms(20)));
        assert_eq!(call(&mut k, ms(20), HDR, false, &mut opens), None);
        assert_eq!(call(&mut k, ms(50), HDR, true, &mut opens), None, "not yet");
        assert_eq!(call(&mut k, ms(130), HDR, true, &mut opens), Some((2, HDR)));
        assert!(!k.hold(ms(130)));
        // a long interruption (a UAC prompt): after HOLD, once a second
        k.lost(ms(200));
        for n in (200..10_200).step_by(16) {
            assert_eq!(call(&mut k, ms(n), HDR, false, &mut opens), None);
        }
        assert!((27..=31).contains(&opens), "{opens}");
        assert!(!k.hold(ms(2300)), "then the ordinary grab");
        assert!(call(&mut k, ms(11_300), HDR, true, &mut opens).is_some());
    }

    /// H-01-AC7: HDR switched on or off, or a new white level, replaces the source.
    #[test]
    fn h_01_ac7_the_screen_is_followed() {
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        let mut opens = 0;
        let mut k = Kept::new(t, Screen::Sdr, Some((0, Screen::Sdr)));
        // looked at once a second, not at every frame
        assert_eq!(
            call(&mut k, ms(500), HDR, true, &mut opens),
            Some((0, Screen::Sdr))
        );
        assert_eq!(
            call(&mut k, ms(1000), HDR, true, &mut opens),
            Some((1, HDR))
        );
        let low = Screen::Hdr(80.0);
        assert_eq!(
            call(&mut k, ms(2000), low, true, &mut opens),
            Some((2, low))
        );
        assert_eq!(
            call(&mut k, ms(3000), Screen::Sdr, true, &mut opens),
            Some((3, Screen::Sdr))
        );
        assert!(!k.hold(ms(3000)));
        // lost on an SDR screen: the ordinary grab's colours are right, nothing is held
        k.lost(ms(3100));
        assert!(!k.hold(ms(3100)));
    }
}
