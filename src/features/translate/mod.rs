//! Full-screen translate, image side: group OCR lines into blocks (the AI
//! gets whole sentences), erase each block's glyphs from the screenshot and
//! draw the translation in their place, never a box over them.
//!
//! Flow: OCR lines -> [`group_blocks`] -> AI translates each `Block::text`
//! (see [`MARKUP`]) -> [`render`] on the captured RGBA frame.
//! `pipeline::translate_frame` runs it once; live translate (`crate::live_core`,
//! its engines in `live_translate::live`) per region whose text changed.

mod accents;
pub(crate) mod action;
mod draw;
pub use draw::Fonts;
mod erase;
mod glossary;
// (the glossary: Settings' editor and the pill read it through here)
pub(crate) use glossary::screen as glossary_screen;
pub(crate) use glossary::store as glossary_store;
pub(crate) use glossary::{Glossary, Term};
pub mod lang;
pub(crate) mod mt;
mod online;
pub mod pipeline;
pub(crate) use pipeline::to_line;
pub(crate) mod screens;
#[cfg(test)]
pub(crate) mod tests;

/// Rules for the AI prompt. `render` draws `[[...]]` spans in the block's
/// accent colour (e.g. a gold name) when the original had one, otherwise in
/// its normal colour; the brackets are never drawn. A translation about as
/// long as the original keeps its size (longer ones shrink, then wrap).
pub const MARKUP: &str = "Wrap names of people, places and items (words a game usually shows \
in a highlight colour) in double square brackets, e.g. [[Sunstone]]. Use no other brackets \
or markup. Keep each translation about as long as the original.";

/// One OCR line. `bounds` = x, y, w, h in image pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub bounds: [f32; 4],
    pub text: String,
}

/// Lines that read as one paragraph, top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub lines: Vec<Line>,
    /// The lines' texts joined with spaces: what gets translated.
    pub text: String,
    /// Union of the line boxes, x, y, w, h.
    pub bounds: [f32; 4],
}

/// A label and its field's value read as one line ("Nombres de municipios:
/// Inglés", the value in a game's drop-down) are cut where the field
/// starts: the label is translated and drawn on the panel, the value inside
/// its field. Only a line with a label (`: ` then more) is looked at.
pub fn split_fields(rgba: &[u8], w: usize, h: usize, lines: &[Line]) -> Vec<Line> {
    // (OCR may drop the space: "municipios:Inglés"; "10:30" is no label)
    let labelled = |l: &Line| {
        l.text.find(':').filter(|&k| {
            let rest = l.text[k + 1..].trim_start();
            rest.starts_with(char::is_alphabetic)
        })
    };
    if rgba.len() != w * h * 4 || !lines.iter().any(|l| labelled(l).is_some()) {
        return lines.to_vec();
    }
    let mut scratch = rgba.to_vec();
    let mut out = Vec::with_capacity(lines.len());
    for l in lines {
        let [x, y, lw, lh] = l.bounds;
        let cut = labelled(l)
            .zip(labelled(l).and_then(|_| erase::field_start(&mut scratch, w, h, l.bounds)))
            .filter(|&(_, f)| (f as f32) > x + 0.25 * lw && (f as f32) < x + 0.9 * lw);
        match cut {
            Some((k, f)) => {
                let fx = f as f32;
                out.push(Line {
                    bounds: [x, y, fx - 2.0 - x, lh],
                    text: l.text[..k + 1].to_string(),
                });
                out.push(Line {
                    bounds: [fx, y, x + lw - fx, lh],
                    text: l.text[k + 1..].trim_start().to_string(),
                });
            }
            None => out.push(l.clone()),
        }
    }
    out
}

