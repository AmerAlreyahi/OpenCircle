//! Scrolling-capture stitcher (spike S5, production port).
//!
//! Feed it successive captures of one screen region while the content scrolls
//! down (`BothWays`: up as well). Per frame: a colour signature per row in 4 px bins (right-hand scrollbar
//! strip left out), sticky header/footer = rows fixed in the moving pairs,
//! the frame's place in the page so far = lowest mean row cost over informative
//! rows, around where the last frame was (else anywhere in the page). Output
//! pixels are always copied from a real frame, never blended. Pure: no I/O, no
//! platform code.

use std::borrow::Cow;

use crate::shared::platform::capture::shrink::Shrink;

mod both;
mod page;
pub use both::BothWays;
use page::Page;

/// Hard cap on the stitched height, in pixels.
pub const MAX_HEIGHT: u32 = 100_000;
/// And on the finished picture's pixels: Copy and Save need it whole, once more or twice (100,000
/// rows at up to 2,684 px wide, 52,000 on a 5,120 px screen).
// ponytail: one number for every PC; ask how much memory is free if someone needs more.
const MAX_BYTES: usize = 1 << 30;

/// Pixels per signature bin. Fine enough that two text lines differing in one
/// character differ in a bin (64 bins over the width could not tell them apart).
const BIN_PX: usize = 4;
/// A bin whose mean differs more than this in any channel is a mismatch. Per
/// channel: pastel bands of equal luma (pink vs green) must not match.
const BIN_BAD: u8 = 24;
/// A row is informative when one channel's range reaches this (flat rows match anywhere).
const FLAT: u8 = 24;
/// Largest mean row cost accepted for an offset, in percent of the row cap: up to
/// ~40 % of the overlap may be covered by things that do not scroll with the page.
const ACCEPT_PCT: u64 = 40;
/// Informative overlap rows needed, at minimum, to trust an offset.
const MIN_MATCH: usize = 8;
/// Mean row cost (mismatched bins a row) under which a second offset, away
/// from the best, makes the match ambiguous.
const RIVAL: f64 = 0.05;
/// Two rows this close in a channel are the same pixels: what scrolls on a screen is copied
/// exactly, so among places that all match within `BIN_BAD` the true one matches this well.
const FINE: u8 = 3;
/// The share of rows a real step has to the pixel (real recordings: 74 % and more, the rest
/// animation, popups and carets).
const EXACT: f64 = 0.5;
/// The same for a place found once the page was lost, or far off: a guess at a page that repeats
/// itself, so it must be plain.
const EXACT_LOST: f64 = 0.75;
/// The share of whole rows, what stood still too, under which a frame that adds rows is doubted:
/// what it painted over is kept (`Stitcher::before`). A side panel stands still, but so did half
/// of a browser's picture caught before it had moved (its other tiles had): that got into the
/// page, and no frame after it fitted (Windows VM, 2026-12-29).
const CLEAN: f64 = 0.9;
/// Rows looked at to see whether a place may be `EXACT` (`Stitcher::plausible`).
const SAMPLE: usize = 64;
/// How far above the best mean cost a place with more rows is still looked at (share of the cap).
const WIDER: f64 = 0.05;
/// Rows (px) in place in a row that make something floating: more than the gap between lines.
const FLOAT_ROWS: usize = 16;
/// Lookalikes compared that finely at most (a page of equal lines has hundreds).
const FINE_MOST: usize = 24;
/// How far (px) a rival offset must be from the best to count: nearer ones
/// differ by a few rows over plain stretches, not by a section.
const RIVAL_GAP: usize = 8;
/// Largest scroll step accepted, in percent of the scrolling body. Bigger steps
/// leave too little overlap to tell from a blank-row coincidence.
const MAX_STEP_PCT: usize = 90;

/// Per-row signatures: the mean of every `BIN_PX` bin, row after row; in a row all bins' R, then
/// their G, then B (`mismatched` compares 32 bins at once that way).
#[derive(Clone, Default)]
struct Rows {
    /// Bytes per row (3 per bin).
    n: usize,
    /// Mismatched bins counted per row (1/8 of them): a row costs at most this,
    /// so rows spoilt by something that does not scroll (popup, video) weigh
    /// little, and a small animation inside a row still lets it match.
    cap: u32,
    sig: Vec<u8>,
    info: Vec<bool>,
}

impl Rows {
    fn row(&self, y: usize) -> &[u8] {
        &self.sig[y * self.n..(y + 1) * self.n]
    }

    fn truncate(&mut self, rows: usize) {
        self.sig.truncate(rows * self.n);
        self.info.truncate(rows);
    }

    /// `ys` of `other` added at the end.
    fn extend(&mut self, other: &Rows, ys: std::ops::Range<usize>) {
        self.sig
            .extend_from_slice(&other.sig[ys.start * other.n..ys.end * other.n]);
        self.info.extend_from_slice(&other.info[ys]);
    }
}

/// Right-hand strip (px) ignored when matching: where a scrollbar thumb moves.
fn scrollbar_strip(w: usize) -> usize {
    (w / 40).clamp(6, 24).min(w / 4)
}

/// `strip`: px at the right left out (at least the scrollbar's, `scrollbar_strip`).
fn rows(rgba: &[u8], w: usize, h: usize, strip: usize) -> Rows {
    let strip = strip.max(scrollbar_strip(w)).min(w.saturating_sub(BIN_PX));
    let bins = ((w - strip) / BIN_PX).max(1).min(w);
    let px = (bins * BIN_PX).min(w);
    let n = bins * 3;
    let (mut sig, mut info) = (Vec::with_capacity(n * h), Vec::with_capacity(h));
    for row in rgba.chunks_exact(w * 4).take(h) {
        let start = sig.len();
        sig.resize(start + n, 0);
        let r = &mut sig[start..];
        for (i, bin) in row.as_chunks::<4>().0[..px].chunks(BIN_PX).enumerate() {
            let mut sum = [0u32; 3];
            for p in bin {
                sum[0] += p[0] as u32;
                sum[1] += p[1] as u32;
                sum[2] += p[2] as u32;
            }
            for (c, v) in sum.into_iter().enumerate() {
                r[c * bins + i] = (v / bin.len() as u32) as u8;
            }
        }
        let range = |plane: &[u8]| {
            let (mn, mx) = (plane.iter()).fold((255u8, 0u8), |(a, b), &v| (a.min(v), b.max(v)));
            mx.saturating_sub(mn)
        };
        info.push(r.chunks_exact(bins).any(|plane| range(plane) >= FLAT));
    }
    Rows {
        n,
        cap: (bins as u32 / 8).max(4),
        sig,
        info,
    }
}

/// Bins of `b`'s row that are not `a`'s to the pixel, those that did not change since `prev`
/// left out (`bad`).
fn unlike(a: &[u8], b: &[u8], prev: &[u8]) -> u32 {
    mismatched(a, b, prev, FINE, u32::MAX)
}

/// Bins where `b` is further than `far` from `a` in a channel, and from `z` too, counted up to
/// `cap`. The stitcher's hot loop (a frame that fits nowhere: a million rows, 230-640 ms on a
/// laptop bin by bin, 2026-12-28): plain loops over 32 bins, which the compiler vectorises.
fn mismatched(a: &[u8], b: &[u8], z: &[u8], far: u8, cap: u32) -> u32 {
    const LANES: usize = 32;
    let bins = b.len() / 3;
    let mut n = 0;
    for i in (0..bins).step_by(LANES) {
        n += match bins - i >= LANES {
            true => apart::<LANES>(a, b, z, bins, i, LANES, far),
            false => apart::<LANES>(a, b, z, bins, i, bins - i, far),
        };
        if n >= cap {
            return cap;
        }
    }
    n
}

/// `mismatched` for the `m` (at most `N`) bins from `i` on.
#[inline(always)]
fn apart<const N: usize>(
    a: &[u8],
    b: &[u8],
    z: &[u8],
    bins: usize,
    i: usize,
    m: usize,
    far: u8,
) -> u32 {
    let differ = |x: &[u8]| {
        let mut on = [0u8; N];
        for c in 0..3 {
            let at = c * bins + i;
            for ((on, x), y) in on.iter_mut().zip(&x[at..at + m]).zip(&b[at..at + m]) {
                *on |= u8::from(x.abs_diff(*y) > far);
            }
        }
        on
    };
    let first = differ(a);
    if first == [0; N] {
        return 0;
    }
    let both = first.iter().zip(differ(z)).map(|(x, y)| u32::from(x & y));
    both.sum()
}

/// Bins where two rows differ by more than `BIN_BAD` in a channel, counted up
/// to `cap`. With `still` (b's row in the previous frame at the same screen
/// spot), bins where b did not change are left out: a popup or chat bubble that
/// floats over the page stays put while the page scrolls under it.
fn bad(a: &[u8], b: &[u8], still: Option<&[u8]>, cap: u32) -> u32 {
    mismatched(a, b, still.unwrap_or(a), BIN_BAD, cap)
}

/// Same row, give or take one spoilt bin (a blinking cursor).
fn same(a: &[u8], b: &[u8]) -> bool {
    bad(a, b, None, 2) <= 1
}

/// Most changed width (px, in all) a fixed row may have: a scrollbar
/// thumb, a spinner, a caret.
const SMALL_PX: usize = 64;
/// Moving pairs whose bands are voted on (`Stitcher::recent`).
const RECENT: usize = 5;

/// Same row but for a few changed bins (`SMALL_PX`): a scrollbar thumb or a
/// spinner in a fixed bar, or a line whose number changed.
fn still(a: &[u8], b: &[u8]) -> bool {
    bad(a, b, None, (SMALL_PX / BIN_PX + 1) as u32) <= (SMALL_PX / BIN_PX) as u32
}

/// The longest run from the start whose votes sum highest.
fn run(votes: impl Iterator<Item = i32>) -> usize {
    let (mut sum, mut best, mut k) = (0, 0, 0);
    for (i, v) in votes.enumerate() {
        sum += v;
        if sum >= best {
            (best, k) = (sum, i + 1);
        }
    }
    k
}

/// Fixed (top, bottom) bands of a pair that scrolled down by `d`, thumb
/// and all: a scrollbar thumb that runs through a fixed bar changes its
/// rows, so `fixed_rows` took them for page (a chat app's prompt box, 25 %
/// of the area, stitched again and again in place of the messages, owner
/// 2026-11-03). From each edge, the rows `still` in place each vote: fixed
/// when they match in place better than scrolled by `d`, page when worse
/// (a line whose number changed: page), none on a tie (plain rows); the
/// band is the run whose votes sum highest.
fn bands(a: &Rows, b: &Rows, d: usize) -> (usize, usize) {
    let (h, all) = (a.info.len(), a.n as u32);
    let cost = |x: &[u8], y: &[u8]| bad(x, y, None, all);
    let vote = |here: u32, moved: u32| (here < moved) as i32 - (moved < here) as i32;
    let held = |y: &usize| still(a.row(*y), b.row(*y));
    let top = run((0..h - d)
        .take_while(held)
        .map(|y| vote(cost(a.row(y), b.row(y)), cost(a.row(y + d), b.row(y)))));
    let bot = run((d..h)
        .rev()
        .take_while(held)
        .map(|y| vote(cost(a.row(y), b.row(y)), cost(a.row(y), b.row(y - d)))));
    (top, bot)
}

/// Fixed (top, bottom) row counts between two frames, or None when the pair
/// looks unmoved (everything fixed), which says nothing about sticky bars.
fn fixed_rows(a: &Rows, b: &Rows) -> Option<(usize, usize)> {
    let h = a.info.len();
    let eq = |y: usize| same(a.row(y), b.row(y));
    let top = (0..h).take_while(|&y| eq(y)).count();
    let bot = (0..h).rev().take_while(|&y| eq(y)).count();
    (top + bot < h).then_some((top, bot))
}

