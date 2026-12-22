//! A screen-frame source that is made again when it is lost (H-01): a UAC prompt, the lock
//! screen, a mode change or a full-screen app ends a duplication. Before, every frame after
//! that was an ordinary grab, washed out on an HDR screen; now one that had worked is opened
//! again at once, then about once a second, and the screen is looked at again, so HDR
//! switched on or off is followed. One that never worked backs off (each try makes a graphics
//! device on the frame thread). The OS calls are the caller's (`frames.rs`), so this runs in
//! the tests anywhere.
#![cfg_attr(not(windows), allow(dead_code))]
use std::time::{Duration, Instant};

use super::hdr::Screen;

/// How often the screen is looked at, and a lost source is tried again.
const RETRY: Duration = Duration::from_secs(1);
/// On an HDR screen a lost source is tried again this often at first...
const QUICK: Duration = Duration::from_millis(100);
/// ...for this long, the last frame standing: an ordinary grab would jump to washed-out colours.
const HOLD: Duration = Duration::from_secs(2);
/// The longest wait between tries of a source that never worked.
const SLOW: Duration = Duration::from_secs(30);

/// Whether a source that would not open is worth another try.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Again {
    Later,
    /// Not before the screen list changes (a turned screen, an area across two).
    NewScreens,
}

pub struct Kept<S> {
    source: Option<S>,
    screen: Screen,
    /// Which screen list was last seen.
    screens: u64,
    look_at: Instant,
    /// The next try to open; none until the screen list changes.
    try_at: Option<Instant>,
    /// Since when a source that had worked is gone.
    lost: Option<Instant>,
    /// Times this source was handed out: the second says it worked.
    reads: u32,
    /// The pause after the next failed try of a source that never worked.
    pause: Duration,
}

impl<S> Kept<S> {
    pub fn new(now: Instant, screen: Screen, screens: u64, first: Result<S, Again>) -> Kept<S> {
        let mut kept = Kept {
            source: None,
            screen,
            screens,
            look_at: now + RETRY,
            try_at: Some(now),
            lost: None,
            reads: 0,
            pause: RETRY,
        };
        kept.opened(now, first);
        kept
    }

    pub fn get(&self) -> Option<&S> {
        self.source.as_ref()
    }

    /// The source to read now: the screen is looked at (`look`: what it is, and which screen
    /// list) at most every `RETRY`, and a source made for what it was is replaced; a missing
    /// one is opened when it is due.
    pub fn source(
        &mut self,
        now: Instant,
        look: impl FnOnce() -> (Screen, u64),
        open: impl FnOnce(Screen) -> Result<S, Again>,
    ) -> Option<&mut S> {
        if now >= self.look_at {
            self.look_at = now + RETRY;
            let (screen, screens) = look();
            if screen != self.screen {
                // (replaced, not broken: the new one is opened at once)
                if self.source.take().is_some() && self.reads > 1 {
                    self.lost = Some(now);
                }
            }
            if screen != self.screen || screens != self.screens {
                (self.screen, self.screens) = (screen, screens);
                self.pause = RETRY;
                self.try_at = Some(now);
            }
        }
        if self.source.is_none() && self.try_at.is_some_and(|at| now >= at) {
            let opened = open(self.screen);
            self.opened(now, opened);
        }
        if self.source.is_some() {
            self.reads = self.reads.saturating_add(1);
            if self.reads > 1 {
                (self.lost, self.pause) = (None, RETRY);
            }
        }
        self.source.as_mut()
    }

    fn opened(&mut self, now: Instant, opened: Result<S, Again>) {
        self.reads = 0;
        match opened {
            Ok(source) => self.source = Some(source),
            Err(Again::NewScreens) => self.try_at = None,
            Err(Again::Later) => self.pace(now),
        }
    }

    /// When to try next after a failure.
    fn pace(&mut self, now: Instant) {
        let pause = match self.lost {
            Some(_) if self.hold(now) => QUICK,
            Some(_) => RETRY,
            None => {
                let pause = self.pause;
                self.pause = (pause * 2).min(SLOW);
                pause
            }
        };
        self.try_at = Some(now + pause);
    }

    /// The source failed: it is dropped; one that had worked is opened again (and the screen
    /// looked at) at the next call.
    pub fn lost(&mut self, now: Instant) {
        if self.source.take().is_none() {
            return;
        }
        self.look_at = now;
        if self.reads > 1 {
            (self.lost, self.try_at) = (Some(now), Some(now));
        } else {
            self.pace(now);
        }
        self.reads = 0;
    }

    /// Lost just now on an HDR screen: rather no new frame than a washed-out one.
    pub fn hold(&self, now: Instant) -> bool {
        self.screen != Screen::Sdr
            && self.source.is_none()
            && self
                .lost
                .is_some_and(|at| now.saturating_duration_since(at) < HOLD)
    }
}

