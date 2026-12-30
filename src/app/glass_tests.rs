//! Glass over the overlay (G-02): what a dragged widget draws, its golden images, and by hand the
//! owner's sheets and the timings.
use std::path::PathBuf;
use std::time::Instant;

use iced::widget::{image, pin, stack, tooltip};
use iced::{Element, Point, Rectangle, Size, Vector, window};

use super::App;
use super::frame_times::{Drawn, frames, report};
use super::tests::{drag, open_app, settle_bar, snipping_on};
use crate::app::message::Message;
use crate::features::ask_ai::screens::ai_chat::{self, AiChat};
use crate::features::snip::annotate::{Menu, Message as E, Tool};
use crate::features::snip::screens::snip_toolbar::toolbar;
use crate::features::translate::screens::pill;
use crate::shared::kit::glass::{self, Pieces};
use crate::shared::kit::panel_frame::{Drag, Event};
use crate::shared::kit::surface::Join;
use crate::shared::kit::testing::{golden, shot};
use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE, THEMES, Theme};

/// The snipped area, on a 1920 px wide screen.
const AREA: Rectangle = Rectangle {
    x: 420.0,
    y: 330.0,
    width: 1080.0,
    height: 420.0,
};

/// Snip over `picture` (`w` x `h` px at `scale`), an area picked, the arrow chosen, all still.
fn snipped(picture: image::Handle, (w, h): (u32, u32), scale: f32) -> App {
    let size = Size::new(w as f32 / scale, h as f32 / scale);
    let mut app = snipping_on(w, h, AREA);
    app.set_frame(picture, scale, Point::ORIGIN, size);
    let k = size.width / 1920.0;
    app.select(Rectangle::new(
        Point::new(AREA.x * k, AREA.y * k),
        AREA.size() * k,
    ));
    let crop = app.crop().unwrap();
    let _ = app.snip_routed(crop, true, false);
    let _ = app.on_snip_toolbar(E::Tool(Tool::Arrow));
    app.o.edit.as_mut().unwrap().annotator.studio_hint = false;
    settle_bar(&mut app);
    app
}

/// The Snip toolbar held by its grip and moved a step each frame.
fn dragged(app: &mut App, n: u32, pixels: bool) -> Vec<Drawn> {
    let at = app.bar_at();
    frames(app, n, pixels, |app, i, now| {
        if i == 0 {
            let _ = app.on_snip_toolbar(E::Grab);
            let _ = app.update(Message::BarMoved(at));
        }
        let by = Vector::new(6.0 * i as f32, -5.0 * i as f32);
        let _ = app.update(Message::BarMoved(at + by));
        let _ = app.update(Message::Frame(now));
    })
}

/// The AI chat open over `picture` with a long answer on it, drawn by the overlay (as on Wayland
/// and for Snip's quick question: elsewhere it has a window of its own).
fn chatting(picture: image::Handle, (w, h): (u32, u32), scale: f32) -> App {
    let size = Size::new(w as f32 / scale, h as f32 / scale);
    let mut app = open_app(w, h, scale);
    app.can_hide = false;
    app.set_frame(picture, scale, Point::ORIGIN, size);
    let k = size.width / 1920.0;
    let at = |x: f32, y: f32| Point::new(x * k, y * k);
    drag(&mut app, at(100.0, 100.0), at(400.0, 300.0), false);
    let _ = app.update(Message::Run(&crate::features::ask_ai::ask::ACTION));
    let id = app.o.ai_chat.as_ref().unwrap().0;
    app.o.ai_chat = Some((id, ai_chat::tests::long_chat(false)));
    settle_bar(&mut app);
    app
}

/// The chat moved by its header, or resized by its inner edge, a step each frame.
fn chat_dragged(app: &mut App, how: Drag, n: u32, pixels: bool) -> Vec<Drawn> {
    let id = app.o.ai_chat.as_ref().unwrap().0;
    let from = app.chat_card_at().position(); // (docked at the right)
    frames(app, n, pixels, |app, i, _| {
        if i == 0 {
            let grab = Event::Grab(how);
            let _ = app.update(Message::AiChat(id, ai_chat::Msg::Card(grab)));
            let _ = app.update(Message::CardMoved(from));
        }
        let by = Vector::new(-7.0 * i as f32, 2.0 * i as f32);
        let _ = app.update(Message::CardMoved(from + by));
    })
}