/// Where frame `b` is in the page: the offset d (one of `ds`) such that b's
/// body row y (frame row `t + y`, `y < h`) shows page row `at + y + d`
/// (`at` = the page row the last frame located, `prev`, showed at frame row
/// `t`): the lowest mean row cost over b's evidence rows, against the page
/// itself (`page`, `page_rows` of them), not only the last frame, so a
/// frame anywhere in what is captured is found again.
/// Evidence = informative rows that changed at their spot (against
/// `prev`): a row that stayed put (a sticky bar, even one that appeared
/// later and so is not in the fixed header) matches any offset whose
/// overlap it fills, and so made a short scroll back up read as a step
/// down by nearly a screen (the owner's README, 2026-11-02: sections twice,
/// the limit reached). So do the rows at the edges that changed only a
/// little (`still`: a fixed bar with a caret, a spinner or a scrollbar
/// thumb in it; a chat app's prompt box made a step down read as a scroll
/// back up by most of a screen): left out while enough other rows changed
/// (a document whose lines differ only in their numbers has only those).
/// `d: 0` also means "nothing changed that says anything, assume no
/// movement"; None = no trustworthy match (animated frame, too-large step).
/// Not `sure` when another offset, `RIVAL_GAP` away or more, with as much
/// evidence, matches about as well (repeated rows).
/// The page's first `t` rows show the fixed bar, not the document under it, and so do its last
/// ones until rows were added (`page_rows`: without them): no frame is measured against them
/// (the true place lost to a lookalike there).
#[allow(clippy::too_many_arguments)]
fn offset(
    page: &Rows,
    page_rows: usize,
    prev: &Rows,
    b: &Rows,
    (t, h): (usize, usize),
    at: isize,
    ds: &[isize],
    quiet: &[usize],
    floats: &Floats,
) -> Option<Found> {
    let evidence = Evidence::of(prev, b, t, h);
    if evidence.rows.is_empty() {
        return Some(Found {
            d: 0,
            sure: true,
            ..Found::default()
        });
    }
    let (info, whole) = (&evidence.rows, evidence.whole);
    let need = MIN_MATCH.max(info.len() / 16).min(info.len());
    // Only rows that changed a little: whole rows must match (a document's
    // lines one line pitch on, the numbers moving with them), not just the
    // bins that changed (a spinner on a still page "moved" by a pixel: the
    // spinner rows were stitched again and again, the owner's 2026-11-03).
    let cost = |d: isize, y: usize| {
        let still = (!whole).then(|| prev.row(t + y));
        let p = (at + y as isize + d) as usize;
        bad(page.row(p), b.row(t + y), still, b.cap) as u64
    };
    // b's evidence rows that the page holds at d.
    let overlap = |d: isize| {
        let lo = (t as isize - at - d).clamp(0, h as isize) as usize;
        let hi = (page_rows as isize - at - d).clamp(lo as isize, h as isize) as usize;
        let rows = &info[info.partition_point(|&y| y < lo)..info.partition_point(|&y| y < hi)];
        floats.clear(rows, |y| at + y as isize + d)
    };
    // Every 16th row first, to try the offsets best first: the full pass then
    // cuts the others short. Stable sort: on a tie the first of `ds` wins
    // (0, "did not move", then down over up).
    // An offset's sample stops once it is past the lowest so far (`floor`):
    // only the order needs it, and the lowest ones keep their exact cost (a
    // whole-screen frame has ~1,400 offsets of 480 bins a row: W46, 2026-11-10).
    let mut floor = u64::MAX;
    let mut order: Vec<(u64, isize)> = (ds.iter().copied())
        .filter_map(|d| {
            let rows = overlap(d);
            if rows.len() < need {
                return None;
            }
            let n = rows.len().div_ceil(16) as u64;
            let mut c = 0;
            for &y in rows.iter().step_by(16) {
                c += cost(d, y);
                if c * 1000 > floor.saturating_mul(n) {
                    return Some(((c * 1000 / n).max(floor + 1), d));
                }
            }
            floor = floor.min(c * 1000 / n);
            Some((c * 1000 / n, d))
        })
        .collect();
    order.sort_by_key(|&(c, _)| c);
    // (cost, rows, d): mean cost = cost / rows. On an equal mean the offset
    // with more evidence rows wins: a far step down overlaps only a few
    // rows, and a few rows match by chance.
    let mut best: Option<(u64, u64, isize)> = None;
    for &(_, d) in &order {
        let rows = overlap(d);
        let n = rows.len() as u64;
        let limit = ACCEPT_PCT * b.cap as u64 * n;
        let mut sum = 0u64;
        // Past what is accepted, or already worse than the best mean: give up on d.
        let beaten = rows.iter().any(|&y| {
            sum += cost(d, y);
            sum * 100 > limit || best.is_some_and(|(c, r, _)| sum * r > c * n)
        });
        let better = best.is_none_or(|(c, r, _)| sum * r < c * n || 4 * n > 5 * r);
        if !beaten && better {
            best = Some((sum, n, d));
        }
    }
    // Zero competes: a still page with an animation in it (a colour box)
    // changes only the animated rows, and those match the box as an earlier
    // frame left it in the page, a step away (or nothing matches them). When
    // the informative rows that did not change outnumber the evidence, a move
    // must fit them too (a document of lookalike lines does), else it is no
    // move. (`quiet`: frame rows, informative and unchanged.)
    if quiet.len() > info.len() && best.is_none_or(|(.., d)| d != 0) {
        let fits = best.is_some_and(|(.., d)| {
            let (mut sum, mut n) = (0u64, 0u64);
            for &y in quiet {
                let p = at - t as isize + y as isize + d;
                if p >= 0 && (p as usize) < page_rows {
                    sum += bad(page.row(p as usize), b.row(y), None, b.cap) as u64;
                    n += 1;
                }
            }
            n > 0 && sum * 100 <= ACCEPT_PCT * b.cap as u64 * n
        });
        if !fits {
            return Some(Found {
                d: 0,
                sure: true,
                ..Found::default()
            });
        }
    }
    let (c, r, found) = best?;
    // A rival: an offset away from it, with as much evidence, whose mean
    // is within reach of it: no telling them apart (repeated rows). An
    // exact match only has exact rivals (a document of lines that differ
    // in a digit or two, the page above it all in reach).
    let reach = match c {
        0 => 0.0,
        _ => 1.2 * c as f64 / r as f64 + RIVAL,
    };
    let alike: Vec<isize> = (order.iter().map(|&(_, d)| d))
        .filter(|&d| {
            let rows = overlap(d);
            let limit = reach * rows.len() as f64;
            let mut sum = 0u64;
            d.abs_diff(found) > RIVAL_GAP
                && 4 * rows.len() as u64 >= r
                && !rows.iter().any(|&y| {
                    sum += cost(d, y);
                    sum as f64 > limit
                })
        })
        .take(FINE_MOST)
        .collect();
    // A place that shares few rows with the page may fit by chance (lines that repeat), above
    // all as the rows that did not change are no evidence. So when it leaves many out, all
    // the frame's rows are asked: the true place has clearly more that are the page's.
    let held = |d: isize| {
        let on = |y: isize| {
            let p = at + y + d;
            (p >= t as isize && (p as usize) < page_rows).then_some(p as usize)
        };
        let moved = (info.iter()).filter(|&&y| {
            on(y as isize).is_some_and(|p| unlike(page.row(p), b.row(t + y), prev.row(t + y)) <= 1)
        });
        let stayed = (quiet.iter())
            .filter(|&&y| on(y as isize - t as isize).is_some_and(|p| same(page.row(p), b.row(y))));
        moved.count() + stayed.count()
    };
    // Lookalikes: the one that is the page to the pixel, if only one is. (A place mostly past
    // the page's end is a candidate here too: fewer rows, all of them exact.)
    if !alike.is_empty() {
        let fine = |d: isize| {
            let rows = overlap(d);
            let unlike: u32 = (rows.iter())
                .map(|&y| {
                    let p = (at + y as isize + d) as usize;
                    unlike(page.row(p), b.row(t + y), prev.row(t + y))
                })
                .sum();
            f64::from(unlike) / rows.len() as f64
        };
        let mut fits: Vec<(f64, isize)> = (alike.iter().chain([&found]))
            .map(|&d| (fine(d), d))
            .collect();
        fits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let ((first, d), (second, _)) = (fits[0], fits[1]);
        if first < RIVAL && second > 4.0 * first + RIVAL && 6 * held(d) >= 5 * held(found) {
            let rows = overlap(d);
            return Some(Found {
                d,
                sure: true,
                cost: rows.iter().map(|&y| cost(d, y)).sum(),
                rows: rows.len(),
                of: info.len(),
            });
        }
    }
    if 10 * r < 9 * info.len() as u64 {
        let wide = 1.2 * c as f64 / r as f64 + f64::from(b.cap) * WIDER;
        // (every 16th row first: most places are far off)
        let near = |d: isize, rows: &[usize], step: usize, most: f64| {
            let limit = most * rows.len().div_ceil(step) as f64;
            let mut sum = 0u64;
            !rows.iter().step_by(step).any(|&y| {
                sum += cost(d, y);
                sum as f64 > limit
            })
        };
        let more = (order.iter().map(|&(_, d)| (d, overlap(d))))
            .filter(|(d, rows)| {
                d.abs_diff(found) > RIVAL_GAP
                    && near(*d, rows, 16, 3.0 * wide)
                    && near(*d, rows, 1, wide)
            })
            .take(FINE_MOST)
            .map(|(d, rows)| (held(d), d, rows))
            .max_by_key(|&(n, ..)| n);
        if let Some((n, d, rows)) = more
            && 5 * n > 6 * held(found)
        {
            return Some(Found {
                d,
                sure: true,
                cost: rows.iter().map(|&y| cost(d, y)).sum(),
                rows: rows.len(),
                of: info.len(),
            });
        }
    }
    let rival = alike.iter().any(|&d| overlap(d).len() as u64 >= r);
    Some(Found {
        d: found,
        sure: !rival,
        cost: c,
        rows: r as usize,
        of: info.len(),
    })
}

/// What floats over the page (a message box, a sticky row) is in the page's end as well, as the
/// frame that was added last showed it: those page rows are not the document.
#[derive(Default)]
struct Floats {
    /// The page row that frame's top is at, and its rows that hold something floating.
    at: isize,
    rows: Vec<bool>,
}

impl Floats {
    /// Rows in place from `prev` to `b`, `FLOAT_ROWS` or more in a row with something drawn in
    /// them (a blank stretch is the page's, and tells where its text is not). (Lines that repeat look
    /// the same: they say nothing for any place, so nothing is lost.)
    fn of(prev: &Rows, b: &Rows, (at, from): (isize, usize)) -> Self {
        let mut rows = vec![false; b.info.len()];
        let mut start = from;
        for y in from..=rows.len() {
            if y == rows.len() || !same(prev.row(y), b.row(y)) {
                let drawn = (start..y).filter(|&y| b.info[y]).count();
                if y - start >= FLOAT_ROWS && drawn >= MIN_MATCH {
                    rows[start..y].fill(true);
                }
                start = y + 1;
            }
        }
        Floats { at, rows }
    }

    fn holds(&self, page_row: isize) -> bool {
        usize::try_from(page_row - self.at)
            .is_ok_and(|y| self.rows.get(y).copied().unwrap_or_default())
    }

    /// `ys` but those whose page row floats.
    fn clear<'a>(&self, ys: &'a [usize], page_row: impl Fn(usize) -> isize) -> Cow<'a, [usize]> {
        let hit = |&&y: &&usize| self.holds(page_row(y));
        match ys.iter().any(|y| hit(&y)) {
            true => ys.iter().filter(|y| !hit(y)).copied().collect(),
            false => Cow::Borrowed(ys),
        }
    }
}

/// A frame's evidence rows (body rows, `offset`): informative, changed at
/// their spot against the last frame located; the edge rows that changed
/// only a little left out while enough others changed. `whole`: all of them
/// changed only a little.
struct Evidence {
    rows: Vec<usize>,
    whole: bool,
}