/// Groups lines (in reading order) into blocks: a wrapped paragraph becomes
/// one block, list items and labels stay separate. A line continues the
/// latest block whose last line sits right above it in the same column, so
/// columns side by side (read interleaved, row by row) still group.
/// ponytail: heuristic (see [`continues`]); the AI step can re-split with
/// context later.
pub fn group_blocks(lines: &[Line]) -> Vec<Block> {
    let lines = join_rows(lines);
    let mut out: Vec<Block> = Vec::new();
    for l in &lines {
        let [x, y, w, h] = l.bounds;
        // a line read in between (that did not join) keeps them apart: one
        // block's box never covers another's line
        let between = |p: &Line| {
            out.iter().flat_map(|b| &b.lines).any(|m| {
                let [mx, my, mw, _] = m.bounds;
                my > p.bounds[1] && my < y && mx < x + w && x < mx + mw
            })
        };
        // nor across a line OCR missed: the step from the last line is about
        // the paragraph's own line pitch
        let in_step = |b: &Block| match &b.lines[..] {
            [.., q, p] => y - p.bounds[1] <= 1.5 * (p.bounds[1] - q.bounds[1]),
            _ => true,
        };
        match out.iter().rposition(|b| {
            let p = b.lines.last().expect("never empty");
            continues(p, l) && !between(p) && in_step(b)
        }) {
            Some(i) => {
                let b = &mut out[i];
                b.lines.push(l.clone());
                b.text = format!("{} {}", b.text, l.text);
                let [bx, by, bw, bh] = b.bounds;
                let (x1, y1) = ((bx + bw).max(x + w), (by + bh).max(y + h));
                let (x0, y0) = (bx.min(x), by.min(y));
                b.bounds = [x0, y0, x1 - x0, y1 - y0];
            }
            None => out.push(Block {
                lines: vec![l.clone()],
                text: l.text.clone(),
                bounds: l.bounds,
            }),
        }
    }
    out
}

/// Fragments of one line joined back: a detector splits a widely spaced
/// line at its word gaps ("El sendero" | "está" | "abierto"), and each
/// fragment alone translates to nonsense ("He's here.") at its own size.
/// The next fragment (reading order) joins when it sits on the same row,
/// about as tall, their OCR boxes overlap (a detector's boxes reach past
/// the ink, so a split line's fragments overlap; separate items, a heading
/// and its "hide" button 2 px apart, do not), and the sentence goes on: it
/// starts lower case, or
/// both are capitals (a sign's title), and the first is no label ("Fecha:" |
/// "1 Ene 1950" stay apart).
fn join_rows(lines: &[Line]) -> Vec<Line> {
    let caps = |t: &str| t.chars().any(char::is_alphabetic) && !t.chars().any(char::is_lowercase);
    let mut out: Vec<Line> = Vec::new();
    for l in lines {
        let [x, y, w, h] = l.bounds;
        if let Some(p) = out.last_mut() {
            let [px, py, pw, ph] = p.bounds;
            let (lo, overlap) = (ph.min(h), (py + ph).min(y + h) - py.max(y));
            // between the OCR boxes (`pipeline::to_line` pads 0.1 of the
            // OCR height each side)
            let gap = x - (px + pw) + 0.1 * (ph + h) / 1.3;
            let goes_on =
                l.text.starts_with(char::is_lowercase) || (caps(&p.text) && caps(&l.text));
            if overlap > 0.6 * lo
                && ph.max(h) / lo < 1.5
                && (-lo..0.0).contains(&gap)
                && goes_on
                && !p.text.trim_end().ends_with(':')
            {
                let (x0, y0) = (px.min(x), py.min(y));
                let (x1, y1) = ((px + pw).max(x + w), (py + ph).max(y + h));
                p.bounds = [x0, y0, x1 - x0, y1 - y0];
                p.text = format!("{} {}", p.text, l.text);
                continue;
            }
        }
        out.push(l.clone());
    }
    out
}