/// A page of dark lines on a warm ground, a dark side and three colour fields.
fn page(w: u32, h: u32) -> image::Handle {
    let rgba: Vec<u8> = (0..h)
        .flat_map(|y| {
            (0..w).flat_map(move |x| {
                let dark = x < w * 2 / 5;
                let field = (y / 90) % 3 == 1 && (x / 170) % 4 != 3;
                let line = y % 24 < 9 && (x / 7 + y / 24) % 5 != 0;
                match (dark, field, line) {
                    (true, true, _) => [150, 70, 30, 255],
                    (true, false, _) => [16, 20, (24 + x % 60) as u8, 255],
                    (_, true, _) => match (x / 170) % 3 {
                        0 => [246, 183, 60, 255],
                        1 => [47, 126, 216, 255],
                        _ => [42, 165, 119, 255],
                    },
                    (.., true) => [60, 66, 80, 255],
                    _ => [252, 251, 248, 255],
                }
            })
        })
        .collect();
    image::Handle::from_rgba(w, h, rgba)
}

/// A dragged glass toolbar redraws only round itself, and what it draws is the frame drawn afresh.
#[test]
fn a_dragged_glass_toolbar_leaves_no_trail() {
    // (the options row at rest: the drag is what is checked)
    let _still = shot::still();
    glass::set(Some(Pieces::Groups));
    let (w, h) = (1920, 1080);
    let mut app = snipped(page(w, h), (w, h), 1.0);
    let drawn = dragged(&mut app, 8, true);
    for (i, d) in drawn.iter().enumerate() {
        let area: f32 = d.damage.iter().map(|r| r.width * r.height).sum();
        let share = area / (w * h) as f32;
        assert!(share < 0.2, "frame {i}: {share} of the screen redrawn");
    }
    let whole = frames(&mut app, 1, true, |_, _, _| {}).remove(0).rgba;
    let last = &drawn.last().unwrap().rgba;
    let off = last.iter().zip(&whole).filter(|(a, b)| a.abs_diff(**b) > 2);
    assert_eq!(off.count(), 0, "the redrawn frame is the frame");
    glass::set(None);
}

/// The glass chat, too: moved (drawn a little bigger while held) and resized.
#[test]
fn a_dragged_glass_chat_leaves_no_trail() {
    // (its content at rest: the drag is what is checked)
    let _still = shot::still();
    glass::set(Some(Pieces::Groups));
    let (w, h) = (1280, 720);
    for how in [Drag::Move, Drag::Resize] {
        let mut app = chatting(page(w, h), (w, h), 1.0);
        let made = glass::made();
        let drawn = chat_dragged(&mut app, how, 6, true);
        assert!(glass::made() >= made + 6, "a patch per place");
        assert!(drawn.iter().all(|d| !d.damage.is_empty()), "it moves");
        let whole = frames(&mut app, 1, true, |_, _, _| {}).remove(0).rgba;
        let last = &drawn.last().unwrap().rgba;
        let off = last.iter().zip(&whole).filter(|(a, b)| a.abs_diff(**b) > 2);
        assert_eq!(off.count(), 0, "the redrawn frame is the frame");
    }
    glass::set(None);
}

/// Another theme (Settings) recolours an open bar at its next frame.
#[test]
fn a_new_theme_recolours_an_open_bar() {
    glass::set(Some(Pieces::Groups));
    let (w, h) = (1280, 720);
    let mut app = open_app(w, h, 1.0);
    settle_bar(&mut app);
    let at = app.bar_at() + Vector::new(app.dock_size().width / 2.0, 3.0);
    let i = (at.y as usize * w as usize + at.x as usize) * 4;
    let drawn = frames(&mut app, 2, true, |_, i, _| {
        themes::set(if i < 2 { &SAPPHIRE } else { &themes::ROSE });
    });
    let shown = |f: usize| [0, 1, 2].map(|c| drawn[f].rgba[i + c]);
    let (before, after) = (shown(0), shown(1));
    assert!(after[0] > before[0] + 6, "{before:?} -> {after:?}");
    assert!(!drawn[1].damage.is_empty());
    glass::set(None);
    themes::set(&SAPPHIRE);
}