impl Evidence {
    fn of(prev: &Rows, b: &Rows, t: usize, h: usize) -> Self {
        let info: Vec<usize> = (0..h)
            .filter(|&y| b.info[t + y] && !same(prev.row(t + y), b.row(t + y)))
            .collect();
        let held = |y: &usize| still(prev.row(t + y), b.row(t + y));
        let (up, down) = (
            (0..h).take_while(held).count(),
            (0..h).rev().take_while(held).count(),
        );
        let inner: Vec<usize> = (info.iter().copied())
            .filter(|&y| y >= up && y + down < h)
            .collect();
        let rows = if inner.len() >= MIN_MATCH {
            inner
        } else {
            info
        };
        let whole = rows.iter().all(held);
        Evidence { rows, whole }
    }
}

/// Most places one anchor row may match in the page for a search of the
/// whole page (`Stitcher::anywhere`): more is a plain row, no anchor.
const ANCHOR_HITS: usize = 32;
/// Largest mean row cost (percent of the row cap) for a frame found that
/// way: nearly exact, not the 40 % (`ACCEPT_PCT`) a step nearby may be.
const FAR_PCT: u64 = 10;

/// An offset `offset` found; not `sure` when another one, at least
/// `RIVAL_GAP` away, matches about as well.
#[derive(Debug, Clone, Copy, Default)]
struct Found {
    d: isize,
    sure: bool,
    /// Its summed row cost over its `rows` evidence rows, `of` in all.
    cost: u64,
    rows: usize,
    of: usize,
}

impl Found {
    /// Its offset, unless a rival makes it a guess at a real step (a small
    /// one cannot stitch a section twice).
    fn trusted(self) -> Option<isize> {
        (self.sure || self.d.unsigned_abs() <= RIVAL_GAP).then_some(self.d)
    }
}

/// The preview's shown width narrows in steps of this share (`whole`).
const STEP: f64 = 0.02;

/// `w0` narrowed by `i` steps.
fn width_at(w0: usize, i: u32) -> usize {
    ((w0 as f64 * (1.0 - STEP).powi(i as i32)).round() as usize).max(1)
}

/// `Stitcher::whole`'s state: the page at the widest preview width (`base`,
/// fed `fed` page rows, its finished rows `small`), and that scaled to the
/// shown width (`mini`: scaler, `small` rows fed, finished rows) at `step`.
struct Preview {
    /// The page's width.
    w: usize,
    base: Shrink,
    fed: usize,
    small: Vec<u8>,
    step: u32,
    mini: Option<(Shrink, usize, Vec<u8>)>,
}

impl Preview {
    fn new(w: usize, w0: usize) -> Self {
        Preview {
            w,
            base: Shrink::new(w, w0),
            fed: 0,
            small: Vec::new(),
            step: 0,
            mini: None,
        }
    }

    /// `page` (final rows when `settled`) then `foot`, at most `max_h` tall
    /// (`Stitcher::whole`). `beside`: page rows shown with these at the same scale.
    fn show(
        &mut self,
        page: &Page,
        settled: usize,
        foot: &[u8],
        max_h: usize,
        beside: usize,
    ) -> (Vec<u8>, u32, u32) {
        let stride = self.w * 4;
        let w0 = self.base.out_w();
        if settled > self.fed {
            let (base, small) = (&mut self.base, &mut self.small);
            page.each(self.fed, settled, |row| base.feed(row, small));
            self.fed = settled;
        }
        let mut rest = self.base.clone();
        let mut end = Vec::new();
        page.each(self.fed, page.rows(), |row| rest.feed(row, &mut end));
        for row in foot.chunks_exact(stride) {
            rest.feed(row, &mut end);
        }
        rest.flush(&mut end);
        // the widest step that fits the height: w0 * (1 - STEP)^i
        let total = page.rows() + foot.len() / stride + beside;
        let fits = |w1: usize| (total * w1).div_ceil(self.w) <= max_h;
        let mut i = self.step;
        while i > 0 && fits(width_at(w0, i - 1)) {
            i -= 1;
        }
        while width_at(w0, i) > 1 && !fits(width_at(w0, i)) {
            i += 1;
        }
        let w1 = width_at(w0, i);
        let (row0, row1) = (w0 * 4, w1 * 4);
        if w1 == w0 {
            self.step = 0;
            let mut out = self.small.clone();
            out.extend_from_slice(&end);
            let h = (out.len() / row0).min(max_h);
            out.truncate(h * row0);
            return (out, w0 as u32, h as u32);
        }
        if self.step != i || self.mini.is_none() {
            self.mini = Some((Shrink::new(w0, w1), 0, Vec::new()));
            self.step = i;
        }
        let Some((mini, fed, small)) = &mut self.mini else {
            return (Vec::new(), 0, 0);
        };
        for row in self.small[*fed * row0..].chunks_exact(row0) {
            mini.feed(row, small);
        }
        *fed = self.small.len() / row0;
        let mut rest = mini.clone();
        let mut out = small.clone();
        for row in end.chunks_exact(row0) {
            rest.feed(row, &mut out);
        }
        rest.flush(&mut out);
        let h = (out.len() / row1).min(max_h);
        out.truncate(h * row1);
        (out, w1 as u32, h as u32)
    }
}

/// Result of [`Stitcher::push`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Push {
    /// The frame scrolled by this many new rows, now part of the image (the first frame: its height).
    Added(u32),
    /// Found in what is captured already, elsewhere than the last frame
    /// (scrolled back up, or down again over it): nothing new.
    Moved,
    /// Same content as the last frame located (the page did not move): nothing new.
    NoMovement,
    /// Wrong size, not found in the page (animated, or it jumped past what
    /// is captured) or the height cap is reached. The frame is dropped; the
    /// next one is looked for in the page again, around the last position
    /// first.
    Rejected,
}

/// What the last `push` decided, for a per-frame log line (`scroll`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Step {
    /// The frame's offset from the last position (none: not found).
    pub d: Option<isize>,
    /// Found by the search of the whole page, not around the position.
    pub anywhere: bool,
    /// The viewport's position in the page after it (its top row).
    pub at: isize,
    /// The page's rows (the footer not counted).
    pub page: usize,
    /// The fixed (top, bottom) bands the page is cut at.
    pub bands: (usize, usize),
}

impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.d {
            Some(d) => write!(f, "d {d}")?,
            None => write!(f, "not found")?,
        }
        let far = if self.anywhere { " (whole page)" } else { "" };
        write!(
            f,
            "{far}, at {} of {} rows, bands {:?}",
            self.at, self.page, self.bands
        )
    }
}

/// `Stitcher::since`.
struct Before {
    from: usize,
    page: Vec<u8>,
    sigs: Rows,
    foot: Vec<u8>,
    fixed: Option<(usize, usize)>,
    recent: Vec<(usize, usize)>,
    at: isize,
    prev: Option<Rows>,
    tail: (isize, usize),
}

/// Incremental stitcher: `push` frames, then `finish`. Keeps the page so
/// far (`page`, down to the body's bottom in the frame that reached
/// furthest, with each row's signature: `sigs`), the last footer (`foot`)
/// and where the viewport is in the page (`at`): each frame is looked for
/// in the page around there (a frame is freed once pushed). A frame inside
/// what is captured only moves `at`; rows past the page's end are added;
/// a frame not found leaves everything as it was, so the capture goes on
/// as soon as one is found again, anywhere in the page.
pub struct Stitcher {
    w: usize,
    h: usize,
    /// The last frame located (its rows say what changed at their spot).
    prev: Option<Rows>,
    /// The page row `prev`'s frame row 0 shows (above the page: < 0).
    at: isize,
    /// `page`'s row signatures.
    sigs: Rows,
    /// Sticky (header, footer) rows the page is cut at, once a frame added rows.
    fixed: Option<(usize, usize)>,
    /// The bands of the last `RECENT` moving pairs (their median is used).
    recent: Vec<(usize, usize)>,
    page: Page,
    /// The page before the last frame that added rows, when that one was not `CLEAN`.
    before: Option<Before>,
    foot: Vec<u8>,
    /// The height cap (`MAX_HEIGHT` unless `limit` lowers it).
    max: u32,
    /// The preview's scalers and what they made so far (`whole`).
    preview: Option<Preview>,
    /// What the last `push` decided.
    pub step: Step,
    /// The last frame was not found.
    lost: bool,
    /// Where the frame last added is in the page, and its first row painted there.
    tail: (isize, usize),
    /// Our own pop-up's corner at the frames' top right, (width, rows), in
    /// every frame after the first (`cover`).
    cover: (usize, usize),
}

impl Stitcher {
    /// `width` x `height` is the size of every frame that will be pushed.
    pub fn new(width: u32, height: u32) -> Self {
        Stitcher {
            w: width as usize,
            h: height as usize,
            prev: None,
            at: 0,
            sigs: Rows::default(),
            fixed: None,
            recent: Vec::new(),
            page: Page::new(width as usize * 4),
            before: None,
            foot: Vec::new(),
            max: MAX_HEIGHT,
            preview: None,
            step: Step::default(),
            lost: false,
            tail: (0, 0),
            cover: (0, 0),
        }
    }

    /// Every frame after the first has our own pop-up in its top-right
    /// corner, `width` x `rows` (Wayland, an area with no room beside it:
    /// the stream holds what the screen shows). Those columns are left out
    /// of matching, as the scrollbar's are, and no row under it is added: a
    /// step too big for the rows below it is rejected (scroll back a little).
    pub fn cover(mut self, width: u32, rows: u32) -> Self {
        self.cover = (width as usize, (rows as usize).min(self.h));
        self
    }

    /// Stops growing at `max` px (at most `MAX_HEIGHT`; Settings > Snip).
    #[cfg(test)] // (the app limits both ways together: `BothWays::limit`)
    pub fn limit(mut self, max: u32) -> Self {
        self.max = max.clamp(1, MAX_HEIGHT);
        self
    }

    /// The frames' size.
    pub fn size(&self) -> (u32, u32) {
        (self.w as u32, self.h as u32)
    }

    /// Height of the image `finish` would return (0 before the first frame).
    pub fn height(&self) -> u32 {
        (self.page.rows() + self.foot.len() / (self.w * 4).max(1)) as u32
    }

    /// True once the height cap is reached; further frames are rejected.
    pub fn is_full(&self) -> bool {
        self.height() >= self.max
    }

    #[cfg(test)] // (the app captures both ways: `BothWays`)
    pub fn push(&mut self, rgba: &[u8]) -> Push {
        self.look(rgba, false)
    }

    /// `push`; `afar`: the last frame located is an old one (`BothWays`), so nothing near it is
    /// likelier than the rest of the page, and only a sure, nearly exact place counts.
    fn look(&mut self, rgba: &[u8], afar: bool) -> Push {
        self.step = Step::default();
        let mut push = self.place(rgba, afar);
        if push == Push::Rejected
            && let Some(before) = self.before.take()
        {
            // the doubted frame may be why: without it, or else as it was
            let doubted = self.swap(before);
            push = self.place(rgba, afar);
            if push == Push::Rejected {
                self.swap(doubted);
            }
        }
        self.lost = push == Push::Rejected;
        self.step.at = self.at;
        self.step.page = self.page.rows();
        self.step.bands = self.fixed.unwrap_or_default();
        push
    }

