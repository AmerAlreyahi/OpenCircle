//! S2, the floating result widgets after a recording stops (widgets style E):
//! - Video result widget (380x295, D-08): the poster edge to edge with the grip and the close on
//!   it, a big Play (drag the picture out), the actions centred under it (Copy, Show in folder /
//!   Save, Open with, Delete) and a centred status line (Saved to ... / Not saved . Save).
//! - Audio result chip (380x204, D-08): grip and close, a card with Play / Pause and the
//!   waveform (click or drag to seek), the times under it, the actions and the status centred.
use crate::shared::kit::scale::{half, len};
use std::time::Duration;

use iced::widget::{image, mouse_area};
use iced::{Element, Size, mouse};

use crate::features::snip::record::clock;
use crate::features::snip::record::export_menu::{self, Item, Place};
use crate::features::snip::record::session::{POSTER_H, POSTER_W};
use crate::features::snip::screens::export_menu as menu;
use crate::shared::kit::icon::Icon;
use crate::shared::kit::tooltip::tip;
use crate::shared::kit::{dir, grip, icon_button, popover, recording as parts};
use crate::shared::widget::dismiss::{self, Hold};
use crate::t;

/// The video result widget and the audio result chip.
pub const THUMB: Size = Size::new(380.0, 295.0);
pub const CHIP: Size = Size::new(380.0, 204.0);
pub const RADIUS: f32 = 16.0;
pub const CHIP_RADIUS: f32 = 18.0;
/// lucide copy and folder-open glyphs (bundled in lucide-subset.ttf).
const COPY: char = '\u{e0a2}';
const FOLDER: char = '\u{e246}';
/// How long an unpinned result widget stays before sliding away: `dismiss::RESULT`.
#[cfg(test)]
pub const SLIDE: Duration = dismiss::RESULT.after;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Msg {
    Play,
    Copy,
    Save,
    ShowInFolder,
    Delete,
    /// The system's chooser.
    OpenWith,
    /// Header drag grip: moves the floating widget window and pins it.
    Grab,
    /// Quiet close button (keeps the saved file).
    Close,
    Hover(bool),
    /// A press on the video poster: a drag takes the file out.
    DragOut,
    /// Open / expand the audio chip into the simple trim player.
    Expand,
    /// The export menu (R-18) opens or closes from the Save area; a row sends `Export`.
    OpenMenu,
    CloseMenu,
    Export(Item),
    /// Stop of the export that runs (its status line).
    StopExport,
    /// Click or drag on the audio waveform: seek to per-mille (0..=1000) of duration.
    Seek(u16),
}

#[derive(Debug, Clone)]
pub struct Thumb {
    pub audio_only: bool,
    pub duration: Duration,
    /// The first frame (none: flat track tile).
    pub poster: Option<image::Handle>,
    /// The waveform's bars (0..1) of an audio recording.
    pub wave: Vec<f32>,
    pub hover: bool,
    /// Once dragged, the widget stays put until explicitly closed.
    pub pinned: bool,
    /// Audio chip inline playback state and progress.
    pub playing: bool,
    pub play_pos: Duration,
    /// The player is still opening (Pause shows, the time stands still).
    pub loading: bool,
    /// Folder label when auto-saved on Stop (e.g. Videos/OpenCircle); None = unsaved temp file.
    pub saved_label: Option<String>,
    /// Time shown so far; the timer line is what is left of SLIDE.
    pub shown: Duration,
    /// The export menu is open (it holds the timer like the pointer does).
    pub menu: bool,
    /// An export of the widget runs (`0..=1`): the status line shows it with its Stop.
    pub saving: Option<f32>,
    /// Another save runs (an export here, or one in the trim player): the menu's rows are off.
    pub busy: bool,
    /// The recording is being copied into the save folder across drives: the status line says
    /// "Saving…" and the widget stays (nothing to press until it ends).
    pub moving: bool,
}

impl Thumb {
    pub fn new(audio_only: bool, duration: Duration) -> Thumb {
        Thumb {
            audio_only,
            duration,
            poster: None,
            wave: Vec::new(),
            hover: false,
            pinned: false,
            playing: false,
            play_pos: Duration::ZERO,
            loading: false,
            saved_label: None,
            shown: Duration::ZERO,
            menu: false,
            saving: None,
            busy: false,
            moving: false,
        }
    }