/// Words a line never ends on unless it wraps (articles, prepositions,
/// conjunctions) in the Latin-script languages offline MT reads.
const JOINERS: &[&str] = &[
    "a", "an", "the", "of", "to", "in", "for", "with", "and", "or", "de", "del", "la", "el", "los",
    "las", "al", "y", "o", "en", "con", "por", "para", "un", "una", "des", "du", "le", "les", "et",
    "ou", "au", "aux", "avec", "pour", "der", "die", "das", "und", "oder", "zu", "mit", "für",
    "von", "da", "do", "dos", "e", "em", "di", "il", "lo", "gli", "per",
];

/// `l` is the next line of the paragraph `p` ends: right below it, same left
/// edge (or same centre: subtitles), about the same size, not wider by more
/// than a few words (a narrow column beside a picture does not join the full
/// width below it), the sentence goes on, and neither is a list of items
/// (`a · b · c`).
fn continues(p: &Line, l: &Line) -> bool {
    let [x, y, w, h] = l.bounds;
    let [px, py, pw, ph] = p.bounds;
    let gap = y - (py + ph);
    // a right-to-left paragraph shares its right edge (Arabic), its lines
    // tight: Arabic has no capitals to tell a heading under a paragraph that
    // ends without its full stop (OCR drops it) from a next line
    let rtl_col = rtl_text(&p.text)
        && rtl_text(&l.text)
        && (px + pw - x - w).abs() < 0.6 * h
        && gap < 0.3 * h;
    let same_col =
        (px - x).abs() < 0.6 * h || (px + pw / 2.0 - x - w / 2.0).abs() < 0.6 * h || rtl_col;
    let close = gap < 0.6 * h && y > py;
    // OCR boxes of one font vary with ascenders, descenders and brackets
    let similar = ph.max(h) / ph.min(h) < 1.45;
    let fits = w < pw + 5.0 * h;
    let list = |t: &str| t.contains(['·', '•', '|']);
    // a line ending on an article or a preposition is cut mid-phrase
    // ("Revoluciones de la" | "Luna": one TOC entry wrapped)
    let cut = p
        .text
        .rsplit(' ')
        .next()
        .is_some_and(|w| JOINERS.contains(&w.to_lowercase().as_str()) && p.text.contains(' '));
    let goes_on = l.text.starts_with(char::is_lowercase)
        || cut
        || (p.text.chars().count() > 30 && !p.text.ends_with(['.', '!', '?', ':']));
    // an address bar is never one block with the page under it ("...org/wiki/
    // Système_solaire WIKIPÉDIA": the logo's word made it a sentence)
    let code = |t: &str| pipeline::code(t);
    // a key hint starts an item of its own ("[V] Questgebiet anzeigen" under
    // a quest's goal is no next line of it)
    // (a citation "[12]" wrapped to the line start goes on)
    let key = pipeline::key_hint(&l.text).is_some();
    same_col
        && !key
        && close
        && similar
        && fits
        && goes_on
        && !list(&p.text)
        && !list(&l.text)
        && !code(&p.text)
        && !code(&l.text)
}

/// What [`render`] did. Blocks it left as they were: `busy` = the background
/// behind them could not be erased cleanly (a photo, heavy texture), so the
/// original stays rather than a smear; `no_room` = the translation did not
/// fit legibly (>= 70 % of the original size) in the free space around it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawn {
    pub drawn: usize,
    pub busy: usize,
    pub no_room: usize,
    /// Per block (in order): where its translation may be drawn, x, y, w, h.
    pub rooms: Vec<[f32; 4]>,
    /// Per block (in order): the box its drawn translation's glyphs span,
    /// x, y, w, h (zeros when the block was left as it was).
    pub ink: Vec<[f32; 4]>,
}

/// Erase uncertainty (`erase::LineStyle::residual`) above which a line's
/// background counts as busy. Flat, gradient, textured and translucent game
/// panels measure 6-12, an outlined subtitle on jagged trees 22, text on a
/// photo's fine detail 39 (test: `busy_background_threshold`).
const BUSY: f32 = 30.0;