    fn place(&mut self, rgba: &[u8], afar: bool) -> Push {
        let stride = self.w * 4;
        if self.w == 0 || self.h == 0 || rgba.len() != stride * self.h {
            return Push::Rejected;
        }
        let rows = rows(rgba, self.w, self.h, self.cover.0);
        let Some(prev) = &self.prev else {
            self.page.extend(rgba);
            self.sigs = rows.clone();
            self.prev = Some(rows);
            self.step.d = Some(0);
            return Push::Added(self.h as u32);
        };
        let Some((t, b)) = fixed_rows(prev, &rows) else {
            self.step.d = Some(0);
            return Push::NoMovement;
        };
        // matched on this pair's own body: rows fixed in both frames (a
        // sticky bar that appeared after the first pairs) say nothing
        let body = self.h - t - b;
        let max_d = (body * MAX_STEP_PCT / 100) as isize;
        let page_rows = self.page.rows();
        let at = self.at + t as isize;
        // around the position first (0, then down, then up: the order a tie
        // goes), else anywhere in the page, if one place clearly wins
        let near: Vec<isize> = (0..=max_d).chain((-max_d..0).rev()).collect();
        // the informative rows between the page's fixed bands that did not
        // change (`offset`: zero competes; a fixed band of this pair alone,
        // most of a frame torn between two scroll positions, is no header)
        let (qt, qb) = self.fixed.unwrap_or_default();
        let quiet: Vec<usize> = (qt..self.h - qb)
            .filter(|&y| rows.info[y] && same(prev.row(y), rows.row(y)))
            .collect();
        let floats = Floats::of(prev, &rows, self.tail);
        // Most of the frame changed and no step nearby has the page's own pixels: gone too far, or
        // something plays over it. No place is taken without them (`exact`), so none is searched.
        let evidence = Evidence::of(prev, &rows, t, body);
        let gone = !evidence.whole
            && quiet.len() <= evidence.rows.len()
            && !near.iter().any(|&d| {
                d != 0 && self.plausible(prev, &rows, (t, b), &evidence.rows, d, &floats)
            });
        let found = match afar || gone {
            true => None,
            false => offset(
                &self.sigs,
                self.solid(b),
                prev,
                &rows,
                (t, body),
                at,
                &near,
                &quiet,
                &floats,
            ),
        };
        let reach = if afar { -1 } else { max_d };
        let (d, anywhere) = match found.and_then(Found::trusted) {
            Some(d) => (d, false),
            None => match self.anywhere(prev, &rows, (t, body, b), reach, &near, &quiet, &floats) {
                Some(d) => (d, true),
                None => return Push::Rejected,
            },
        };
        // Too far to follow, a page of lookalike lines still offers a place: what scrolled is
        // the same pixels, so a real step has most of its rows exact.
        let least = match anywhere || afar || self.lost {
            true => EXACT_LOST,
            false => EXACT,
        };
        let (share, whole) = match d {
            0 => (1.0, 1.0),
            _ => self.exact(prev, &rows, (t, body, b), d, &floats),
        };
        if share < least {
            return Push::Rejected;
        }
        (self.step.d, self.step.anywhere) = (Some(d), anywhere);
        if d == 0 {
            return Push::NoMovement;
        }
        let to = self.at + d;
        // This pair's bands (a thumb or spinner through them as well,
        // `bands`), then the median of the last `RECENT` pairs: one noisy
        // pair neither drops a footer nor grows one (the minimum over every
        // pair let one such pair switch the footer off for good).
        let (vt, vb) = match d {
            1.. if (d as usize) < self.h => bands(prev, &rows, d as usize),
            _ => (t, b),
        };
        let pair = match vt.max(t) + vb.max(b) + d.unsigned_abs() < self.h {
            true => (vt.max(t), vb.max(b)),
            false => (t, b),
        };
        let mut recent = self.recent.clone();
        if recent.len() == RECENT {
            recent.remove(0);
        }
        recent.push(pair);
        let median = |f: fn(&(usize, usize)) -> usize| {
            let mut v: Vec<usize> = recent.iter().map(f).collect();
            v.sort_unstable();
            v[v.len() / 2]
        };
        let (top, bot) = (median(|p| p.0), median(|p| p.1));
        // The page ends at the furthest frame's body bottom; before any
        // rows were added it is the first frame, its footer too.
        let end = self.h - bot;
        let ends = match self.fixed {
            Some(_) => page_rows,
            None => page_rows - bot,
        };
        // the frame row the page ends at; inside what is captured when the
        // body ends above it (the footer the page was cut at, not this
        // pair's guess: a row the footer grew by is no move inside)
        let start = ends as isize - to;
        let body_end = self.h - self.fixed.map_or(bot, |f| f.1);
        if start >= body_end as isize {
            // inside what is captured: only the position moves
            (self.at, self.prev, self.before) = (to, Some(rows), None);
            return Push::Moved;
        }
        // (the rows from `start` on are new: none may be under the pop-up)
        let covered = self.cover.0 > 0 && start < self.cover.1 as isize;
        if anywhere && end as isize - start > max_d || self.is_full() || covered {
            // (found anywhere, far past the end on a few rows: a lookalike)
            return Push::Rejected;
        }
        let before = self.height();
        // ponytail: a footer shrinking by more than the step reaches into the
        // header (`top`); clamped there, a few rows may go missing once.
        let start = (start.max(0) as usize).max(top);
        let grow = end - start.min(end);
        // The page's tail is painted again from this frame's lower part
        // (half the area, or a quarter + the step; as Snow Shot): a fixed
        // band no pair saw yet (up to about a quarter) is left only at the
        // end, never stitched in; the same pixels when it was seen.
        let from = (self.h.saturating_sub((self.h / 2).max(self.h / 4 + grow)))
            .min(start)
            .min(end)
            .max(top)
            .max(self.cover.1.min(end));
        let keep = (to + from as isize) as usize;
        self.before = (whole < CLEAN).then(|| self.since(keep.min(page_rows)));
        self.recent = recent;
        if self.fixed.is_none() {
            // the first rows added: the first frame's footer goes
            self.page.truncate(ends);
            self.sigs.truncate(ends);
        }
        self.page.truncate(keep);
        self.sigs.truncate(keep);
        let room = (self.max as usize).saturating_sub(keep + bot);
        let take = end.saturating_sub(from).min(room);
        self.fixed = Some((top, bot));
        self.page
            .extend(&rgba[from * stride..(from + take) * stride]);
        self.sigs.extend(&rows, from..from + take);
        self.foot = rgba[end * stride..].to_vec();
        (self.at, self.prev, self.tail) = (to, Some(rows), (to, from));
        Push::Added(self.height().saturating_sub(before))
    }

    /// All that a frame which adds rows changes, the page from its row `from` on.
    fn since(&self, from: usize) -> Before {
        let mut page = Vec::with_capacity((self.page.rows() - from) * self.w * 4);
        self.page.each(from, self.page.rows(), |r| {
            page.extend_from_slice(r);
        });
        let mut sigs = Rows {
            n: self.sigs.n,
            cap: self.sigs.cap,
            ..Rows::default()
        };
        sigs.extend(&self.sigs, from..self.sigs.info.len());
        Before {
            from,
            page,
            sigs,
            foot: self.foot.clone(),
            fixed: self.fixed,
            recent: self.recent.clone(),
            at: self.at,
            prev: self.prev.clone(),
            tail: self.tail,
        }
    }

    /// Puts the page back to `b`; gives what it was, for the way back.
    fn swap(&mut self, b: Before) -> Before {
        let now = self.since(b.from);
        self.page.truncate(b.from);
        self.page.extend(&b.page);
        self.sigs.truncate(b.from);
        self.sigs.extend(&b.sigs, 0..b.sigs.info.len());
        (self.foot, self.fixed, self.recent) = (b.foot, b.fixed, b.recent);
        (self.at, self.prev, self.tail) = (b.at, b.prev, b.tail);
        now
    }

    /// The share of `b`'s evidence rows on the page at `d` that are the page's to the pixel: in
    /// what changed since `prev`, and as whole rows.
    fn exact(
        &self,
        prev: &Rows,
        b: &Rows,
        (t, h, foot): (usize, usize, usize),
        d: isize,
        floats: &Floats,
    ) -> (f64, f64) {
        let at = self.at + t as isize;
        let solid = self.solid(foot) as isize;
        let (mut same, mut whole, mut n) = (0usize, 0usize, 0usize);
        for y in Evidence::of(prev, b, t, h).rows {
            let p = at + y as isize + d;
            if p >= t as isize && p < solid && !floats.holds(p) {
                n += 1;
                let (page, now, was) = (self.sigs.row(p as usize), b.row(t + y), prev.row(t + y));
                same += usize::from(unlike(page, now, was) <= 1);
                whole += usize::from(mismatched(page, now, page, FINE, 2) <= 1);
            }
        }
        let share = |k| k as f64 / n.max(1) as f64;
        (share(same), share(whole))
    }

    /// Whether `exact` may reach `EXACT` at `d`: a sample of the evidence rows (`ys`), half of
    /// that share asked.
    fn plausible(
        &self,
        prev: &Rows,
        b: &Rows,
        (t, foot): (usize, usize),
        ys: &[usize],
        d: isize,
        floats: &Floats,
    ) -> bool {
        let at = self.at + t as isize + d;
        let solid = self.solid(foot) as isize;
        let on = |y: usize| at + y as isize;
        let lo = ys.partition_point(|&y| on(y) < t as isize);
        let hi = ys.partition_point(|&y| on(y) < solid);
        let ys = &ys[lo..hi.max(lo)];
        let (mut same, mut n) = (0, 0);
        for &y in ys.iter().step_by((ys.len() / SAMPLE).max(1)) {
            let p = on(y);
            if !floats.holds(p) {
                n += 1;
                let (page, now, was) = (self.sigs.row(p as usize), b.row(t + y), prev.row(t + y));
                same += u32::from(mismatched(page, now, was, FINE, 2) <= 1);
            }
        }
        n > 0 && f64::from(same) >= EXACT / 2.0 * f64::from(n)
    }

    /// The page's rows that show the document: all, but the first frame's fixed bottom band
    /// (`foot` rows) while that is still on it.
    fn solid(&self, foot: usize) -> usize {
        let rows = self.page.rows();
        match self.fixed {
            Some(_) => rows,
            None => rows.saturating_sub(foot),
        }
    }

    /// Where frame `b` is in the whole page, when one place clearly wins
    /// (`sure`): it jumped further than the search around the position
    /// reaches (a flick, a scrollbar drag, Page Down) and came back into
    /// what is captured. A few of its evidence rows are looked up in the
    /// page row by row; the offsets they point at are then tried in full.
    #[allow(clippy::too_many_arguments)]
    fn anywhere(
        &self,
        prev: &Rows,
        b: &Rows,
        (t, h, foot): (usize, usize, usize),
        max_d: isize,
        near: &[isize],
        quiet: &[usize],
        floats: &Floats,
    ) -> Option<isize> {
        let page_rows = self.page.rows();
        let at = self.at + t as isize;
        let rows = Evidence::of(prev, b, t, h).rows;
        let mut ds = Vec::new();
        for k in 1..=3 {
            let Some(&y) = rows.get(rows.len() * k / 4) else {
                continue;
            };
            let hits: Vec<isize> = (0..page_rows)
                .filter(|&p| self.sigs.info[p] && same(self.sigs.row(p), b.row(t + y)))
                .map(|p| p as isize - at - y as isize)
                .take(ANCHOR_HITS + 1)
                .collect();
            if hits.len() <= ANCHOR_HITS {
                ds.extend(hits.into_iter().filter(|d| d.abs() > max_d));
            }
        }
        ds.sort_unstable();
        ds.dedup();
        // (one of these is the answer or there is none)
        ds.retain(|&d| self.plausible(prev, b, (t, foot), &rows, d, floats));
        if ds.is_empty() {
            return None;
        }
        // the search around the position again, as rivals: what it found
        // there must not lose to a lookalike the anchors pointed at
        ds.extend(near);
        let solid = self.solid(foot);
        let found = offset(&self.sigs, solid, prev, b, (t, h), at, &ds, quiet, floats)?;
        // far, sure, and nearly exact over most of the frame
        let clear = found.cost * 100 <= FAR_PCT * b.cap as u64 * found.rows as u64;
        (found.d.abs() > max_d && found.sure && clear && 2 * found.rows >= found.of)
            .then_some(found.d)
    }

