//! Our short messages are never in a picture. Where the system keeps a window out of
//! captures (Windows) they stay; where it can't (Linux, or Windows refusing) they leave
//! the screen while a picture is taken and come back after.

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
    /// When it goes (it was on screen); `None`: never shown, its whole `ms` to come.
    until: Option<Instant>,
    ms: u64,
}

/// One waits of each: a plain message, one with an action word, the card.
fn slot(said: &Said) -> u8 {
    match said {
        Said::Pill { action: None, .. } => 0,
        Said::Pill { .. } => 1,
        Said::Card(_) => 2,
    }
}

impl Windows {
    /// Called after every message with whether a picture of the screen is being taken.
    pub fn hush(&mut self, picture: bool) -> Task<super::Msg> {
        self.hush_as(picture && !platform::windows::keeps_out())
    }

    pub(super) fn hush_as(&mut self, on: bool) -> Task<super::Msg> {
        if std::mem::replace(&mut self.quiet, on) == on {
            return Task::none();
        }
        if on {
            return Task::batch(self.take_toasts().into_iter().map(super::gone_now));
        }
        let now = Instant::now();
        // the card first: a card replaces the plain message, never the other way
        let mut held = std::mem::take(&mut self.held);
        held.sort_by_key(|h| slot(&h.said) != 2);
        let back: Vec<_> = (held.into_iter())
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

    /// Takes every message off the screen (the caller closes the windows). One with an
    /// action word and the "Exported" card come back; a plain one on screen was read.
    pub(super) fn take_toasts(&mut self) -> Vec<window::Id> {
        let now = Instant::now();
        let places = std::mem::take(&mut self.toast_at);
        let clock = std::mem::take(&mut self.toast_clock);
        let card = self.exported.take();
        (std::mem::take(&mut self.toasts).into_iter())
            .map(|(id, text, tone, action)| {
                let back = action.is_some() || card.as_ref().is_some_and(|(c, _)| *c == id);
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
                    self.keep(said, Some(now + Duration::from_millis(ms)), ms);
                }
                id
            })
            .collect()
    }

    fn keep(&mut self, said: Said, until: Option<Instant>, ms: u64) {
        self.held.retain(|h| slot(&h.said) != slot(&said));
        self.held.push(Held { said, until, ms });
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
        self.keep(said, None, ms);
    }

    pub(super) fn hold_card(&mut self, path: std::path::PathBuf, ms: u64) {
        self.keep(Said::Card(path), None, ms);
    }

    /// A waiting message with an action word goes (`close_action_toasts`).
    pub(super) fn drop_held_actions(&mut self) {
        self.held.retain(|h| slot(&h.said) != 1);
    }
}
