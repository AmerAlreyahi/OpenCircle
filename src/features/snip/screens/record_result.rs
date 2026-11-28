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
pub const THUMB: Size = Size::new(284.0, 226.0);
pub const CHIP: Size = Size::new(324.0, 128.0);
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
            Msg::Seek(mille) if self.audio_only => {
                let frac = (mille.min(1000) as f32) / 1000.0;
                let secs =
                    (self.duration.as_secs_f32() * frac).clamp(0.0, self.duration.as_secs_f32());
                self.play_pos = Duration::from_secs_f32(secs);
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
        let progress = if self.duration > Duration::ZERO {
            (self.play_pos.as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let time_str = if self.playing || self.play_pos > Duration::ZERO {
            clock::short(self.play_pos)
        } else {
            clock::short(self.duration)
        };
        let wave = parts::wave(&self.wave, progress, Msg::Seek);
        let time_btn = tip(
            mouse_area(parts::time(time_str))
                .on_press(Msg::Expand)
                .interaction(mouse::Interaction::Pointer),
            t!(trim_audio_title),
            top,
        );
        let player = parts::audio_player(
            tip(parts::action(glyph, true, Msg::Play), t!(rec_play), top),
            wave,
            time_btn,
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

    #[test]
    fn u05_2_audio_waveform_click_and_drag_seeks_and_time_follows() {
        let mut a = audio();
        let size = a.size();
        // Waveform sits in the middle of the player row (~y = 58, between Play button and time).
        let y = 58.0;
        let dragged = shot::press_move(
            a.view(CHIP_RADIUS),
            size,
            Point::new(90.0, y),
            Point::new(220.0, y),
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
            Point::new(220.0, y),
            Point::new(90.0, y),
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
        let bg = at(60, 42);
        let diff = |a: [u8; 4], b: [u8; 4]| -> u32 {
            a.iter()
                .zip(b.iter())
                .map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs())
                .sum()
        };
        let left_hits = (60..100).filter(|&x| diff(at(x, 58), bg) > 25).count();
        let right_hits = (220..260).filter(|&x| diff(at(x, 58), bg) > 25).count();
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
        assert!(is_cyan(12, 55), "poster must fill left inner edge");
        assert!(
            is_cyan(w - 13, 55),
            "poster must fill right inner edge (no empty band)"
        );
    }
}
