use std::path::PathBuf;
use std::time::Instant;

use iced::widget::image;
use iced::{Element, Point, Rectangle, Size, Vector, window};

use super::frame_times::{Drawn, frames, report};
use super::tests::{open_app, settle_bar, snipping_on};
use super::{App, Purpose};
use crate::app::message::Message;
use crate::features::circle::screens::overlay;
use crate::features::snip::annotate::{Message as E, Tool};
use crate::features::translate::screens::pill;
use crate::shared::kit::glass::{self, Strength};
use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};

const WINDOW: Rectangle = Rectangle {
    x: 420.0,
    y: 330.0,
    width: 1080.0,
    height: 420.0,
};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Widget {
    Bar,
    Toolbar,
    Pill,
}

/// The overlay over `picture` (`w` x `h` px at `scale`) with `widget` up and still.
fn showing(widget: Widget, picture: image::Handle, (w, h): (u32, u32), scale: f32) -> App {
    let size = Size::new(w as f32 / scale, h as f32 / scale);
    let mut app = match widget {
        Widget::Toolbar => snipping_on(w, h, WINDOW),
        _ => open_app(w, h, scale),
    };
    app.set_frame(picture.clone(), scale, Point::ORIGIN, size);
    app.o.view = overlay::View::new(w, h, size);
    match widget {
        Widget::Bar => {}
        Widget::Toolbar => {
            let k = size.width / 1920.0;
            app.select(Rectangle::new(
                Point::new(WINDOW.x * k, WINDOW.y * k),
                WINDOW.size() * k,
            ));
            let crop = app.crop().unwrap();
            let _ = app.snip_routed(crop, true, false);
            let _ = app.on_snip_toolbar(E::Tool(Tool::Arrow));
            // (its one-time hint is not what is looked at)
            app.o.edit.as_mut().unwrap().annotator.studio_hint = false;
        }
        Widget::Pill => {
            let (mut session, _) = pill::Session::start(
                picture.clone(),
                [0, 0, w, h],
                scale,
                app.cache.clone(),
                true,
                0,
            );
            session.show(picture);
            app.o.translate = Some((7, session));
        }
    }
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
        let _ = app.update(Message::BarMoved(
            at + Vector::new(6.0 * i as f32, -5.0 * i as f32),
        ));
        let _ = app.update(Message::Frame(now));
    })
}

fn stripes(w: u32, h: u32) -> image::Handle {
    let rgba: Vec<u8> = (0..h)
        .flat_map(|y| {
            (0..w).flat_map(move |x| {
                let line = y % 24 < 12 && (x / 7 + y / 24) % 3 != 0;
                match line {
                    true => [40, 44, 52, 255],
                    false => [250, (x >> 3) as u8, (y >> 2) as u8, 255],
                }
            })
        })
        .collect();
    image::Handle::from_rgba(w, h, rgba)
}

/// A dragged glass toolbar redraws only round itself, and what it draws is the frame drawn afresh.
#[test]
fn a_dragged_glass_toolbar_leaves_no_trail() {
    glass::set(Some(Strength::Strong));
    let (w, h) = (1920, 1080);
    let mut app = showing(Widget::Toolbar, stripes(w, h), (w, h), 1.0);
    let drawn = dragged(&mut app, 8, true);
    for (i, d) in drawn.iter().enumerate() {
        let area: f32 = d.damage.iter().map(|r| r.width * r.height).sum();
        let share = area / (w * h) as f32;
        assert!(share < 0.15, "frame {i}: {share} of the screen redrawn");
    }
    let whole = frames(&mut app, 1, true, |_, _, _| {}).remove(0).rgba;
    let last = &drawn.last().unwrap().rgba;
    let off = last.iter().zip(&whole).filter(|(a, b)| a.abs_diff(**b) > 2);
    assert_eq!(off.count(), 0, "the redrawn frame is the frame");
    glass::set(None);
}