/// The lower median: one big outlier moves nobody, and a pair stays as read. None of none (a
/// line whose measured height is not a real one isn't even its own sibling).
fn middle(mut v: Vec<f32>) -> Option<f32> {
    v.sort_by(f32::total_cmp);
    v.get(v.len().checked_sub(1)? / 2).copied()
}

#[cfg(test)]
/// Replaces each block's text in `rgba` (width x height, 4 bytes per pixel)
/// with `translations[i]` (may contain [`MARKUP`] spans). Blocks without a
/// translation (or with an empty one) are left untouched, and so are blocks
/// over a busy background or whose translation does not fit ([`Drawn`]).
/// `rtl` = the target language is right-to-left (Arabic): text is
/// right-aligned to the block's right edge (blocks in one left-aligned column
/// share the column's right edge, as far as the space is free); otherwise
/// left-aligned. Centred text stays centred. A short label may grow one em
/// toward its line end, into free space only. The redraw never grows past
/// the original size and never covers another block or a picture.
pub fn render(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    blocks: &[Block],
    translations: &[String],
    rtl: bool,
) -> Drawn {
    render_with(
        rgba,
        width,
        height,
        blocks,
        translations,
        rtl,
        Tweak::default(),
    )
}

/// What the user set over the matched look (Studio's Edit text): size (em),
/// colour, weight. `None` = matched to the original.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tweak {
    pub em: Option<f32>,
    pub colour: Option<[u8; 3]>,
    pub bold: Option<bool>,
    /// Selected words translated in place: grow into free space and shrink rather than
    /// truncating with an ellipsis.
    pub selected_word: bool,
}

/// `render` with the user's own size, colour and weight over the matched ones.
pub fn render_with(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    blocks: &[Block],
    translations: &[String],
    rtl: bool,
    tweak: Tweak,
) -> Drawn {
    render_in(
        &mut draw::Fonts::new(),
        rgba,
        width,
        height,
        blocks,
        translations,
        rtl,
        tweak,
    )
}

