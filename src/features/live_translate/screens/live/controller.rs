//! The live translate mini-controller (Circle to Search's floating controller):
//! the one small, draggable widget of live mode, at the bottom right of the
//! layer's monitor (the layer shows nothing else; errors and the first-run
//! note are its notice line). It takes clicks (the layer
//! doesn't) and, on Windows, is excluded from capture like the layer. The
//! language picker (source → target, `features/translate/screens/language_picker.rs`), Pause / Resume, Hide
//! (collapses to a dot), Stop; and, when the languages' models are missing,
//! the download question (live mode never steps without them). This file is
//! its state and view (kit parts only: the widget surface, the grip, the
//! language picker's openers and list, `.oc-btn`s); `live_layer` owns the
//! window.
use crate::shared::app_language::{S, fmt};
use crate::t;
use iced::widget::{column, container, row};
use iced::{Center, Element, Fill, Size};

use crate::features::ask_ai::screens::ai_chat::note;
use crate::features::translate::screens::language_picker::{self as picker, Picker};
use crate::shared::kit::button::{label, pill as word_pill, regular_round_in};
use crate::shared::kit::dir;
use crate::shared::kit::grip::{self, grip};
use crate::shared::kit::progress;
use crate::shared::kit::scale::len;
use crate::shared::kit::surface::{Material, hanging, segment, segment_row};
use crate::shared::kit::text::error;
use crate::shared::kit::tokens::{Role, radius, space};
use crate::shared::widget::scale;

/// The window's corners (`rounded-2xl`) and the room inside its edge (`p-2`).
pub const RADIUS: f32 = radius::WINDOW;
const PAD: f32 = 8.0;
/// Button cells (one width per kind, consistency rule) and the drag grip.
const CHIP_WIDTH: f32 = 76.0;
/// Room beside a button's word in its cell.
const CELL_PAD: f32 = 8.0;
const GRIP_WIDTH: f32 = grip::SIZE.width;
/// What opens above the controls (the picker's list, the question): as wide
/// as the controls without the grip.
/// The minimised controller.
const DOT: f32 = 28.0;
/// The download question under the controls: two lines, then the buttons.
const ASK_TEXT: f32 = 40.0;
/// The one-line notice (an error, the first-run note) above the controls.
const NOTICE_HEIGHT: f32 = 24.0;
/// Longest notice shown (one line).
const NOTICE_CHARS: usize = 64;

/// What opens above the controls, as wide as the controls without the grip, and the download
/// question's height (both from the scaled parts).
/// A button's cell: the design's width, wider when a longer language's word needs it.
fn chip_w() -> f32 {
    let role = crate::shared::kit::tokens::Role::CONTROL;
    let face = crate::shared::kit::text::font(role);
    let size = crate::shared::kit::text::size(role);
    [
        t!(lc_resume),
        t!(lc_pause),
        t!(lc_hide),
        t!(chat_stop),
        t!(md_download),
        t!(c_cancel),
    ]
    .iter()
    .map(|w| {
        // the button's own padding is 8 px at every widget size
        let pad = len(CELL_PAD).max(CELL_PAD);
        (crate::shared::kit::text::width(w, size, face) + 2.0 * pad).ceil()
    })
    .fold(len(CHIP_WIDTH), f32::max)
}

/// The two groups and the gap between them: the pickers, then Pause / Hide / Stop.
fn list_width() -> f32 {
    picker::scaled::width()
        + 3.0 * chip_w()
        + 2.0 * picker::scaled::spacing()
        + 2.0 * picker::scaled::seg_extra()
        + len(space::GAP)
}

/// A group's height: the controls' one height.
fn group_h() -> f32 {
    picker::scaled::chip().height + picker::scaled::seg_extra()
}
fn ask_height() -> f32 {
    picker::scaled::spacing()
        + len(ASK_TEXT)
        + picker::scaled::spacing()
        + picker::scaled::chip().height
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Pressed on the grip: move the window with the pointer.
    Drag,
    /// The language picker.
    Picker(picker::Msg),
    Pause,
    Minimise,
    Restore,
    Stop,
    /// The download question's Download.
    Download,
}

