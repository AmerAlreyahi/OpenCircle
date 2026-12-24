//! The snip capture flow's screens (N-73 states 1-7) drawn as the overlay
//! draws them, over a synthetic desktop, against golden images
//! (`tests/fixtures/screens/snip-<state>-<theme>@1x.png`, Sapphire + Daylight;
//! `OPENCIRCLE_UPDATE_GOLDEN=1` writes them anew). `OPENCIRCLE_RENDER_DIR`
//! also saves each one there (for the proof sheets).
use iced::widget::image;
use iced::{Point, Rectangle, Size, Vector};

use super::pick;
use crate::app::App;
use crate::app::frame_times::frames;
use crate::app::message::Message;
use crate::app::tests::snipping_on;
use crate::features::circle::screens::overlay::Event;
use crate::features::snip::annotate::Message as E;
use crate::features::snip::capture::scroll::Update;
use crate::features::snip::capture::stitch::MAX_HEIGHT;
use crate::features::snip::screens::long_capture;
use crate::features::snip::screens::tools::{self, Which, picker, ruler};
use crate::shared::kit::testing::golden;
use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
use crate::shared::picture::Crop;

const W: u32 = 1280;
const H: u32 = 720;
/// The light window under the pointer, and the area picked in it.
const WINDOW: Rectangle = Rectangle {
    x: 80.0,
    y: 50.0,
    width: 700.0,
    height: 520.0,
};
const AREA: Rectangle = Rectangle {
    x: 110.0,
    y: 130.0,
    width: 520.0,
    height: 300.0,
};

