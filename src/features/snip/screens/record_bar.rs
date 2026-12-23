//! R1, the recording bar (approved design, style E): a pill at the top centre of
//! the recorded screen with the red dot and the timer, Pause / Resume, Stop,
//! the bin, the microphone button (mute on a click of its mic, the device list
//! on its name), and the capture size and fps; in an audio recording the level
//! bars instead of the size. Ready (before the first frame) shows the size, the
//! microphone, a red Record and a quiet x. It is dragged by its body and
//! remembered for the session (`Bar::spot`). Its error is the one calm error card
//! under it. Placed through `windows::floating`, out of captures like every
//! floating widget of ours.
use crate::shared::kit::scale::len;
use crate::shared::platform::capture::NO_ANSWER;
use std::time::Duration;

use iced::widget::{column, mouse_area};
use iced::{Element, Size, mouse};

use crate::features::snip::record::clock;
use crate::features::snip::record::state::Fault;
use crate::shared::kit::button::regular;
use crate::shared::kit::error_card::{self, ErrorCard};
use crate::shared::kit::icon::Icon;
use crate::shared::kit::option_list;
use crate::shared::kit::tokens::Role;
use crate::shared::kit::tooltip::tip;
use crate::shared::kit::{dir, grip, icon_button, recording as parts, text};
use crate::t;

/// The bar's corners (`.rec`: 26).
pub const RADIUS: f32 = 26.0;
/// The error card's width and the gap under the bar.
const CARD_W: f32 = 420.0;
const GAP: f32 = parts::GAP;
/// Space between the keep card's parts.
const PAD: f32 = 8.0;
/// A group heading of the device list.
const HEADING: f32 = 30.0;
/// The distance from the screen's top edge (the design: 14 px).
/// The bar's distance from the top of its screen (logical px).
pub const TOP: f32 = 14.0;

/// Which popover hangs under the recording bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Menu {
    #[default]
    None,
    /// Microphone & PC sound device picker (no Hide group).
    Audio,
    /// Dedicated Hide zones popover (Hide an area, Hide an app, Clear all).
    Hide,
    /// Recording options popover (fps 15/30/60, show cursor, countdown off/3/5/10 s).
    Options,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Before the first frame: Record / x.
    Ready,
    Recording,
    Paused,
    /// Stopping: flushing the file.
    Saving,
    Error(Fault),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    Record,
    Cancel,
    Pause,
    Resume,
    Stop,
    Discard,
    /// One-click mute / unmute the microphone.
    ToggleMic,
    /// One-click toggle PC sound on / off.
    ToggleSound,
    /// Open / close the Audio device picker.
    Menu,
    /// Open / close the dedicated Hide popover.
    MenuHide,
    /// Open / close the Options popover (fps, cursor, countdown).
    MenuOptions,
    /// A microphone of the list (None = off).
    Mic(Option<usize>),
    /// The PC's sound on or off.
    Sound(bool),
    /// Frame rate choice from the Options popover (24, 30 or 60).
    SetFps(u32),
    /// Show cursor choice from the Options popover.
    SetCursor(bool),
    /// Countdown choice from the Options popover (0, 3, 5 or 10 s).
    SetCountdown(u8),
    /// The error card's fix (record without a microphone) and Try again.
    Fix,
    Retry,
    /// The write-failed card's "Save what was recorded".
    Keep,
    /// The silent-microphone card's buttons: open OS microphone privacy settings, or dismiss.
    MicSettings,
    DismissSilent,
    /// A press on the bar's body: the window is dragged.
    Grab,
    /// The Hide group of the list (before Record and while paused): drag an area to hide, pick
    /// an app to hide and follow, show everything again.
    HideArea,
    HideApp,
    HideClear,
}

/// What the bar shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub phase: Phase,
    pub audio_only: bool,
    pub elapsed: Duration,
    pub muted: bool,
    /// The microphones and the one in use (`None`: off); the PC sound's name and whether it is on.
    pub mics: Vec<String>,
    pub mic: Option<usize>,
    pub sound: Option<String>,
    pub sound_on: bool,
    pub menu: Menu,
    /// Live microphone RMS level (0..1) for the bar's Mic meter.
    pub mic_level: f32,
    /// Live PC sound RMS level (0..1) for the bar's Speaker meter.
    pub sound_level: f32,
    /// Show cursor in video recordings.
    pub show_cursor: bool,
    /// Pre-record countdown seconds (0, 3, 5 or 10).
    pub countdown: u8,
    /// True when an unmuted mic is delivering all-zero packets (shows calm notice card).
    pub mic_silent: bool,
    pub size: (u32, u32),
    pub fps: u32,
    /// Level bars (0..1) of an audio recording.
    pub levels: Vec<f32>,
    /// The countdown's number (3, 2, 1) while it runs: it replaces the Record button's words.
    pub count: Option<u8>,
    /// The words behind an error (the missing plugins' names): the Encoder card's hint.
    pub note: String,
    /// The kept recording is being copied across drives (the write-failed card's "Save what was
    /// recorded"): the card says "Saving…" and offers nothing to press.
    pub saving: bool,
    /// Zones hidden in the recording (R-06), and whether this desktop can name an app's window
    /// to follow (native Wayland cannot: areas only).
    pub zones: usize,
    pub can_hide_app: bool,
    /// Its list or card opens above it (no room under it in the work area: `kit::popover`).
    pub above: bool,
}

impl Bar {
    pub fn new(audio_only: bool) -> Bar {
        Bar {
            phase: Phase::Ready,
            audio_only,
            elapsed: Duration::ZERO,
            muted: false,
            mics: Vec::new(),
            mic: None,
            sound: None,
            sound_on: false,
            menu: Menu::None,
            mic_level: 0.0,
            sound_level: 0.0,
            show_cursor: true,
            countdown: 3,
            mic_silent: false,
            size: (1920, 1080),
            fps: 30,
            levels: Vec::new(),
            count: None,
            note: String::new(),
            saving: false,
            zones: 0,
            can_hide_app: false,
            above: false,
        }
    }

    /// The Hide group is in the list: a picture recording, before it starts, while it records
    /// (choosing it pauses, picks and resumes by itself) or paused.
    pub fn hides(&self) -> bool {
        !self.audio_only && matches!(self.phase, Phase::Ready | Phase::Recording | Phase::Paused)
    }