/// `render_with` on the caller's `fonts`: one job's updates (the streaming frames, a
/// live session's patches) share the parsed faces and the glyph cache.
#[allow(clippy::too_many_arguments)]
pub fn render_in(
    fonts: &mut Fonts,
    rgba: &mut [u8],
    width: u32,
    height: u32,
    blocks: &[Block],
    translations: &[String],
    rtl: bool,
    tweak: Tweak,
) -> Drawn {
    let dims = (width as usize, height as usize);
    let mut report = Drawn::default();
    if rgba.len() != dims.0 * dims.1 * 4 {
        return report;
    }
    // the free space around each block, read before anything is erased
    report.rooms = blocks
        .iter()
        .map(|b| room(rgba, dims, b, blocks, rtl, tweak.selected_word))
        .collect();
    // erase every block first, so a long translation is never erased by a neighbour
    let mut todo = Vec::new();
    for (i, (b, t)) in blocks.iter().zip(translations).enumerate() {
        if t.trim().is_empty() {
            continue;
        }
        let mut undo = Vec::new();
        let styles: Vec<erase::LineStyle> = (b.lines.iter())
            .map(|l| {
                let (mut s, u) = erase::erase_line(rgba, dims.0, dims.1, l.bounds);
                undo.push(u);
                if let Some(c) = tweak.colour {
                    (s.color, s.accent) = (c, None);
                }
                s
            })
            .collect();
        todo.push((i, t, styles, undo));
    }
    let mut fits = Vec::new();
    let mut restore = Vec::new();
    let mut placed = Vec::new();
    for (i, t, styles, undo) in todo {
        let b = &blocks[i];
        // never over an icon or a frame the erase left (a radio button, a
        // field's edge), and a label after one stays by it, in its own box
        let [rx, ry, rw, rh] = report.rooms[i];
        let x0 = (styles.iter()).fold(rx, |x, s| x.max(s.text_x[0] as f32));
        let x1 = (styles.iter()).fold(rx + rw, |x, s| x.min(s.text_x[1] as f32));
        let x1 = match styles.iter().any(|s| s.text_x[0] > i32::MIN) {
            true => x1.min(b.bounds[0] + b.bounds[2]),
            false => x1,
        };
        // a value in a field (a game's drop-down) may use the field's width
        let (x0, x1) = match styles.iter().map(|s| s.field).collect::<Option<Vec<_>>>() {
            Some(f) if !f.is_empty() => (
                f.iter().map(|f| f[0] + 2).max().unwrap_or(0) as f32,
                f.iter().map(|f| f[0] + f[2] - 2).min().unwrap_or(0) as f32,
            ),
            _ => (x0, x1),
        };
        report.rooms[i] = [x0, ry, (x1 - x0).max(0.0), rh];
        let p = draw::Placement {
            bounds: report.rooms[i],
            line_h: b.lines[0].bounds[3],
            texts: b.lines.iter().map(|l| l.text.clone()).collect(),
            centred: centred(b, dims.0 as f32),
            right: !rtl && rtl_text(&b.text),
            styles,
            rtl,
            shared_em: None,
            em: tweak.em,
            bold: tweak.bold,
            selected_word: tweak.selected_word,
        };
        placed.push((i, t, p, undo));
    }
    // buttons of one size (one line each, one height, one edge or centre)
    // get one size: the middle reading (one thin-banded label reads small)
    let sibling = |a: &draw::Placement, b: &draw::Placement| {
        let [ax, _, aw, _] = a.bounds;
        let [bx, _, bw, _] = b.bounds;
        a.texts.len() == 1
            && b.texts.len() == 1
            && (a.line_h - b.line_h).abs() <= 0.08 * a.line_h
            && [ax - bx, ax + aw - bx - bw, ax + aw / 2.0 - bx - bw / 2.0]
                .iter()
                .any(|d| d.abs() <= 3.0)
    };
    let shared: Vec<Option<f32>> = placed
        .iter()
        .map(|(_, _, a, _)| {
            (a.texts.len() == 1)
                .then(|| {
                    middle(
                        (placed.iter().filter(|(_, _, b, _)| sibling(a, b)))
                            .map(|(_, _, b, _)| draw::original_em(b))
                            .collect(),
                    )
                })
                .flatten()
        })
        .collect();
    for ((i, t, mut p, undo), shared_em) in placed.into_iter().zip(shared) {
        p.shared_em = shared_em;
        let b = &blocks[i];
        let busy = p.styles.iter().any(|s| s.residual > BUSY);
        match (!busy).then(|| draw::fit(fonts, t, &p)).flatten() {
            Some(fit) => fits.push((i, t, p, fit, undo)),
            None => {
                // why a block stays as it was (its place, never its text)
                let [x, y, w, h] = b.bounds.map(|v| v as i32);
                let why = if busy {
                    report.busy += 1;
                    "the background could not be erased cleanly"
                } else {
                    report.no_room += 1;
                    "the translation does not fit legibly"
                };
                crate::log!(
                    "[opencircle] translate: block at {x},{y} {w}x{h} left as it was: {why}"
                );
                restore.push((i, undo));
            }
        }
    }
    separate(fonts, &mut fits, &mut restore, &mut report);
    // put the skipped blocks back, last erased first
    restore.sort_by_key(|(i, _)| std::cmp::Reverse(*i));
    for (at, old) in restore.iter().flat_map(|(_, b)| b.iter().rev()).flatten() {
        rgba[*at..at + 3].copy_from_slice(old);
    }
    report.drawn = fits.len();
    report.ink = vec![[0.0; 4]; blocks.len()];
    for (i, _, p, fit, _) in fits {
        report.ink[i] = draw::ink_rect(&fit);
        draw::draw_block(fonts, rgba, dims, &p, fit);
    }
    report
}