    /// The whole image so far, miniature (owner, 2026-11-02, as iTop): scaled
    /// by min(`max_w` / width, `max_h` / height), never taller than `max_h`, so it
    /// starts `max_w` wide and narrows as the page grows; sharp (area average,
    /// `shrink`). Two stages, both fed only the rows added since the last call:
    /// the page at `max_w` (`base`, kept whole), then that at the shown width
    /// (`mini`). The shown width moves in steps of `STEP` (2 %), so `mini` is
    /// rebuilt from `base` once per 2 % of growth, not every call; the
    /// footer and the partial last rows are scaled on copies (they change).
    /// Empty before the first frame.
    pub fn whole(&mut self, max_w: u32, max_h: u32) -> (Vec<u8>, u32, u32) {
        self.whole_beside(max_w, max_h, 0)
    }

    /// `whole` at the scale that fits `beside` more page rows too (`BothWays`).
    fn whole_beside(&mut self, max_w: u32, max_h: u32, beside: usize) -> (Vec<u8>, u32, u32) {
        if self.height() == 0 || max_w == 0 || max_h == 0 {
            return (Vec::new(), 0, 0);
        }
        let (w, w0) = (self.w, (max_w as usize).min(self.w));
        let p = self.preview.get_or_insert_with(|| Preview::new(w, w0));
        if p.base.out_w() != w0 {
            *p = Preview::new(w, w0);
        }
        // page rows are final once the first pair is matched (before it, the
        // first frame's footer may still be cut off the page), but for the
        // last frame's height (`push` may paint its tail again)
        let settled = match self.fixed {
            Some(_) => self.page.rows().saturating_sub(self.h),
            None => 0,
        };
        p.show(&self.page, settled, &self.foot, max_h as usize, beside)
    }

    /// The stitched RGBA image and its width and height (empty when nothing was pushed).
    pub fn finish(self) -> (Vec<u8>, u32, u32) {
        let height = self.height();
        let mut out = Vec::with_capacity(height as usize * self.w * 4);
        for block in self.page.into_blocks() {
            out.extend_from_slice(&block);
        }
        out.extend_from_slice(&self.foot);
        (out, self.w as u32, height)
    }
}

/// Synthetic pages and viewport frames for tests (here and in `scroll`).
#[cfg(test)]
pub(super) mod synth {
    pub struct Rng(u64);

    impl Rng {
        pub fn new(seed: u64) -> Self {
            Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
        }
        pub fn next_u64(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        /// Uniform in lo..hi.
        pub fn range(&mut self, lo: u32, hi: u32) -> u32 {
            lo + (self.next_u64() % (hi - lo) as u64) as u32
        }
    }

    /// RGBA image.
    #[derive(Clone, PartialEq)]
    pub struct Img {
        pub w: usize,
        pub h: usize,
        pub px: Vec<u8>,
    }

    impl Img {
        pub fn white(w: usize, h: usize) -> Self {
            Img {
                w,
                h,
                px: vec![255; w * h * 4],
            }
        }
        pub fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, c: [u8; 3]) {
            for yy in y..(y + h).min(self.h) {
                for xx in x..(x + w).min(self.w) {
                    let i = (yy * self.w + xx) * 4;
                    self.px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
        }
        fn rows(&self, y: usize, n: usize) -> &[u8] {
            &self.px[y * self.w * 4..(y + n) * self.w * 4]
        }
    }

    /// Tall page: text-like lines, textured images, blank stretches up to `max_blank` px.
    pub fn page(w: usize, h: usize, seed: u64, max_blank: u32) -> Img {
        let mut img = Img::white(w, h);
        let mut r = Rng::new(seed);
        let mut y = 10;
        while y < h {
            match r.range(0, 10) {
                0..=5 => {
                    for _ in 0..r.range(3, 10) {
                        let (mut x, gh) = (20, r.range(9, 13) as usize);
                        let g = r.range(10, 90) as u8;
                        while x + 40 < w {
                            let cw = r.range(3, 9) as usize;
                            if r.range(0, 6) > 0 {
                                img.fill(x, y + 12 - gh, cw, gh, [g, g, g + 20]);
                            }
                            x += cw + 2 + if r.range(0, 7) == 0 { 8 } else { 0 };
                        }
                        y += 22;
                    }
                }
                6..=7 => {
                    let ih = r.range(80, 220) as usize;
                    for cy in (0..ih).step_by(8) {
                        for cx in (0..w.saturating_sub(40)).step_by(8) {
                            let c = [
                                r.range(0, 256) as u8,
                                r.range(0, 256) as u8,
                                r.range(0, 256) as u8,
                            ];
                            img.fill(20 + cx, y + cy, 8, 8, c);
                        }
                    }
                    y += ih;
                }
                _ => y += r.range(20, max_blank.max(21)) as usize,
            }
            y += 14;
        }
        img
    }

    /// A chat: bubbles left (grey) and right (blue), a few text lines each,
    /// on a plain background, small gaps between them.
    pub fn chat(w: usize, h: usize, seed: u64) -> Img {
        let mut img = Img::white(w, h);
        img.fill(0, 0, w, h, [236, 240, 245]);
        let mut r = Rng::new(seed);
        let mut y = 12;
        while y + 80 < h {
            let mine = r.range(0, 2) == 0;
            let lines = r.range(1, 5) as usize;
            let bw = r.range(160, (w as u32 * 2 / 3).max(161)) as usize;
            let bh = 16 + 20 * lines;
            let x = if mine { w - 24 - bw } else { 24 };
            let (bg, ink) = match mine {
                true => ([37, 99, 235], [235, 240, 255]),
                false => ([255, 255, 255], [40, 44, 52]),
            };
            img.fill(x, y, bw, bh, bg);
            for l in 0..lines {
                let mut cx = x + 12;
                while cx + 20 < x + bw {
                    let cw = r.range(3, 9) as usize;
                    if r.range(0, 6) > 0 {
                        img.fill(cx, y + 12 + 20 * l, cw, 10, ink);
                    }
                    cx += cw + 2;
                }
            }
            y += bh + r.range(6, 30) as usize;
        }
        img
    }

    /// A document of `h / 22` lines that are the same text but for their
    /// 3-digit number ("line 001: the quick brown fox ...").
    pub fn document(w: usize, h: usize) -> Img {
        let mut img = Img::white(w, h);
        let mut r = Rng::new(99);
        let text: Vec<(usize, usize)> = (0..60).map(|_| (r.range(3, 9) as usize, 2)).collect();
        for (n, y) in (0..h / 22).map(|n| (n, n * 22 + 6)) {
            // the number: one glyph per digit, its shape set by the digit
            for (i, digit) in [n / 100, n / 10 % 10, n % 10].into_iter().enumerate() {
                let g = 30 + digit as u8 * 20;
                img.fill(20 + i * 9, y + digit % 4, 7, 10 - digit % 4, [g, g, g]);
            }
            let mut x = 60;
            for &(cw, gap) in &text {
                img.fill(x, y, cw, 10, [40, 40, 40]);
                x += cw + gap + 1;
                if x + 20 > w {
                    break;
                }
            }
        }
        img
    }

    /// A README at `scale` (device px per CSS px): headings, paragraphs, bullet
    /// lists, hairline rules and grey code blocks whose lines repeat (`cargo
    /// build` three times, a table of near-identical rows): many rows look alike.
    pub fn readme(w: usize, h: usize, scale: f32, seed: u64) -> Img {
        let mut img = Img::white(w, h);
        let mut r = Rng::new(seed);
        let px = |v: f32| (v * scale).round() as usize;
        let line = px(24.0);
        // a few fixed "words" so code lines repeat exactly
        let words: Vec<Vec<usize>> = (0..6)
            .map(|_| {
                (0..r.range(4, 9))
                    .map(|_| px(r.range(5, 9) as f32))
                    .collect()
            })
            .collect();
        let glyphs = |img: &mut Img, x0: usize, y: usize, word: &[usize], ink: [u8; 3]| {
            let mut x = x0;
            for &cw in word {
                img.fill(x, y, cw, px(11.0), ink);
                x += cw + px(2.0);
            }
            x
        };
        let mut y = px(16.0);
        while y < h {
            match r.range(0, 10) {
                // heading + hairline under it
                0..=1 => {
                    let mut x = px(16.0);
                    for _ in 0..r.range(1, 4) {
                        let cw = px(r.range(40, 120) as f32);
                        img.fill(x, y, cw, px(18.0), [31, 35, 40]);
                        x += cw + px(10.0);
                    }
                    y += px(30.0);
                    img.fill(px(16.0), y, w - px(32.0), 1.max(px(1.0)), [208, 215, 222]);
                    y += px(12.0);
                }
                // paragraph
                2..=4 => {
                    for _ in 0..r.range(2, 6) {
                        let mut x = px(16.0);
                        while x + px(60.0) < w {
                            let wd = &words[r.range(0, 6) as usize];
                            x = glyphs(&mut img, x, y, wd, [31, 35, 40]) + px(6.0);
                        }
                        y += line;
                    }
                }
                // bullet list
                5..=6 => {
                    for _ in 0..r.range(2, 6) {
                        img.fill(px(24.0), y + px(4.0), px(4.0), px(4.0), [31, 35, 40]);
                        let n = r.range(1, 4);
                        let mut x = px(40.0);
                        for _ in 0..n {
                            x = glyphs(
                                &mut img,
                                x,
                                y,
                                &words[r.range(0, 6) as usize],
                                [9, 105, 218],
                            ) + px(6.0);
                        }
                        y += line;
                    }
                }
                // code block: grey box, repeated lines
                _ => {
                    let n = r.range(2, 9) as usize;
                    let bh = n * px(20.0) + px(32.0);
                    img.fill(px(16.0), y, w - px(32.0), bh, [246, 248, 250]);
                    let same = r.range(0, 2) == 0;
                    for i in 0..n {
                        let wd = if same { &words[0] } else { &words[i % 3] };
                        let ly = y + px(16.0) + i * px(20.0);
                        let x = glyphs(&mut img, px(32.0), ly, &words[5], [130, 80, 223]);
                        glyphs(&mut img, x + px(7.0), ly, wd, [31, 35, 40]);
                    }
                    y += bh;
                }
            }
            y += px(16.0);
        }
        img
    }

    /// A browser over `page`: a `vh` px tall viewport, optionally a sticky bar
    /// on top (`head` px, from the start or only once scrolled past `head_from`)
    /// and a sticky side column (`toc` px wide on the right, its own content,
    /// fixed); positions come from `smooth`.
    pub struct Browser {
        pub page: Img,
        pub vh: usize,
        pub head: usize,
        pub head_from: usize,
        pub toc: usize,
        bar: Img,
        side: Img,
    }

    impl Browser {
        pub fn new(page: Img, vh: usize, head: usize, head_from: usize, toc: usize) -> Self {
            let w = page.w;
            let mut bar = Img::white(w, head.max(1));
            bar.fill(0, 0, w, head, [246, 248, 250]);
            bar.fill(12, head / 3, 90, head / 3, [31, 35, 40]);
            bar.fill(w / 2, head / 3, 60, head / 3, [9, 105, 218]);
            bar.fill(0, head.saturating_sub(1), w, 1, [208, 215, 222]);
            let side = match toc {
                0 => Img::white(1, 1),
                _ => super::synth::readme(toc, vh, 1.0, 77),
            };
            Browser {
                page,
                vh,
                head,
                head_from,
                toc,
                bar,
                side,
            }
        }
        pub fn max_scroll(&self) -> usize {
            self.page.h - self.vh
        }
        pub fn frame(&self, s: usize) -> Img {
            let s = s.min(self.max_scroll());
            let w = self.page.w;
            let mut f = Img {
                w,
                h: self.vh,
                px: self.page.rows(s, self.vh).to_vec(),
            };
            if self.head > 0 && s >= self.head_from {
                f.px[..self.head * w * 4].copy_from_slice(self.bar.rows(0, self.head));
            }
            if self.toc > 0 {
                let x0 = w - self.toc;
                for y in 0..self.vh {
                    let row = &self.side.px[y * self.toc * 4..(y + 1) * self.toc * 4];
                    f.px[(y * w + x0) * 4..(y * w + w) * 4].copy_from_slice(row);
                }
            }
            f
        }
    }

    /// Smooth scrolling as Chrome / Edge do it, grabbed every ~66 ms: each
    /// wheel notch (`notch` px) adds to the target, the position eases there
    /// over ~150 ms (frames land mid-way); notches `every` ms apart in bursts
    /// of `burst`, a pause between bursts; every `back`-th notch goes back up
    /// (0: never). Integer device px positions.
    pub fn smooth(
        notch: f32,
        every: u32,
        burst: u32,
        back: u32,
        until: usize,
        seed: u64,
    ) -> Vec<usize> {
        let mut r = Rng::new(seed);
        let (mut t, mut target, mut from, mut since) = (0u32, 0f32, 0f32, 0u32);
        let mut pos = vec![0usize];
        let mut next_notch = 100u32;
        let (mut in_burst, mut notches) = (0, 0);
        let mut at = 0f32;
        while (at as usize) < until && pos.len() < 4000 {
            let step = 60 + r.range(0, 13);
            for _ in 0..step {
                t += 1;
                if t >= next_notch {
                    from = at;
                    notches += 1;
                    target = match back > 0 && notches % back == 0 {
                        true => (target - notch * r.range(1, 4) as f32).max(0.0),
                        false => target + notch,
                    };
                    since = 0;
                    in_burst += 1;
                    next_notch = t + if in_burst >= burst {
                        in_burst = 0;
                        every * 3 + r.range(0, 200)
                    } else {
                        every
                    };
                }
                since += 1;
                let k = (since as f32 / 150.0).min(1.0);
                at = from + (target - from) * (1.0 - (1.0 - k).powi(3));
            }
            pos.push(at.max(0.0).round() as usize);
        }
        pos
    }

    /// A page behind a viewport with sticky header (60 px) and footer (40 px).
    pub struct Rig {
        pub page: Img,
        header: Img,
        footer: Img,
        pub vh: usize,
    }

    impl Rig {
        pub fn new(w: usize, page_h: usize, vh: usize, seed: u64, max_blank: u32) -> Self {
            Rig {
                page: page(w, page_h, seed, max_blank),
                header: page(w, 60, seed + 1, 20),
                footer: page(w, 40, seed + 2, 20),
                vh,
            }
        }
        /// `page` behind the viewport, with a sticky header and footer.
        pub fn with(page: Img, vh: usize, seed: u64) -> Self {
            let w = page.w;
            Rig {
                page,
                header: super::synth::page(w, 60, seed + 1, 20),
                footer: super::synth::page(w, 40, seed + 2, 20),
                vh,
            }
        }
        pub fn body_h(&self) -> usize {
            self.vh - 100
        }
        pub fn max_scroll(&self) -> usize {
            self.page.h - self.body_h()
        }
        fn compose(&self, s: usize, rows: usize) -> Img {
            let mut px = Vec::with_capacity((100 + rows) * self.page.w * 4);
            px.extend_from_slice(self.header.rows(0, 60));
            px.extend_from_slice(self.page.rows(s, rows));
            px.extend_from_slice(self.footer.rows(0, 40));
            Img {
                w: self.page.w,
                h: 100 + rows,
                px,
            }
        }
        /// Viewport frame at scroll position `s` (clamped to the end of the page).
        pub fn frame(&self, s: usize) -> Img {
            self.compose(s.min(self.max_scroll()), self.body_h())
        }
        /// Ground truth after scrolling to `s` (clamped): everything seen from 0.
        pub fn truth(&self, s: usize) -> Img {
            self.compose(0, s.min(self.max_scroll()) + self.body_h())
        }
        /// Cumulative clamped scroll positions for the requested steps, starting at 0.
        pub fn positions(&self, steps: &[usize]) -> Vec<usize> {
            let mut p = vec![0];
            for st in steps {
                p.push((p[p.len() - 1] + st).min(self.max_scroll()));
            }
            p
        }
    }
}

#[cfg(test)]
mod tests {
    use super::synth::{Img, Rig, Rng};
    use super::*;

