//! Perf probe for one-shot translate's streaming redraws (v0.6.3 P3 item 1).
//! `cargo test --release translate::tests::perf -- --ignored --nocapture`

use super::super::pipeline::*;
use super::*;
use crate::features::text_reading::TextBlock;
use std::time::Instant;

const DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/translate/games/"
);

/// A game screen at 2560x1440 (as on the owner's screen) with its recorded
/// PP-OCR read grouped into blocks and a stand-in translation per block.
pub(super) fn screen(name: &str) -> (Vec<u8>, Vec<Block>, Vec<String>) {
    let img = image::open(format!("{DIR}{name}.jpg")).unwrap();
    let img = img.resize_exact(2560, 1440, image::imageops::FilterType::Triangle);
    let rgba = img.to_rgba8().into_raw();
    let read: Vec<TextBlock> =
        serde_json::from_slice(&std::fs::read(format!("{DIR}{name}.pp.json")).unwrap()).unwrap();
    let lines: Vec<_> = read.into_iter().map(|b| to_line(b, 2560, 1440)).collect();
    let blocks = group_blocks(&lines);
    let tr = blocks
        .iter()
        .map(|b| format!("Translated {}", b.text))
        .collect();
    (rgba, blocks, tr)
}

#[test]
#[ignore]
fn perf_stream_redraws() {
    for name in ["menu", "gacha", "quest"] {
        let (rgba, blocks, tr) = screen(name);
        let t = Instant::now();
        let _ = draw::Fonts::new();
        let fonts = t.elapsed();
        let mut timings = Timings::default();
        // five partial frames (a fifth more each), then the final one
        let t = Instant::now();
        for k in 1..=5 {
            let n = blocks.len() * k / 6;
            let part: Vec<String> = (tr.iter().enumerate())
                .map(|(i, t)| if i < n { t.clone() } else { String::new() })
                .collect();
            let _ = draw(
                &rgba,
                (2560, 1440),
                "en",
                &blocks,
                &part,
                &mut timings,
                false,
            );
        }
        let partials = t.elapsed();
        let t = Instant::now();
        let _ = draw(&rgba, (2560, 1440), "en", &blocks, &tr, &mut timings, false);
        eprintln!(
            "PERF {name}: {} blocks; Fonts::new {fonts:?}; 5 partials {partials:?}; final {:?}",
            blocks.len(),
            t.elapsed()
        );
    }
}

#[test]
#[ignore]
fn perf_stream_redraws_after() {
    for name in ["menu", "gacha", "quest"] {
        let (rgba, blocks, tr) = screen(name);
        let mut timings = Timings::default();
        let mut fonts = draw::Fonts::new();
        let t = Instant::now();
        for k in 1..=5 {
            let n = blocks.len() * k / 6;
            let part: Vec<String> = (tr.iter().enumerate())
                .map(|(i, t)| if i < n { t.clone() } else { String::new() })
                .collect();
            let _ = draw_in(
                &mut fonts,
                &rgba,
                (2560, 1440),
                "en",
                &blocks,
                &part,
                &mut timings,
                false,
            );
        }
        let partials = t.elapsed();
        eprintln!("PERF-AFTER {name}: 5 partials {partials:?}");
    }
}