/// What a line looks like now: its size (em), colour and weight, as the
/// erase reads them (what `replace_line` matches).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matched {
    pub em: f32,
    pub colour: [u8; 3],
    pub bold: bool,
}

fn one_line(line: &Line) -> Block {
    Block {
        lines: vec![line.clone()],
        text: line.text.clone(),
        bounds: line.bounds,
    }
}

/// `line`'s matched look (the picture is left as it is).
pub fn matched(rgba: &[u8], width: u32, height: u32, line: &Line) -> Matched {
    let mut copy = rgba.to_vec();
    let dims = (width as usize, height as usize);
    let (style, _) = erase::erase_line(&mut copy, dims.0, dims.1, line.bounds);
    let p = draw::Placement {
        bounds: line.bounds,
        line_h: line.bounds[3],
        texts: vec![line.text.clone()],
        styles: vec![style],
        rtl: false,
        right: false,
        centred: false,
        shared_em: None,
        em: None,
        bold: None,
        selected_word: false,
    };
    let em = draw::original_em(&p);
    Matched {
        em,
        colour: style.color,
        bold: draw::weight(&style, em) >= 600,
    }
}

/// One line's text replaced in place (Snip Studio's Edit text): `render`'s own
/// erase and redraw on a block of that one line, so the new text takes the
/// old one's size, colour, weight and alignment unless `tweak` sets them.
/// `drawn == 0` = the line was left as it was (busy background, or no room).
pub fn replace_line(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    line: &Line,
    text: &str,
    tweak: Tweak,
) -> Drawn {
    let rtl = rtl_text(text);
    render_with(
        rgba,
        width,
        height,
        &[one_line(line)],
        &[text.to_string()],
        rtl,
        tweak,
    )
}

type Fitted<'a> = (
    usize,
    &'a String,
    draw::Placement,
    draw::Fit,
    Vec<erase::Undo>,
);

/// Two translations whose glyphs collide (rows whose boxes overlap, a label
/// beside its value, both widened into the gap between them) each give up
/// half the overlap on the side that faces the other and are fitted again; one
/// that no longer fits is left as it was.
fn separate(
    fonts: &mut draw::Fonts,
    fits: &mut Vec<Fitted>,
    restore: &mut Vec<(usize, Vec<erase::Undo>)>,
    report: &mut Drawn,
) {
    // ponytail: pairwise, one pair settled per round until none collide; a
    // page has hundreds of blocks at most
    for _ in 0..3 + fits.len() {
        let mut hit = None;
        'find: for a in 0..fits.len() {
            for b in a + 1..fits.len() {
                let (ra, rb) = (draw::ink_rect(&fits[a].3), draw::ink_rect(&fits[b].3));
                let ox = (ra[0] + ra[2]).min(rb[0] + rb[2]) - ra[0].max(rb[0]);
                let oy = (ra[1] + ra[3]).min(rb[1] + rb[3]) - ra[1].max(rb[1]);
                if ox > 1.0 && oy > 1.0 {
                    hit = Some((a, b, ra, rb, ox < oy));
                    break 'find;
                }
            }
        }
        let Some((a, b, ra, rb, sideways)) = hit else {
            return;
        };
        let axis = if sideways { 0 } else { 1 };
        let (lo, hi) = if ra[axis] <= rb[axis] { (a, b) } else { (b, a) };
        let (rl, rh) = if lo == a { (ra, rb) } else { (rb, ra) };
        let mid = (rl[axis] + rl[axis + 2] + rh[axis]) / 2.0;
        let mut gone = Vec::new();
        for (k, keep_far) in [(lo, false), (hi, true)] {
            let f = &mut fits[k];
            let r = &mut f.2.bounds;
            let (from, to) = (r[axis], r[axis] + r[axis + 2]);
            let (from, to) = if keep_far {
                (from.max(mid), to)
            } else {
                (from, to.min(mid))
            };
            r[axis] = from;
            r[axis + 2] = (to - from).max(0.0);
            report.rooms[f.0] = *r;
            match draw::fit(fonts, f.1, &f.2) {
                Some(fit) => f.3 = fit,
                None => gone.push(k),
            }
        }
        gone.sort_unstable_by_key(|&k| std::cmp::Reverse(k));
        for k in gone {
            let (i, _, _, _, undo) = fits.remove(k);
            crate::log!(
                "[opencircle] translate: block {i} left as it was: no room beside its neighbour"
            );
            report.no_room += 1;
            restore.push((i, undo));
        }
    }
}