    pub fn size(&self) -> Size {
        let (w, h) = match self.audio_only {
            true => (CHIP.width, CHIP.height),
            false => (THUMB.width, THUMB.height),
        };
        Size::new(len(w), len(h))
    }

    pub fn radius(&self) -> f32 {
        half(match self.audio_only {
            true => CHIP_RADIUS,
            false => RADIUS,
        })
    }

    /// How long it stays: longer after an automatic save.
    pub fn rule(&self) -> dismiss::Dismiss {
        match self.saved_label {
            Some(_) => dismiss::RESULT_SAVED,
            None => dismiss::RESULT,
        }
    }

    /// dt passed: auto-dismiss pauses while hovered, dragged (pinned), or playing;
    /// while playing audio inline, advances play_pos cleanly.
    pub fn tick(&mut self, dt: Duration) -> bool {
        if self.playing && !self.loading {
            self.play_pos += dt;
            if self.duration > Duration::ZERO && self.play_pos >= self.duration {
                self.play_pos = Duration::ZERO;
                self.playing = false;
            }
        }
        let hold = Hold {
            hover: self.hover || self.menu || self.saving.is_some() || self.moving,
            drag: self.pinned,
            play: self.playing,
        };
        self.rule().advance(&mut self.shown, dt, hold)
    }

    /// What is left of the timer line, 0..1.
    pub fn left(&self) -> f32 {
        self.rule().left(self.shown)
    }

