//! Long capture both ways (owner, 2026-12-24): the page grows below AND above where
//! the capture started, in any order. Scrolling up is scrolling down on a picture
//! turned upside down, so the rows above are gathered by a second [`Stitcher`] fed
//! flipped frames; both start from the first frame. Only the one the viewport is in
//! looks at a frame, the other joins when the viewport passes the first frame's top
//! edge, so a capture that only goes down costs what it did.
//!
//! The page is cut in the middle of the first frame: rows above the cut come from
//! `UP`, rows below from `DOWN` (each paints the half towards its own end again, which
//! takes out a fixed bar nobody had seen move yet).

use super::{MAX_HEIGHT, Push, Step, Stitcher};

const DOWN: usize = 0;
const UP: usize = 1;

/// The page both ways; the API is [`Stitcher`]'s.
pub struct BothWays {
    /// `[DOWN, UP]`; `UP` sees every frame flipped.
    sides: [Stitcher; 2],
    /// The one the viewport is in.
    side: usize,
    max: u32,
    /// Our own pop-up covers the area's top right (`Stitcher::cover`): that is where new
    /// rows come in on the way up, so there the page only grows down.
    // ponytail: Wayland, an area with no room beside it; move the pop-up down to lift this.
    covered: bool,
    /// What the last `push` decided (positions: from the first frame's top, down).
    pub step: Step,
}

/// `rgba`, its rows (`stride` bytes) in reverse order.
fn flipped(rgba: &[u8], stride: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for row in rgba.rchunks_exact(stride.max(1)) {
        out.extend_from_slice(row);
    }
    out
}

impl BothWays {
    /// `width` x `height` is the size of every frame that will be pushed.
    pub fn new(width: u32, height: u32) -> Self {
        BothWays {
            sides: [Stitcher::new(width, height), Stitcher::new(width, height)],
            side: DOWN,
            max: MAX_HEIGHT,
            covered: false,
            step: Step::default(),
        }
    }

    /// Stops growing at `max` px in all.
    pub fn limit(mut self, max: u32) -> Self {
        self.max = max.clamp(1, MAX_HEIGHT);
        self.share();
        self
    }

    /// `Stitcher::cover`.
    pub fn cover(mut self, width: u32, rows: u32) -> Self {
        self.covered = width > 0 && rows > 0;
        let [down, up] = self.sides;
        self.sides = [down.cover(width, rows), up];
        self
    }

    pub fn size(&self) -> (u32, u32) {
        self.sides[DOWN].size()
    }

    /// Height of the image `finish` would return (0 before the first frame).
    pub fn height(&self) -> u32 {
        self.sides[DOWN].height() + self.above() as u32
    }

    pub fn is_full(&self) -> bool {
        self.height() >= self.max
    }

    /// Rows gathered above the first frame.
    fn above(&self) -> usize {
        let up = &self.sides[UP];
        let rows = up.page.len() / (up.w * 4).max(1);
        // (its "footer" is the page's header: cut off its page once it added rows)
        (up.fixed).map_or(0, |(_, header)| (rows + header).saturating_sub(up.h))
    }

    /// Each side may use what the other leaves of the height.
    fn share(&mut self) {
        let (down, above) = (self.sides[DOWN].height(), self.above() as u32);
        let first = self.sides[DOWN].h as u32;
        self.sides[DOWN].max = self.max.saturating_sub(above).max(1);
        // (its height counts the first frame, which `down` counts already)
        self.sides[UP].max = (self.max + first).saturating_sub(down.max(first)).max(1);
    }

    pub fn push(&mut self, rgba: &[u8]) -> Push {
        let first = self.sides[DOWN].prev.is_none();
        let mut push = self.give(self.side, rgba);
        if first {
            if push != Push::Rejected && !self.covered {
                self.give(UP, rgba);
                self.note(DOWN);
            }
            return push;
        }
        // Past the first frame's edge, or lost near it: the other side's rows.
        let here = &self.sides[self.side];
        let near = push == Push::Rejected && !self.is_full() && here.at < here.h as isize;
        if !self.covered && (here.at < 0 || near) {
            let other = 1 - self.side;
            let there = self.give(other, rgba);
            match there {
                // (where the viewport is, it found nothing: back on the first side's word)
                Push::Rejected => self.note(self.side),
                _ if self.sides[other].at > 0 => self.side = other,
                _ => {}
            }
            push = there;
        }
        push
    }

    fn give(&mut self, side: usize, rgba: &[u8]) -> Push {
        self.share();
        let stride = self.sides[side].w * 4;
        let push = match side {
            UP => self.sides[UP].push(&flipped(rgba, stride)),
            _ => self.sides[DOWN].push(rgba),
        };
        self.note(side);
        push
    }