/// Where `b`'s translation may go: its box, widened through free space only
/// (plain background like the box's edge; another block's text, a picture or
/// a frame line stops it): for RTL out to its column's right edge, and, for a
/// single line, one em toward the line end (left for RTL, right otherwise; a
/// paragraph keeps its column's edge). Centred text keeps its box.
fn room(
    rgba: &[u8],
    dims: (usize, usize),
    b: &Block,
    blocks: &[Block],
    rtl: bool,
    selected_word: bool,
) -> [f32; 4] {
    let [x, y, w, h] = b.bounds;
    // ponytail: the OCR box (the line box without its padding) as one em
    let em = if b.lines.len() == 1 {
        b.lines[0].bounds[3] / 1.3
    } else {
        0.0
    };
    let extra = if selected_word {
        (3.0 * w).max(6.0 * em)
    } else {
        em
    };
    if centred(b, dims.0 as f32) {
        if selected_word {
            let left = free(rgba, dims, b, x, x - extra);
            let right = free(rgba, dims, b, x + w, x + w + extra);
            let sym = (x - left).min(right - (x + w));
            return [x - sym, y, w + 2.0 * sym, h];
        }
        return b.bounds;
    }
    let (mut x0, mut x1) = (x, x + w);
    if rtl {
        // not when another block shares the row on that side (captions side
        // by side, a setting and its value): the text stays under its own
        let right = column_right(b, blocks);
        let beside = blocks.iter().any(|o| {
            let [ox, oy, _, oh] = o.bounds;
            ox >= x1 && ox < right && (oy + oh).min(y + h) - oy.max(y) > 0.5 * h.min(oh)
        });
        x1 = if beside {
            x1
        } else {
            free(rgba, dims, b, x1, right)
        };
        x0 = free(rgba, dims, b, x0, x0 - extra);
    } else if rtl_text(&b.text) {
        // a right-to-left original keeps its right edge (`Placement::right`)
        // and grows to the left, where its lines end: to its column's left
        // edge, a single line half its width more (or `extra` for selected words)
        // where that is free.
        let line_em = b.lines[0].bounds[3] / 1.3;
        let left = match (b.lines.len(), selected_word) {
            (1, true) => column_left(b, blocks).min(x0 - extra),
            (1, false) => column_left(b, blocks).min(x0 - 0.5 * w) - line_em,
            _ => column_left(b, blocks) - line_em,
        };
        x0 = free(rgba, dims, b, x0, left);
    } else {
        x1 = free(rgba, dims, b, x1, x1 + extra);
    }
    [x0, y, x1 - x0, h]
}

/// Most of `t`'s letters are of a right-to-left script (Arabic, Hebrew).
fn rtl_text(t: &str) -> bool {
    use lang::Script::{Arabic, Hebrew};
    let letters = t.chars().filter(|c| c.is_alphabetic());
    let (n, rtl) = letters.fold((0, 0), |(n, r), c| {
        (n + 1, r + (Arabic.has(c) || Hebrew.has(c)) as usize)
    });
    rtl * 2 > n
}