/// The parts of a composed scene.
struct Parts {
    main: App,
    snip: App,
    pill: pill::Session,
}

impl Parts {
    fn new(size: (u32, u32)) -> Parts {
        let ground = image::Handle::from_rgba(size.0, size.1, {
            [128, 128, 128, 255].repeat((size.0 * size.1) as usize)
        });
        let mut main = open_app(size.0, size.1, 1.0);
        settle_bar(&mut main);
        let (mut pill, _) = pill::Session::start(
            ground.clone(),
            [0, 0, size.0, size.1],
            1.0,
            main.cache.clone(),
            true,
            0,
        );
        pill.show(ground.clone());
        let snip = snipped(ground, size, 1.0);
        Parts { main, snip, pill }
    }

    /// The Snip toolbar (its tools' panel `open`), its options row and the main bar over
    /// `picture`, each centred at its height, as the overlay builds them; the translate pill with
    /// `pill`, at its own place moved down.
    fn view(
        &self,
        picture: &image::Handle,
        size: Size,
        scale: f32,
        [pill, snip, row, main]: [Option<f32>; 4],
    ) -> Element<'_, ()> {
        let backdrop = glass::Backdrop {
            window: self.main.overlay,
            pictures: vec![(picture.clone(), Rectangle::with_size(size))],
            scale,
            dim: 0.0,
            clear: None,
            glow: None,
        };
        let shown = image(picture.clone())
            .width(size.width)
            .height(size.height)
            .filter_method(image::FilterMethod::Nearest);
        let centred = |w: f32| ((size.width - w) / 2.0).round();
        let view = glass::build(|| {
            let mut all = stack![shown];
            if let Some(y) = pill {
                let at = Rectangle::new(Point::ORIGIN, Size::new(400.0, 300.0));
                let layer = self.pill.view(size, at, false).map(drop);
                let down = Point::new(0.0, y - pill::view::PILL_TOP);
                all = all.push(pin(layer).position(down));
            }
            let e = &self.snip.o.edit.as_ref().unwrap().annotator;
            if let Some(y) = snip {
                let bar = toolbar::size_for(e);
                let at = Rectangle::new(Point::new(centred(bar.width), y), bar);
                let below = tooltip::Position::Bottom;
                let (bar, panel) = toolbar::view_at(e, at, below, below, Join::None);
                all = all.push(pin(bar.map(drop)).position(at.position()));
                all = all.extend(panel.map(|p| p.map(drop)));
            }
            if let Some(y) = row {
                let row =
                    toolbar::options_row_tips(e, size.width, tooltip::Position::Bottom, Join::None)
                        .expect("the arrow has options");
                let row = iced::widget::container(row.map(drop)).center_x(size.width);
                all = all.push(pin(row).position(Point::new(0.0, y)));
            }
            if let Some(y) = main {
                let at = Point::new(centred(self.main.dock_size().width), y);
                all = all.push(pin(self.main.bottom_bar().map(drop)).position(at));
            }
            all
        });
        glass::behind(backdrop, view.into())
    }
}

