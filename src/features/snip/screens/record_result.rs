//! S2, the floating result widgets after a recording stops (widgets style E):
//! - Video result widget (284x214): draggable header grip + quiet close, poster with centred
//!   Play button + drag-out, always-visible raised action segment (Copy, Show in folder /
//!   Save, Open with, Delete), and clickable save-location footer.
//! - Audio result chip (324x114): draggable header grip + quiet close, raised inline Play/Pause
//!   + progress waveform + time readout, and footer with save link + actions.
use std::time::Duration;

use iced::widget::{image, mouse_area};
use iced::{Element, Size, mouse};

use crate::features::snip::record::clock;
use crate::features::snip::record::session::{POSTER_H, POSTER_W};
use crate::shared::kit::icon::Icon;
use crate::shared::kit::tooltip::tip;
use crate::shared::kit::{grip, icon_button, recording as parts};
use crate::t;

/// The video result widget and the audio result chip.
pub const THUMB: Size = Size::new(284.0, 214.0);
pub const CHIP: Size = Size::new(324.0, 114.0);
pub const RADIUS: f32 = 16.0;
pub const CHIP_RADIUS: f32 = 18.0;
/// lucide copy and folder-open glyphs (bundled in lucide-subset.ttf).
const COPY: char = '\u{e0a2}';
const FOLDER: char = '\u{e246}';
/// How long an unpinned result widget stays before sliding away.
pub const SLIDE: Duration = Duration::from_secs(10);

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
        }
    }

    pub fn size(&self) -> Size {
        match self.audio_only {
            true => CHIP,
            false => THUMB,
        }
    }

    pub fn radius(&self) -> f32 {
        match self.audio_only {
            true => CHIP_RADIUS,
            false => RADIUS,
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
        if !self.hover && !self.pinned && !self.playing {
            self.shown += dt;
        }
        self.shown >= SLIDE
    }

    /// What is left of the timer line, 0..1.
    pub fn left(&self) -> f32 {
        (1.0 - self.shown.as_secs_f32() / SLIDE.as_secs_f32()).clamp(0.0, 1.0)
    }

    pub fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Hover(on) => self.hover = on,
            Msg::Grab => self.pinned = true,
            Msg::Play if self.audio_only => {
                self.loading = false;
                self.playing = !self.playing;
                if self.playing && self.duration > Duration::ZERO && self.play_pos >= self.duration
                {
                    self.play_pos = Duration::ZERO;
                }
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

    fn header(&self) -> Element<'_, Msg> {
        let below = iced::widget::tooltip::Position::Bottom;
        parts::result_header(
            grip::small(Msg::Grab),
            tip(
                icon_button::quiet_close(false, Some(Msg::Close)),
                t!(rec_close),
                below,
            ),
        )
    }

    fn save_link(&self) -> Element<'_, Msg> {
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
        let items = words
            .into_iter()
            .map(|(glyph, words, primary, msg)| tip(parts::action(glyph, primary, msg), words, top))
            .collect();
        parts::actions(items)
    }

    fn audio_actions(&self) -> Element<'_, Msg> {
        let top = iced::widget::tooltip::Position::Top;
        let folder_or_save = match self.saved_label.is_some() {
            true => (FOLDER, t!(rec_show_folder), false, Msg::ShowInFolder),
            false => (Icon::Download.glyph(), t!(rec_save), false, Msg::Save),
        };
        let words = [
            (COPY, t!(rec_copy), false, Msg::Copy),
            folder_or_save,
            (Icon::Trash.glyph(), t!(rec_delete), false, Msg::Delete),
        ];
        let items = words
            .into_iter()
            .map(|(glyph, words, primary, msg)| tip(parts::action(glyph, primary, msg), words, top))
            .collect();
        parts::actions(items)
    }

    fn video(&self, corners: f32) -> Element<'_, Msg> {
        let poster_view = parts::poster(
            self.poster.as_ref(),
            Size::new(POSTER_W, POSTER_H),
            parts::play_circle(Msg::Play),
            parts::duration(Icon::Video, &clock::short(self.duration)),
        );
        let poster_drag: Element<'_, Msg> = mouse_area(poster_view)
            .on_press(Msg::DragOut)
            .interaction(mouse::Interaction::Grab)
            .into();
        let footer = parts::result_footer(self.save_link(), None);
        parts::video_result(
            corners,
            self.header(),
            poster_drag,
            self.video_actions(),
            footer,
            self.left(),
        )
    }

    fn chip(&self, corners: f32) -> Element<'_, Msg> {
        let top = iced::widget::tooltip::Position::Top;
        let glyph = if self.playing {
            Icon::Pause.glyph()
        } else {
            Icon::Play.glyph()
        };
        let played = if self.duration > Duration::ZERO && !self.wave.is_empty() {
            let frac = (self.play_pos.as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0);
            ((frac * self.wave.len() as f32).round() as usize).min(self.wave.len())
        } else {
            0
        };
        let time_str = if self.playing || self.play_pos > Duration::ZERO {
            clock::short(self.play_pos)
        } else {
            clock::short(self.duration)
        };
        let wave = tip(
            mouse_area(parts::wave(&self.wave, played))
                .on_press(Msg::Expand)
                .interaction(mouse::Interaction::Pointer),
            t!(trim_audio_title),
            top,
        );
        let player = parts::audio_player(
            tip(parts::action(glyph, true, Msg::Play), t!(rec_play), top),
            wave,
            parts::time(time_str),
        );
        let footer = parts::result_footer(self.save_link(), Some(self.audio_actions()));
        parts::audio_result(corners, self.header(), player, footer, self.left())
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
                let mut a_playing = audio();
                a_playing.playing = true;
                a_playing.play_pos = Duration::from_secs(4);
                let cases = [
                    ("video", video()),
                    ("video-hover", v_unsaved),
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

    #[test]
    fn r02_8_it_slides_away_unless_hovered() {
        let mut t = video();
        t.shown = Duration::ZERO;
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

    #[test]
    fn r02_10_audio_is_the_small_chip() {
        assert_eq!(audio().size(), CHIP);
        assert_eq!(video().size(), THUMB);
        assert!(audio().size().height < video().size().height);
    }
}