/// Left edge of the right-aligned column `b` sits in (an Arabic page's
/// paragraphs): mirrored from [`column_right`].
fn column_left(b: &Block, blocks: &[Block]) -> f32 {
    let [x, y, w, _] = b.bounds;
    let lh = b.lines[0].bounds[3];
    blocks
        .iter()
        .filter(|o| {
            let olh = o.lines[0].bounds[3];
            (o.bounds[0] + o.bounds[2] - x - w).abs() < lh.max(8.0)
                && (o.bounds[1] - y).abs() < 8.0 * lh
                && (olh - lh).abs() * 3.0 < lh
        })
        .map(|o| o.bounds[0])
        .fold(x, f32::min)
}

/// From the box edge at `from` toward `to` (either way): how far the pixel
/// columns over `b`'s rows stay like the first one, row by row (90 % of the
/// rows within 16 plus twice the background's grain): a pill or a picture
/// edge, another block's text or a frame line stops it.
fn free(rgba: &[u8], (iw, ih): (usize, usize), b: &Block, from: f32, to: f32) -> f32 {
    let [_, y, _, h] = b.bounds;
    let (y0, y1) = (y.max(0.0) as usize, ((y + h) as usize).min(ih));
    let last = iw as f32 - 1.0;
    let (start, end) = (from.clamp(0.0, last) as usize, to.clamp(0.0, last) as usize);
    if y1 <= y0 + 1 || start == end {
        return from;
    }
    let px = |x: usize, y: usize| &rgba[(y * iw + x) * 4..(y * iw + x) * 4 + 3];
    let diff = |a: &[u8], b: &[u8]| (0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap_or(0);
    // grain: the median step between neighbouring pixels of the first column
    let mut steps: Vec<u8> = (y0..y1 - 1)
        .map(|y| diff(px(start, y), px(start, y + 1)))
        .collect();
    steps.sort_unstable();
    let tol = 16 + 2 * steps[steps.len() / 2];
    // the first column must be the block's own background, not past the
    // edge of a pill or a panel it sits in: like the box's padding just in
    let inside = if end > start {
        start.saturating_sub(1)
    } else {
        (start + 1).min(iw - 1)
    };
    let changed = (y0..y1).filter(|&y| diff(px(start, y), px(inside, y)) > tol);
    if changed.count() * 10 > (y1 - y0) * 3 {
        return from;
    }
    let plain = |x: usize| {
        let odd = (y0..y1).filter(|&y| diff(px(x, y), px(start, y)) > tol);
        odd.count() * 10 <= y1 - y0
    };
    let mut x = start;
    while x != end {
        let next = if end > start { x + 1 } else { x - 1 };
        if !plain(next) {
            break;
        }
        x = next;
    }
    if x == start { from } else { x as f32 }
}

/// Right edge of the left-aligned column `b` sits in (a menu, a quest list):
/// mirrored to RTL, the column shares one right edge instead of going ragged.
fn column_right(b: &Block, blocks: &[Block]) -> f32 {
    let [x, y, _, _] = b.bounds;
    let lh = b.lines[0].bounds[3];
    blocks
        .iter()
        .filter(|o| {
            let olh = o.lines[0].bounds[3];
            (o.bounds[0] - x).abs() < lh.max(8.0)
                && (o.bounds[1] - y).abs() < 8.0 * lh
                && (olh - lh).abs() * 3.0 < lh
        })
        .map(|o| o.bounds[0] + o.bounds[2])
        .fold(b.bounds[0] + b.bounds[2], f32::max)
}

/// Centred text: a paragraph whose lines share a centre but not a left edge,
/// or a single line in the middle of the screen.
/// ponytail: a single centred line in an off-centre panel reads as left-aligned.
fn centred(b: &Block, width: f32) -> bool {
    let mid = |l: &Line| l.bounds[0] + l.bounds[2] / 2.0;
    match &b.lines[..] {
        [l] => (mid(l) - width / 2.0).abs() < width * 0.02,
        [first, rest @ ..] => rest.iter().all(|l| {
            (mid(l) - mid(first)).abs() < l.bounds[3] * 0.5
                && (l.bounds[0] - first.bounds[0]).abs() > l.bounds[3]
        }),
        [] => false,
    }
}