/// The bars in glass: groups and one piece, English and Arabic, dark and light.
#[test]
fn the_glass_bars_match_their_golden_images() {
    let size = Size::new(1000.0, 300.0);
    let picture = page(1000, 300);
    let mut failed = Vec::new();
    for (pieces, kind) in [(Pieces::Groups, "groups"), (Pieces::One, "one")] {
        for ar in [false, true] {
            let _ar = ar.then(crate::shared::kit::testing::arabic);
            let lang = if ar { "ar" } else { "en" };
            for theme in [&SAPPHIRE, &DAYLIGHT] {
                themes::set(theme);
                glass::set(Some(pieces));
                let parts = Parts::new((1000, 600));
                let name = format!("glass-bars-{kind}-{lang}-{}", theme.id);
                let at = [Some(20.0), Some(90.0), Some(154.0), Some(226.0)];
                failed.extend(golden::check("screens", &name, size, &[1.0], || {
                    parts.view(&picture, size, 1.0, at)
                }));
            }
        }
    }
    glass::set(None);
    themes::set(&SAPPHIRE);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The Snip bar on glass: its switch is a group of its own, and in one piece has no fill either.
#[test]
fn the_snip_bar_is_one_piece_too() {
    use crate::features::snip::screens::{capture_widget, pick::Mode};
    let bar = capture_widget::size();
    let size = Size::new(bar.width + 40.0, bar.height + 60.0);
    let mut failed = Vec::new();
    for (pieces, kind) in [(Pieces::Groups, "groups"), (Pieces::One, "one")] {
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            themes::set(theme);
            glass::set(Some(pieces));
            let picture = page(size.width as u32, size.height as u32);
            let window = window::Id::unique();
            let name = format!("glass-snip-bar-{kind}-{}", theme.id);
            failed.extend(golden::check("screens", &name, size, &[1.0], || {
                let backdrop = glass::Backdrop {
                    window,
                    pictures: vec![(picture.clone(), Rectangle::with_size(size))],
                    scale: 1.0,
                    dim: 0.0,
                    clear: None,
                    glow: None,
                };
                let send = capture_widget::Send {
                    grab: (),
                    close: (),
                    record: (),
                };
                let view = glass::build(|| {
                    let bar = capture_widget::view(Mode::Picture, send, |_| ());
                    stack![
                        image(picture.clone()).width(size.width).height(size.height),
                        pin(bar).position(Point::new(20.0, 20.0)),
                    ]
                });
                glass::behind(backdrop, view.into())
            }));
        }
    }
    glass::set(None);
    themes::set(&SAPPHIRE);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// One piece closes the gaps, and what the app says a bar's size is stays what it draws.
#[test]
fn one_piece_closes_the_gaps() {
    let widths = |pieces: Option<Pieces>| {
        glass::set(pieces);
        let parts = Parts::new((1200, 720));
        let e = &parts.snip.o.edit.as_ref().unwrap().annotator;
        let said = [
            toolbar::size_for(e).width,
            crate::features::translate::screens::language_picker::scaled::pill().width,
        ];
        let below = tooltip::Position::Bottom;
        let at = Rectangle::with_size(toolbar::size_for(e));
        let (bar, _) = glass::build(|| toolbar::view_at(e, at, below, below, Join::None));
        let drawn = shot::right_edge(bar, Size::new(1200.0, 100.0));
        assert!((drawn - said[0]).abs() <= 1.0, "{drawn} for {}", said[0]);
        glass::set(None);
        said
    };
    let (solid, groups) = (widths(None), widths(Some(Pieces::Groups)));
    let one = widths(Some(Pieces::One));
    assert_eq!(solid, groups);
    assert!(
        one[0] < groups[0] && one[1] < groups[1],
        "{one:?} {groups:?}"
    );
}

/// The AI chat (its follow-up still streaming) at `at` and the word card, on glass over `picture`.
struct Cards {
    window: window::Id,
    chat: AiChat,
    word: pill::Session,
}

impl Cards {
    fn new(ar: bool) -> Cards {
        Cards {
            window: window::Id::unique(),
            chat: ai_chat::tests::long_chat(ar),
            word: pill::tests::word_card(),
        }
    }

    fn view(&self, picture: &image::Handle, size: Size) -> Element<'_, ()> {
        let under = glass::Backdrop {
            window: self.window,
            pictures: vec![(picture.clone(), Rectangle::with_size(size))],
            scale: 1.0,
            dim: 0.0,
            clear: None,
            glow: None,
        };
        let tall = size.height - 40.0;
        let chat = Rectangle::new(Point::new(size.width - 520.0, 20.0), Size::new(480.0, tall));
        let word = Rectangle::new(Point::new(40.0, 90.0), Size::new(420.0, tall - 70.0));
        let view = glass::build(|| {
            stack![
                image(picture.clone()).width(size.width).height(size.height),
                self.word.view(size, word, false).map(drop),
                self.chat.view(chat, size, false).map(drop),
            ]
        });
        glass::behind(under, view.into())
    }
}

