//! The recording state machine (R-01 section 5), pure: no capture, no clock, no
//! window. The App feeds it `Event`s and does what the returned `Effect`s say.
//!
//! ```text
//! Idle --StartVideo--> Picking --Picked--> (Asking) --Allowed--> Countdown(3..1) --> Recording
//! Idle --StartAudio--> Recording(audio)
//! Idle --StartAudioCounted--> AudioCountdown(n..1) --> Recording(audio)   (the capture widget)
//! Recording <--Pause / Resume--> Paused
//! Recording|Paused --Stop / the start key--> Stopping --Flushed--> Result --Dismissed--> Idle
//! Recording|Paused --Discard (bin)--> Idle
//! any --Fault--> Error (disk low / stream ended: Stopping, what we have is kept)
//! ```
//! Esc does nothing while recording or paused (owner, 2026-11-28). Choices the design is
//! silent on: a start event during the countdown is ignored (it must not start a second
//! recording; the App turns the same record key into `Skip`); a second Stop while `Stopping`
//! is ignored.

/// Where a recording is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    /// Video: the user picks an area, a window or a screen.
    Picking,
    /// Wayland: the desktop's own permission dialog is up.
    Asking,
    /// 3, 2, 1 before the first frame.
    Countdown(u8),
    /// 3, 2, 1 before an audio recording (the capture widget's Audio).
    AudioCountdown(u8),
    Recording {
        audio_only: bool,
    },
    Paused {
        audio_only: bool,
    },
    /// Flushing the file ("Saving").
    Stopping {
        audio_only: bool,
    },
    /// The corner thumbnail (S2) is up.
    Result {
        audio_only: bool,
    },
    Error(Fault),
}

/// What went wrong (the one error card says it plainly).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The microphone is gone or was refused (recording goes on without it when
    /// the user chooses so).
    Mic,
    /// The desktop said no (permission, window gone before the start).
    Refused,
    /// The disk is nearly full: stop and keep what we have.
    DiskLow,
    /// The captured stream ended (window closed, screen off): stop and keep.
    StreamEnded,
    /// The screen source failed before the first frame (portal error, area off the shared
    /// screens): nothing was recorded, so it is a start failure, not a stop.
    NoFrames,
    /// The user cancelled the desktop's screen-share dialog: the Refused card (a Stop pressed
    /// while the dialog was up ends quietly).
    Cancelled,
    /// This PC cannot encode (GStreamer's plugins are missing, or the encoder would not open):
    /// nothing was recorded.
    Encoder,
    /// The folder the recording is written in could not be made: nothing was recorded.
    TempFolder,
    /// The file could not be written (disk error, encoder error): stop, keep what is valid.
    WriteFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// Alt+Shift+R, the tray, or Video on the pick screen.
    StartVideo,
    /// Alt+Shift+M or the tray: audio only, no pick.
    StartAudio,
    /// The capture widget's Audio: the countdown first (Settings > Capture: 3, 5 or 10 s, as for
    /// a video; 0 = off: one step); Skip or the same key starts it.
    StartAudioCounted {
        secs: u8,
    },
    /// The area, window or screen was picked (`ask`: Wayland asks the desktop).
    Picked {
        ask: bool,
        /// The countdown's seconds (Settings > Capture: 3, 5 or 10; 0 = off: one step).
        secs: u8,
    },
    // Planned: the desktop's answer (Linux portal flow); nothing raises these yet.
    #[allow(dead_code)]
    Allowed {
        secs: u8,
    },
    #[allow(dead_code)]
    Denied,
    /// One second of the countdown went by.
    Tick,
    /// Skip / Enter on the countdown.
    Skip,
    Pause,
    Resume,
    /// The bar's Stop.
    Stop,
    /// The start key pressed again (Alt+Shift+R / M): stop and save.
    Key,
    Esc,
    /// The bar's bin.
    Discard,
    /// A recording an earlier run left behind is offered on the thumbnail.
    Offer {
        audio_only: bool,
    },
    /// The sink wrote and closed the file.
    Flushed,
    /// The file could not be written or closed cleanly: the card says so, what is valid stays.
    FlushFailed(Fault),
    /// An S2 action ran, or S2 slid away; or the error card was closed.
    Dismiss,
    Fault(Fault),
    /// The capture could not start (nothing was recorded: the card, nothing to keep).
    StartFailed(Fault),
}