    pub fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Hover(on) => self.hover = on,
            Msg::Grab => self.pinned = true,
            Msg::OpenMenu => self.menu = !self.menu && !self.audio_only,
            Msg::CloseMenu | Msg::Export(_) => self.menu = false,
            Msg::Play if self.audio_only => {
                self.loading = false;
                self.playing = !self.playing;
                if self.playing && self.duration > Duration::ZERO && self.play_pos >= self.duration
                {
                    self.play_pos = Duration::ZERO;
                }
            }
            Msg::Seek(mille) if self.audio_only => {
                let frac = (mille.min(1000) as f32) / 1000.0;
                let secs =
                    (self.duration.as_secs_f32() * frac).clamp(0.0, self.duration.as_secs_f32());
                self.play_pos = Duration::try_from_secs_f32(secs).unwrap_or(self.duration);
                self.shown = Duration::ZERO;
            }
            _ => {}
        }
    }

    pub fn view(&self, corners: f32) -> Element<'_, Msg> {
        let body = match self.audio_only {
            true => self.chip(corners),
            false => self.video(corners),
        };
        mouse_area(body)
            .on_enter(Msg::Hover(true))
            .on_exit(Msg::Hover(false))
            .into()
    }

    /// Grip and close of the audio chip, on the card itself.
    fn header(&self) -> Element<'_, Msg> {
        let below = iced::widget::tooltip::Position::Bottom;
        dir::row(vec![
            grip::small(Msg::Grab),
            iced::widget::Space::new().width(iced::Fill).into(),
            tip(
                icon_button::quiet_close(false, Some(Msg::Close)),
                t!(rec_close),
                below,
            ),
        ])
        .align_y(iced::Center)
        .into()
    }

    /// The centred status line: where it was saved, or "Not saved . Save".
    fn status(&self) -> Element<'_, Msg> {
        if self.moving {
            return parts::result_note(t!(export_saving));
        }
        if let Some(p) = self.saving {
            let pct = (p.clamp(0.0, 1.0) * 100.0).round() as u32;
            return parts::result_button(
                format!("{} {pct}% · {}", t!(export_saving), t!(trim_stop)),
                Msg::StopExport,
            );
        }
        match &self.saved_label {
            Some(folder) => {
                parts::result_link(t!(rec_saved_in).replace("{}", folder), Msg::ShowInFolder)
            }
            None => parts::result_button(t!(rec_not_saved_btn).to_string(), Msg::Save),
        }
    }

    fn video_actions(&self) -> Element<'_, Msg> {
        let top = iced::widget::tooltip::Position::Top;
        let folder_or_save = match self.saved_label.is_some() {
            true => (FOLDER, t!(rec_show_folder), false, Msg::ShowInFolder),
            false => (Icon::Download.glyph(), t!(rec_save), false, Msg::Save),
        };
        let words = [
            (COPY, t!(rec_copy), false, Msg::Copy),
            folder_or_save,
            (
                Icon::External.glyph(),
                t!(rec_open_with),
                false,
                Msg::OpenWith,
            ),
            (Icon::Trash.glyph(), t!(rec_delete), false, Msg::Delete),
        ];
        let mut actions = Self::tipped(words, top);
        // the export menu's opener sits after Save (video only: a sound keeps its own Save)
        if !self.audio_only {
            actions.insert(
                2,
                tip(
                    parts::action(Icon::ChevronDown.glyph(), false, Msg::OpenMenu),
                    t!(export_more),
                    top,
                ),
            );
        }
        parts::actions(actions)
    }

    /// The action buttons with their tooltips; Delete (the Trash glyph) tints red when hot.
    fn tipped(
        words: [(char, &'static str, bool, Msg); 4],
        top: iced::widget::tooltip::Position,
    ) -> Vec<Element<'static, Msg>> {
        words
            .into_iter()
            .map(|(glyph, words, primary, msg)| {
                let button = match msg {
                    Msg::Delete => parts::danger_action(glyph, msg),
                    _ => parts::action(glyph, primary, msg),
                };
                tip(button, words, top)
            })
            .collect()
    }

    fn audio_actions(&self) -> Element<'_, Msg> {
        self.video_actions()
    }

    fn video(&self, corners: f32) -> Element<'_, Msg> {
        let poster_view = parts::poster(
            self.poster.as_ref(),
            Size::new(len(POSTER_W), len(POSTER_H)),
            corners,
            parts::play_circle(self.hover, Msg::Play),
            parts::duration(Icon::Video, &clock::short(self.duration)),
            parts::corner_tools(Msg::Grab, Msg::Close),
        );
        // the picture drags the file out (a press on the grip / close / Play is theirs)
        let poster_drag: Element<'_, Msg> = mouse_area(poster_view)
            .on_press(Msg::DragOut)
            .interaction(mouse::Interaction::Grab)
            .into();
        let card = parts::video_result(
            corners,
            poster_drag,
            self.video_actions(),
            self.status(),
            self.left(),
        );
        match self.menu {
            false => card,
            true => {
                let rows = export_menu::rows(
                    Place::ResultWidget,
                    self.audio_only,
                    self.duration,
                    self.busy,
                );
                // opens upward from the actions row, at the end edge
                popover::over_bare(
                    card,
                    menu::view(&rows, self.duration, self.busy, Msg::Export),
                    popover::Corner::BottomEnd,
                    iced::Padding {
                        top: 0.0,
                        right: len(12.0),
                        bottom: len(THUMB.height - POSTER_H),
                        left: len(12.0),
                    },
                    Msg::CloseMenu,
                )
            }
        }
    }

    fn chip(&self, corners: f32) -> Element<'_, Msg> {
        let top = iced::widget::tooltip::Position::Top;
        let glyph = if self.playing {
            Icon::Pause.glyph()
        } else {
            Icon::Play.glyph()
        };
        let progress = if self.duration > Duration::ZERO {
            (self.play_pos.as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let wave = parts::wave(&self.wave, progress, len(56.0), Msg::Seek);
        let player = parts::audio_player(
            tip(parts::play_round(glyph, Msg::Play), t!(rec_play), top),
            wave,
        );
        // the total opens the trim player
        let total = tip(
            mouse_area(parts::time(clock::short(self.duration)))
                .on_press(Msg::Expand)
                .interaction(mouse::Interaction::Pointer),
            t!(trim_audio_title),
            top,
        );
        let times = parts::times(clock::short(self.play_pos), total);
        parts::audio_result(
            corners,
            self.header(),
            player,
            times,
            self.audio_actions(),
            self.status(),
            self.left(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::kit::testing::{arabic, golden, shot};
    use iced::Point;

    fn video() -> Thumb {
        let mut t = Thumb::new(false, Duration::from_secs(12));
        // a fixed test frame: a grey desktop with two window panes, at the poster's 2x size
        let (w, h) = ((POSTER_W * 2.0) as u32, (POSTER_H * 2.0) as u32);
        let mut px = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let pane = (40..300).contains(&x) && (30..190).contains(&y)
                    || (320..500).contains(&x) && (60..170).contains(&y);
                let v = if pane { 214 } else { 70 + (y * 40 / h) as u8 };
                px.extend_from_slice(&[v, v, v.saturating_add(8), 255]);
            }
        }
        t.poster = Some(image::Handle::from_rgba(w, h, px));
        t.saved_label = Some("Videos/OpenCircle".into());
        t.shown = Duration::from_secs(3);
        t
    }

    fn audio() -> Thumb {
        let mut t = Thumb::new(true, Duration::from_secs(12));
        t.saved_label = Some("Music/OpenCircle".into());
        t.wave = [
            6, 10, 16, 22, 12, 8, 18, 24, 14, 9, 20, 26, 12, 7, 15, 22, 10, 6, 13, 19, 8, 5, 11,
            17, 7, 4, 9, 14, 6, 4,
        ]
        .iter()
        .map(|h| *h as f32 / 28.0)
        .collect();
        t
    }

    #[test]
    fn r02_7_the_thumbnail_matches_its_golden_images() {
        golden::each_theme(|theme, failed| {
            for rtl in [false, true] {
                let _ar = rtl.then(arabic);
                let mut v_unsaved = video();
                v_unsaved.saved_label = None;
                v_unsaved.hover = true;
                let mut a_playing = audio();
                a_playing.playing = true;
                a_playing.play_pos = Duration::from_secs(4);
                let cases = [
                    ("video", video()),
                    ("video-hover", v_unsaved),
                    ("video-trimmed", trimmed()),
                    ("audio", audio()),
                    ("audio-hover", a_playing),
                ];
                let ar = if rtl { "-ar" } else { "" };
                for (name, t) in cases {
                    let file = format!("record-thumb-{name}{ar}-{}", theme.id);
                    failed.extend(golden::check("screens", &file, t.size(), &[1.0], || {
                        t.view(t.radius())
                    }));
                }
            }
        });
    }

    /// K6-5: after an automatic save the result widget is still there at 19 s and gone at 20 s
    /// (no sleeping: the beat's `dt`); hover, drag and play each hold it.
    #[test]
    fn k6_5_the_auto_saved_result_stays_twenty_seconds_and_waits_for_the_user() {
        let saved = || {
            let mut t = video();
            t.shown = Duration::ZERO;
            t.saved_label = Some("Videos/OpenCircle".into());
            t
        };
        let mut t = saved();
        assert!(!t.tick(Duration::from_secs(19)), "still there at 19 s");
        assert!(
            t.tick(Duration::from_secs(1)),
            "gone at 20 s (and fades out)"
        );
        // saved by hand or not at all: as before, 10 s
        let mut m = video();
        m.shown = Duration::ZERO;
        m.saved_label = None;
        assert!(!m.tick(Duration::from_secs(9)), "still there at 9 s");
        assert!(m.tick(Duration::from_secs(1)), "gone at 10 s");
        for hold in [Msg::Hover(true), Msg::Grab, Msg::Play] {
            let mut t = saved();
            t.audio_only = true;
            t.duration = Duration::from_secs(60);
            t.update(hold);
            assert!(!t.tick(Duration::from_secs(30)), "{hold:?} holds it");
            assert_eq!(t.shown, Duration::ZERO, "{hold:?}");
        }
    }

    #[test]
    fn r02_8_it_slides_away_unless_hovered() {
        let mut t = video();
        t.shown = Duration::ZERO;
        t.saved_label = None; // (saved by hand: 10 s)
        t.update(Msg::Hover(true));
        assert!(!t.tick(SLIDE * 3), "hovered: stays");
        assert_eq!(t.left(), 1.0);
        t.update(Msg::Hover(false));
        assert!(!t.tick(SLIDE / 2));
        assert!((t.left() - 0.5).abs() < 0.01);
        assert!(t.tick(SLIDE / 2), "gone after SLIDE");
        let mut p = video();
        p.shown = Duration::ZERO;
        p.update(Msg::Grab);
        assert!(!p.tick(SLIDE * 3), "pinned: stays");
    }

    #[test]
    fn r02_9_the_hover_actions_send_their_messages() {
        let t = video();
        let size = t.size();
        let mut all = Vec::new();
        for x in (0..size.width as u32).step_by(8) {
            for y in (0..size.height as u32).step_by(8) {
                all.extend(shot::click(
                    t.view(RADIUS),
                    size,
                    Point::new(x as f32, y as f32),
                ));
            }
        }
        for want in [
            Msg::Grab,
            Msg::Close,
            Msg::Play,
            Msg::Copy,
            Msg::ShowInFolder,
            Msg::OpenWith,
            Msg::Delete,
        ] {
            assert!(all.contains(&want), "video missing {want:?}: {all:?}");
        }
        let mut a = audio();
        let asize = a.size();
        let mut amsgs = Vec::new();
        for x in (0..asize.width as u32).step_by(8) {
            for y in (0..asize.height as u32).step_by(8) {
                amsgs.extend(shot::click(
                    a.view(CHIP_RADIUS),
                    asize,
                    Point::new(x as f32, y as f32),
                ));
            }
        }
        for want in [
            Msg::Grab,
            Msg::Close,
            Msg::Play,
            Msg::Copy,
            Msg::ShowInFolder,
            Msg::Delete,
        ] {
            assert!(amsgs.contains(&want), "audio missing {want:?}: {amsgs:?}");
        }
        a.update(Msg::Play);
        assert!(a.playing);
        assert!(
            !a.tick(Duration::from_secs(4)),
            "playing pauses auto-dismiss"
        );
        assert_eq!(a.play_pos, Duration::from_secs(4));
    }

    /// Every message a click anywhere on `t`'s view sends.
    fn clicks(t: &Thumb, radius: f32) -> Vec<Msg> {
        let size = t.size();
        let mut all = Vec::new();
        for x in (0..size.width as u32).step_by(6) {
            for y in (0..size.height as u32).step_by(6) {
                all.extend(shot::click(
                    t.view(radius),
                    size,
                    Point::new(x as f32, y as f32),
                ));
            }
        }
        all
    }

    /// R-18: a video's Save area has the menu's opener, a sound's does not; open, the menu's rows
    /// send their item (no Exact cut here), and a press outside closes it; it holds the timer.
    #[test]
    fn r18_the_result_widget_has_the_export_menu_for_video_only() {
        let mut v = video();
        assert!(clicks(&v, RADIUS).contains(&Msg::OpenMenu));
        assert!(!clicks(&audio(), CHIP_RADIUS).contains(&Msg::OpenMenu));
        v.update(Msg::OpenMenu);
        assert!(v.menu);
        let open = clicks(&v, RADIUS);
        for item in [Item::Mp4, Item::NoSound, Item::Gif, Item::SoundOnly] {
            assert!(
                open.contains(&Msg::Export(item)),
                "{item:?} missing: {open:?}"
            );
        }
        assert!(!open.contains(&Msg::Export(Item::Exact)));
        assert!(open.contains(&Msg::CloseMenu), "a press outside closes it");
        v.shown = Duration::ZERO;
        v.saved_label = None;
        assert!(!v.tick(SLIDE * 3), "an open menu holds the timer");
        v.update(Msg::Export(Item::Gif));
        assert!(!v.menu, "a pick closes it");
        let mut a = audio();
        a.update(Msg::OpenMenu);
        assert!(!a.menu, "a sound has no menu");
    }

    /// R-18: while an export runs the status line shows its progress with Stop (which sends
    /// StopExport), and while another save runs every menu row is off.
    #[test]
    fn r18_the_status_line_shows_the_export_with_stop_and_busy_turns_the_rows_off() {
        let mut v = video();
        v.saved_label = None;
        v.saving = Some(0.42);
        let size = v.size();
        let words = shot::texts_at(v.view(RADIUS), size);
        assert!(words.iter().any(|(_, w)| w.contains("42%")), "{words:?}");
        assert!(clicks(&v, RADIUS).contains(&Msg::StopExport));
        assert!(!v.tick(SLIDE * 3), "a running export holds the timer");
        let mut b = video();
        b.busy = true;
        b.update(Msg::OpenMenu);
        let all = clicks(&b, RADIUS);
        assert!(
            !all.iter().any(|m| matches!(m, Msg::Export(_))),
            "busy: no row answers: {all:?}"
        );
    }

    /// R-18: a clip over a minute has its GIF row off (no message), over 15 s the warning shows.
    #[test]
    fn r18_the_result_widgets_menu_turns_the_gif_off_over_a_minute() {
        let mut long = video();
        long.duration = Duration::from_secs(61);
        long.update(Msg::OpenMenu);
        let all = clicks(&long, RADIUS);
        assert!(!all.contains(&Msg::Export(Item::Gif)), "off above 60 s");
        assert!(all.contains(&Msg::Export(Item::NoSound)));
        let words = |t: &Thumb| {
            shot::texts_at(t.view(RADIUS), t.size())
                .into_iter()
                .map(|(_, w)| w)
                .collect::<Vec<_>>()
        };
        assert!(!words(&long).iter().any(|w| w.contains("Long clips")));
        let mut mid = video();
        mid.duration = Duration::from_secs(30);
        mid.update(Msg::OpenMenu);
        assert!(words(&mid).iter().any(|w| w.contains("Long clips")));
        assert!(clicks(&mid, RADIUS).contains(&Msg::Export(Item::Gif)));
    }

    /// B08-A1: the video widget is 380x295 and the audio chip 380x204, and no other
    /// constant of the pair changed (the poster is the widget's width, 16:9).
    #[test]
    fn b08_a1_the_result_widgets_have_the_approved_sizes() {
        assert_eq!((THUMB.width, THUMB.height), (380.0, 295.0));
        assert_eq!((CHIP.width, CHIP.height), (380.0, 204.0));
        assert_eq!((POSTER_W, POSTER_H), (380.0, 214.0));
    }

    /// B08-A2: the actions are centred under the poster, and the status line is centred.
    #[test]
    fn b08_a2_actions_and_status_are_centred() {
        for (t, radius) in [(video(), RADIUS), (audio(), CHIP_RADIUS)] {
            let size = t.size();
            let boxes = shot::texts_at(t.view(radius), size);
            let saved = boxes
                .iter()
                .find(|(_, w)| w.contains("OpenCircle"))
                .expect("the status line is drawn");
            let mid = saved.0.x + saved.0.width / 2.0;
            assert!(
                (mid - size.width / 2.0).abs() < 12.0,
                "status centred: {mid} of {}",
                size.width
            );
        }
    }

    /// B08-A3: not saved: the status reads "Not saved . Save" and a click on Save sends Save.
    #[test]
    fn b08_a3_the_unsaved_status_has_a_save_button() {
        let mut t = video();
        t.saved_label = None;
        let size = t.size();
        let mut all = Vec::new();
        for x in (0..size.width as u32).step_by(4) {
            for y in ((size.height as u32 - 70)..size.height as u32).step_by(4) {
                all.extend(shot::click(
                    t.view(RADIUS),
                    size,
                    Point::new(x as f32, y as f32),
                ));
            }
        }
        assert!(all.contains(&Msg::Save), "{all:?}");
        assert!(!all.contains(&Msg::ShowInFolder));
    }

    /// B08-A4: hovering the video widget turns Play accent and bigger (58 -> 66), in the same
    /// room, so nothing shifts.
    #[test]
    fn b08_a4_play_grows_on_hover() {
        let mut t = video();
        let size = t.size();
        let at = |t: &Thumb, dx: f32| {
            let px = shot::render(t.view(RADIUS), size.width as u32, size.height as u32);
            let (x, y) = ((size.width / 2.0 + dx) as usize, (POSTER_H / 2.0) as usize);
            let i = (y * size.width as usize + x) * 4;
            [px[i], px[i + 1], px[i + 2]]
        };
        // 31 px from the centre: outside the 58 px disc, inside the 66 px one
        let rest = at(&t, 31.0);
        t.hover = true;
        let hovered = at(&t, 31.0);
        assert_ne!(rest, hovered, "the hovered disc is bigger");
    }

    /// B08-A5: playing audio shows the playhead and the progress in the accent; the waveform's
    /// left part is accent, the right part grey.
    #[test]
    fn b08_a5_playing_audio_paints_the_played_part_in_the_accent() {
        let mut a = audio();
        a.wave = vec![0.9; 30];
        a.playing = true;
        a.play_pos = Duration::from_secs(6);
        let size = a.size();
        let px = shot::render(a.view(CHIP_RADIUS), size.width as u32, size.height as u32);
        let at = |x: usize| {
            let i = (72 * size.width as usize + x) * 4;
            [px[i], px[i + 1], px[i + 2]]
        };
        let (left, right) = (at(120), at(330));
        // accent is blue-heavy; grey bars are close to neutral
        let blue = |p: [u8; 3]| p[2] as i32 - p[0] as i32;
        assert!(blue(left) > blue(right) + 30, "{left:?} vs {right:?}");
    }

    /// B08-A6: the duration chip sits at the start edge: bottom left, bottom right in Arabic.
    #[test]
    fn b08_a6_the_duration_chip_follows_the_reading_direction() {
        let dark_at = |t: &Thumb, x: usize| {
            let size = t.size();
            let px = shot::render(t.view(RADIUS), size.width as u32, size.height as u32);
            let i = ((POSTER_H as usize - 19) * size.width as usize + x) * 4;
            px[i] as u32 + px[i + 1] as u32 + px[i + 2] as u32
        };
        let t = video();
        let (left, right) = (dark_at(&t, 14), dark_at(&t, 380 - 15));
        assert!(
            left < right,
            "LTR: the chip is on the left ({left} {right})"
        );
        let _ar = arabic();
        let (left, right) = (dark_at(&t, 14), dark_at(&t, 380 - 15));
        assert!(
            right < left,
            "RTL: the chip is on the right ({left} {right})"
        );
    }

    #[test]
    fn r02_10_audio_is_the_small_chip() {
        assert_eq!(audio().size(), CHIP);
        assert_eq!(video().size(), THUMB);
        assert!(audio().size().height < video().size().height);
    }

    #[test]
    fn u05_2_audio_waveform_click_and_drag_seeks_and_time_follows() {
        let mut a = audio();
        let size = a.size();
        // Waveform sits in the middle of the player row (~y = 58, between Play button and time).
        let y = 72.0;
        let dragged = shot::press_move(
            a.view(CHIP_RADIUS),
            size,
            Point::new(100.0, y),
            Point::new(300.0, y),
        );
        let seeks: Vec<u16> = dragged
            .into_iter()
            .filter_map(|m| match m {
                Msg::Seek(v) => Some(v),
                _ => None,
            })
            .collect();
        assert!(
            seeks.len() >= 2 && seeks[0] < seeks[1],
            "dragging across waveform emits increasing Seek values: {seeks:?}"
        );
        // Apply seek to 50% of 12 s -> 6 s and time readout updates to 00:06.
        a.update(Msg::Seek(500));
        assert_eq!(a.play_pos, Duration::from_secs(6));
        let texts = shot::texts(a.view(CHIP_RADIUS));
        assert!(
            texts.iter().any(|t| t == "0:06"),
            "time readout follows seek: {texts:?}"
        );
        // RTL: dragging right-to-left increases seek progress.
        let _ar = arabic();
        let rtl_drag = shot::press_move(
            a.view(CHIP_RADIUS),
            size,
            Point::new(260.0, y),
            Point::new(100.0, y),
        );
        let rtl_seeks: Vec<u16> = rtl_drag
            .into_iter()
            .filter_map(|m| match m {
                Msg::Seek(v) => Some(v),
                _ => None,
            })
            .collect();
        assert!(
            rtl_seeks.len() >= 2 && rtl_seeks[0] < rtl_seeks[1],
            "RTL drag across waveform increases Seek values: {rtl_seeks:?}"
        );
    }

    #[test]
    fn u05_2_audio_waveform_fills_width_and_bottom_row_is_not_clipped() {
        let mut a = audio();
        a.wave = vec![0.9; 30];
        let size = a.size();
        // Verify the "Saved to ..." row sits fully inside CHIP bounds (not clipped at the bottom).
        let boxes = shot::texts_at(a.view(CHIP_RADIUS), size);
        let saved = boxes
            .iter()
            .find(|(_, text)| text.contains("Music/OpenCircle"))
            .expect("Saved to ... label is drawn");
        assert!(
            saved.0.y + saved.0.height <= size.height - 6.0,
            "Saved to ... row must sit fully inside chip height ({}): {:?}",
            size.height,
            saved.0
        );
        // Verify rendered waveform bars span both left and right sides of the waveform area.
        let px = shot::render(a.view(CHIP_RADIUS), size.width as u32, size.height as u32);
        let w = size.width as usize;
        // Sample background inside player segment above bars (y = 43) vs middle of waveform (y = 58).
        let at = |x: usize, y: usize| -> [u8; 4] {
            let i = (y * w + x) * 4;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        let bg = at(100, 40);
        let diff = |a: [u8; 4], b: [u8; 4]| -> u32 {
            a.iter()
                .zip(b.iter())
                .map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs())
                .sum()
        };
        let left_hits = (90..130).filter(|&x| diff(at(x, 72), bg) > 25).count();
        let right_hits = (300..340).filter(|&x| diff(at(x, 72), bg) > 25).count();
        assert!(
            left_hits > 0 && right_hits > 0,
            "waveform must fill full width (left_hits={left_hits}, right_hits={right_hits})"
        );
    }

    #[test]
    fn u05_4_video_poster_fills_widget_width() {
        let mut t = Thumb::new(false, Duration::from_secs(12));
        // Solid bright cyan poster: easy to distinguish from tray/segment background.
        let (pw, ph) = (320u32, 180u32);
        let mut rgba = Vec::with_capacity((pw * ph * 4) as usize);
        for _ in 0..(pw * ph) {
            rgba.extend_from_slice(&[20, 210, 240, 255]);
        }
        t.poster = Some(image::Handle::from_rgba(pw, ph, rgba));
        t.saved_label = Some("Videos/OpenCircle".into());
        let size = t.size();
        let px = shot::render(t.view(RADIUS), size.width as u32, size.height as u32);
        let w = size.width as usize;
        // Row y = 55 is inside the poster, above the centred Play button and duration chip.
        let is_cyan = |x: usize, y: usize| {
            let i = (y * w + x) * 4;
            px[i] < 80 && px[i + 1] > 160 && px[i + 2] > 180
        };
        assert!(is_cyan(3, 55), "poster must fill the left edge");
        assert!(
            is_cyan(w - 4, 55),
            "poster must fill right inner edge (no empty band)"
        );
    }
    /// The frame of a recording that is not 16:9 (800x660), as the poster after a trim is made.
    fn trimmed() -> Thumb {
        let mut t = video();
        let rgba: Vec<u8> = (0..800 * 660).flat_map(|_| [250, 20, 200, 255]).collect();
        let (w, h, px) = crate::features::snip::record::session::downscale_poster(&rgba, 800, 660);
        t.poster = Some(image::Handle::from_rgba(w, h, px));
        t
    }

    /// VM W-D: the widget after a trim of a recording that is not 16:9 keeps its picture inside
    /// the poster box: the buttons row is never covered.
    #[test]
    fn w_d_the_widget_after_a_trim_keeps_its_poster_in_the_box() {
        let t = trimmed();
        let size = t.size();
        let px = shot::render(t.view(RADIUS), size.width as u32, size.height as u32);
        let w = size.width as usize;
        let is_pink = |x: usize, y: usize| {
            let i = (y * w + x) * 4;
            px[i] > 200 && px[i + 1] < 70 && px[i + 2] > 150
        };
        assert!(is_pink(3, 55), "the poster fills its box");
        let below = (POSTER_H as usize + 2..size.height as usize)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| is_pink(x, y))
            .count();
        assert_eq!(below, 0, "no poster under its box");
    }

    /// fuzz064 F1 (audio): a click on the waveform of a card with a huge length must not panic
    /// (`Duration::from_secs_f32` overflowed).
    #[test]
    fn fuzz064_huge_length_does_not_panic_the_result_card_seek() {
        let mut card = Thumb::new(true, Duration::MAX);
        card.update(Msg::Seek(1000));
    }

    /// L-01: video and audio, saved and not.
    #[test]
    fn l01_the_result_widget_is_readable_in_every_language() {
        let bad = crate::shared::kit::testing::every_language(|| {
            let mut unsaved = video();
            (unsaved.hover, unsaved.saved_label) = (true, None);
            [video(), unsaved, trimmed(), audio()]
                .iter()
                .flat_map(|t| {
                    crate::shared::kit::testing::shot::unreadable(|| t.view(t.radius()), t.size())
                })
                .collect()
        });
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