/// The AI chat and the word card in glass: English and Arabic, dark and light.
#[test]
fn the_glass_cards_match_their_golden_images() {
    let size = Size::new(1040.0, 700.0);
    let picture = page(1040, 700);
    let mut failed = Vec::new();
    glass::set(Some(Pieces::Groups));
    for ar in [false, true] {
        let _ar = ar.then(crate::shared::kit::testing::arabic);
        let lang = if ar { "ar" } else { "en" };
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            themes::set(theme);
            let cards = Cards::new(ar);
            let name = format!("glass-chat-{lang}-{}", theme.id);
            failed.extend(golden::check("screens", &name, size, &[1.0], || {
                cards.view(&picture, size)
            }));
        }
    }
    glass::set(None);
    themes::set(&SAPPHIRE);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// While an answer streams, its glass is the same picture: nothing is blurred again per piece.
#[test]
fn a_streaming_answer_keeps_its_glass() {
    glass::set(Some(Pieces::Groups));
    let size = Size::new(1040.0, 700.0);
    let picture = page(1040, 700);
    let mut cards = Cards::new(false);
    let shown = |cards: &Cards| {
        let px = drawn(cards.view(&picture, size), (1040, 700), 1.0);
        (px, glass::made())
    };
    let (before, made) = shown(&cards);
    for piece in ["the light", " is low", " and the bird", " is hungry."] {
        let _ = cards.chat.update(ai_chat::Msg::Delta(piece.into()));
        let (px, now) = shown(&cards);
        assert_ne!(px, before, "the answer grew");
        assert_eq!(now, made, "no picture made anew");
    }
    glass::set(None);
}

// ---- by hand ----

fn png(file: PathBuf) -> (image::Handle, (u32, u32)) {
    let read = std::fs::File::open(&file).unwrap_or_else(|e| panic!("{file:?}: {e}"));
    let mut reader = png::Decoder::new(std::io::BufReader::new(read))
        .read_info()
        .unwrap();
    let mut px = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut px).unwrap();
    px.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgb => (px.as_chunks::<3>().0.iter())
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        _ => px,
    };
    let size = (info.width, info.height);
    (image::Handle::from_rgba(size.0, size.1, rgba), size)
}

fn pixels(picture: &image::Handle) -> &[u8] {
    match picture {
        image::Handle::Rgba { pixels, .. } => pixels,
        _ => unreachable!(),
    }
}

/// A sheet being filled: titled pictures in columns.
struct Sheet {
    px: Vec<u8>,
    w: usize,
    h: usize,
}

const GAP: usize = 16;
const HEAD: usize = 32;

impl Sheet {
    fn new((cols, rows): (usize, usize), (w, h): (usize, usize)) -> Sheet {
        let (w, h) = (cols * (w + GAP) + GAP, rows * (h + HEAD + GAP) + GAP);
        Sheet {
            px: [246u8, 247, 249, 255].repeat(w * h),
            w,
            h,
        }
    }

    fn put(&mut self, (col, row): (usize, usize), (w, h): (usize, usize), px: &[u8], title: &str) {
        use crate::shared::kit::text::text;
        use crate::shared::kit::tokens::Role;
        let (x, y) = (GAP + col * (w + GAP), GAP + row * (h + HEAD + GAP));
        let ink = iced::Color::from_rgb8(30, 34, 44);
        let words: Element<'_, ()> = text(Role::ROW_TITLE, title.to_string()).color(ink).into();
        let head = super::offscreen::alone(words, (w as u32, 26), 1.0);
        for (i, p) in head.as_chunks::<4>().0.iter().enumerate() {
            let to = ((y + i / w) * self.w + x + i % w) * 4;
            for c in 0..3 {
                let under = u32::from(self.px[to + c]) * (255 - u32::from(p[3])) / 255;
                self.px[to + c] = (u32::from(p[c]) + under) as u8;
            }
        }
        for (i, line) in px.chunks_exact(w * 4).take(h).enumerate() {
            let to = ((y + HEAD + i) * self.w + x) * 4;
            self.px[to..to + w * 4].copy_from_slice(line);
        }
    }