fn page(name: &str) -> (image::Handle, (u32, u32)) {
    let dir = PathBuf::from(std::env::var("OC_PAGES").expect("OC_PAGES: the pages' folder"));
    let file = std::fs::File::open(dir.join(format!("{name}.png"))).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap();
    let mut px = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut px).unwrap();
    let rgba = match info.color_type {
        png::ColorType::Rgb => (px.as_chunks::<3>().0.iter())
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        _ => px,
    };
    let size = (info.width, info.height);
    (image::Handle::from_rgba(size.0, size.1, rgba), size)
}

fn drawn_whole(app: &mut App) -> Vec<u8> {
    frames(app, 1, true, |_, _, _| {}).remove(0).rgba
}

/// The owner's sheets: today, light and strong glass side by side for each widget over each page,
/// with how the text reads (run by hand: `OC_PAGES=<pages> OC_OUT=<folder> cargo test --release
/// glass_sheets -- --ignored --nocapture`).
#[test]
#[ignore = "pictures, by hand"]
fn glass_sheets() {
    let out = PathBuf::from(std::env::var("OC_OUT").expect("OC_OUT: where the sheets go"));
    let looks = [None, Some(Strength::Light), Some(Strength::Strong)];
    let named = ["Today", "Glass, light", "Glass, strong"];
    let pages = [
        ("doc", "Document"),
        ("code", "Code editor"),
        ("photo", "Photo"),
    ];
    let widgets = [
        (Widget::Bar, "Main bar"),
        (Widget::Toolbar, "Snip toolbar and options row"),
        (Widget::Pill, "Translate pill"),
    ];
    // each strip: this many px of the screen round the widget
    const STRIP: (usize, usize) = (1000, 190);
    const GAP: usize = 16;
    const HEAD: usize = 34;
    for theme in [&SAPPHIRE, &DAYLIGHT] {
        let (w, h) = (3 * (STRIP.0 + GAP) + GAP, 9 * (STRIP.1 + HEAD + GAP) + GAP);
        let mut sheet = [246u8, 247, 249, 255].repeat(w * h);
        for (r, ((widget, what), (page_name, page_what))) in widgets
            .iter()
            .flat_map(|w| pages.iter().map(move |p| (w, p)))
            .enumerate()
        {
            let (picture, size) = page(page_name);
            for (l, look) in looks.into_iter().enumerate() {
                themes::set(theme);
                glass::set(look);
                let mut app = showing(*widget, picture.clone(), size, 1.0);
                let px = drawn_whole(&mut app);
                for ((pw, ph), tint, [text, sub, accent]) in glass::readings(1.0) {
                    println!(
                        "{:<9} {:<7} {:<8} {:<8} {pw}x{ph}: tint {:.0}%, text {text:.1}, \
                         quiet {sub:.1}, accent {accent:.1}",
                        theme.id,
                        format!("{widget:?}"),
                        page_name,
                        format!("{:?}", look.unwrap()),
                        tint * 100.0
                    );
                }
                if page_name == &"photo" {
                    let name = format!("full-{}-{widget:?}-{l}.png", theme.id).to_lowercase();
                    crate::shared::picture::write_png(&out.join(name), size.0, size.1, &px)
                        .unwrap();
                }
                let middle = match widget {
                    Widget::Pill => 38.0 + 57.0,
                    Widget::Bar => app.bar_at().y + 30.0,
                    Widget::Toolbar => app.bar_at().y + 52.0,
                };
                let x0 = (size.0 as usize - STRIP.0) / 2;
                let y0 = (middle as usize)
                    .saturating_sub(STRIP.1 / 2)
                    .min(size.1 as usize - STRIP.1);
                let (tx, ty) = (GAP + l * (STRIP.0 + GAP), GAP + r * (STRIP.1 + HEAD + GAP));
                let title = format!("{what} · {page_what} · {}", named[l]);
                stamp(&mut sheet, w, (tx, ty), &title);
                for y in 0..STRIP.1 {
                    let from = ((y0 + y) * size.0 as usize + x0) * 4;
                    let to = ((ty + HEAD + y) * w + tx) * 4;
                    sheet[to..to + STRIP.0 * 4].copy_from_slice(&px[from..from + STRIP.0 * 4]);
                }
            }
        }
        let file = out.join(format!("glass-{}.png", theme.id));
        crate::shared::picture::write_png(&file, w as u32, h as u32, &sheet).unwrap();
        println!("{}", file.display());
        // the edge close up: the Snip toolbar's start at 200 %
        const NEAR: (usize, usize) = (860, 280);
        let (w, h) = (3 * (NEAR.0 + GAP) + GAP, 2 * (NEAR.1 + HEAD + GAP) + GAP);
        let mut sheet = [246u8, 247, 249, 255].repeat(w * h);
        for (r, (page_name, page_what)) in [pages[0], pages[2]].into_iter().enumerate() {
            let (picture, size) = page(&format!("{page_name}@2"));
            for (l, look) in looks.into_iter().enumerate() {
                glass::set(look);
                let mut app = showing(Widget::Toolbar, picture.clone(), size, 2.0);
                let px = drawn_whole(&mut app);
                let at = app.bar_at();
                let (x0, y0) = ((at.x * 2.0) as usize - 40, (at.y * 2.0) as usize - 28);
                let (tx, ty) = (GAP + l * (NEAR.0 + GAP), GAP + r * (NEAR.1 + HEAD + GAP));
                stamp(
                    &mut sheet,
                    w,
                    (tx, ty),
                    &format!("200 % · {page_what} · {}", named[l]),
                );
                for y in 0..NEAR.1 {
                    let from = ((y0 + y) * size.0 as usize + x0) * 4;
                    let to = ((ty + HEAD + y) * w + tx) * 4;
                    sheet[to..to + NEAR.0 * 4].copy_from_slice(&px[from..from + NEAR.0 * 4]);
                }
            }
        }
        let file = out.join(format!("glass-close-up-{}.png", theme.id));
        crate::shared::picture::write_png(&file, w as u32, h as u32, &sheet).unwrap();
    }
    glass::set(None);
    themes::set(&SAPPHIRE);
}