    /// The device button's words.
    fn fps_words(&self) -> String {
        format!("{} {}", self.fps, t!(rec_fps))
    }

    #[cfg(test)]
    fn device_label(&self) -> String {
        match (self.muted, self.mic.and_then(|i| self.mics.get(i))) {
            (true, _) => t!(rec_mic_muted).to_string(),
            (false, Some(name)) => name.clone(),
            (false, None) => t!(rec_mic).to_string(),
        }
    }

    /// As wide as what it shows (`parts::natural_width`): the time's slot and the Record
    /// button's are fixed, so it does not breathe as it counts, up or down.
    fn bar_width(&self) -> f32 {
        parts::natural_width(self.bar(0.0))
    }

    fn menu_rows(&self) -> (usize, usize) {
        match self.menu {
            Menu::None => (0, 0),
            Menu::Audio => match self.sound.is_some() {
                true => (self.mics.len() + 3, 1),
                false => (self.mics.len() + 1, 0),
            },
            Menu::Hide => (
                1 + usize::from(self.can_hide_app) + usize::from(self.zones > 0),
                0,
            ),
            Menu::Options => (9, 2),
        }
    }

    pub fn shows_silent_card(&self) -> bool {
        self.mic_silent
            && self.menu == Menu::None
            && matches!(self.phase, Phase::Recording | Phase::Paused)
    }

    /// The window's size: the bar, and the active popover or error/silent card under it.
    pub fn size(&self) -> Size {
        let under = match (self.menu, self.phase) {
            (Menu::Audio | Menu::Hide | Menu::Options, _) => {
                let (items, lines) = self.menu_rows();
                len(GAP)
                    + option_list::floating_menu_height(items, lines)
                    + len(HEADING) * (lines + 1) as f32
            }
            // as tall as its words make it, so its buttons are never squeezed
            (Menu::None, Phase::Error(fault)) => {
                len(GAP) + parts::natural_height(self.error(fault))
            }
            _ if self.shows_silent_card() => len(GAP) + len(128.0),
            _ => 0.0,
        };
        let width = match (self.menu, self.phase) {
            (_, Phase::Error(_)) => self.bar_width().max(len(CARD_W)),
            _ if self.shows_silent_card() => self.bar_width().max(len(CARD_W)),
            _ => self.bar_width(),
        };
        Size::new(width, len(parts::BAR_H) + under)
    }