/// What the layer must do after a message.
#[derive(Debug, PartialEq)]
pub enum Out {
    Drag,
    Stop,
    /// The user agreed to the download.
    Download,
}

/// Models the languages need are missing: what to download, and how it goes.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    /// "the text-recognition model (about 40 MB)".
    pub what: String,
    /// Downloading, 0..=1.
    pub progress: Option<f32>,
    /// The last attempt failed.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Controller {
    /// The source and target languages (start as the config's).
    pub picker: Picker,
    pub paused: bool,
    pub minimised: bool,
    /// The download question (live mode doesn't step while it is up).
    pub ask: Option<Ask>,
    /// One line about the layer: the last step's error, or the first-run note.
    pub notice: Option<String>,
}

impl Controller {
    pub fn new(source: &str, target: &str, offline: bool) -> Controller {
        Controller {
            picker: Picker::new(source, target, offline),
            paused: false,
            minimised: false,
            ask: None,
            notice: None,
        }
    }

    /// Sets the notice, cut to one line.
    pub fn set_notice(&mut self, text: Option<String>) {
        self.notice = text.map(|t| match t.chars().count() > NOTICE_CHARS {
            true => t.chars().take(NOTICE_CHARS - 1).chain(['…']).collect(),
            false => t,
        });
    }

    /// Asks before downloading `what` ("English → Arabic offline
    /// translation") of `bytes`.
    pub fn ask(&mut self, what: &str, bytes: u64) {
        let mb = bytes.div_ceil(10_000_000) * 10;
        self.picker.close();
        self.minimised = false;
        self.ask = Some(Ask {
            what: fmt(S::lc_about, &[&what, &mb]),
            progress: None,
            error: None,
        });
    }

    pub fn update(&mut self, msg: Msg) -> Option<Out> {
        match msg {
            Msg::Drag => return Some(Out::Drag),
            Msg::Stop => return Some(Out::Stop),
            Msg::Download => match &mut self.ask {
                Some(ask) if ask.progress.is_none() => {
                    ask.progress = Some(0.0);
                    ask.error = None;
                    return Some(Out::Download);
                }
                _ => {}
            },
            Msg::Picker(msg) => {
                self.picker.update(msg);
            }
            Msg::Pause => self.paused = !self.paused,
            Msg::Minimise => {
                self.minimised = true;
                self.picker.close();
            }
            Msg::Restore => self.minimised = false,
        }
        None
    }

    /// The window's size for what it shows now (logical px).
    pub fn size(&self) -> Size {
        scale::sized(|| self.size_sized())
    }

    fn size_sized(&self) -> Size {
        if self.minimised {
            return Size::new(len(DOT), len(DOT));
        }
        let pad = 2.0 * len(PAD);
        let mut below = match (&self.ask, self.picker.is_open()) {
            (Some(_), _) => ask_height(),
            (None, true) => picker::scaled::spacing() + picker::scaled::list().height,
            (None, false) => 0.0,
        };
        if self.notice.is_some() {
            below += picker::scaled::spacing() + len(NOTICE_HEIGHT);
        }
        Size::new(
            len(GRIP_WIDTH) + len(space::GAP) + list_width() + pad,
            group_h() + below + pad,
        )
    }