    /// The log line's step, in the page's own direction.
    fn note(&mut self, side: usize) {
        self.step = self.sides[side].step;
        if side == UP {
            let step = &mut self.step;
            (step.d, step.at) = (step.d.map(|d| -d), -step.at);
            step.bands = (step.bands.1, step.bands.0);
        }
        self.step.page = self.height() as usize;
    }

    /// Where the page is cut: the first frame's row from which `DOWN` is used.
    fn cut(&self) -> usize {
        let [down, up] = &self.sides;
        let (footer, header) = up.fixed.unwrap_or_default();
        let rows = down.page.len() / (down.w * 4).max(1);
        (down.h / 2)
            .max(header)
            .min(down.h - footer.min(down.h))
            .min(rows)
    }

    /// `Stitcher::whole` of the page both ways: the two halves at one scale.
    pub fn whole(&mut self, max_w: u32, max_h: u32) -> (Vec<u8>, u32, u32) {
        let above = self.above();
        if above == 0 {
            return self.sides[DOWN].whole(max_w, max_h);
        }
        let (cut, first, w) = (self.cut(), self.sides[UP].h, self.sides[DOWN].w);
        let below = (self.sides[DOWN].height() as usize).saturating_sub(first);
        let (up, w1, up_h) = self.sides[UP].whole_beside(max_w, max_h, below);
        let (down, _, _) = self.sides[DOWN].whole_beside(max_w, max_h, above);
        let scaled = |rows: usize| (rows as f64 * w1 as f64 / w as f64).round() as usize;
        let row = w1 as usize * 4;
        let mut out = flipped(&up, row);
        // (each at most half a preview px off at the cut)
        out.truncate((up_h as usize).saturating_sub(scaled(first - cut)) * row);
        out.extend_from_slice(&down[(scaled(cut) * row).min(down.len())..]);
        let h = (out.len() / row.max(1)).min(max_h as usize);
        out.truncate(h * row);
        (out, w1, h as u32)
    }

    /// The stitched RGBA image and its width and height (empty when nothing was pushed).
    pub fn finish(self) -> (Vec<u8>, u32, u32) {
        let (above, cut, height) = (self.above(), self.cut(), self.height());
        let [down, up] = self.sides;
        if above == 0 {
            return down.finish();
        }
        let (w, stride) = (down.w, down.w * 4);
        let mut out = Vec::with_capacity(height as usize * stride);
        out.extend(flipped(&up.foot, stride)); // the page's fixed header
        out.extend(flipped(&up.page[(up.h - cut) * stride..], stride));
        drop(up);
        out.extend_from_slice(&down.page[cut * stride..]);
        out.extend_from_slice(&down.foot);
        let height = (out.len() / stride) as u32;
        (out, w as u32, height)
    }
}

#[cfg(test)]
mod tests {
    use super::super::synth::{Browser, Img, page};
    use super::*;

    const VH: usize = 400;

    /// Pushes the browser's frames at `positions`; the pushes.
    fn feed(st: &mut BothWays, b: &Browser, positions: &[usize]) -> Vec<Push> {
        positions.iter().map(|&s| st.push(&b.frame(s).px)).collect()
    }

    /// `from` to `to` in steps of `by`, both ends included.
    fn walk(from: usize, to: usize, by: usize) -> Vec<usize> {
        let mut out: Vec<usize> = match from <= to {
            true => (from..=to).step_by(by).collect(),
            false => (to..=from).rev().step_by(by).collect(),
        };
        if out.last() != Some(&to) {
            out.push(to);
        }
        out
    }

    /// The page's document rows `lo..hi`, under `head` rows of the bar.
    fn truth(b: &Browser, lo: usize, hi: usize) -> Vec<u8> {
        let stride = b.page.w * 4;
        let mut out = b.frame(lo).px[..b.head * stride].to_vec();
        out.extend_from_slice(&b.page.px[(lo + b.head) * stride..hi * stride]);
        out
    }

    fn browser(head: usize) -> Browser {
        Browser::new(page(480, 4000, 5, 60), VH, head, 0, 0)
    }

    #[track_caller]
    fn exact(st: BothWays, want: &[u8], what: &str) {
        let height = st.height();
        let (got, w, h) = st.finish();
        assert_eq!((w, height), (480, h), "{what}: the height told");
        assert_eq!(h as usize, want.len() / (480 * 4), "{what}: rows");
        let bad = (got.chunks(480 * 4).zip(want.chunks(480 * 4))).position(|(a, b)| a != b);
        assert_eq!(bad, None, "{what}: first wrong row");
    }