    fn save(&self, name: &str) {
        let file = out().join(name);
        crate::shared::picture::write_png(&file, self.w as u32, self.h as u32, &self.px).unwrap();
        println!("{}", file.display());
    }
}

fn out() -> PathBuf {
    PathBuf::from(std::env::var("OC_OUT").expect("OC_OUT: where the sheets go"))
}

fn drawn(view: Element<'_, ()>, size: (u32, u32), scale: f32) -> Vec<u8> {
    let ground = iced::Color::BLACK;
    super::offscreen::paint(view, &mut shot::renderer(), size, scale, ground)
}

/// The owner's sheets (run by hand: `OC_PAGES=<backgrounds> OC_TARGET=<the design's pictures>
/// OC_OUT=<folder> cargo test --release glass_sheets -- --ignored --nocapture`).
#[test]
#[ignore = "pictures, by hand"]
fn glass_sheets() {
    let pages = PathBuf::from(std::env::var("OC_PAGES").expect("OC_PAGES: the backgrounds"));
    let target = PathBuf::from(std::env::var("OC_TARGET").expect("OC_TARGET: the design"));
    let (scene, (w, h)) = png(pages.join("scene.png"));
    let size = Size::new(w as f32, h as f32);
    let parts = Parts::new((w, h));
    let one = (w as usize, h as usize);
    // the design beside the app, at the same size and the same places
    let looks: [(&str, &str, &'static Theme, Pieces); 4] = [
        ("SoftGroups", "groups-dark", &SAPPHIRE, Pieces::Groups),
        ("SoftGroupsLight", "groups-light", &DAYLIGHT, Pieces::Groups),
        ("SoftSheet", "one-piece-dark", &SAPPHIRE, Pieces::One),
        ("SoftSheetLight", "one-piece-light", &DAYLIGHT, Pieces::One),
    ];
    for (design, name, theme, pieces) in looks {
        themes::set(theme);
        glass::set(Some(pieces));
        let (picture, (pw, ph)) = png(target.join(format!("{design}.png")));
        let from = ((ph - h) * pw * 4) as usize; // (under its heading)
        let at = [Some(34.0), Some(318.0), Some(386.0), Some(616.0)];
        let real = drawn(parts.view(&scene, size, 1.0, at), (w, h), 1.0);
        for read in glass::readings() {
            println!("{name}: {read:.1?}");
        }
        let mut sheet = Sheet::new((2, 1), one);
        sheet.put((0, 0), one, &pixels(&picture)[from..], "Design");
        sheet.put((1, 0), one, &real, "Built");
        sheet.save(&format!("target-vs-built-{name}.png"));
    }
    // every theme over the same backgrounds
    glass::set(Some(Pieces::Groups));
    let grey = |v: u8| image::Handle::from_rgba(1000, 60, [v, v, v, 255].repeat(60_000));
    let strip = (1000usize, 290usize);
    let mut sheet = Sheet::new((3, 4), strip);
    for (i, theme) in THEMES.into_iter().enumerate() {
        themes::set(theme);
        let row = |px: &[u8], y0: usize, tall: usize| -> Vec<u8> {
            let x0 = (one.0 - strip.0) / 2;
            (y0..y0 + tall)
                .flat_map(|y| px[(y * one.0 + x0) * 4..][..strip.0 * 4].to_vec())
                .collect()
        };
        let at = [None, Some(330.0), None, Some(412.0)];
        let real = drawn(parts.view(&scene, size, 1.0, at), (w, h), 1.0);
        let mut px = row(&real, 312, 170);
        for v in [0, 255] {
            let small = Size::new(1000.0, 60.0);
            let at = [None, Some(4.0), None, None];
            px.extend(drawn(parts.view(&grey(v), small, 1.0, at), (1000, 60), 1.0));
        }
        sheet.put((i % 3, i / 3), strip, &px, theme.name);
        for read in glass::readings() {
            println!("{}: {read:.1?}", theme.id);
        }
    }
    sheet.save("themes.png");
    // what opens from the bars
    let mut sheet = Sheet::new((3, 2), one);
    for (row, theme) in [&SAPPHIRE, &DAYLIGHT].into_iter().enumerate() {
        themes::set(theme);
        let menus = [(Menu::More, "More"), (Menu::Colour, "Colour")];
        for (col, (menu, what)) in menus.into_iter().enumerate() {
            let mut parts = Parts::new((w, h));
            parts.snip.o.edit.as_mut().unwrap().annotator.menu = Some(menu);
            let at = [None, Some(90.0), None, Some(616.0)];
            let px = drawn_live(&parts, &scene, size, at);
            sheet.put((col, row), one, &px, &format!("{} · {what}", theme.name));
        }
        let mut parts = Parts::new((w, h));
        let open = crate::features::translate::screens::language_picker::Msg::Open(
            crate::features::translate::screens::language_picker::Side::Target,
        );
        let _ = parts.pill.update(pill::Msg::Picker(open));
        let px = drawn_live(&parts, &scene, size, [Some(34.0), None, None, Some(616.0)]);
        sheet.put((2, row), one, &px, &format!("{} · Languages", theme.name));
    }
    sheet.save("menus.png");
    // long text: the chat and the word card
    let mut sheet = Sheet::new((2, 2), one);
    for (row, ar) in [false, true].into_iter().enumerate() {
        let _ar = ar.then(crate::shared::kit::testing::arabic);
        for (col, theme) in [&SAPPHIRE, &DAYLIGHT].into_iter().enumerate() {
            themes::set(theme);
            let cards = Cards::new(ar);
            let px = drawn(cards.view(&scene, size), (w, h), 1.0);
            let lang = if ar { "Arabic" } else { "English" };
            sheet.put((col, row), one, &px, &format!("{} · {lang}", theme.name));
            for read in glass::readings() {
                println!("chat {}: {read:.1?}", theme.id);
            }
        }
    }
    sheet.save("chat-and-card.png");
    glass::set(None);
    themes::set(&SAPPHIRE);
}

/// `Parts::view` with what floats over it (a panel is an overlay: only an updated window has it).
fn drawn_live(parts: &Parts, picture: &image::Handle, size: Size, at: [Option<f32>; 4]) -> Vec<u8> {
    shot::render_with(parts.view(picture, size, 1.0, at), size, None, &[])
}

/// The cost of glass: each patch, then the Snip toolbar dragged with glass off and on (run by hand
/// in release: `cargo test --release glass_times -- --ignored --nocapture`).
#[test]
#[ignore = "timing: run by hand, in release"]
fn glass_times() {
    for (w, h) in [(1920, 1080), (3840, 2160)] {
        for scale in [1.0f32, 2.0] {
            let picture = page(w, h);
            let all = Rectangle::with_size(Size::new(w as f32 / scale, h as f32 / scale));
            let backdrop = glass::Backdrop {
                window: window::Id::unique(),
                pictures: vec![(picture.clone(), all)],
                scale,
                dim: 0.33,
                clear: None,
                glow: None,
            };
            for (name, size) in [
                ("main bar", Size::new(860.0, 60.0)),
                ("Snip toolbar", Size::new(700.0, 52.0)),
                ("options row", Size::new(480.0, 44.0)),
                ("translate pill", Size::new(420.0, 48.0)),
                ("language list", Size::new(280.0, 400.0)),
            ] {
                let mut ms: Vec<f64> = (0..200)
                    .map(|i| {
                        let at = Point::new(20.0 + i as f32, 100.0 + (i % 7) as f32);
                        let r = Rectangle::new(at, size);
                        let t = Instant::now();
                        std::hint::black_box(glass::patch_for_timing(&backdrop, r));
                        t.elapsed().as_secs_f64() * 1e3
                    })
                    .collect();
                ms.sort_by(f64::total_cmp);
                println!(
                    "patch {name:<15} {w}x{h} @{scale}: median {:.3} ms, p95 {:.3} ms",
                    ms[100], ms[190]
                );
            }
            for look in [None, Some(Pieces::Groups)] {
                glass::set(look);
                let mut app = snipped(picture.clone(), (w, h), scale);
                let size = app.o.screen;
                let t = dragged(&mut app, 60, false);
                report(&format!("drag {look:?}"), size, scale, &t);
                for how in [Drag::Move, Drag::Resize] {
                    let mut app = chatting(picture.clone(), (w, h), scale);
                    let t = chat_dragged(&mut app, how, 60, false);
                    report(&format!("chat {how:?} {look:?}"), size, scale, &t);
                }
            }
            glass::set(None);
        }
    }
}

/// The pointer on the Snip toolbar's `n`th tool group.
fn over_tool(app: &App, n: usize) -> Point {
    let at = app.bar_at();
    let bar = toolbar::size_for(&app.o.edit.as_ref().unwrap().annotator);
    // (past the grip and the size chip, a button apart)
    at + Vector::new(218.0 + 36.0 * n as f32, bar.height / 2.0)
}

fn overlay_view(app: &App) -> Element<'_, Message> {
    app.view(app.overlay)
}