    pub fn view<'a>(&'a self) -> Element<'a, Msg> {
        crate::shared::kit::glass::over_system(|| scale::drawn(scale::sized(|| self.view_sized())))
    }

    fn view_sized<'a>(&'a self) -> Element<'a, Msg> {
        if self.minimised {
            return crate::shared::kit::button::dot(len(DOT), Msg::Restore);
        }
        let pause = match self.paused {
            true => t!(lc_resume),
            false => t!(lc_pause),
        };
        let button = |name, msg| regular_round_in(name, chip_w(), msg);
        let controls = dir::row([
            container(grip(Msg::Drag)).center_y(group_h()).into(),
            segment(self.picker.chips().map(Msg::Picker)).into(),
            segment_row([
                button(pause, Msg::Pause),
                button(t!(lc_hide), Msg::Minimise),
                button(t!(chat_stop), Msg::Stop),
            ]),
        ])
        .spacing(len(space::GAP))
        .align_y(Center);
        // The window grows upward from the controls (it sits at the bottom of
        // the screen), so what opens goes above them.
        let mut body = column![].spacing(picker::scaled::spacing());
        let width = list_width();
        let indent = |e: Element<'a, Msg>| {
            // past the grip, on whichever side it is
            let past = len(GRIP_WIDTH) + len(space::GAP);
            let pad = iced::Padding::ZERO;
            container(e).padding(match dir::rtl() {
                true => pad.right(past),
                false => pad.left(past),
            })
        };
        if let Some(ask) = &self.ask {
            body = body.push(indent(ask_view(ask, width)));
        } else if let Some(list) = self.picker.list() {
            body = body.push(indent(list.map(Msg::Picker)));
        }
        if let Some(notice) = &self.notice {
            let line = container(note(notice.clone()))
                .center_y(len(NOTICE_HEIGHT))
                .width(width)
                .clip(true);
            body = body.push(indent(line.into()));
        }
        let body = body.push(controls);
        let size = self.size();
        hanging(Material::Tray, RADIUS, body)
            .padding(len(PAD))
            .width(size.width)
            .height(size.height)
            .into()
    }
}

/// A button (`.oc-btn`) centred in a `chip_w` cell.
fn cell<'a>(name: &'a str, msg: Msg) -> Element<'a, Msg> {
    container(word_pill(label(name), Some(msg)))
        .center_x(chip_w())
        .center_y(picker::scaled::chip().height)
        .into()
}

/// The download question: what and how big, then Download and Cancel (=
/// Stop), or the progress.
fn ask_view(ask: &Ask, width: f32) -> Element<'static, Msg> {
    let line: Element<'static, Msg> = match &ask.error {
        Some(e) => error(Role::NOTE, fmt(S::lc_failed, &[e])).into(),
        None => note(fmt(S::lc_needs, &[&ask.what])).into(),
    };
    let below: Element<'static, Msg> = match ask.progress {
        Some(done) => container(progress::bar(done))
            .center_y(picker::scaled::chip().height)
            .into(),
        None => row![
            cell(t!(md_download), Msg::Download),
            cell(t!(c_cancel), Msg::Stop)
        ]
        .spacing(picker::scaled::spacing())
        .into(),
    };
    column![container(line).height(len(ASK_TEXT)).width(Fill), below]
        .spacing(picker::scaled::spacing())
        .width(width)
        .into()
}