/// `title` in dark letters on the sheet.
fn stamp(sheet: &mut [u8], w: usize, (x, y): (usize, usize), title: &str) {
    use crate::shared::kit::text::text;
    use crate::shared::kit::tokens::Role;
    let (tw, th) = (840u32, 28u32);
    let ink = iced::Color::from_rgb8(30, 34, 44);
    let view: Element<'_, ()> = text(Role::ROW_TITLE, title.to_string()).color(ink).into();
    let px = crate::app::offscreen::alone(view, (tw, th), 1.0);
    for ty in 0..th as usize {
        for tx in 0..tw as usize {
            let from = &px[(ty * tw as usize + tx) * 4..][..4];
            let to = &mut sheet[((y + ty + 6) * w + x + tx) * 4..][..3];
            for (t, f) in to.iter_mut().zip(from) {
                *t = (u32::from(*f) + u32::from(*t) * (255 - u32::from(from[3])) / 255) as u8;
            }
        }
    }
}

/// The cost of glass: each patch, then the Snip toolbar dragged with glass off and on (run by hand
/// in release: `cargo test --release glass_times -- --ignored --nocapture`).
#[test]
#[ignore = "timing: run by hand, in release"]
fn glass_times() {
    for (w, h) in [(1920, 1080), (3840, 2160)] {
        for scale in [1.0f32, 2.0] {
            let picture = stripes(w, h);
            let backdrop = glass::Backdrop {
                window: window::Id::unique(),
                picture: picture.clone(),
                at: Rectangle::with_size(Size::new(w as f32 / scale, h as f32 / scale)),
                scale,
                dim: 0.33,
                clear: None,
            };
            for (name, size) in [
                ("main bar", Size::new(860.0, 60.0)),
                ("Snip toolbar", Size::new(700.0, 52.0)),
                ("options row", Size::new(480.0, 44.0)),
                ("translate pill", Size::new(420.0, 48.0)),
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
            for look in [None, Some(Strength::Light), Some(Strength::Strong)] {
                glass::set(look);
                let mut app = showing(Widget::Toolbar, picture.clone(), (w, h), scale);
                assert!(matches!(app.o.purpose, Purpose::Snip(_)));
                let size = app.o.screen;
                let t = dragged(&mut app, 60, false);
                report(&format!("drag {look:?}"), size, scale, &t);
            }
            glass::set(None);
        }
    }
}