/// `n` frames of the overlay with the pointer on `at` (none: away), the tool changed to
/// `tool` before the first; and the patches blurred after the first of them.
fn moving(app: &mut App, n: u32, at: Option<Point>, tool: Option<Tool>) -> (Vec<Drawn>, usize) {
    let (size, k) = (app.o.screen, app.o.scale);
    let mut first = 0;
    let drawn = super::frame_times::drawn(
        app,
        size,
        k,
        overlay_view,
        n,
        false,
        |app, i, now| {
            if i == 2 {
                first = glass::patches_made();
            }
            if i == 1
                && let Some(tool) = tool
            {
                let _ = app.on_snip_toolbar(E::Tool(tool));
            }
            let _ = app.update(Message::Frame(now));
        },
        |i| match at.filter(|_| i > 0) {
            Some(at) => (iced::mouse::Cursor::Available(at), Vec::new()),
            None => (iced::mouse::Cursor::Unavailable, Vec::new()),
        },
    );
    (drawn, glass::patches_made() - first)
}

/// M-01 over glass: a hover fading and the chosen tool gliding blur nothing again. A new
/// tool's options row (a tray of its own width) is blurred once, and its contents coming in
/// blur nothing.
#[test]
fn m01_motion_over_glass_never_blurs_a_patch_again() {
    crate::shared::kit::motion::set_reduced(false);
    glass::set(Some(Pieces::Groups));
    let (w, h) = (1920, 1080);
    let mut app = snipped(page(w, h), (w, h), 1.0);
    let on = over_tool(&app, 2);
    let (drawn, later) = moving(&mut app, 8, Some(on), None);
    assert!(
        drawn.iter().any(|d| !d.damage.is_empty()),
        "the hover shows"
    );
    assert_eq!(later, 0, "hover");
    let (_, later) = moving(&mut app, 14, None, Some(Tool::Blur));
    assert_eq!(later, 0, "the glide and the row coming in");
    glass::set(None);
}