/// What the App does for a transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Start capturing (the first frame).
    Begin,
    Pause,
    Resume,
    /// Stop capturing, drain the queue, close the file.
    Flush,
    /// Delete the temp file.
    DeleteTemp,
}

impl State {
    /// 3, 2, 1 (video or audio): Esc cancels, the start key skips.
    pub fn is_counting(self) -> bool {
        matches!(self, State::Countdown(_) | State::AudioCountdown(_))
    }

    /// Ready: the pick is done, the bar waits for Record (nothing is recorded, no timer runs).
    pub fn is_ready(self) -> bool {
        matches!(self, State::Picking | State::Asking)
    }

    /// Recording or paused: a bar is on screen.
    pub fn is_live(self) -> bool {
        matches!(self, State::Recording { .. } | State::Paused { .. })
    }

    #[cfg(test)]
    pub fn audio_only(self) -> bool {
        matches!(
            self,
            State::Recording { audio_only: true }
                | State::Paused { audio_only: true }
                | State::Stopping { audio_only: true }
                | State::Result { audio_only: true }
        )
    }

    /// The next state and what to do. An event that means nothing here changes nothing.
    pub fn on(self, event: Event) -> (State, Option<Effect>) {
        use Event as E;
        use State as S;
        let same = (self, None);
        match (self, event) {
            // starting (also from a finished recording: its thumbnail goes)
            (S::Idle | S::Result { .. } | S::Error(_), E::StartVideo) => (S::Picking, None),
            (S::Idle | S::Result { .. } | S::Error(_), E::StartAudio) => {
                (S::Recording { audio_only: true }, Some(Effect::Begin))
            }
            (S::Picking, E::Picked { ask: true, .. }) => (S::Asking, None),
            (S::Picking, E::Picked { ask: false, secs }) | (S::Asking, E::Allowed { secs }) => {
                (S::Countdown(secs.max(1)), None)
            }
            (S::Idle | S::Result { .. } | S::Error(_), E::StartAudioCounted { secs }) => {
                (S::AudioCountdown(secs.max(1)), None)
            }
            (S::Picking | S::Asking, E::Esc) => (S::Idle, None),
            (S::Asking, E::Denied) => (S::Error(Fault::Refused), None),
            // n .. 1 (the chosen seconds)
            (S::Countdown(n), E::Tick) if n > 1 => (S::Countdown(n - 1), None),
            (S::Countdown(_), E::Tick | E::Skip) => {
                (S::Recording { audio_only: false }, Some(Effect::Begin))
            }
            (S::Countdown(_), E::Esc) => (S::Idle, None),
            (S::AudioCountdown(n), E::Tick) if n > 1 => (S::AudioCountdown(n - 1), None),
            (S::AudioCountdown(_), E::Tick | E::Skip) => {
                (S::Recording { audio_only: true }, Some(Effect::Begin))
            }
            (S::AudioCountdown(_), E::Esc) => (S::Idle, None),
            (S::AudioCountdown(_), E::Key) => same,
            // `Key` during the countdown is swallowed (the App sends `Skip` for the record key)
            (S::Countdown(_), E::Key) => same,
            // recording
            (S::Recording { audio_only }, E::Pause) => {
                (S::Paused { audio_only }, Some(Effect::Pause))
            }
            (S::Paused { audio_only }, E::Resume) => {
                (S::Recording { audio_only }, Some(Effect::Resume))
            }
            (S::Recording { audio_only } | S::Paused { audio_only }, E::Stop | E::Key) => {
                (S::Stopping { audio_only }, Some(Effect::Flush))
            }
            // Esc does NOTHING while recording (owner, 2026-11-28): Stop is the record key, the
            // bar's Stop or the tray
            (S::Recording { .. } | S::Paused { .. }, E::Discard) => {
                (S::Idle, Some(Effect::DeleteTemp))
            }
            // stopping: a second Stop is nothing; the flush ends in the thumbnail
            (S::Stopping { audio_only }, E::Flushed) => (S::Result { audio_only }, None),
            (S::Stopping { .. }, E::FlushFailed(f)) => (S::Error(f), None),
            // stopped before the source ever answered (the desktop's dialog was still up): a
            // quiet end like a cancel, nothing to show (the file is already gone)
            (S::Stopping { .. }, E::Fault(Fault::Cancelled)) => (S::Idle, Some(Effect::DeleteTemp)),
            // leftovers of an earlier run, offered once (nothing is recorded)
            (S::Idle, E::Offer { audio_only }) => (S::Result { audio_only }, None),
            (S::Result { .. }, E::Dismiss | E::Esc) => (S::Idle, None),
            // the error card (a fault before recording: nothing was kept) closed
            // (Stop and the bin end it too: a card nothing can clear is a frozen bar, U-A)
            (S::Error(_), E::Dismiss | E::Esc | E::Stop | E::Discard) => {
                (S::Idle, Some(Effect::DeleteTemp))
            }
            // faults
            (S::Recording { .. }, E::StartFailed(f)) => (S::Error(f), None),
            // the source gave no frame at all: no file to keep (deleted) and the Refused card;
            // the desktop dialog's Cancel is the same (v0.6.3 VM pass F3: it used to end silently)
            (
                S::Recording { .. } | S::Paused { .. },
                E::Fault(Fault::NoFrames | Fault::Cancelled),
            ) => (S::Error(Fault::Refused), Some(Effect::DeleteTemp)),
            // mid-recording, every fault ends in what we have (a lost mic or a desktop that
            // says no at minute 30 must not delete the recording)
            (S::Recording { audio_only } | S::Paused { audio_only }, E::Fault(_)) => {
                (S::Stopping { audio_only }, Some(Effect::Flush))
            }
            (S::Picking | S::Asking | S::Countdown(_) | S::AudioCountdown(_), E::Fault(f)) => {
                (S::Error(f), None)
            }
            _ => same,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Effect as F;
    use super::Event as E;
    use super::State as S;
    use super::*;

    const REC: S = S::Recording { audio_only: false };
    const PAU: S = S::Paused { audio_only: false };
    const AUDIO: S = S::Recording { audio_only: true };
    const STOPPING: S = S::Stopping { audio_only: false };

    /// U-A: an error card is cleared by Stop, the bin and Esc alike (nothing may stay frozen).
    #[test]
    fn u_a_every_exit_leaves_the_error_card() {
        for ev in [E::Stop, E::Discard, E::Esc, E::Dismiss] {
            assert_eq!(
                S::Error(Fault::Refused).on(ev),
                (S::Idle, Some(F::DeleteTemp)),
                "{ev:?}"
            );
        }
    }

    /// Every arrow of R-01's diagram, one row each: from, event, to, effect.
    #[test]
    fn every_arrow_of_the_diagram() {
        let rows: Vec<(S, E, S, Option<F>)> = vec![
            (S::Idle, E::StartVideo, S::Picking, None),
            (
                S::Idle,
                E::StartAudio,
                S::Recording { audio_only: true },
                Some(F::Begin),
            ),
            (
                S::Picking,
                E::Picked { ask: true, secs: 3 },
                S::Asking,
                None,
            ),
            (
                S::Picking,
                E::Picked {
                    ask: false,
                    secs: 3,
                },
                S::Countdown(3),
                None,
            ),
            (
                S::Picking,
                E::Picked {
                    ask: false,
                    secs: 10,
                },
                S::Countdown(10),
                None,
            ),
            (
                S::Picking,
                E::Picked {
                    ask: false,
                    secs: 5,
                },
                S::Countdown(5),
                None,
            ),
            (S::Asking, E::Allowed { secs: 3 }, S::Countdown(3), None),
            (S::Asking, E::Denied, S::Error(Fault::Refused), None),
            (S::Countdown(3), E::Tick, S::Countdown(2), None),
            (S::Countdown(2), E::Tick, S::Countdown(1), None),
            (S::Countdown(1), E::Tick, REC, Some(F::Begin)),
            (S::Countdown(3), E::Skip, REC, Some(F::Begin)),
            (
                S::Idle,
                E::StartAudioCounted { secs: 3 },
                S::AudioCountdown(3),
                None,
            ),
            (
                S::Idle,
                E::StartAudioCounted { secs: 10 },
                S::AudioCountdown(10),
                None,
            ),
            (
                S::Idle,
                E::StartAudioCounted { secs: 0 },
                S::AudioCountdown(1),
                None,
            ),
            (S::AudioCountdown(3), E::Tick, S::AudioCountdown(2), None),
            (S::AudioCountdown(1), E::Tick, AUDIO, Some(F::Begin)),
            (S::AudioCountdown(3), E::Skip, AUDIO, Some(F::Begin)),
            (S::AudioCountdown(2), E::Esc, S::Idle, None),
            (REC, E::Pause, PAU, Some(F::Pause)),
            (PAU, E::Resume, REC, Some(F::Resume)),
            (REC, E::Stop, STOPPING, Some(F::Flush)),
            (PAU, E::Stop, STOPPING, Some(F::Flush)),
            (REC, E::Key, STOPPING, Some(F::Flush)),
            (PAU, E::Key, STOPPING, Some(F::Flush)),
            (STOPPING, E::Flushed, S::Result { audio_only: false }, None),
            (S::Result { audio_only: false }, E::Dismiss, S::Idle, None),
            (REC, E::Discard, S::Idle, Some(F::DeleteTemp)),
            (PAU, E::Discard, S::Idle, Some(F::DeleteTemp)),
            (REC, E::Fault(Fault::DiskLow), STOPPING, Some(F::Flush)),
            (PAU, E::Fault(Fault::StreamEnded), STOPPING, Some(F::Flush)),
            (REC, E::Fault(Fault::Mic), STOPPING, Some(F::Flush)),
            // P-08: a stop before the source answered ends quietly
            (
                STOPPING,
                E::Fault(Fault::Cancelled),
                S::Idle,
                Some(F::DeleteTemp),
            ),
            // P-06 + F3: no frame ever came: a start failure (file deleted), a cancel too
            (
                REC,
                E::Fault(Fault::NoFrames),
                S::Error(Fault::Refused),
                Some(F::DeleteTemp),
            ),
            (
                PAU,
                E::Fault(Fault::NoFrames),
                S::Error(Fault::Refused),
                Some(F::DeleteTemp),
            ),
            (
                REC,
                E::Fault(Fault::Cancelled),
                S::Error(Fault::Refused),
                Some(F::DeleteTemp),
            ),
            (
                PAU,
                E::Fault(Fault::Cancelled),
                S::Error(Fault::Refused),
                Some(F::DeleteTemp),
            ),
            (REC, E::StartFailed(Fault::Mic), S::Error(Fault::Mic), None),
            (
                STOPPING,
                E::FlushFailed(Fault::WriteFailed),
                S::Error(Fault::WriteFailed),
                None,
            ),
            (REC, E::Fault(Fault::WriteFailed), STOPPING, Some(F::Flush)),
            (
                S::Idle,
                E::Offer { audio_only: false },
                S::Result { audio_only: false },
                None,
            ),
            (PAU, E::Fault(Fault::Refused), STOPPING, Some(F::Flush)),
            (
                S::Asking,
                E::Fault(Fault::Refused),
                S::Error(Fault::Refused),
                None,
            ),
            (
                S::Error(Fault::Mic),
                E::Dismiss,
                S::Idle,
                Some(F::DeleteTemp),
            ),
            (
                S::Error(Fault::Refused),
                E::Esc,
                S::Idle,
                Some(F::DeleteTemp),
            ),
        ];
        for (from, event, to, effect) in rows {
            assert_eq!(from.on(event), (to, effect), "{from:?} --{event:?}-->");
        }
    }

    /// Esc in every state: a pick or a countdown is cancelled, a recording or a pause does
    /// NOT move (it neither stops nor asks), nothing else moves.
    #[test]
    fn esc_in_each_state() {
        let cases = [
            (S::Idle, S::Idle),
            (S::Picking, S::Idle),
            (S::Asking, S::Idle),
            (S::Countdown(2), S::Idle),
            (REC, REC),
            (PAU, PAU),
            (STOPPING, STOPPING),
            (S::Result { audio_only: true }, S::Idle),
            (S::Error(Fault::Mic), S::Idle),
        ];
        for (from, to) in cases {
            assert_eq!(from.on(E::Esc).0, to, "Esc in {from:?}");
        }
        // no effect either: nothing is flushed, nothing deleted
        assert_eq!(REC.on(E::Esc).1, None);
        assert_eq!(PAU.on(E::Esc).1, None);
    }

    #[test]
    fn a_second_stop_does_nothing() {
        let (stopping, effect) = REC.on(E::Stop);
        assert_eq!(effect, Some(F::Flush));
        assert_eq!(stopping.on(E::Stop), (stopping, None));
        assert_eq!(stopping.on(E::Key), (stopping, None));
        // the flush finishing still lands in the thumbnail
        assert_eq!(stopping.on(E::Flushed).0, S::Result { audio_only: false });
    }

    #[test]
    fn the_start_key_during_the_countdown_starts_nothing() {
        for n in 1..=3 {
            assert_eq!(S::Countdown(n).on(E::Key), (S::Countdown(n), None));
            assert_eq!(S::Countdown(n).on(E::StartVideo), (S::Countdown(n), None));
            assert_eq!(S::Countdown(n).on(E::StartAudio), (S::Countdown(n), None));
            // C01: the audio 3-2-1 swallows them too (the key skips through `Skip`)
            let audio = S::AudioCountdown(n);
            for e in [
                E::Key,
                E::StartVideo,
                E::StartAudio,
                E::StartAudioCounted { secs: 3 },
            ] {
                assert_eq!(audio.on(e), (audio, None), "{e:?}");
            }
        }
    }

    #[test]
    fn audio_only_stays_audio_only_to_the_thumbnail() {
        let (rec, _) = S::Idle.on(E::StartAudio);
        let (paused, _) = rec.on(E::Pause);
        let (stopping, _) = paused.on(E::Stop);
        let (result, _) = stopping.on(E::Flushed);
        assert_eq!(result, S::Result { audio_only: true });
        assert!(result.audio_only() && !REC.audio_only());
    }

    #[test]
    fn a_new_recording_starts_from_the_thumbnail_or_the_error_card() {
        let result = S::Result { audio_only: false };
        assert_eq!(result.on(E::StartVideo).0, S::Picking);
        assert_eq!(
            S::Error(Fault::Mic).on(E::StartAudio).0,
            S::Recording { audio_only: true }
        );
    }

    #[test]
    fn meaningless_events_change_nothing() {
        let all = [
            E::Pause,
            E::Resume,
            E::Stop,
            E::Key,
            E::Discard,
            E::Flushed,
            E::Tick,
            E::Skip,
            E::Allowed { secs: 3 },
            E::Denied,
        ];
        for event in all {
            assert_eq!(S::Idle.on(event), (S::Idle, None), "Idle {event:?}");
        }
        assert_eq!(REC.on(E::Resume), (REC, None));
        assert_eq!(PAU.on(E::Pause), (PAU, None));
        assert_eq!(REC.on(E::StartVideo), (REC, None));
    }

    #[test]
    fn faults_before_recording_go_to_the_card() {
        for from in [S::Picking, S::Asking, S::Countdown(2)] {
            assert_eq!(
                from.on(E::Fault(Fault::Refused)).0,
                S::Error(Fault::Refused)
            );
        }
        assert!(REC.is_live() && PAU.is_live());
        assert!(!STOPPING.is_live() && !S::Idle.is_live());
    }
}