/// Paints `rect` (x, y, w, h; clipped to the frame) black in an RGBA capture:
/// where a capture shows the controller (X11), live mode never reads its labels.
pub fn mask(rgba: &mut [u8], width: u32, height: u32, rect: [u32; 4]) {
    let [x, y, w, h] = rect;
    let (x0, x1) = (x.min(width), x.saturating_add(w).min(width));
    for row in y.min(height)..y.saturating_add(h).min(height) {
        let start = (row * width + x0) as usize * 4;
        let end = (row * width + x1) as usize * 4;
        if let Some(px) = rgba.get_mut(start..end) {
            px.as_chunks_mut::<4>().0.fill([0, 0, 0, 255]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::translate::screens::language_picker::Side;

    fn open(c: &mut Controller, side: Side) {
        c.update(Msg::Picker(picker::Msg::Open(side)));
    }

    #[test]
    fn pause_hide_and_stop() {
        let mut c = Controller::new("auto", "ar", false);
        assert_eq!(c.picker.label(), "Auto → AR");
        let full = c.size();
        assert_eq!(c.update(Msg::Pause), None);
        assert!(c.paused);
        assert_eq!(c.update(Msg::Pause), None);
        assert!(!c.paused, "Pause again = Resume");
        // Hide: a dot, and the list closes with it
        open(&mut c, Side::Target);
        c.update(Msg::Minimise);
        assert!(c.minimised && !c.picker.is_open());
        assert_eq!(c.size(), Size::new(DOT, DOT));
        c.update(Msg::Restore);
        assert_eq!(c.size(), full);
        assert_eq!(c.update(Msg::Drag), Some(Out::Drag));
        assert_eq!(c.update(Msg::Stop), Some(Out::Stop));
    }

    /// The picker in the controller; PNGs of it closed and open (headless
    /// renderer, `OPENCIRCLE_RENDER_DIR=<dir>`).
    #[test]
    fn the_language_picker_switches_source_and_target() {
        let mut c = Controller::new("auto", "ar", false);
        let closed = c.size();
        crate::shared::kit::testing::shot::save("live-controller", c.view(), closed);
        open(&mut c, Side::Target);
        assert!(c.size().height > closed.height, "the list needs room");
        assert_eq!(c.size().width, closed.width, "never wider");
        let texts = crate::shared::kit::testing::shot::texts(c.view());
        assert!(texts.iter().any(|t| t == "English"), "{texts:?}");
        let arabic = texts.iter().filter(|t| *t == "Arabic").count();
        assert_eq!(arabic, 3, "the chip, the list's current and A–Z: {texts:?}");
        let size = c.size();
        let px = crate::shared::kit::testing::shot::save("live-controller-picker", c.view(), size);
        assert!(px.chunks(4).any(|p| p != &px[..4]), "something drawn");
        c.update(Msg::Picker(picker::Msg::Query("fren".into())));
        crate::shared::kit::testing::shot::save("live-controller-search", c.view(), size);
        c.update(Msg::Picker(picker::Msg::First));
        assert_eq!(c.picker.target, "fr");
        assert_eq!(c.picker.label(), "Auto → FR");
        assert_eq!(c.size(), closed);
        open(&mut c, Side::Source);
        c.update(Msg::Picker(picker::Msg::Pick("ja".into())));
        assert_eq!(c.picker.label(), "JA → FR");
        // the view builds in every state
        c.update(Msg::Minimise);
        let _ = c.view();
    }

    /// The window is exactly what it shows: drawn in a bigger canvas, the
    /// surface's border is the last row / column of `size()`, and nothing
    /// is drawn past it (closed, list open, notice, download question, dot).
    #[test]
    fn the_window_is_exactly_the_size_of_what_is_visible() {
        let mut c = Controller::new("auto", "ar", false);
        let mut states = vec![("closed", c.clone())];
        c.update(Msg::Picker(picker::Msg::Open(Side::Target)));
        states.push(("list", c.clone()));
        c.set_notice(Some("x".repeat(500)));
        assert!(c.notice.as_ref().unwrap().chars().count() <= NOTICE_CHARS);
        states.push(("list+notice", c.clone()));
        c.picker.close();
        states.push(("notice", c.clone()));
        c.ask("the model", 40_000_000);
        states.push(("ask", c.clone()));
        c.minimised = true;
        c.notice = None;
        states.push(("dot", c.clone()));
        let bg = crate::shared::kit::themes::c().bg;
        let bg = [bg.r, bg.g, bg.b, bg.a].map(|v| (v * 255.0).round() as u8);
        for (name, c) in states {
            let size = c.size();
            let (w, h) = (size.width as u32 + 40, size.height as u32 + 40);
            let px = crate::shared::kit::testing::shot::render(c.view(), w, h);
            let at = |x: u32, y: u32| px[((y * w + x) * 4) as usize..][..4].to_vec();
            let (sw, sh) = (size.width as u32, size.height as u32);
            let (mx, my) = (sw / 2, sh / 2);
            if name != "dot" {
                assert_ne!(at(sw - 1, my), bg, "{name}: right edge");
                assert_ne!(at(mx, sh - 1), bg, "{name}: bottom edge");
            }
            for d in 2..20 {
                assert_eq!(at(sw - 1 + d, my), bg, "{name}: empty box right");
                assert_eq!(at(mx, sh - 1 + d), bg, "{name}: empty box below");
            }
        }
    }

    #[test]
    fn mask_blanks_only_its_rect_and_clips() {
        let mut rgba = vec![9; 4 * 3 * 4];
        mask(&mut rgba, 4, 3, [2, 1, 10, 10]);
        let black = |x: usize, y: usize| rgba[(y * 4 + x) * 4..][..4] == [0, 0, 0, 255];
        assert!(black(2, 1) && black(3, 2));
        assert!(!black(1, 1) && !black(2, 0));
        mask(&mut rgba, 4, 3, [9, 9, 2, 2]); // off the frame: nothing
    }

    /// The controller closed, with the target list open, with a notice, and
    /// asking for its download, in Sapphire and Daylight.
    #[test]
    fn every_controller_state_matches_its_golden_image() {
        use crate::shared::kit::testing::golden;
        let mut c = Controller::new("auto", "ar", true);
        let mut states = vec![("closed", c.clone())];
        open(&mut c, Side::Target);
        states.push(("list", c.clone()));
        c.picker.close();
        c.set_notice(Some("Nothing to translate on this screen yet.".into()));
        states.push(("notice", c.clone()));
        c.notice = None;
        c.ask("English → Arabic local translation", 117_600_822);
        states.push(("ask", c.clone()));
        golden::each_theme(|theme, failed| {
            for (name, c) in &states {
                let file = format!("live-controller-{name}-{}", theme.id);
                failed.extend(golden::check("screens", &file, c.size(), &[1.0], || {
                    c.view()
                }));
            }
        });
    }

    /// L-01: its buttons grow with their words.
    #[test]
    fn l01_the_controller_is_readable_in_every_language() {
        use crate::shared::config::WidgetSize::{L, M, S, Xl};
        let bad = crate::shared::kit::testing::every_language(|| {
            let mut bad = Vec::new();
            for size in [S, M, L, Xl] {
                crate::shared::widget::scale::with(size, || {
                    let mut c = Controller::new("auto", "ar", true);
                    let mut found =
                        crate::shared::kit::testing::shot::unreadable(|| c.view(), c.size());
                    c.ask("English", 117_600_822);
                    found.extend(crate::shared::kit::testing::shot::unreadable(
                        || c.view(),
                        c.size(),
                    ));
                    bad.extend(found.into_iter().map(|f| format!("{size:?} {f}")));
                });
            }
            bad
        });
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// F-04: the controller's two groups (the pickers, Pause / Hide / Stop) have the bar's one
    /// height, in every state, language and Widget size.
    #[test]
    fn f04_every_group_of_the_controller_has_one_height() {
        use crate::shared::config::WidgetSize::{L, M, S, Xl};
        use crate::shared::kit::testing::shot;
        let bad = crate::shared::kit::testing::every_language(|| {
            let mut bad = Vec::new();
            for size in [S, M, L, Xl] {
                crate::shared::widget::scale::with(size, || {
                    let c = Controller::new("auto", "ar", true);
                    let mut paused = c.clone();
                    paused.paused = true;
                    paused.set_notice(Some("x".into()));
                    let mut list = c.clone();
                    open(&mut list, Side::Target);
                    for (name, c) in [("closed", c), ("paused", paused), ("list", list)] {
                        let groups = shot::containers(
                            c.view(),
                            c.size(),
                            crate::shared::kit::surface::GROUP,
                        );
                        let [a, b] = groups[..] else {
                            bad.push(format!("{size:?} {name}: {} groups", groups.len()));
                            continue;
                        };
                        // (either order: the bar is mirrored in Arabic)
                        let apart = a.x + a.width <= b.x || b.x + b.width <= a.x;
                        if a.height != b.height || !apart {
                            bad.push(format!("{size:?} {name}: {a:?} {b:?}"));
                        }
                        if groups.iter().any(|g| g.x + g.width > c.size().width) {
                            bad.push(format!("{size:?} {name}: cut at the end {groups:?}"));
                        }
                    }
                });
            }
            bad
        });
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