/// Hover, the tool glide, a panel opening and the options row, over glass, three runs each
/// (release: `cargo test --release motion_glass_times -- --ignored --nocapture`); target p95
/// under 8 ms.
#[test]
#[ignore = "timing: run by hand, in release"]
fn motion_glass_times() {
    crate::shared::kit::motion::set_reduced(false);
    glass::set(Some(Pieces::Groups));
    for (w, h, k) in [
        (1920, 1080, 1.0),
        (1920, 1080, 2.0),
        (3440, 1440, 1.0),
        (3440, 1440, 2.0),
    ] {
        for run in 1..=3 {
            let mut app = snipped(page(w, h), (w, h), k);
            let screen = app.o.screen;
            let on = over_tool(&app, 2);
            let t = moving(&mut app, 7, Some(on), None).0;
            report(&format!("hover glass #{run}"), screen, k, &t);
            // (frame 1: the new row's tray blurred once, then the glide and the row coming in)
            let t = moving(&mut app, 12, None, Some(Tool::Blur)).0;
            report(&format!("tool first #{run}"), screen, k, &t[..1]);
            report(&format!("tool glide #{run}"), screen, k, &t[1..]);
            let _ = app.on_snip_toolbar(E::Menu(Menu::More));
            let t = moving(&mut app, 11, None, None).0;
            report(&format!("panel first #{run}"), screen, k, &t[..1]);
            report(&format!("panel rise #{run}"), screen, k, &t[1..]);
        }
    }
    glass::set(None);
}