/// A desktop: a blue-grey wallpaper, a light window (title bar, text lines, a
/// dark picture) and a dark one beside it, a taskbar.
fn desktop() -> Vec<u8> {
    let mut px = vec![0u8; (W * H * 4) as usize];
    let mut fill = |r: Rectangle, c: [u8; 3]| {
        for y in r.y as u32..(r.y + r.height) as u32 {
            for x in r.x as u32..(r.x + r.width) as u32 {
                let i = ((y * W + x) * 4) as usize;
                px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
    };
    let rect = |x, y, w, h| Rectangle::new(Point::new(x, y), Size::new(w, h));
    for y in 0..H {
        let t = y as f32 / H as f32;
        let c = [(70.0 + 40.0 * t) as u8, (88.0 + 30.0 * t) as u8, 128];
        fill(rect(0.0, y as f32, W as f32, 1.0), c);
    }
    fill(WINDOW, [246, 247, 250]);
    fill(rect(80.0, 50.0, 700.0, 34.0), [226, 230, 238]);
    for i in 0..9 {
        let w = [
            520.0, 480.0, 300.0, 500.0, 440.0, 360.0, 510.0, 280.0, 400.0,
        ][i];
        fill(rect(110.0, 110.0 + 26.0 * i as f32, w, 9.0), [70, 78, 92]);
    }
    fill(rect(110.0, 360.0, 330.0, 180.0), [22, 34, 70]);
    fill(rect(470.0, 360.0, 280.0, 60.0), [37, 99, 235]);
    fill(rect(840.0, 90.0, 380.0, 470.0), [24, 28, 38]);
    for i in 0..8 {
        fill(
            rect(870.0, 130.0 + 30.0 * i as f32, 260.0, 8.0),
            [150, 160, 180],
        );
    }
    fill(rect(0.0, 680.0, W as f32, 40.0), [18, 22, 32]);
    px
}

/// A snip over the desktop, the pointer on the light window.
fn snipping() -> App {
    let mut app = snipping_on(W, H, WINDOW);
    app.o.frame = Some(image::Handle::from_rgba(W, H, desktop()));
    app
}

/// After the pick: the live area with its handles and the docked toolbar.
fn picked() -> App {
    let mut app = snipping();
    app.select(AREA);
    let crop = app.crop().unwrap();
    let route = false;
    let _ = app.snip_routed(crop, true, route);
    settle(&mut app);
    app
}

/// Every motion run to its end.
fn settle(app: &mut App) {
    let now = std::time::Instant::now();
    for ms in [0, 400, 800, 1600, 4000] {
        let _ = app.update(crate::app::message::Message::Frame(
            now + std::time::Duration::from_millis(ms),
        ));
    }
}

/// The states, each a fresh app.
fn states() -> Vec<(&'static str, App)> {
    let mut out = Vec::new();
    // 1: frozen, the hint at the top, the pointer on the wallpaper
    let mut app = snipping();
    let _ = app.on_overlay(Event::Hover(Point::new(1100.0, 640.0)));
    out.push(("1-freeze", app));
    // 2: a window under the pointer
    let mut app = snipping();
    let _ = app.on_overlay(Event::Hover(Point::new(400.0, 300.0)));
    out.push(("2-hover", app));
    // 3: an area dragged
    let mut app = snipping();
    let from = AREA.position();
    let _ = app.on_overlay(Event::Press {
        at: from,
        shift: false,
    });
    for i in 1..=10 {
        let at = from + Vector::new(AREA.width, AREA.height) * (i as f32 / 10.0);
        let _ = app.on_overlay(Event::Move(at));
    }
    out.push(("3-drag", app));
    // 4: picked
    out.push(("4-picked", picked()));
    // 5: resizing by the bottom-right handle
    let mut app = picked();
    let corner = AREA.position() + Vector::new(AREA.width, AREA.height);
    let _ = app.on_snip_toolbar(E::Press(corner));
    let _ = app.on_snip_toolbar(E::Move(corner + Vector::new(60.0, 40.0)));
    settle(&mut app);
    out.push(("5-resizing", app));
    // 6: moved by the keyboard
    let mut app = picked();
    let _ = app.on_snip_toolbar(E::Nudge((1, 0), (false, true, false)));
    settle(&mut app);
    out.push(("6a-keyboard", app));
    // 6b: Shift+Tab twice: on Save
    let mut app = picked();
    let _ = app.on_snip_toolbar(E::Focus(true));
    let _ = app.on_snip_toolbar(E::Focus(true));
    out.push(("6b-tab", app));
    // 7: long capture: started (the hint), going (the picture), at the limit
    out.push(("7a-long-start", long(0, false)));
    out.push(("7b-long", long(3240, false)));
    out.push(("7c-long-limit", long(MAX_HEIGHT, true)));
    // 8: the colour picker: started from the toolbar (its hint), then three
    // colours picked (the swatches, the Copied pill)
    let mut app = picked();
    let _ = app.on_snip_toolbar(E::ScreenTool(Which::Picker));
    let _ = app.on_overlay(Event::Hover(Point::new(520.0, 390.0)));
    out.push(("8a-picker", app));
    let mut app = tool(Which::Picker);
    for at in [(200.0, 450.0), (900.0, 300.0), (520.0, 390.0)] {
        let at = Point::new(at.0, at.1);
        let _ = app.on_overlay(Event::Press { at, shift: false });
        let _ = app.on_overlay(Event::Release);
    }
    out.push(("8b-picker-copied", app));
    // 9: the ruler: just opened (its hint), a line, across the dark picture, a box
    let mut app = snipping();
    let _ = app.start_tool(Which::Ruler);
    let _ = app.on_overlay(Event::Hover(Point::new(250.0, 450.0)));
    out.push(("9-ruler", app));
    let mut app = tool(Which::Ruler);
    let _ = app.on_overlay(Event::Press {
        at: Point::new(470.0, 300.0),
        shift: false,
    });
    let _ = app.on_overlay(Event::Move(Point::new(760.0, 470.0)));
    out.push(("9a-ruler-line", app));
    let mut app = tool(Which::Ruler);
    let _ = app.on_tool(tools::Msg::Mode(ruler::Mode::Across));
    let _ = app.on_overlay(Event::Hover(Point::new(250.0, 450.0)));
    out.push(("9b-ruler-across", app));
    let mut app = tool(Which::Ruler);
    let _ = app.on_tool(tools::Msg::Mode(ruler::Mode::Box));
    let _ = app.on_overlay(Event::Press {
        at: Point::new(470.0, 360.0),
        shift: false,
    });
    let _ = app.on_overlay(Event::Move(Point::new(750.0, 420.0)));
    let _ = app.on_overlay(Event::Release);
    out.push(("9c-ruler-box", app));
    // 10: Snip's More (SNIP_MORE_SPEC): open with the area read; still reading;
    // no text; Ask AI to the browser; during a long capture; the AI chat; the
    // translation running, shown, and with no model yet
    out.extend(more_states());
    out
}

/// More open on the picked area, the text read as `read` says.
fn more(read: Option<Result<Vec<crate::features::text_reading::TextBlock>, String>>) -> App {
    crate::features::text_reading::text::MODELS_HERE.set(Some(true));
    let mut app = picked();
    let _ = app.on_snip_toolbar(E::Menu(crate::features::snip::annotate::Menu::More));
    if let Some(read) = read {
        let _ = app.on_more_read(app.opening, app.more_reads(), read);
    }
    settle(&mut app);
    app
}

fn line(text: &str) -> crate::features::text_reading::TextBlock {
    crate::features::text_reading::TextBlock {
        text: text.into(),
        bounds: [20.0, 20.0, 200.0, 14.0],
        confidence: 1.0,
        words: Vec::new(),
    }
}

fn more_states() -> Vec<(&'static str, App)> {
    use crate::features::snip::annotate::Menu;
    let mut out = Vec::new();
    out.push(("10a-more", more(Some(Ok(vec![line("hello")])))));
    out.push(("10b-more-reading", more(None)));
    out.push(("10c-more-notext", more(Some(Ok(vec![])))));
    // Ask AI to the browser (no key): the external mark and the foot
    let mut app = more(Some(Ok(vec![line("hello")])));
    if let Some(edit) = app.o.edit.as_mut() {
        edit.annotator.more.browser = true;
    }
    out.push(("10d-more-browser", app));
    // a long capture running: Translate off
    let mut app = more(Some(Ok(vec![line("hello")])));
    if let Some(edit) = app.o.edit.as_mut() {
        edit.annotator.capturing = true;
    }
    out.push(("10e-more-long", app));
    // Ask AI: the chat docks on the side away from the area, the picture attached
    let mut app = picked();
    let task = app.on_snip_toolbar(E::AskAi);
    crate::app::tests::run_task(&mut app, task);
    settle(&mut app);
    out.push(("10f-ai", app));
    // Translate: the session starts (the pill and "Translating…")
    let mut app = more(Some(Ok(vec![line("hola")])));
    let _ = app.on_snip_toolbar(E::Menu(Menu::More));
    let _ = app.on_snip_toolbar(E::Translate);
    settle(&mut app);
    out.push(("10g-translating", app));
    // ...its result in the picture, the row now Show original
    let mut app = more(Some(Ok(vec![line("hola")])));
    let _ = app.on_snip_toolbar(E::Menu(Menu::More));
    let _ = app.on_snip_toolbar(E::Translate);
    app.show_translated_for_test();
    let _ = app.on_snip_toolbar(E::Menu(Menu::More));
    settle(&mut app);
    out.push(("10h-translated", app));
    // no offline model for the pair yet: the existing download card
    crate::features::text_reading::text::MODELS_HERE.set(Some(false));
    let mut app = picked();
    let _ = app.on_snip_toolbar(E::Translate);
    settle(&mut app);
    out.push(("10i-nomodel", app));
    crate::features::text_reading::text::MODELS_HERE.set(Some(true));
    out
}

/// A screen tool opened by its shortcut, its hint gone.
fn tool(which: Which) -> App {
    let mut app = snipping();
    let _ = app.start_tool(which);
    let opening = app.opening;
    let _ = app.update(Message::Snip(pick::Msg::HintGone(opening)));
    app
}

/// Long capture from the picked area, after `height` px (none: just
/// started); its picture is the area's, repeated `height` px tall and scaled
/// as the thread does (`Stitcher::whole`: the whole page, fitted to the room).
fn long(height: u32, full: bool) -> App {
    let mut app = picked();
    let picture = app.crop().unwrap();
    let _ = app.on_snip_toolbar(E::Scroll);
    if height == 0 {
        return app;
    }
    let size = crate::features::snip::screens::snip_toolbar::SnipToolbar::toolbar_size();
    let bar = Rectangle::new(app.bar_at(), size);
    let room = long_capture::layout(AREA, app.o.screen, bar, 1.0).unwrap();
    let w = picture.width as usize;
    let tall = height.min(3 * picture.height) as usize;
    let page: Vec<u8> = picture
        .rgba
        .iter()
        .copied()
        .cycle()
        .take(tall * w * 4)
        .collect();
    let mut st = crate::features::snip::capture::stitch::Stitcher::new(w as u32, tall as u32);
    st.push(&page);
    // (not `height`: the page is taller than its picture)
    let (rgba, width, scaled) = st.whole(room.width as u32, room.height as u32);
    let preview = Crop {
        width,
        height: scaled,
        rgba,
    };
    let first = Update {
        height: picture.height,
        full: false,
        lost: false,
        preview: None,
    };
    let update = Update {
        height,
        full,
        lost: false,
        preview: Some(preview),
    };
    let _ = app.update(Message::Snip(pick::Msg::Progress(first)));
    let _ = app.update(Message::Snip(pick::Msg::Progress(update)));
    app
}

fn shoot(name: &str, app: &mut App) -> Result<(), String> {
    let _still = crate::shared::kit::testing::shot::still();
    let drawn = frames(app, 1, true, |_, _, _| {});
    let rgba = &drawn[0].rgba;
    if let Some(dir) = std::env::var_os("OPENCIRCLE_RENDER_DIR") {
        let file = std::path::Path::new(&dir).join(format!("{name}.png"));
        let _ = std::fs::create_dir_all(file.parent().unwrap());
        crate::shared::picture::write_png(&file, W, H, rgba).unwrap();
    }
    if !golden::enabled() {
        return Ok(());
    }
    golden::compare("screens", &format!("{name}@1x"), W, H, rgba)
}

/// Long capture's count chip under its picture, Latin and Arabic (the app
/// has no Arabic UI yet: the screens above are Latin), going and at the
/// limit, both themes.
#[test]
fn the_long_capture_count_mirrors() {
    let mut failed = Vec::new();
    let size = Size::new(220.0, 26.0);
    for theme in [&SAPPHIRE, &DAYLIGHT] {
        themes::set(theme);
        for (name, height, full, rtl) in [
            ("ltr", 3240, false, false),
            ("rtl", 3240, false, true),
            ("limit-rtl", MAX_HEIGHT, true, true),
        ] {
            let _ar = rtl.then(crate::shared::kit::testing::arabic);
            let view = long_capture::count::<crate::features::snip::screens::pick::Msg>(
                height, full, false,
            );
            let px = crate::shared::kit::testing::shot::render(
                view,
                size.width as u32,
                size.height as u32,
            );
            let name = format!("snip-7-count-{name}-{}@1x", theme.id);
            if golden::enabled() {
                let (w, h) = (size.width as u32, size.height as u32);
                failed.extend(golden::compare("screens", &name, w, h, &px).err());
            }
        }
    }
    themes::set(&SAPPHIRE);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The screen tools' toolbars, Latin and Arabic, both themes: the picker
/// with no colours yet and with some, the ruler with a measure.
#[test]
fn the_screen_tool_toolbars_mirror() {
    let mut failed = Vec::new();
    let measure = ruler::Measure {
        mode: ruler::Mode::Line,
        a: (10, 10),
        b: (310, 410),
        scale: 1.5,
        live: false,
    };
    let recent = [[30, 144, 255], [239, 68, 68], [255, 255, 255]];
    for theme in [&SAPPHIRE, &DAYLIGHT] {
        themes::set(theme);
        for rtl in [false, true] {
            let dir = if rtl { "rtl" } else { "ltr" };
            let _ar = rtl.then(crate::shared::kit::testing::arabic);
            let bars = [
                ("picker-empty", picker::toolbar(None, &[])),
                ("picker", picker::toolbar(Some([30, 144, 255]), &recent)),
                ("ruler", ruler::toolbar(ruler::Mode::Line, Some(&measure))),
                ("ruler-empty", ruler::toolbar(ruler::Mode::Across, None)),
            ];
            for (name, bar) in bars {
                let (w, h) = (620, 60);
                let px = crate::shared::kit::testing::shot::render(bar, w, h);
                let name = format!("snip-tools-{name}-{dir}-{}@1x", theme.id);
                if golden::enabled() {
                    failed.extend(golden::compare("screens", &name, w, h, &px).err());
                }
            }
        }
    }
    themes::set(&SAPPHIRE);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// States 1-9 in Sapphire and Daylight.
#[test]
fn the_snip_screens_match_their_golden_images() {
    golden::each_theme(|theme, failed| {
        for (state, mut app) in states() {
            let name = format!("snip-{state}-{}", theme.id);
            failed.extend(shoot(&name, &mut app).err());
        }
    });
}

/// The pick screen with the capture widget (the pointer on the wallpaper), English and Arabic
/// (mirrored), Video and Audio (its Record button) selected too, both themes.
#[test]
fn the_pick_screen_switch_matches_its_golden_images() {
    let mut failed = Vec::new();
    for theme in [&SAPPHIRE, &DAYLIGHT] {
        themes::set(theme);
        for (name, rtl, mode) in [
            // English on Picture is snip-1-freeze (the same frame)
            ("pickmode-video", false, pick::Mode::Video),
            ("pickmode-audio", false, pick::Mode::Audio),
            ("pickmode-ar", true, pick::Mode::Picture),
            ("pickmode-ar-audio", true, pick::Mode::Audio),
        ] {
            let _ar = rtl.then(crate::shared::kit::testing::arabic);
            let mut app = snipping();
            let _ = app.on_pick_mode(mode);
            let _ = app.on_overlay(Event::Hover(Point::new(1100.0, 640.0)));
            failed.extend(shoot(&format!("snip-{name}-{}", theme.id), &mut app).err());
        }
    }
    themes::set(&SAPPHIRE);
    assert!(failed.is_empty(), "{failed:#?}");
}