    pub fn view(&self, corners: f32) -> Element<'_, Msg> {
        let under = match (self.menu, self.phase) {
            (Menu::Audio, _) => Some(self.devices()),
            (Menu::Hide, _) => Some(self.hide_menu()),
            (Menu::Options, _) => Some(self.options_menu()),
            (Menu::None, Phase::Error(fault)) => Some(self.error(fault)),
            _ if self.shows_silent_card() => Some(self.silent_mic_card()),
            _ => None,
        };
        let bar = mouse_area(self.bar(corners))
            .on_press(Msg::Grab)
            .interaction(mouse::Interaction::Grab)
            .into();
        parts::hung(bar, under, self.above)
    }

    fn bar(&self, corners: f32) -> Element<'_, Msg> {
        let below = iced::widget::tooltip::Position::Bottom;
        let segments: Vec<Vec<Element<'_, Msg>>> = match self.phase {
            Phase::Ready => {
                let mut segs = vec![
                    vec![
                        parts::record_button(
                            match self.count {
                                Some(3) => "3",
                                Some(2) => "2",
                                Some(1) => "1",
                                _ => t!(rec_record),
                            },
                            t!(rec_record),
                            Msg::Record,
                        ),
                        tip(
                            icon_button::quiet_close(false, Some(Msg::Cancel)),
                            t!(rec_cancel),
                            below,
                        ),
                    ],
                    self.audio_segment(),
                ];
                // sound has no size, no fps and no area to hide: only a picture recording has
                // the Hide group and the size / fps pill
                if !self.audio_only {
                    segs.push(vec![tip(
                        parts::hide_button(self.zones, self.menu == Menu::Hide, Msg::MenuHide),
                        t!(rec_hide),
                        below,
                    )]);
                    segs.push(vec![tip(
                        parts::meta_button(
                            self.size.0,
                            self.size.1,
                            self.fps_words(),
                            self.menu == Menu::Options,
                            Some(Msg::MenuOptions),
                        ),
                        t!(rec_options),
                        below,
                    )]);
                }
                segs
            }
            _ => {
                let paused = matches!(self.phase, Phase::Paused | Phase::Error(_));
                let live = matches!(self.phase, Phase::Recording | Phase::Paused);
                // Stop and the bin also clear an error card (U-A: nothing may be stuck)
                let ends = live || matches!(self.phase, Phase::Error(_));
                let status = vec![parts::status(paused, &clock::format(self.elapsed))];
                let transport = vec![
                    match self.phase {
                        Phase::Paused => tip(
                            icon_button::icon_button(
                                Icon::Play.glyph(),
                                icon_button::State::default(),
                                Some(Msg::Resume),
                            ),
                            t!(rec_resume),
                            below,
                        ),
                        _ => tip(
                            icon_button::icon_button(
                                Icon::Pause.glyph(),
                                icon_button::State::default(),
                                (self.phase == Phase::Recording).then_some(Msg::Pause),
                            ),
                            t!(rec_pause),
                            below,
                        ),
                    },
                    tip(parts::stop(ends.then_some(Msg::Stop)), t!(rec_stop), below),
                    tip(
                        icon_button::icon_button(
                            Icon::Trash.glyph(),
                            icon_button::State::default(),
                            ends.then_some(Msg::Discard),
                        ),
                        t!(rec_discard),
                        below,
                    ),
                ];
                let audio = self.audio_segment();
                let tail = vec![match self.audio_only {
                    true => parts::levels(&self.levels),
                    false => {
                        parts::meta_button(self.size.0, self.size.1, self.fps_words(), false, None)
                    }
                }];
                let mut segs = vec![status, transport, audio];
                if self.hides() {
                    segs.push(vec![tip(
                        parts::hide_button(self.zones, self.menu == Menu::Hide, Msg::MenuHide),
                        t!(rec_hide),
                        below,
                    )]);
                }
                segs.push(tail);
                segs
            }
        };
        parts::bar(corners, false, Some(grip::small(Msg::Grab)), segments)
    }

    /// The mic button's tooltip: its state and the device it reads.
    fn mic_tip(&self) -> String {
        let name = self.mic.and_then(|i| self.mics.get(i));
        match (self.muted, name) {
            (true, Some(n)) => format!("{} · {n}", t!(rec_mic_muted)),
            (true, None) => t!(rec_mic_muted).to_string(),
            (false, Some(n)) => n.clone(),
            (false, None) => t!(rec_mic_pick).to_string(),
        }
    }

    /// The PC sound button's tooltip: the device and whether it is recorded.
    fn sound_tip(&self) -> String {
        let state = if self.sound_on {
            t!(rec_on)
        } else {
            t!(rec_off)
        };
        match self.sound.as_deref().filter(|n| !n.is_empty()) {
            Some(name) => format!("{} · {} · {}", t!(rec_sound_toggle), state, name),
            None => format!("{} · {}", t!(rec_sound_toggle), state),
        }
    }

    fn audio_segment(&self) -> Vec<Element<'_, Msg>> {
        let below = iced::widget::tooltip::Position::Bottom;
        let mut items = vec![tip(
            parts::mic_control(
                self.muted,
                self.mic_level,
                self.menu == Menu::Audio,
                Msg::ToggleMic,
                Msg::Menu,
            ),
            self.mic_tip(),
            below,
        )];
        if self.sound.is_some() {
            items.push(tip(
                parts::sound_control(self.sound_on, self.sound_level, Msg::ToggleSound),
                self.sound_tip(),
                below,
            ));
        }
        items
    }

    /// Audio device picker: Microphones (+ Off) and PC sound (+ Off), live device clearly marked.
    fn devices(&self) -> Element<'_, Msg> {
        let mut rows: Vec<Element<'_, Msg>> = vec![parts::heading(t!(rec_mic))];
        for (i, name) in self.mics.iter().enumerate() {
            let on = self.mic == Some(i) && !self.muted;
            rows.push(option_list::floating_item(
                name,
                on,
                None,
                false,
                on,
                Msg::Mic(Some(i)),
            ));
        }
        let off = self.mic.is_none() || self.muted;
        rows.push(option_list::floating_item(
            t!(rec_off),
            off,
            None,
            false,
            off,
            Msg::Mic(None),
        ));
        if let Some(sound) = &self.sound {
            rows.push(option_list::separator());
            rows.push(parts::heading(t!(rec_sound)));
            rows.push(option_list::floating_item(
                sound,
                self.sound_on,
                None,
                false,
                self.sound_on,
                Msg::Sound(true),
            ));
            rows.push(option_list::floating_item(
                t!(rec_off),
                !self.sound_on,
                None,
                false,
                !self.sound_on,
                Msg::Sound(false),
            ));
        }
        option_list::floating_menu_width(crate::shared::kit::tokens::widget_e::MENU_W_REC, rows)
    }

    /// Dedicated Hide popover (out of the mic picker): Hide an area, Hide an app, Clear all.
    fn hide_menu(&self) -> Element<'_, Msg> {
        let mut rows: Vec<Element<'_, Msg>> = vec![parts::heading(t!(rec_hide))];
        let item = |label, msg| option_list::floating_item_when(label, None, false, Some(msg));
        rows.push(item(t!(rec_hide_area), Msg::HideArea));
        if self.can_hide_app {
            rows.push(item(t!(rec_hide_app), Msg::HideApp));
        }
        if self.zones > 0 {
            rows.push(item(t!(rec_hide_clear), Msg::HideClear));
        }
        option_list::floating_menu_width(crate::shared::kit::tokens::widget_e::MENU_W, rows)
    }

    /// Compact Options popover opened from the size/fps readout: fps 15/30/60, cursor, countdown.
    fn options_menu(&self) -> Element<'_, Msg> {
        let mut rows: Vec<Element<'_, Msg>> = vec![parts::heading(t!(rec_fps_h))];
        for fps in crate::shared::config::FPS_CHOICES {
            let label = match fps {
                15 => "15 fps",
                30 => "30 fps",
                _ => "60 fps",
            };
            let on = self.fps == fps;
            rows.push(option_list::floating_item(
                label,
                on,
                None,
                false,
                on,
                Msg::SetFps(fps),
            ));
        }
        rows.push(option_list::separator());
        rows.push(parts::heading(t!(rec_cursor)));
        rows.push(option_list::floating_item(
            t!(rec_on),
            self.show_cursor,
            None,
            false,
            self.show_cursor,
            Msg::SetCursor(true),
        ));
        rows.push(option_list::floating_item(
            t!(rec_off),
            !self.show_cursor,
            None,
            false,
            !self.show_cursor,
            Msg::SetCursor(false),
        ));
        rows.push(option_list::separator());
        rows.push(parts::heading(t!(rec_countdown)));
        for (secs, name) in [
            (3, t!(rec_countdown_3s)),
            (5, t!(rec_countdown_5s)),
            (10, t!(rec_countdown_10s)),
        ] {
            rows.push(option_list::floating_item(
                name,
                self.countdown == secs,
                None,
                false,
                self.countdown == secs,
                Msg::SetCountdown(secs),
            ));
        }
        rows.push(option_list::floating_item(
            t!(rec_off),
            self.countdown == 0,
            None,
            false,
            self.countdown == 0,
            Msg::SetCountdown(0),
        ));
        option_list::floating_menu_width(crate::shared::kit::tokens::widget_e::MENU_W, rows)
    }

    /// A source that failed before its first frame says why, under the translated hint.
    pub fn with_reason(&self, fault: Fault, hint: &str) -> String {
        match (fault, self.note.is_empty()) {
            // (its headline already says it)
            (Fault::Refused, false) if self.note.contains(NO_ANSWER) => hint.into(),
            (Fault::Refused, false) => format!("{hint}\n{}", self.note),
            _ => hint.into(),
        }
    }

    /// What the error card says for `fault`: its headline, its hint and its one fix. The hints
    /// that name a drive, a folder or a missing plugin take it from `note` (never a raw error:
    /// those go to the log).
    fn card_words(&self, fault: Fault) -> (&'static str, String, Option<(&'static str, Msg)>) {
        let named = |hint: &str| hint.replace("{}", &self.note);
        match fault {
            Fault::Mic => (
                t!(rec_err_mic),
                t!(rec_err_mic_d).into(),
                Some((t!(rec_err_mic_fix), Msg::Fix)),
            ),
            Fault::Encoder => (
                t!(rec_err_encoder),
                match self.note.is_empty() {
                    true => t!(rec_err_encoder_d).into(),
                    false => self.note.clone(),
                },
                None,
            ),
            Fault::WriteFailed if self.saving => {
                (t!(rec_err_write), t!(export_saving).into(), None)
            }
            Fault::WriteFailed => (
                t!(rec_err_write),
                t!(rec_err_write_d).into(),
                Some((t!(rec_err_write_keep), Msg::Keep)),
            ),
            Fault::Refused if self.note.contains(NO_ANSWER) => {
                (t!(rec_err_noanswer), t!(rec_err_noanswer_d).into(), None)
            }
            Fault::DiskLow => (t!(rec_err_disk), named(t!(rec_err_disk_d)), None),
            Fault::TempFolder => (t!(rec_err_folder), named(t!(rec_err_folder_d)), None),
            _ => (t!(rec_err_refused), t!(rec_err_refused_d).into(), None),
        }
    }

    fn error(&self, fault: Fault) -> Element<'_, Msg> {
        let (headline, hint, fix) = self.card_words(fault);
        let hint = self.with_reason(fault, &hint);
        let card = error_card::error_card(ErrorCard {
            headline: headline.into(),
            hint,
            detail: String::new(),
            width: len(CARD_W),
            open: false,
            on_details: Msg::Retry,
            fix,
            retry: (!self.saving).then_some(Msg::Retry),
            words: error_card::Words {
                show: "",
                hide: "",
                retry: t!(rec_try_again),
            },
        });
        parts::card_under(len(CARD_W), card)
    }

    /// Calm notice when an unmuted microphone delivers continuous all-zero packets.
    fn silent_mic_card(&self) -> Element<'_, Msg> {
        let card = column![
            text::text(Role::ROW_TITLE, t!(rec_mic_silent_h)),
            text::text(Role::ROW_DESC, t!(rec_mic_silent_d)),
            dir::row(vec![
                regular(t!(rec_mic_settings), false, Some(Msg::MicSettings)),
                regular(t!(rec_mic_silent_dismiss), false, Some(Msg::DismissSilent)),
            ])
            .spacing(len(PAD)),
        ]
        .spacing(len(PAD));
        parts::card_under(len(CARD_W), card.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::kit::scale::half;
    use crate::shared::kit::testing::{arabic, golden, shot};
    use iced::{Point, Rectangle};

    fn bar(phase: Phase, audio: bool) -> Bar {
        let mut b = Bar::new(audio);
        b.phase = phase;
        b.elapsed = Duration::from_secs(12);
        b.mics = vec!["Realtek Microphone Array".into(), "USB Headset Mic".into()];
        b.mic = Some(0);
        b.sound = Some("Speakers (Realtek)".into());
        b.sound_on = true;
        b.levels = vec![0.3, 0.6, 0.9, 0.5, 0.7, 0.4, 0.2];
        b
    }

    /// R02-1: the bar is drawn by the approved design in every state, both
    /// themes, English and Arabic (goldens under tests/fixtures/screens).
    #[test]
    fn r02_1_the_bar_matches_its_golden_images() {
        golden::each_theme(|theme, failed| {
            for rtl in [false, true] {
                let _ar = rtl.then(arabic);
                let mut muted = bar(Phase::Recording, false);
                muted.muted = true;
                let mut open = bar(Phase::Recording, false);
                open.menu = Menu::Audio;
                let mut hide_ready = bar(Phase::Ready, false);
                (hide_ready.menu, hide_ready.can_hide_app) = (Menu::Hide, true);
                let mut hide_paused = bar(Phase::Paused, false);
                (hide_paused.menu, hide_paused.zones) = (Menu::Hide, 2);
                let cases = [
                    ("hide-ready", hide_ready),
                    ("hide-paused", hide_paused),
                    ("ready", bar(Phase::Ready, false)),
                    ("recording", bar(Phase::Recording, false)),
                    ("paused", bar(Phase::Paused, false)),
                    ("audio", bar(Phase::Recording, true)),
                    ("muted", muted),
                    ("devices", open),
                    ("error-mic", bar(Phase::Error(Fault::Mic), false)),
                    ("error-refused", bar(Phase::Error(Fault::Refused), false)),
                ];
                let ar = if rtl { "-ar" } else { "" };
                for (name, b) in cases {
                    let file = format!("record-bar-{name}{ar}-{}", theme.id);
                    failed.extend(golden::check("screens", &file, b.size(), &[1.0], || {
                        b.view(RADIUS)
                    }));
                }
            }
        });
    }

    /// W02-6: the bar's window follows the Widget size (SPEC B: the bar is 44 / 52 / 60 / 68 high,
    /// its 598 px width and the list's rows go with it), and the bar drawn at S and XL matches its
    /// golden images (light, English and Arabic; M is `r02_1`'s).
    #[test]
    fn w02_6_the_bar_follows_the_widget_size() {
        use crate::shared::config::WidgetSize::{L, M, S, Xl};
        use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
        use crate::shared::widget::scale;
        let mut widths = Vec::new();
        for (size, h) in [(S, 44.0), (M, 52.0), (L, 60.0), (Xl, 68.0)] {
            let got = scale::with(size, || bar(Phase::Recording, false).size());
            assert_eq!(got.height, h, "{size:?}");
            widths.push(got.width);
        }
        assert!(widths.is_sorted_by(|a, b| a < b), "{widths:?}");
        // with the list open the window grows by the scaled list, not by today's
        let open = |size| {
            let mut b = bar(Phase::Recording, false);
            b.menu = Menu::Audio;
            scale::with(size, || b.size().height)
        };
        assert!(open(S) < open(M) && open(M) < open(L) && open(L) < open(Xl));
        themes::set(&DAYLIGHT);
        let mut failed = Vec::new();
        for rtl in [false, true] {
            let _ar = rtl.then(arabic);
            let ar = if rtl { "-ar" } else { "" };
            for (size, tag) in [(S, "s"), (Xl, "xl")] {
                for (name, phase) in [("ready", Phase::Ready), ("recording", Phase::Recording)] {
                    let b = bar(phase, false);
                    let at = scale::with(size, || b.size());
                    let file = format!("w02-record-bar-{name}-{tag}{ar}-daylight");
                    failed.extend(golden::check("screens", &file, at, &[1.0], || {
                        scale::view(size, || b.view(scale::with(size, || half(RADIUS))))
                    }));
                }
            }
        }
        themes::set(&SAPPHIRE);
        assert!(failed.is_empty(), "{failed:#?}");
    }

    /// B3 (owner shot 2026-12-04): the last element keeps the same room to the bar's end as the
    /// first has (the kit's END_PAD, at every Widget size, both directions), also with a 4-digit
    /// size and a hidden-zone count in the bar (the count squeezed the pill against the end).
    #[test]
    fn b3_the_bars_last_element_keeps_the_end_padding() {
        use crate::shared::config::WidgetSize::{L, M, S, Xl};
        use crate::shared::kit::tokens::widget_e;
        use crate::shared::widget::scale;
        for rtl in [false, true] {
            let _ar = rtl.then(arabic);
            for size in [S, M, L, Xl] {
                for phase in [Phase::Ready, Phase::Recording, Phase::Paused] {
                    let mut b = bar(phase, false);
                    b.size = (2880, 1800);
                    b.zones = 1;
                    let at = scale::with(size, || b.size());
                    let spots = scale::with(size, || {
                        shot::texts_at(scale::view(size, || b.view(half(RADIUS))), at)
                    });
                    let words = spots.iter().filter(|(_, w)| !w.is_empty());
                    let end = match rtl {
                        false => words
                            .map(|(r, _)| at.width - (r.x + r.width))
                            .fold(f32::MAX, f32::min),
                        true => words.map(|(r, _)| r.x).fold(f32::MAX, f32::min),
                    };
                    // tray edge + the bar's end room + the pill's room + the readout's own
                    // padding (a button or words, the same)
                    let want = scale::with(size, || len(widget_e::END_PAD + widget_e::ROOM + 8.0));
                    assert!(
                        (end - want).abs() <= 2.0,
                        "{size:?} rtl={rtl} {phase:?}: {end} of {want}"
                    );
                }
            }
        }
    }

    /// W02-6b: at every Widget size, in both directions, every text of the bar sits inside it with
    /// the bar's end padding, and no two texts touch (the size and fps pill's words used to run into
    /// each other and past its edge), M Arabic included.
    #[test]
    fn w02_6b_every_text_of_the_bar_fits_at_every_size_in_both_directions() {
        use crate::shared::config::WidgetSize::{L, M, S, Xl};
        use crate::shared::widget::scale;
        for rtl in [false, true] {
            let _ar = rtl.then(arabic);
            for size in [S, M, L, Xl] {
                for (phase, audio) in [
                    (Phase::Ready, false),
                    (Phase::Recording, false),
                    (Phase::Paused, false),
                    (Phase::Recording, true),
                ] {
                    let b = bar(phase, audio);
                    let at = scale::with(size, || b.size());
                    let margin = scale::with(size, || len(8.0));
                    let spots = scale::with(size, || {
                        shot::texts_at(scale::view(size, || b.view(half(RADIUS))), at)
                    });
                    // (words only: the icon font's glyphs sit close by design)
                    let shown: Vec<_> = (spots.iter())
                        .filter(|(_, w)| {
                            !w.is_empty()
                                && !w.chars().any(|c| ('\u{e000}'..='\u{f8ff}').contains(&c))
                        })
                        .collect();
                    for (r, words) in &shown {
                        // a text gets the room it is shaped at (the Arabic fps word was squeezed)
                        if words.contains("إطار") || words.contains("fps") {
                            let want = scale::with(size, || parts::meta_width(words));
                            assert!(
                                r.width + 0.5 >= want,
                                "{size:?} rtl={rtl} {phase:?}: {words:?} squeezed to {} of {want}",
                                r.width
                            );
                        }
                        assert!(
                            r.x >= margin && r.x + r.width <= at.width - margin,
                            "{size:?} rtl={rtl} {phase:?} audio={audio}: {words:?} {r:?} in {at:?}"
                        );
                    }
                    for (i, (a, wa)) in shown.iter().enumerate() {
                        for (c, wc) in &shown[i + 1..] {
                            let same_line = (a.y - c.y).abs() < a.height;
                            let apart = a.x + a.width <= c.x || c.x + c.width <= a.x;
                            assert!(
                                !same_line || apart,
                                "{size:?} rtl={rtl} {phase:?}: {wa:?} touches {wc:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// R04-30 (owner shot 2026-11-27): the timer, the microphone's name and the size all sit on
    /// the bar's one centre line (the microphone's was a little high), in the live bar, the
    /// ready bar and the audio bar; a long device name is cut, never wider than the bar.
    #[test]
    fn r04_30_every_item_shares_the_bars_centre_line() {
        let mut long = bar(Phase::Recording, false);
        long.mics = vec!["Microphone Array (Realtek High Definition Audio) Extra Long".into()];
        let cases = [
            bar(Phase::Recording, false),
            bar(Phase::Paused, false),
            bar(Phase::Ready, false),
            bar(Phase::Recording, true),
            long,
        ];
        for b in cases {
            let size = b.size();
            let spots = shot::texts_at(b.view(RADIUS), size);
            let mid = crate::shared::kit::recording::BAR_H / 2.0;
            assert!(spots.len() >= 2, "{:?}: {spots:?}", b.phase);
            for (r, words) in &spots {
                if words.is_empty() {
                    continue;
                }
                let centre = r.y + r.height / 2.0;
                assert!(
                    (centre - mid).abs() <= 1.0,
                    "{:?}: {words:?} centred at {centre}, the bar's line is {mid}",
                    b.phase
                );
                assert!(r.x + r.width <= b.bar_width() + 0.5, "{words:?} sticks out");
            }
        }
    }

    /// R02-2: Pause, Stop, the bin, the mic and Resume send their messages.
    #[test]
    fn r02_2_the_buttons_send_their_messages() {
        let rec = bar(Phase::Recording, false);
        let hit = |b: &Bar, x: f32| shot::click(b.view(RADIUS), b.size(), Point::new(x, 26.0));
        let all: Vec<Msg> = (0..rec.size().width as u32)
            .step_by(3)
            .flat_map(|x| hit(&rec, x as f32))
            .collect();
        for want in [Msg::Pause, Msg::Stop, Msg::Discard, Msg::Menu] {
            assert!(all.contains(&want), "{want:?} not reachable: {all:?}");
        }
        let paused = bar(Phase::Paused, false);
        let all: Vec<Msg> = (0..paused.size().width as u32)
            .step_by(3)
            .flat_map(|x| hit(&paused, x as f32))
            .collect();
        assert!(all.contains(&Msg::Resume) && !all.contains(&Msg::Pause));
        let ready = bar(Phase::Ready, false);
        let all: Vec<Msg> = (0..ready.size().width as u32)
            .step_by(3)
            .flat_map(|x| hit(&ready, x as f32))
            .collect();
        assert!(all.contains(&Msg::Record) && all.contains(&Msg::Cancel));
    }

    /// U-A: on the error card the bar's Stop and bin are enabled (they were greyed: nothing on
    /// the bar could clear a card left by a share nobody answered).
    #[test]
    fn u_a_stop_and_the_bin_work_on_the_error_card() {
        let card = bar(Phase::Error(Fault::Refused), false);
        let hit = |b: &Bar, x: f32| shot::click(b.view(RADIUS), b.size(), Point::new(x, 26.0));
        let all: Vec<Msg> = (0..card.size().width as u32)
            .step_by(3)
            .flat_map(|x| hit(&card, x as f32))
            .collect();
        for want in [Msg::Stop, Msg::Discard] {
            assert!(all.contains(&want), "{want:?} not enabled: {all:?}");
        }
        assert!(!all.contains(&Msg::Pause), "Pause stays off");
    }

    /// R02-3: the bar starts at the top centre of the recorded screen, and a
    /// second screen's origin moves it with the screen.
    #[test]
    fn r02_3_the_bar_opens_at_the_top_centre_of_its_screen() {
        use crate::app::windows::bar_spot;
        let b = bar(Phase::Recording, false);
        let screen = Rectangle::new(Point::new(0.0, 0.0), Size::new(1920.0, 1080.0));
        let at = bar_spot(b.size(), screen, 1.0, None, None);
        assert_eq!(at.y, TOP);
        assert!((at.x + b.size().width / 2.0 - 960.0).abs() < 0.51);
        let second = Rectangle::new(Point::new(1920.0, 0.0), Size::new(1280.0, 720.0));
        assert!(
            (bar_spot(b.size(), second, 1.0, None, None).x + b.size().width / 2.0 - 2560.0).abs()
                < 0.51
        );
    }

    /// R02-4: a press on the bar's body starts the window drag.
    #[test]
    fn r02_4_a_press_on_the_body_grabs_the_bar() {
        let b = bar(Phase::Recording, false);
        // the far end of the bar is its quiet readout: nothing there but the body
        let got = shot::click(
            b.view(RADIUS),
            b.size(),
            Point::new(b.size().width - 4.0, 26.0),
        );
        assert!(got.contains(&Msg::Grab), "{got:?}");
    }

    /// R02-5: the device button says what is on: the name, "Mic muted", or the
    /// plain word when nothing is chosen.
    #[test]
    fn r02_5_the_device_button_says_what_is_on() {
        let mut b = bar(Phase::Recording, false);
        assert_eq!(b.device_label(), "Realtek Microphone Array");
        b.muted = true;
        assert_eq!(b.device_label(), "Mic muted");
        b.muted = false;
        b.mic = None;
        assert_eq!(b.device_label(), "Microphone");
    }

    /// R02-6: the device list and the error card grow the window under the bar;
    /// an audio recording's bar is narrower than a video's (no size readout).
    #[test]
    fn r02_6_the_window_grows_for_the_list_and_the_card() {
        let plain = bar(Phase::Recording, false);
        let mut open = plain.clone();
        open.menu = Menu::Audio;
        assert!(open.size().height > plain.size().height + 100.0);
        assert!(bar(Phase::Error(Fault::Mic), false).size().height > plain.size().height + 80.0);
        assert!(bar(Phase::Recording, true).size().width < plain.size().width);
        assert_eq!(bar(Phase::Paused, false).size().width, plain.size().width);
    }

    /// R06-10: the Hide group (area, app, show again) is in the list only for a picture recording
    /// that has not started or is paused; the app item only where windows can be named, the
    /// "show again" item only with a zone; and its rows send their messages.
    #[test]
    fn r06_10_the_hide_group_is_in_the_list_before_record_and_while_paused() {
        let open = |phase, audio| {
            let mut b = bar(phase, audio);
            b.menu = Menu::Hide;
            b
        };
        let mut plain = bar(Phase::Recording, false);
        plain.menu = Menu::Audio;
        assert!(
            plain.hides() && !open(Phase::Ready, true).hides(),
            "Hide while recording; never in audio"
        );
        let ready = open(Phase::Ready, false);
        assert!(ready.hides() && open(Phase::Paused, false).hides());
        let h = |b: &Bar| b.size().height;
        let mut with_app = ready.clone();
        with_app.can_hide_app = true;
        let mut with_zone = with_app.clone();
        with_zone.zones = 1;
        assert!(h(&with_app) > h(&ready) && h(&with_zone) > h(&with_app));
        let reach = |b: &Bar| -> Vec<Msg> {
            let size = b.size();
            (30..size.height as u32)
                .step_by(4)
                .flat_map(|y| {
                    shot::click(b.view(RADIUS), size, Point::new(size.width / 2.0, y as f32))
                })
                .collect()
        };
        let all = reach(&with_zone);
        for want in [Msg::HideArea, Msg::HideApp, Msg::HideClear] {
            assert!(all.contains(&want), "{want:?} not reachable");
        }
        let all = reach(&ready);
        assert!(
            all.contains(&Msg::HideArea)
                && !all.contains(&Msg::HideApp)
                && !all.contains(&Msg::HideClear)
        );
        assert!(
            !reach(&plain).contains(&Msg::HideArea),
            "not while recording"
        );
    }

    /// R06-20: a zone's outline on screen matches its golden, both themes.
    #[test]
    fn r06_20_the_zone_outline_matches_its_golden_images() {
        golden::each_theme(|theme, failed| {
            let file = format!("record-zone-outline-{}", theme.id);
            failed.extend(golden::check(
                "screens",
                &file,
                Size::new(220.0, 120.0),
                &[1.0],
                || crate::shared::kit::recording::zone_outline::<Msg>(8.0),
            ));
        });
    }

    /// R04C-3: pressing anywhere under the bar (open dropdown or card) never grabs the window,
    /// and the silent-microphone card grows the window and sends MicSettings / DismissSilent.
    #[test]
    fn r04c_3_dropdown_press_does_not_grab_and_silent_card_sends_messages() {
        let mut open = bar(Phase::Recording, false);
        open.menu = Menu::Audio;
        let size = open.size();
        // Sweep the entire dropdown area below the bar (y > BAR_H): Msg::Grab must NEVER fire.
        for y in ((parts::BAR_H as u32 + 4)..size.height as u32).step_by(6) {
            let got = shot::click(
                open.view(RADIUS),
                size,
                Point::new(size.width / 2.0, y as f32),
            );
            assert!(
                !got.contains(&Msg::Grab),
                "press at y={y} in dropdown must not grab the bar: {got:?}"
            );
        }

        let plain = bar(Phase::Recording, false);
        let mut silent = plain.clone();
        silent.mic_silent = true;
        assert!(
            silent.size().height > plain.size().height,
            "silent-mic card grows the window"
        );
        let ssize = silent.size();
        let mut msgs = Vec::new();
        for x in (40..ssize.width as u32).step_by(24) {
            for y in ((parts::BAR_H as u32 + 4)..ssize.height as u32).step_by(10) {
                let got = shot::click(silent.view(RADIUS), ssize, Point::new(x as f32, y as f32));
                assert!(
                    !got.contains(&Msg::Grab),
                    "press on silent card must not grab"
                );
                msgs.extend(got);
            }
        }
        assert!(
            msgs.contains(&Msg::MicSettings),
            "MicSettings button missing: {msgs:?}"
        );
        assert!(
            msgs.contains(&Msg::DismissSilent),
            "DismissSilent button missing: {msgs:?}"
        );
    }

    /// U02-2: Mic toggle, PC sound toggle, dedicated Hide button, and Options popover (fps 15/30/60,
    /// cursor on/off, countdown 0/3 s) are all reachable and emit their messages; Hide is out of Audio menu.
    /// U04-2: PC sound tooltip names what it does ("Record PC sound · On/Off · <device>") in EN + AR,
    /// and its icon differs between ON (volume-2) and OFF (volume-x).
    #[test]
    fn u04_2_pc_sound_icon_and_tooltip() {
        let mut b = bar(Phase::Ready, false);
        b.sound = Some("Speakers (Realtek)".into());
        b.sound_on = true;
        assert_eq!(b.sound_tip(), "Record PC sound · On · Speakers (Realtek)");
        b.sound_on = false;
        assert_eq!(b.sound_tip(), "Record PC sound · Off · Speakers (Realtek)");
        {
            let _ar = arabic();
            assert!(b.sound_tip().contains("تسجيل صوت الجهاز"));
        }
        let on_px = shot::render(parts::sound_control(true, 0.0, Msg::ToggleSound), 72, 34);
        let off_px = shot::render(parts::sound_control(false, 0.0, Msg::ToggleSound), 72, 34);
        assert_ne!(on_px, off_px, "ON and OFF PC sound icons must differ");
        // the glyph itself changed (not only the colour): volume-2 when on, volume-x when off
        let glyphs = |on: bool| {
            shot::texts(parts::sound_control(on, 0.0, Msg::ToggleSound))
                .concat()
                .chars()
                .collect::<Vec<_>>()
        };
        assert_eq!(glyphs(true), [Icon::Volume2.glyph()]);
        assert_eq!(glyphs(false), [Icon::VolumeX.glyph()]);
        assert_ne!(Icon::Volume2.glyph(), Icon::VolumeX.glyph());
    }

    #[test]
    fn u02_2_bar_controls_and_options_popover() {
        let ready = bar(Phase::Ready, false);
        let hit = |b: &Bar, x: f32| shot::click(b.view(RADIUS), b.size(), Point::new(x, 26.0));
        let top: Vec<Msg> = (0..ready.size().width as u32)
            .step_by(3)
            .flat_map(|x| hit(&ready, x as f32))
            .collect();
        for want in [
            Msg::Record,
            Msg::Cancel,
            Msg::ToggleMic,
            Msg::Menu,
            Msg::ToggleSound,
            Msg::MenuHide,
            Msg::MenuOptions,
        ] {
            assert!(top.contains(&want), "Ready bar missing {want:?}: {top:?}");
        }
        let mut opts = bar(Phase::Ready, false);
        opts.menu = Menu::Options;
        let size = opts.size();
        let all: Vec<Msg> = (parts::BAR_H as u32 + 4..size.height as u32)
            .step_by(4)
            .flat_map(|y| {
                shot::click(
                    opts.view(RADIUS),
                    size,
                    Point::new(size.width / 2.0, y as f32),
                )
            })
            .collect();
        // R-17: the bar and Settings read ONE list; 24 is no longer offered.
        let offered: Vec<u32> = all
            .iter()
            .filter_map(|m| {
                if let Msg::SetFps(f) = m {
                    Some(*f)
                } else {
                    None
                }
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        assert_eq!(offered, crate::shared::config::FPS_CHOICES.to_vec());
        for want in [
            Msg::SetFps(15),
            Msg::SetFps(30),
            Msg::SetFps(60),
            Msg::SetCursor(true),
            Msg::SetCursor(false),
            Msg::SetCountdown(3),
            Msg::SetCountdown(5),
            Msg::SetCountdown(10),
            Msg::SetCountdown(0),
        ] {
            assert!(
                all.contains(&want),
                "Options popover missing {want:?}: {all:?}"
            );
        }
    }

    /// U-06 (owner): an audio bar has no size / fps pill (nor Hide), before or while it records;
    /// the video bar keeps both.
    #[test]
    fn u06_the_audio_bar_has_no_size_fps_pill() {
        for phase in [Phase::Ready, Phase::Recording, Phase::Paused] {
            let mut audio = Bar::new(true);
            audio.phase = phase;
            let mut video = Bar::new(false);
            video.phase = phase;
            let fps = |b: &Bar| shot::texts(b.view(8.0)).iter().any(|t| t.contains("fps"));
            assert!(!fps(&audio), "{phase:?}: audio shows no fps");
            assert!(fps(&video), "{phase:?}: video keeps it");
        }
    }
    /// M6: a start that failed for its own reason says that reason: disk space, the recording
    /// folder, the encoder and the desktop's refusal are four different cards, and only the last
    /// speaks of the desktop and of allowing screen sharing.
    #[test]
    fn m6_every_start_failure_has_its_own_card() {
        let bar = Bar::new(false);
        let cards: Vec<(&str, String)> = [
            Fault::Refused,
            Fault::DiskLow,
            Fault::TempFolder,
            Fault::Encoder,
        ]
        .into_iter()
        .map(|f| {
            let (head, hint, _) = bar.card_words(f);
            (head, hint)
        })
        .collect();
        let heads: std::collections::HashSet<_> = cards.iter().map(|c| c.0).collect();
        assert_eq!(heads.len(), cards.len(), "{cards:?}");
        for (head, hint) in &cards[1..] {
            assert!(
                !head.contains("desktop") && !hint.contains("screen sharing"),
                "{head}: {hint}"
            );
        }
        assert!(
            cards[1].1.contains("2 GB"),
            "the disk card names the room it needs"
        );
    }

    /// M6 (round 2): the encoder card is plain on every OS (no GStreamer in it unless the note
    /// names the fix), and the disk and folder cards name the drive or folder they mean.
    #[test]
    fn m6_the_cards_are_plain_and_name_their_place() {
        let mut bar = Bar::new(false);
        let (head, hint, _) = bar.card_words(Fault::Encoder);
        assert!(
            !head.contains("GStreamer") && !hint.contains("GStreamer"),
            "{head}: {hint}"
        );
        bar.note = "C:".into();
        for f in [Fault::DiskLow, Fault::TempFolder] {
            let (_, hint, _) = bar.card_words(f);
            assert!(hint.contains("C:") && !hint.contains("{}"), "{f:?}: {hint}");
        }
        // a card that is saving offers nothing to press
        bar.saving = true;
        let (_, hint, fix) = bar.card_words(Fault::WriteFailed);
        assert!(fix.is_none() && hint == t!(export_saving));
    }

    /// L-01: every phase and popover.
    #[test]
    fn l01_the_record_bar_is_readable_in_every_language() {
        let bad = crate::shared::kit::testing::every_language(|| {
            let mut cases = vec![
                bar(Phase::Ready, false),
                bar(Phase::Recording, false),
                bar(Phase::Paused, false),
                bar(Phase::Recording, true),
                bar(Phase::Error(Fault::Mic), false),
                bar(Phase::Error(Fault::Refused), false),
            ];
            for menu in [Menu::Audio, Menu::Hide, Menu::Options] {
                let mut b = bar(Phase::Ready, false);
                (b.menu, b.can_hide_app) = (menu, true);
                cases.push(b);
            }
            (cases.iter())
                .flat_map(|b| {
                    crate::shared::kit::testing::shot::unreadable(|| b.view(RADIUS), b.size())
                })
                .collect()
        });
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// The bar never moves or resizes through the countdown: one slot for Record and 3, 2, 1.
    #[test]
    fn f04_the_bar_keeps_its_width_through_the_countdown() {
        let bad = crate::shared::kit::testing::every_language(|| {
            let mut bad = Vec::new();
            for size in [85, 100, 115, 130] {
                let widths = crate::shared::kit::scale::scoped(size, || {
                    [None, Some(3), Some(2), Some(1)].map(|count| {
                        let mut bar = Bar::new(false);
                        bar.count = count;
                        bar.size().width
                    })
                });
                if widths.iter().any(|w| *w != widths[0]) {
                    bad.push(format!("{size}%: {widths:?}"));
                }
            }
            bad
        });
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// Every group of the bar has its inner height, the readouts too, and the time's slot holds
    /// hours: the bar is the same in every state (F-04, "one regular look").
    #[test]
    fn f04_every_group_of_the_record_bar_has_the_bars_height() {
        use crate::shared::kit::tokens::widget_e::ROOM;
        let bad = crate::shared::kit::testing::every_language(|| {
            let mut bad = Vec::new();
            for percent in [85, 100, 115, 130] {
                crate::shared::kit::scale::scoped(percent, || {
                    let phases = [
                        Phase::Ready,
                        Phase::Recording,
                        Phase::Paused,
                        Phase::Saving,
                        Phase::Error(Fault::Mic),
                    ];
                    for (phase, audio) in phases.iter().flat_map(|p| [(*p, false), (*p, true)]) {
                        let at = bar(phase, audio);
                        let mut long = bar(phase, audio);
                        long.elapsed = Duration::from_secs(3600);
                        let case = format!("{percent}% {phase:?} audio={audio}");
                        let (w, h) = (at.size().width, len(parts::BAR_H));
                        if long.size().width != w {
                            bad.push(format!("{case}: {w} grows to {}", long.size().width));
                        }
                        for b in [&at, &long] {
                            let (groups, low) = shot::low_groups(
                                b.bar(0.0),
                                iced::Size::new(b.size().width, h),
                                len(parts::SIDE) + 2.0 * len(ROOM),
                            );
                            if groups < 2 || !low.is_empty() {
                                bad.push(format!("{case}: {groups} groups {low:?}"));
                            }
                        }
                        // one line, inside its slot
                        let spots = shot::texts_at(long.bar(0.0), Size::new(w, h));
                        let time = spots.iter().find(|(_, t)| t == "1:00:00");
                        if phase != Phase::Ready && time.is_none_or(|(r, _)| r.height > len(24.0)) {
                            bad.push(format!("{case}: the hour wraps {time:?}"));
                        }
                    }
                });
            }
            bad
        });
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// The window of an error card is as tall as the card: its buttons are never squeezed low.
    #[test]
    fn f04_the_error_cards_buttons_are_never_squeezed() {
        let bad = crate::shared::kit::testing::every_language(|| {
            let mut bad = Vec::new();
            for percent in [85, 100, 115, 130] {
                crate::shared::kit::scale::scoped(percent, || {
                    for fault in [Fault::Mic, Fault::Refused] {
                        let b = bar(Phase::Error(fault), false);
                        let room = b.size().height - len(parts::BAR_H) - len(GAP);
                        let card = parts::natural_height(b.error(fault));
                        if card > room {
                            bad.push(format!("{percent}% {fault:?}: {card} in {room}"));
                        }
                    }
                });
            }
            bad
        });
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