    /// Started in the middle: up, back to the middle, down to the end; or down first; or
    /// only up; or there and back several times: the same seamless page each time.
    #[test]
    fn a_page_grows_above_and_below_its_start_in_any_order() {
        for head in [0, 48] {
            let b = browser(head);
            let (top, mid, end) = (900, 1700, 2600);
            let ways: [(&str, Vec<Vec<usize>>); 4] = [
                (
                    "up, middle, down",
                    vec![walk(mid, top, 90), walk(top, mid, 130), walk(mid, end, 110)],
                ),
                ("down, up", vec![walk(mid, end, 120), walk(end, top, 100)]),
                (
                    "zigzag",
                    vec![
                        walk(mid, 1500, 70),
                        walk(1500, 2000, 90),
                        walk(2000, top, 110),
                        walk(top, end, 140),
                    ],
                ),
                ("a slow hand", vec![walk(mid, top, 7), walk(top, end, 160)]),
            ];
            for (what, legs) in ways {
                let mut st = BothWays::new(480, VH as u32);
                for leg in &legs {
                    let pushes = feed(&mut st, &b, leg);
                    assert!(!pushes.contains(&Push::Rejected), "{what}: {pushes:?}");
                }
                exact(
                    st,
                    &truth(&b, top, end + VH),
                    &format!("{what}, bar {head}"),
                );
            }
            let mut st = BothWays::new(480, VH as u32);
            feed(&mut st, &b, &walk(mid, top, 95));
            exact(
                st,
                &truth(&b, top, mid + VH),
                &format!("only up, bar {head}"),
            );
        }
    }

    /// A page only scrolled down is what `Stitcher` alone makes of it, to the byte.
    #[test]
    fn only_down_is_the_one_way_stitcher() {
        let b = browser(48);
        let (mut both, mut one) = (BothWays::new(480, 400), Stitcher::new(480, 400));
        for s in walk(1000, 2500, 130) {
            let f = b.frame(s).px;
            assert_eq!(both.push(&f), one.push(&f), "at {s}");
            assert_eq!(both.height(), one.height());
        }
        assert_eq!(both.whole(200, 300), one.whole(200, 300));
        assert!(both.finish() == one.finish());
    }

    /// A jump too far above the start adds nothing; coming back goes on without a seam.
    #[test]
    fn a_jump_up_is_lost_until_the_page_comes_back() {
        let b = browser(0);
        let mut st = BothWays::new(480, VH as u32);
        feed(&mut st, &b, &walk(1700, 1500, 100));
        let before = st.height();
        let lost = feed(&mut st, &b, &[700, 640, 600]);
        assert_eq!(lost, [Push::Rejected; 3]);
        assert_eq!(st.height(), before);
        feed(&mut st, &b, &walk(1550, 1100, 100));
        exact(st, &truth(&b, 1100, 1700 + VH), "after the jump");
    }

    /// The limit holds for both ways together, whichever grew first.
    #[test]
    fn the_height_limit_counts_both_ways() {
        let b = browser(0);
        for legs in [
            [walk(1700, 1300, 100), walk(1300, 3000, 100)],
            [walk(1700, 2100, 100), walk(2100, 300, 100)],
        ] {
            let mut st = BothWays::new(480, VH as u32).limit(1000);
            for leg in &legs {
                feed(&mut st, &b, leg);
            }
            assert!(st.is_full());
            assert_eq!(st.height(), 1000);
            assert_eq!(st.finish().2, 1000);
        }
    }

    /// The live preview shows the whole page so far, both ways, in one scale.
    #[test]
    fn the_preview_is_the_whole_page_both_ways() {
        let b = browser(48);
        let mut st = BothWays::new(480, VH as u32);
        feed(&mut st, &b, &walk(1700, 1300, 80));
        let _ = st.whole(240, 500); // (made bit by bit, as the capture does)
        feed(&mut st, &b, &walk(1300, 2300, 120));
        let (got, w, h) = st.whole(240, 500);
        let (full, fw, _) = st.finish();
        let (want, wh) =
            crate::shared::platform::capture::shrink::shrink(&full, fw as usize, w as usize);
        assert!((h as usize).abs_diff(wh) <= 2 && h <= 500, "{h} of {wh}");
        let n = (h as usize).min(wh) * w as usize * 4;
        let off: u64 = (got[..n].iter().zip(&want[..n]))
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        assert!(off / (n as u64) < 12, "mean difference {}", off / n as u64);
    }

    /// Our pop-up over the area's top (Wayland): new rows above would show it, so the page
    /// only grows down there, as before.
    #[test]
    fn under_our_pop_up_the_page_only_grows_down() {
        let b = browser(0);
        let mut st = BothWays::new(480, VH as u32).cover(120, 80);
        let covered = |s: usize| -> Img {
            let mut f = b.frame(s);
            f.fill(360, 0, 120, 80, [200, 30, 30]);
            f
        };
        st.push(&b.frame(1700).px);
        for s in walk(1690, 1400, 60).into_iter().chain(walk(1400, 2000, 90)) {
            st.push(&covered(s).px);
        }
        exact(st, &truth(&b, 1700, 2000 + VH), "covered");
    }
}