    const W: usize = 780;
    const VH: usize = 700; // 60 header + 600 body + 40 footer

    fn stitch(frames: &[&Img]) -> (Vec<u8>, u32, u32) {
        let mut st = Stitcher::new(frames[0].w as u32, frames[0].h as u32);
        for f in frames {
            st.push(&f.px);
        }
        st.finish()
    }

    fn frames(rig: &Rig, steps: &[usize]) -> (Vec<Img>, usize) {
        let pos = rig.positions(steps);
        (
            pos.iter().map(|&s| rig.frame(s)).collect(),
            *pos.last().unwrap(),
        )
    }

    fn random_steps(seed: u64, lo: u32, hi: u32, n: usize) -> Vec<usize> {
        let mut r = Rng::new(seed);
        (0..n).map(|_| r.range(lo, hi) as usize).collect()
    }

    fn assert_exact(rig: &Rig, steps: &[usize]) {
        let (fr, last) = frames(rig, steps);
        let truth = rig.truth(last);
        assert!(truth.h > 5000, "test must cover most of the page");
        let (px, w, h) = stitch(&fr.iter().collect::<Vec<_>>());
        assert_eq!((w as usize, h as usize), (truth.w, truth.h));
        assert!(px == truth.px, "stitched image differs from the page");
    }

    #[test]
    fn random_steps_up_to_90_percent() {
        for seed in 1..=4 {
            let rig = Rig::new(W, 6000, VH, seed, 40);
            assert_exact(&rig, &random_steps(seed, 60, 541, 30));
        }
    }

    #[test]
    fn long_blank_stretches() {
        // Blank runs up to 150 px; steps <= 70 % keep >= 180 rows of overlap.
        for seed in 10..=13 {
            let rig = Rig::new(W, 6000, VH, seed, 150);
            assert_exact(&rig, &random_steps(seed, 100, 421, 40));
        }
    }

    /// Stitches the frames at scroll positions `at` (any order, repeats).
    fn stitch_at(rig: &Rig, at: &[usize]) -> (Vec<u8>, u32, u32) {
        let fr: Vec<Img> = at.iter().map(|&s| rig.frame(s)).collect();
        stitch(&fr.iter().collect::<Vec<_>>())
    }

    /// By hand at ~15 fps: small steps, many frames that did not move.
    fn by_hand(seed: u64, n: usize) -> Vec<usize> {
        let mut r = Rng::new(seed);
        (0..n)
            .map(|_| match r.range(0, 3) {
                0 => 0,
                _ => r.range(1, 120) as usize,
            })
            .collect()
    }

    /// Wayland, an area that fills the screen: our pop-up sits in the
    /// frames' top-right corner from the second frame on, its picture
    /// changing every frame. Its corner is left out of matching and never
    /// stitched in: the page comes out exact; a step too big for the rows
    /// under the pop-up is rejected, not filled with the pop-up.
    #[test]
    fn our_pop_up_in_the_corner_is_never_matched_nor_stitched() {
        let (cw, ch) = (220, 300);
        let popup = |f: &mut Img, i: u64| {
            let mut r = Rng::new(100 + i);
            for y in (0..ch).step_by(6) {
                let c = [r.range(0, 256) as u8, r.range(0, 256) as u8, 40];
                f.fill(W - cw, y, cw, 6, c);
            }
        };
        let run = |rig: &Rig, steps: &[usize], cover: bool| {
            let (mut fr, last) = frames(rig, steps);
            for (i, f) in fr.iter_mut().enumerate().skip(1) {
                popup(f, i as u64);
            }
            let mut st = Stitcher::new(W as u32, VH as u32);
            if cover {
                st = st.cover(cw as u32, ch as u32);
            }
            let pushes: Vec<Push> = fr.iter().map(|f| st.push(&f.px)).collect();
            (st.finish(), rig.truth(last), pushes)
        };
        for seed in 1..=3 {
            let rig = Rig::new(W, 6000, VH, seed, 40);
            let ((px, w, h), truth, _) = run(&rig, &by_hand(seed, 160), true);
            assert_eq!((w as usize, h as usize), (truth.w, truth.h), "seed {seed}");
            assert!(px == truth.px, "seed {seed}: the pop-up got into the page");
        }
        // a jump nearly a screen down: its new rows reach under the pop-up
        let rig = Rig::new(W, 6000, VH, 4, 40);
        let (.., pushes) = run(&rig, &[400], true);
        assert_eq!(pushes[1], Push::Rejected);
    }

    #[test]
    fn small_steps_by_hand_have_no_seams() {
        for seed in 1..=3 {
            // long blank runs: a footer first guessed too tall
            let rig = Rig::new(W, 6000, VH, seed, 150);
            assert_exact(&rig, &by_hand(seed, 160));
        }
    }

    #[test]
    fn scrolling_back_up_never_duplicates() {
        let rig = Rig::new(W, 6000, VH, 5, 40);
        // down, back up (twice, past the start), down again past where it was
        let mut at = vec![0, 100, 200, 300, 400, 500];
        at.extend([450, 380, 300, 200, 100, 0, 0, 60, 120]);
        at.extend((0..60).map(|i| 180 + i * 90));
        let (px, w, h) = stitch_at(&rig, &at);
        let truth = rig.truth(*at.last().unwrap());
        assert_eq!((w as usize, h as usize), (truth.w, truth.h));
        assert!(px == truth.px, "scrolling back left a repeat or a gap");
    }

    #[test]
    fn a_chat_with_its_title_and_composer_is_seamless() {
        let rig = Rig::with(synth::chat(W, 7000, 3), VH, 3);
        assert_exact(&rig, &by_hand(8, 200));
        assert_exact(&rig, &random_steps(8, 60, 500, 30));
    }

    #[test]
    fn a_document_of_near_identical_lines_is_seamless() {
        // Only the line numbers differ: every other row matches 22 px away.
        let rig = Rig::with(synth::document(W, 6600), VH, 4);
        assert_exact(&rig, &by_hand(9, 200));
        let mut at = vec![0, 66, 132, 88, 44, 132, 198];
        at.extend((0..60).map(|i| 264 + i * 110));
        let (px, _, h) = stitch_at(&rig, &at);
        let truth = rig.truth(*at.last().unwrap());
        assert_eq!(h as usize, truth.h);
        assert!(px == truth.px);
    }

    #[test]
    fn only_the_image_so_far_is_kept() {
        // 10,000 px of a 780 px wide page by hand: one copy of it plus one
        // frame, never a copy per frame (frames are freed once stitched).
        let rig = Rig::new(W, 10_100, VH, 6, 40);
        let mut st = Stitcher::new(W as u32, VH as u32);
        let mut s = 0;
        while s < rig.max_scroll() {
            st.push(&rig.frame(s).px);
            s += 37;
        }
        let image = st.height() as usize * W * 4;
        let kept = st.page.bytes() + st.foot.capacity();
        assert!(st.height() > 10_000);
        assert!(
            kept <= 2 * image,
            "{kept} bytes kept for a {image} byte image"
        );
    }

    /// The preview is the WHOLE page so far, as iTop's (owner, 2026-11-02):
    /// `max_w` wide while it fits, then narrower as the page grows, never
    /// taller than `max_h` and filling it once tall. The owner's numbers: a
    /// 1720 px wide README on a 1440 px screen, iTop ~400 -> 330 -> 190 px
    /// wide; ours (280 px at most, 80 % of the free height: 1112) ~280 -> 250
    /// -> 150 at the same lengths (5,000 / 7,245 / 12,583 px).
    #[test]
    fn the_preview_is_the_whole_page_narrowing_as_it_grows() {
        let w = 1720;
        let page = synth::readme(w, 13_000, 1.0, 2);
        let mut p = Preview::new(w, 280);
        let mut widths = Vec::new();
        let mut so_far = Page::new(w * 4);
        for h in (1440..=12_583).step_by(331).chain([12_583]) {
            so_far.extend(&page.px[so_far.rows() * w * 4..h * w * 4]);
            let (px, pw, ph) = p.show(&so_far, h, &[], 1112, 0);
            assert_eq!(px.len(), (pw * ph * 4) as usize);
            assert!(ph <= 1112);
            // all of it: as tall as the page at that width (give or take a row)
            let want = h as f64 * f64::from(pw) / w as f64;
            assert!((f64::from(ph) - want).abs() <= 2.0, "{h}: {ph} vs {want}");
            if pw < 280 {
                assert!(f64::from(ph) >= 0.97 * 1112.0, "fills the height: {ph}");
            }
            widths.push((h, pw));
        }
        assert!(widths.windows(2).all(|p| p[1].1 <= p[0].1), "{widths:?}");
        let at = |len: usize| widths.iter().find(|(h, _)| *h >= len).unwrap().1;
        assert_eq!(at(5000), 280, "{widths:?}");
        assert!((245..=265).contains(&at(7245)), "{widths:?}");
        assert!((145..=153).contains(&at(12_583)), "{widths:?}");
    }