/// The ordinary grab of a stream: after the first frame a failed one (a UAC prompt, the
/// lock screen) is "nothing new", after a short `wait`, so the last frame stands and a
/// recording goes on.
pub fn or_hold<T, E>(grabbed: Result<T, E>, first: bool, wait: Duration) -> Result<Option<T>, E> {
    match grabbed {
        Err(_) if !first => {
            std::thread::sleep(wait.min(Duration::from_millis(50)));
            Ok(None)
        }
        grabbed => grabbed.map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HDR: Screen = Screen::Hdr(200.0);

    /// A screen and what opening its source does.
    struct Fake {
        t: Instant,
        screen: Screen,
        screens: u64,
        fails: Option<Again>,
        opens: u32,
    }

    type Source = (u32, Screen);

    impl Fake {
        fn new(screen: Screen) -> Fake {
            Fake {
                t: Instant::now(),
                screen,
                screens: 1,
                fails: None,
                opens: 0,
            }
        }

        fn ms(&self, n: u64) -> Instant {
            self.t + Duration::from_millis(n)
        }

        /// A stream whose source opened at the start and has been read twice.
        fn working(&self) -> Kept<Source> {
            let mut k = Kept::new(self.t, self.screen, self.screens, Ok((0, self.screen)));
            for n in [1, 2] {
                k.source(self.ms(n), || unreachable!(), |_| unreachable!());
            }
            k
        }

        fn call(&mut self, k: &mut Kept<Source>, n: u64) -> Option<Source> {
            let (t, screen, screens) = (self.ms(n), self.screen, self.screens);
            let (opens, fails) = (&mut self.opens, self.fails);
            k.source(
                t,
                || (screen, screens),
                |s| {
                    *opens += 1;
                    fails.map_or(Ok((*opens, s)), Err)
                },
            )
            .copied()
        }

        /// Tries made by frames every 16 ms from `from` to `to` (ms).
        fn tries(&mut self, k: &mut Kept<Source>, from: u64, to: u64) -> u32 {
            let before = self.opens;
            for n in (from..to).step_by(16) {
                self.call(k, n);
            }
            self.opens - before
        }
    }

    /// H-01-AC7: a lost source that had worked is made again at once, then about once a
    /// second while it won't open; on an HDR screen the last frame stands meanwhile.
    #[test]
    fn h_01_ac7_a_lost_source_is_made_again() {
        let mut f = Fake::new(HDR);
        let mut k = f.working();
        k.lost(f.ms(20));
        assert!(k.hold(f.ms(20)));
        f.fails = Some(Again::Later);
        assert_eq!(f.call(&mut k, 20), None);
        assert_eq!(f.opens, 1, "at once");
        f.fails = None;
        assert_eq!(f.call(&mut k, 50), None, "not yet");
        assert_eq!(f.call(&mut k, 130), Some((2, HDR)));
        assert!(!k.hold(f.ms(130)));
        // a long interruption (a UAC prompt): after HOLD, once a second
        f.call(&mut k, 140);
        k.lost(f.ms(200));
        f.fails = Some(Again::Later);
        let tries = f.tries(&mut k, 200, 10_200);
        assert!((25..=31).contains(&tries), "{tries}");
        assert!(!k.hold(f.ms(2300)), "then the ordinary grab");
        f.fails = None;
        assert!(f.call(&mut k, 11_300).is_some());
    }

    /// H-01-AC7: a source that never worked backs off to 30 s, on every kind of screen, and
    /// one that can't work on these screens is left alone until they change.
    #[test]
    fn h_01_ac7_a_source_that_never_worked_backs_off() {
        for screen in [Screen::Sdr, HDR, Screen::Unknown] {
            let mut f = Fake::new(screen);
            f.fails = Some(Again::Later);
            let mut k = Kept::new(f.t, screen, 1, Err(Again::Later));
            // after 1, 3, 7, 15 and 31 s, then every 30
            assert_eq!(f.tries(&mut k, 0, 60_000), 5, "{screen:?}");
            assert_eq!(f.tries(&mut k, 60_000, 660_000), 20, "{screen:?}");
            assert!(!k.hold(f.ms(660_000)));

            let mut f = Fake::new(screen);
            f.fails = Some(Again::NewScreens);
            let mut k = Kept::new(f.t, screen, 1, Err(Again::NewScreens));
            assert_eq!(f.tries(&mut k, 0, 600_000), 0, "{screen:?}");
            f.screens = 2;
            assert_eq!(f.tries(&mut k, 600_000, 700_000), 1, "{screen:?}");

            // one that opens and fails at its first frame, every time
            let mut f = Fake::new(screen);
            let mut k = Kept::new(f.t, screen, 1, Ok((0, screen)));
            for n in (0..60_000).step_by(16) {
                if f.call(&mut k, n).is_some() {
                    k.lost(f.ms(n));
                }
            }
            assert!(f.opens <= 6, "{screen:?}: {}", f.opens);
        }
    }

    /// H-01-AC7: HDR switched on or off, or a new white level, replaces the source.
    #[test]
    fn h_01_ac7_the_screen_is_followed() {
        let mut f = Fake::new(Screen::Sdr);
        let mut k = f.working();
        // looked at once a second, not at every frame
        f.screen = HDR;
        assert_eq!(f.call(&mut k, 500), Some((0, Screen::Sdr)));
        assert_eq!(f.call(&mut k, 1000), Some((1, HDR)));
        f.screen = Screen::Hdr(80.0);
        assert_eq!(f.call(&mut k, 2000), Some((2, f.screen)));
        f.screen = Screen::Sdr;
        assert_eq!(f.call(&mut k, 3000), Some((3, Screen::Sdr)));
        assert!(!k.hold(f.ms(3000)));
        // lost on an SDR screen: the ordinary grab's colours are right, nothing is held
        f.call(&mut k, 3010);
        k.lost(f.ms(3100));
        assert!(!k.hold(f.ms(3100)));
    }

    /// H-01-AC7: a grab that fails after the first frame (UAC, Win+L, any screen) holds the
    /// last one.
    #[test]
    fn h_01_ac7_a_failed_grab_holds_the_last_frame() {
        let ms = Duration::from_millis(1);
        assert_eq!(or_hold(Ok::<_, ()>(1), false, ms), Ok(Some(1)));
        assert_eq!(or_hold(Err::<u8, _>(()), false, ms), Ok(None));
        assert_eq!(or_hold(Err::<u8, _>(()), true, ms), Err(()));
    }
}
