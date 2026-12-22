//! Our short messages are never in a picture. Where the system keeps a window out of
//! captures (Windows) they stay; where it can't (Linux, or Windows refusing) they leave
//! the screen while a picture is taken and come back after. One of each waits: a plain
//! message (dropped once it is old news), one with an action word (its time runs from when
//! it was said), an error (never lost: only a newer error takes its place) and the
//! "Exported" card.

use std::time::{Duration, Instant};

use iced::Task;
use iced::window;

use super::Windows;
use crate::app::screens::toast::Tone;
use crate::shared::platform::{self, monitor::Place};

enum Said {
    Pill {
        text: String,
        tone: Tone,
        at: Option<Place>,
        action: Option<&'static str>,
    },
    /// The "Exported" card's file.
    Card(std::path::PathBuf),
}

/// A message waiting until the picture is taken.
pub(super) struct Held {
    said: Said,
    /// An action word's deadline; the others' time stands still while they wait.
    until: Option<Instant>,
    ms: u64,
    since: Instant,
}

/// A plain message older than this is not shown any more (an error always is).
const PLAIN_WAIT: Duration = Duration::from_secs(10);

const PLAIN: u8 = 0;
const ACTION: u8 = 1;
const ERROR: u8 = 2;
const CARD: u8 = 3;

/// One waits of each.
fn slot(said: &Said) -> u8 {
    match said {
        Said::Card(_) => CARD,
        Said::Pill {
            tone: Tone::Error, ..
        } => ERROR,
        Said::Pill { action: None, .. } => PLAIN,
        Said::Pill { .. } => ACTION,
    }
}

impl Windows {
    /// Called after every message with whether a picture of the screen is being taken,
    /// and whether the overlay is open: once hushed, nothing opens over it.
    pub fn hush(&mut self, picture: bool, overlay: bool) -> Task<super::Msg> {
        let on = picture || (self.quiet && overlay);
        self.hush_as(on && !platform::windows::keeps_out())
    }

    pub(super) fn hush_as(&mut self, on: bool) -> Task<super::Msg> {
        if std::mem::replace(&mut self.quiet, on) == on {
            return Task::none();
        }
        if on {
            return Task::batch(self.take_toasts().into_iter().map(super::gone_now));
        }
        let now = Instant::now();
        // the card first (it replaces a plain message), then an error, the rest off them
        let mut held = std::mem::take(&mut self.held);
        held.sort_by_key(|h| std::cmp::Reverse(slot(&h.said)));
        let back: Vec<_> = (held.into_iter())
            .filter(|h| slot(&h.said) != PLAIN || h.since.elapsed() <= PLAIN_WAIT)
            .filter_map(|h| {
                let left = |t: Instant| t.saturating_duration_since(now).as_millis() as u64;
                let ms = h.until.map_or(h.ms, left);
                (ms > 0).then_some((h.said, ms))
            })
            .map(|(said, ms)| match said {
                Said::Pill {
                    text,
                    tone,
                    at,
                    action,
                } => self.toast_with(&text, tone, at, ms, action),
                Said::Card(path) => self.exported_for(path, ms),
            })
            .collect();
        Task::batch(back)
    }

    /// Takes our messages, the touch button and its slices off the screen before a grab
    /// that our windows would be in (`None`: none was up, or the system keeps them out:
    /// nothing to wait for).
    pub fn clear_for_picture(&mut self) -> Option<Task<super::Msg>> {
        if platform::windows::keeps_out() {
            return None;
        }
        let mut ids = self.take_toasts();
        ids.extend(self.take_touch());
        (!ids.is_empty()).then(|| Task::batch(ids.into_iter().map(super::gone_now)))
    }

    /// Takes every message off the screen (the caller closes the windows). An error, one
    /// with an action word and the "Exported" card come back; a plain one was read.
    pub(super) fn take_toasts(&mut self) -> Vec<window::Id> {
        let now = Instant::now();
        let places = std::mem::take(&mut self.toast_at);
        let clock = std::mem::take(&mut self.toast_clock);
        let card = self.exported.take();
        (std::mem::take(&mut self.toasts).into_iter())
            .map(|(id, text, tone, action)| {
                let back = action.is_some()
                    || tone == Tone::Error
                    || card.as_ref().is_some_and(|(c, _)| *c == id);
                if let Some((_, count)) = clock.iter().find(|(t, _)| *t == id)
                    && back
                {
                    let ms = count.ms_left(now);
                    let said = match &card {
                        Some((c, path)) if *c == id => Said::Card(path.clone()),
                        _ => Said::Pill {
                            text,
                            tone,
                            at: places.iter().find(|(t, _)| *t == id).map(|p| p.1),
                            action,
                        },
                    };
                    self.keep(said, ms);
                }
                id
            })
            .collect()
    }

    fn keep(&mut self, said: Said, ms: u64) {
        let slot_of = slot(&said);
        let until = (slot_of == ACTION).then(|| Instant::now() + Duration::from_millis(ms));
        self.held.retain(|h| slot(&h.said) != slot_of);
        let since = Instant::now();
        self.held.push(Held {
            said,
            until,
            ms,
            since,
        });
    }

    /// What waits, as if it had waited `by` longer.
    #[cfg(test)]
    pub(super) fn age_held(&mut self, by: Duration) {
        for h in &mut self.held {
            h.since -= by;
        }
    }

    /// While hushed: a new message waits, unseen.
    pub(super) fn hold_toast(
        &mut self,
        text: &str,
        tone: Tone,
        at: Option<Place>,
        ms: u64,
        action: Option<&'static str>,
    ) {
        let text = text.to_string();
        let said = Said::Pill {
            text,
            tone,
            at,
            action,
        };
        self.keep(said, ms);
    }

    pub(super) fn hold_card(&mut self, path: std::path::PathBuf, ms: u64) {
        self.keep(Said::Card(path), ms);
    }

    /// A waiting message with an action word goes (`close_action_toasts`).
    pub(super) fn drop_held_actions(&mut self) {
        self.held.retain(|h| {
            !matches!(
                h.said,
                Said::Pill {
                    action: Some(_),
                    ..
                }
            )
        });
    }
}