    /// Fed a little at a time (each call scales only what is new, plus a
    /// rebuild per 2 % step) it is what one call at the end gives, and that
    /// is the exact area average of the finished image, give or take.
    #[test]
    fn the_preview_built_bit_by_bit_is_the_one_built_at_once() {
        let rig = Rig::new(W, 6000, VH, 7, 40);
        let mut st = Stitcher::new(W as u32, VH as u32);
        let mut once = Stitcher::new(W as u32, VH as u32);
        assert_eq!(st.whole(300, 900).1, 0, "nothing yet");
        let mut s = 0;
        while s < 5000 {
            st.push(&rig.frame(s).px);
            once.push(&rig.frame(s).px);
            let _ = st.whole(300, 900);
            s += 250;
        }
        let (px, pw, ph) = st.whole(300, 900);
        assert!(pw < 300 && ph > 870, "{pw} x {ph}");
        assert!(px == once.whole(300, 900).0);
        let (rgba, ..) = once.finish();
        let (all, _) = crate::shared::platform::capture::shrink::shrink(&rgba, W, pw as usize);
        let n = px.len().min(all.len());
        let diff: u64 = (px[..n].iter().zip(&all[..n]))
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        assert!(diff / n as u64 <= 3, "mean difference {}", diff / n as u64);
        // a short image comes whole, at full width
        let mut st = Stitcher::new(W as u32, VH as u32);
        st.push(&rig.frame(0).px);
        let (_, pw, ph) = st.whole(390, 5000);
        assert_eq!((pw, ph), (390, 350));
    }

    #[test]
    fn end_of_page_short_last_scroll() {
        let rig = Rig::new(W, 6000, VH, 21, 40);
        // Overshoots the end: last real move is shorter, then no movement.
        assert_exact(&rig, &[500; 12]);
    }

    #[test]
    fn no_movement_never_duplicates() {
        let rig = Rig::new(W, 6000, VH, 31, 40);
        let (fr, _) = frames(&rig, &[300, 300, 300]);
        let seq = [0, 0, 1, 1, 1, 2, 3, 3];
        let dup: Vec<&Img> = seq.iter().map(|&i| &fr[i]).collect();
        assert!(stitch(&dup) == stitch(&fr.iter().collect::<Vec<_>>()));
        assert!(stitch(&[&fr[0]]).0 == fr[0].px);
        assert!(stitch(&[&fr[2], &fr[2]]).0 == fr[2].px);
        let mut st = Stitcher::new(W as u32, VH as u32);
        assert_eq!(st.push(&fr[0].px), Push::Added(VH as u32));
        assert_eq!(st.push(&fr[0].px), Push::NoMovement);
        assert_eq!(st.push(&fr[1].px), Push::Added(300));
        assert_eq!(st.height(), VH as u32 + 300);
    }

    fn noise(f: &mut Img, r: &mut Rng) {
        for p in f.px.as_chunks_mut::<4>().0.iter_mut() {
            for c in &mut p[..3] {
                *c = (*c as i32 + r.range(0, 5) as i32 - 2).clamp(0, 255) as u8;
            }
        }
    }

    /// Number of RGB pixels in `a` that differ from `b` by more than 2 (same size).
    fn bad_pixels(a: &[u8], b: &[u8]) -> usize {
        a.as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0.iter())
            .filter(|(p, q)| p[..3].iter().zip(&q[..3]).any(|(x, y)| x.abs_diff(*y) > 2))
            .count()
    }

    #[test]
    fn noise_and_blinking_cursor() {
        let rig = Rig::new(W, 6000, VH, 41, 40);
        let (mut fr, last) = frames(&rig, &random_steps(41, 80, 500, 14));
        let mut r = Rng::new(7);
        for (i, f) in fr.iter_mut().enumerate() {
            noise(f, &mut r);
            if i % 2 == 1 {
                f.fill(100, 300, 2, 16, [0, 0, 0]); // cursor, fixed on screen
                f.fill(400, 200, 20, 20, [255, 0, 0]); // animated blob
            }
        }
        let (px, w, h) = stitch(&fr.iter().collect::<Vec<_>>());
        let truth = rig.truth(last);
        assert_eq!((w as usize, h as usize), (truth.w, truth.h));
        // Only the cursor/blob pixels of odd frames may differ.
        let bad = bad_pixels(&px, &truth.px);
        assert!(bad < 7 * (32 + 400), "bad pixels: {bad}");
    }

    #[test]
    fn scrollbar_thumb_is_ignored() {
        let rig = Rig::new(W, 6000, VH, 51, 40);
        let steps = random_steps(51, 80, 500, 25);
        let (mut fr, last) = frames(&rig, &steps);
        for (f, &s) in fr.iter_mut().zip(&rig.positions(&steps)) {
            f.fill(W - 14, 60, 14, 600, [235, 235, 235]); // track
            f.fill(W - 14, 60 + s * 600 / 6000, 14, 60, [90, 90, 90]); // thumb
        }
        let (px, w, h) = stitch(&fr.iter().collect::<Vec<_>>());
        let truth = rig.truth(last);
        assert_eq!((w as usize, h as usize), (truth.w, truth.h));
        // Everything left of the bar is exact (the bar column itself is copied as seen).
        for (a, b) in px
            .as_chunks::<{ W * 4 }>()
            .0
            .iter()
            .zip(truth.px.as_chunks::<{ W * 4 }>().0)
        {
            assert!(a[..(W - 14) * 4] == b[..(W - 14) * 4]);
        }
    }

    #[test]
    fn animated_region_does_not_break_matching() {
        let rig = Rig::new(W, 6000, VH, 61, 40);
        let (mut fr, last) = frames(&rig, &random_steps(61, 80, 500, 20));
        let mut r = Rng::new(9);
        let frames_n = fr.len();
        for f in &mut fr {
            // A 60x60 "video" (5 bins wide) with new random colours every frame.
            for (y, x) in (300..360).flat_map(|y| (200..260).map(move |x| (y, x))) {
                f.fill(
                    x,
                    y,
                    1,
                    1,
                    [r.range(0, 256) as u8, r.range(0, 256) as u8, 0],
                );
            }
        }
        let (px, w, h) = stitch(&fr.iter().collect::<Vec<_>>());
        let truth = rig.truth(last);
        assert_eq!((w as usize, h as usize), (truth.w, truth.h));
        let bad = bad_pixels(&px, &truth.px);
        assert!(bad <= frames_n * 3600, "bad pixels: {bad}");
    }

    #[test]
    fn mostly_animated_frame_is_rejected_and_skipped() {
        let rig = Rig::new(W, 6000, VH, 71, 40);
        let (fr, _) = frames(&rig, &[300, 300]);
        let mut garbage = fr[1].clone();
        let mut r = Rng::new(3);
        for p in garbage.px.as_chunks_mut::<4>().0.iter_mut() {
            p[..3].copy_from_slice(&[r.range(0, 256) as u8, r.range(0, 256) as u8, 0]);
        }
        let mut st = Stitcher::new(W as u32, VH as u32);
        assert_eq!(st.push(&fr[0].px), Push::Added(VH as u32));
        assert_eq!(st.push(&garbage.px), Push::Rejected);
        assert_eq!(st.push(&fr[1].px), Push::Added(300));
        // (300 new rows, and the rows a footer guessed too tall gives back)
        assert!(matches!(st.push(&fr[2].px), Push::Added(300..)));
        assert_eq!(st.push(&[0; 10]), Push::Rejected); // wrong size
        let (px, _, h) = st.finish();
        assert_eq!(h as usize, rig.truth(600).h);
        assert!(px == rig.truth(600).px);
    }

    #[test]
    fn height_is_capped() {
        let (w, vh) = (100, 700);
        let rig = Rig::new(w, 104_000, vh, 81, 40);
        let mut st = Stitcher::new(w as u32, vh as u32);
        let mut s = 0;
        while !st.is_full() && s <= rig.max_scroll() {
            assert_ne!(st.push(&rig.frame(s).px), Push::Rejected);
            s += 300;
        }
        assert_eq!(st.height(), MAX_HEIGHT);
        assert_eq!(st.push(&rig.frame(s).px), Push::Rejected);
        let (px, fw, fh) = st.finish();
        assert_eq!((fw, fh), (w as u32, MAX_HEIGHT));
        // All rows above the glued-on footer are the page.
        let keep = (MAX_HEIGHT as usize - 40) * w * 4;
        assert!(px[..keep] == rig.truth(rig.max_scroll()).px[..keep]);
    }

    /// Settings > Snip's long-capture limit: the image stops at that height.
    #[test]
    fn a_lower_limit_caps_the_height_there() {
        let (w, vh) = (100, 700);
        let rig = Rig::new(w, 36_000, vh, 81, 40);
        let mut st = Stitcher::new(w as u32, vh as u32).limit(5_000);
        let mut s = 0;
        while !st.is_full() && s <= rig.max_scroll() {
            assert_ne!(st.push(&rig.frame(s).px), Push::Rejected);
            s += 500;
        }
        assert_eq!(st.height(), 5_000);
        assert_eq!(st.push(&rig.frame(s).px), Push::Rejected);
        assert_eq!(st.finish().2, 5_000);
    }

    /// A PNG fixture (grey or RGB) as RGBA, with its size.
    fn real(png_bytes: &[u8]) -> (Vec<u8>, u32, u32) {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png_bytes))
            .read_info()
            .unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        let rgba = match info.color_type {
            png::ColorType::Rgba => buf,
            png::ColorType::Grayscale => buf.iter().flat_map(|&v| [v, v, v, 255]).collect(),
            png::ColorType::Rgb => (buf.as_chunks::<3>().0.iter())
                .flat_map(|&[r, g, b]| [r, g, b, 255])
                .collect(),
            other => panic!("fixture colour type {other:?}"),
        };
        (rgba, info.width, info.height)
    }

    /// Two real captures from the Windows VM (161 DPI, cropped), 3 wheel notches apart.
    fn real_pair(a: &[u8], b: &[u8]) -> (Push, Push) {
        let ((a, w, h), (b, ..)) = (real(a), real(b));
        let mut st = Stitcher::new(w, h);
        assert_eq!(st.push(&a), Push::Added(h));
        (st.push(&b), st.push(&b))
    }

    #[test]
    fn real_notepad_lines_that_differ_in_a_few_digits() {
        // "OpenCircle QA test document line 001: the quick brown fox ..." x 200:
        // a 64-bin luma signature saw every line as the same ("no movement").
        let (moved, again) = real_pair(
            include_bytes!("testdata/notepad161_0.png"),
            include_bytes!("testdata/notepad161_1.png"),
        );
        assert_eq!((moved, again), (Push::Added(261), Push::NoMovement)); // 9 lines x 29 px
        // The same at 96 DPI, where a digit is only ~7 px wide.
        let (moved, again) = real_pair(
            include_bytes!("testdata/notepad96_0.png"),
            include_bytes!("testdata/notepad96_1.png"),
        );
        assert_eq!((moved, again), (Push::Added(162), Push::NoMovement)); // 9 lines x 18 px
    }

    /// The bottom 400 rows of a chat page on the VM (Edge, 100 %): its prompt
    /// box, a blinking caret and a turning "Working" spinner, the page still.
    /// The spinner rows "moved" by a pixel and were stitched again and again
    /// (owner's shot and VM run, 2026-11-03).
    #[test]
    fn real_spinner_and_caret_on_a_still_page_add_nothing() {
        let pairs: [(&[u8], &[u8]); 2] = [
            (
                include_bytes!("testdata/promptbox_0.png"),
                include_bytes!("testdata/promptbox_1.png"),
            ),
            (
                include_bytes!("testdata/promptbox_2.png"),
                include_bytes!("testdata/promptbox_3.png"),
            ),
        ];
        for (a, b) in pairs {
            assert_eq!(real_pair(a, b), (Push::NoMovement, Push::NoMovement));
        }
    }

    #[test]
    fn real_edge_sticky_header_and_floating_popup() {
        // Pastel paragraph bands under a sticky header, with Edge's "Restore pages"
        // popup floating over the top right, scrolled 300 CSS px at 167.7 %
        // (503 device px): the popup rows never matched, so the frame was rejected.
        let (moved, again) = real_pair(
            include_bytes!("testdata/edge161_0.png"),
            include_bytes!("testdata/edge161_1.png"),
        );
        assert_eq!((moved, again), (Push::Added(503), Push::NoMovement));
    }

    /// Smooth-scrolled README behind a browser: (stitched height, true
    /// height, rows of the page column that differ from the truth).
    fn browse(b: &synth::Browser, pos: &[usize]) -> (usize, usize, usize) {
        let mut st = Stitcher::new(b.page.w as u32, b.vh as u32);
        for &s in pos {
            st.push(&b.frame(s).px);
        }
        let last = pos.iter().copied().max().unwrap().min(b.max_scroll());
        let (px, w, h) = st.finish();
        let w = w as usize;
        let mut truth = b.page.px[..(last + b.vh) * w * 4].to_vec();
        if b.head > 0 && b.head_from == 0 {
            truth[..b.head * w * 4].copy_from_slice(&b.frame(0).px[..b.head * w * 4]);
        }
        let cols = (w - b.toc - scrollbar_strip(w)) * 4;
        let rows = (h as usize).min(last + b.vh);
        let bad = (0..rows)
            .filter(|&y| px[y * w * 4..y * w * 4 + cols] != truth[y * w * 4..y * w * 4 + cols])
            .count();
        (h as usize, last + b.vh, bad)
    }

    /// A README in a browser, scrolled smoothly (Chrome / Edge: frames land
    /// mid-animation) at 100 %, 150 % and 250 %: slow and fast wheel, down
    /// and back up, a touchpad's small steps; a sticky bar that shows only
    /// once scrolled (GitHub's) and a sticky side column. The owner's README
    /// (2026-11-02) came out with sections twice and hit the 20,000 px limit:
    /// here every case is exact, as tall as the page, no row repeated.
    #[test]
    fn a_smoothly_scrolled_readme_is_exact_at_every_scale() {
        for scale in [1.0f32, 1.5, 2.5] {
            let px = |v: f32| (v * scale) as usize;
            let page = synth::readme(px(260.0), px(1800.0), scale, 5);
            let browsers = [
                // a sticky bar from the start
                synth::Browser::new(page.clone(), px(320.0), px(40.0), 0, 0),
                // one that shows once scrolled past 300 px, and a side column
                synth::Browser::new(page, px(320.0), px(40.0), px(300.0), px(60.0)),
            ];
            for b in &browsers {
                for (speed, notch, every, burst, back) in [
                    ("slow", 100.0, 400, 1, 0),
                    ("fast", 60.0, 30, 3, 0),
                    ("down and up", 100.0, 120, 3, 4),
                    ("touchpad", 12.0, 16, 30, 7),
                ] {
                    let until = b.max_scroll() + 50;
                    let pos = synth::smooth(notch * scale, every, burst, back, until, 3);
                    let (h, truth, bad) = browse(b, &pos);
                    let case = format!("{scale}x {speed}, bar from {}", b.head_from);
                    assert_eq!((h, bad), (truth, 0), "{case}: {h} px, {bad} rows wrong");
                }
            }
        }
    }

    /// An app window: a page scrolling in a column (`left`..`w - right`, rows
    /// `top`..`vh - bot`) between fixed bars and side panels, with its
    /// scrollbar thumb inside the area (not at its right edge) running the
    /// whole height, through the fixed bottom band too (a chat app's message
    /// list over its prompt box, owner 2026-11-03).
    struct App {
        page: Img,
        w: usize,
        vh: usize,
        top: usize,
        bot: usize,
        left: usize,
        right: usize,
        chrome: Img,
    }

    impl App {
        fn new(w: usize, vh: usize, (top, bot, left, right): (usize, usize, usize, usize)) -> Self {
            App {
                page: synth::chat(w - left - right, 3000, 11),
                w,
                vh,
                top,
                bot,
                left,
                right,
                chrome: synth::page(w, vh, 12, 20),
            }
        }
        fn body(&self) -> usize {
            self.vh - self.top - self.bot
        }
        fn max_scroll(&self) -> usize {
            self.page.h - self.body()
        }
        fn positions(&self, steps: &[usize]) -> Vec<usize> {
            let mut p = vec![0];
            for st in steps {
                p.push((p[p.len() - 1] + st).min(self.max_scroll()));
            }
            p
        }
        /// The thumb's columns (in the page column, just left of the right panel).
        fn thumb(&self) -> std::ops::Range<usize> {
            let x = self.w - self.right - 12;
            x..x + 8
        }
        fn frame(&self, s: usize) -> Img {
            self.frame_at(s, s)
        }
        /// At scroll position `s`, the spinner and caret at step `k`.
        fn frame_at(&self, s: usize, k: usize) -> Img {
            let s = s.min(self.max_scroll());
            let mut f = self.chrome.clone();
            let cw = self.page.w;
            for y in 0..self.body() {
                let src = &self.page.px[(s + y) * cw * 4..(s + y + 1) * cw * 4];
                let at = ((self.top + y) * self.w + self.left) * 4;
                f.px[at..at + cw * 4].copy_from_slice(src);
            }
            let len = self.vh * self.body() / self.page.h;
            let y = (self.vh - len) * s / self.max_scroll();
            f.fill(self.thumb().start, y, 8, len, [120, 120, 120]);
            if self.bot > 0 {
                // a spinner on the bottom edge and a blinking caret in the
                // prompt box, turning while the page stands still too
                f.fill(self.w / 2, self.vh - 16, 16, 16, [250, 250, 250]);
                f.fill(self.w / 2 + 2 * (k % 7), self.vh - 14, 4, 12, [40, 90, 200]);
                let c = if k.is_multiple_of(2) { 20 } else { 230 };
                f.fill(self.left + 40, self.vh - self.bot / 2, 2, 14, [c, c, c]);
            }
            f
        }
        /// (stitched height, true height, rows of the page column, thumb left
        /// out, that differ from the truth: the top bar, the page seen, the
        /// bottom bar once, as last seen). After the last position the page
        /// stands still while the spinner turns (it was stitched as page,
        /// again and again: the owner's run, 2026-11-03).
        fn check(&self, pos: &[usize]) -> (usize, usize, usize) {
            let mut st = Stitcher::new(self.w as u32, self.vh as u32);
            for &s in pos {
                st.push(&self.frame(s).px);
            }
            let last = pos.iter().copied().max().unwrap().min(self.max_scroll());
            for k in 1..=20 {
                st.push(
                    &self
                        .frame_at(*pos.last().unwrap(), pos.last().unwrap() + k)
                        .px,
                );
            }
            let (px, _, h) = st.finish();
            let truth_h = self.top + last + self.body() + self.bot;
            let (a, b) = (self.left, self.thumb().start);
            // the bottom bar as the last frame shows it (spinner, caret)
            let end = self.frame(last);
            let want = |y: usize| -> &[u8] {
                let cw = self.page.w;
                match y {
                    y if y < self.top => {
                        &self.chrome.px[(y * self.w + a) * 4..(y * self.w + b) * 4]
                    }
                    y if y < truth_h - self.bot => {
                        let p = y - self.top;
                        &self.page.px[p * cw * 4..(p * cw + b - a) * 4]
                    }
                    y => {
                        let y = y + self.vh - truth_h;
                        &end.px[(y * self.w + a) * 4..(y * self.w + b) * 4]
                    }
                }
            };
            let rows = (h as usize).min(truth_h);
            let bad = (0..rows)
                .filter(|&y| px[(y * self.w + a) * 4..(y * self.w + b) * 4] != *want(y))
                .count();
            (h as usize, truth_h, bad)
        }
    }

    /// Fixed bands that do not scroll, a scrollbar thumb moving through them:
    /// a prompt box fixed at the bottom (25 % of the area) was stitched again
    /// and again in place of the messages (owner, 2026-11-03); also a fixed
    /// header + footer, a fixed left sidebar, and both side panels.
    #[test]
    fn fixed_bands_and_panels_are_left_out_of_the_scrolled_page() {
        for (case, bands) in [
            ("footer 25 %", (0, 175, 0, 40)),
            ("header + footer", (60, 120, 0, 0)),
            ("left sidebar", (0, 0, 200, 40)),
            ("chat app", (40, 175, 0, 260)),
            ("all four", (60, 140, 160, 200)),
        ] {
            let app = App::new(W + bands.2 + bands.3, VH, bands);
            for (speed, steps) in [
                ("by hand", by_hand(8, 60)),
                ("big steps", random_steps(8, 60, 380, 15)),
            ] {
                let pos = app.positions(&steps);
                let (h, truth, bad) = app.check(&pos);
                assert_eq!(
                    (h, bad),
                    (truth, 0),
                    "{case}, {speed}: {h} px, {bad} rows wrong"
                );
            }
        }
    }

    /// The viewport's place in the page: a frame anywhere in what is
    /// captured (far back up, then down again over it) only moves it; rows
    /// come again only past the page's end, none twice.
    #[test]
    fn a_frame_anywhere_in_the_page_moves_the_position_only() {
        let rig = Rig::new(W, 6000, VH, 5, 40);
        let mut st = Stitcher::new(W as u32, VH as u32);
        for s in (0..=3000).step_by(300) {
            assert!(matches!(st.push(&rig.frame(s).px), Push::Added(_)));
        }
        let h = st.height();
        for s in [800, 1100, 1400, 1700, 2000, 2300, 2600, 2900] {
            assert_eq!(st.push(&rig.frame(s).px), Push::Moved, "at {s}");
            assert_eq!(st.step.at, s as isize);
        }
        assert_eq!(st.height(), h);
        assert_eq!(st.push(&rig.frame(3200).px), Push::Added(200));
        let (px, _, h) = st.finish();
        assert_eq!(h as usize, rig.truth(3200).h);
        assert!(px == rig.truth(3200).px);
    }

    /// A frame torn between two scroll positions (the VM, Edge with an
    /// animation on the page: the screen's top still at the last position,
    /// its lower part already a step on) took the top for a fixed header and
    /// the step for real: the page's tail was painted again from the stale
    /// top, a step's rows twice. The rows that did not change say "no move".
    #[test]
    fn a_frame_torn_between_two_positions_adds_nothing() {
        let rig = Rig::new(W, 6000, VH, 9, 40);
        let mut st = Stitcher::new(W as u32, VH as u32);
        for s in (0..=1200).step_by(60) {
            st.push(&rig.frame(s).px);
        }
        let (old, new) = (rig.frame(1200), rig.frame(1260));
        let cut = 450 * W * 4;
        let mut torn = old.px[..cut].to_vec();
        torn.extend_from_slice(&new.px[cut..]);
        st.push(&torn);
        for s in (1260..=2400).step_by(60) {
            st.push(&rig.frame(s).px);
        }
        let (px, _, h) = st.finish();
        assert_eq!(h as usize, rig.truth(2400).h);
        assert!(px == rig.truth(2400).px, "a step's rows twice");
    }

    #[test]
    fn empty_stitcher_finishes_empty() {
        let (px, w, h) = Stitcher::new(10, 10).finish();
        assert!(px.is_empty() && w == 10 && h == 0);
    }
}

#[cfg(test)]
mod replay;
