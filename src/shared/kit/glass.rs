//! Glass (roadmap G-02, a trial): a floating widget's tray (`surface::tray`) drawn as a blurred,
//! softly bent patch of the picture we own under it, instead of the solid `track`. The overlay says
//! what lies under its widgets (`behind`); off (`set(None)`) or anywhere else a tray stays solid,
//! pixel for pixel.
//!
//! A patch is a quarter-size copy, three box blurs, the tint, the bend and a thin light rim in the
//! tray's exact round shape. It is made once per place and kept until the widget moves.
//!
//! The tint is never weaker than the text needs: `Tint` thickens it, place by place, where the
//! blurred picture is too bright (dark theme) or too dark (light theme), until the text reads at
//! 4.5:1 there; elsewhere the picture shows through at the strength asked for.
//!
//! The bend (a squircle rim, Snell's law) and the rim light follow the optical model of
//! amazing-glass, Copyright (c) 2026 Ivan Tomac, by way of rf-glass (rustyfiles), Copyright (c)
//! 2026 Özer Güzel (gelenmedya); both MIT, the licence text is in docs/NOTICE.md.
use std::cell::{Cell, RefCell};

use iced::advanced::image::{FilterMethod, Handle, Image, Renderer as _};
use iced::advanced::widget::Tree;
use iced::advanced::{Layout, Renderer as _, renderer};
use iced::{Color, Element, Point, Rectangle, Size, mouse, window};

use super::colour::mix;
use super::themes::{Colours, Theme, c, contrast, current};
use super::{tile, wrap};

/// The contrast every text keeps on glass (WCAG's 4.5:1 and a little for the rim glow, strong colours and rounding).
const READS: f32 = 4.8;
/// The bent band along the edge (logical px), and how thick the glass is (shares of the band).
const BAND: f32 = 11.0;
const THICK: f32 = 1.0;
/// How strongly the colours under the glass come through (1 = as they are).
const VIVID: f32 = 1.35;

/// How much of the picture shows: the least tint a tray and the groups on it take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strength {
    Light,
    Strong,
}

impl Strength {
    /// The one shown until there is a choice in Settings (the owner's pick, G-02).
    pub const DEFAULT: Strength = Strength::Strong;

    /// (tray, groups, blur radius in cells of the quarter-size copy)
    fn tint(self) -> (f32, f32, usize) {
        match self {
            Strength::Light => (0.30, 0.38, 2),
            Strength::Strong => (0.55, 0.60, 3),
        }
    }
}

/// The picture under a window's widgets.
#[derive(Debug, Clone)]
pub struct Backdrop {
    pub window: window::Id,
    pub picture: Handle,
    /// Where the whole picture lies in the window (logical px).
    pub at: Rectangle,
    /// The window's scale.
    pub scale: f32,
    /// The black laid over the picture (its alpha), and the part it leaves clear.
    pub dim: f32,
    pub clear: Option<Rectangle>,
}

/// What a tray on glass hands to the parts on it while they draw.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    tray: f32,
    group: f32,
    accent: Color,
}

#[derive(Clone)]
enum Under {
    Picture(Backdrop),
    /// The system blurs what is behind the window.
    System,
}

struct Kept {
    window: window::Id,
    key: Key,
    patch: Handle,
    look: Look,
    used: bool,
}

/// Everything a patch depends on.
#[derive(PartialEq)]
struct Key {
    picture: iced::advanced::image::Id,
    at: Rectangle,
    scale: f32,
    dim: f32,
    clear: Option<Rectangle>,
    px: Px,
    shape: Shape,
    strength: Strength,
    theme: &'static str,
    edge: Color,
}

thread_local! {
    static STRENGTH: Cell<Option<Strength>> = const { Cell::new(None) };
    static UNDER: RefCell<Option<Under>> = const { RefCell::new(None) };
    static ON: Cell<Option<Look>> = const { Cell::new(None) };
    static KEPT: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) };
}

/// Glass at `strength` from now on, or the solid look (`None`, as at start).
pub fn set(strength: Option<Strength>) {
    STRENGTH.set(strength);
    forget();
}

/// Whether trays over a picture are glass.
pub fn wanted() -> bool {
    STRENGTH.get().is_some()
}

/// Drops the kept patches (the overlay closed).
pub fn forget() {
    KEPT.with(|k| k.borrow_mut().clear());
}

/// `content` with `backdrop` under it: its trays are glass while glass is on.
pub fn behind<'a, M: 'a>(backdrop: Backdrop, content: Element<'a, M>) -> Element<'a, M> {
    wrap::wrap(content, Behind(Under::Picture(backdrop)))
}

/// `content` in a window the system blurs the back of: its trays let that through.
pub fn over_system<'a, M: 'a>(content: Element<'a, M>) -> Element<'a, M> {
    wrap::wrap(content, Behind(Under::System))
}

struct Behind(Under);

impl<M> wrap::Hook<M> for Behind {
    fn draw(
        &self,
        content: &Element<'_, M>,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let window = match &self.0 {
            Under::Picture(b) => Some(b.window),
            Under::System => None,
        };
        let ours = |k: &Kept| Some(k.window) == window;
        KEPT.with(|k| {
            (k.borrow_mut().iter_mut().filter(|k| ours(k))).for_each(|k| k.used = false);
        });
        let before = UNDER.replace(Some(self.0.clone()));
        (content.as_widget()).draw(tree, renderer, theme, style, layout, cursor, viewport);
        UNDER.set(before);
        // (a patch no tray drew this time is of a place left behind)
        KEPT.with(|k| k.borrow_mut().retain(|k| !ours(k) || k.used));
    }
}

/// A tray (`corners`: its radii; `edge`: its outline) that is glass where something it can show
/// lies under it.
pub(super) fn tray<'a, M: 'a>(
    content: Element<'a, M>,
    corners: iced::border::Radius,
    edge: fn() -> Color,
) -> Element<'a, M> {
    wrap::wrap(content, Tray { corners, edge })
}

struct Tray {
    corners: iced::border::Radius,
    edge: fn() -> Color,
}

impl<M> wrap::Hook<M> for Tray {
    fn draw(
        &self,
        content: &Element<'_, M>,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let draw = |renderer: &mut iced::Renderer| {
            (content.as_widget()).draw(tree, renderer, theme, style, layout, cursor, viewport);
        };
        let under = UNDER.with(|u| u.borrow().clone());
        let Some((under, strength)) = under.zip(STRENGTH.get()) else {
            return draw(renderer);
        };
        let look = match under {
            // (what is behind is not ours to read: as if the worst were there)
            Under::System => Some(Look::anywhere(strength)),
            Under::Picture(b) => self.patch(renderer, &b, layout.bounds(), strength),
        };
        let before = ON.replace(look);
        match look {
            // (over the patch: a layer's pictures are drawn above its shapes)
            Some(_) => renderer.with_layer(layout.bounds(), draw),
            None => draw(renderer),
        }
        ON.set(before);
    }
}

impl Tray {
    /// Draws the patch for a tray at `bounds`, kept or new.
    fn patch(
        &self,
        renderer: &mut iced::Renderer,
        b: &Backdrop,
        bounds: Rectangle,
        strength: Strength,
    ) -> Option<Look> {
        let s = b.scale;
        let px = Px::of(bounds, s)?;
        let r = <[f32; 4]>::from(self.corners).map(|r| r * s);
        let key = Key {
            picture: b.picture.id(),
            at: b.at,
            scale: s,
            dim: b.dim,
            clear: b.clear,
            px,
            shape: Shape::new(px, r),
            strength,
            theme: current().id,
            edge: (self.edge)(),
        };
        let kept = KEPT.with(|k| {
            let mut kept = k.borrow_mut();
            let k = (kept.iter_mut()).find(|k| k.window == b.window && k.key == key)?;
            k.used = true;
            Some((k.patch.clone(), k.look))
        });
        let (patch, look) = match kept {
            Some(kept) => kept,
            None => {
                let (rgba, look) = make(b, px, key.shape, strength, current(), key.edge)?;
                let patch = Handle::from_rgba(px.w as u32, px.h as u32, rgba);
                KEPT.with(|k| {
                    k.borrow_mut().push(Kept {
                        window: b.window,
                        key,
                        patch: patch.clone(),
                        look,
                        used: true,
                    })
                });
                (patch, look)
            }
        };
        // pixel for pixel (a quarter pixel in, against float error: as `overlay::Frozen`)
        let at = Point::new((px.x as f32 + 0.25) / s, (px.y as f32 + 0.25) / s);
        let bounds = Rectangle::new(at, Size::new(px.w as f32 / s, px.h as f32 / s));
        let image = Image::new(patch).filter_method(FilterMethod::Nearest);
        renderer.draw_image(image, bounds, bounds.expand(1.0));
        Some(look)
    }
}

/// `fill` of a tray: clear where its patch is drawn, see-through over the system's blur.
pub(super) fn tray_fill(fill: Color, edge: Color) -> (Color, Color) {
    let system = UNDER.with(|u| matches!(&*u.borrow(), Some(Under::System)));
    match ON.get() {
        Some(look) if system => (fill.scale_alpha(look.tray), edge),
        Some(_) => (Color::TRANSPARENT, Color::TRANSPARENT),
        None => (fill, edge),
    }
}

/// `fill` of a group or a field on a tray: see-through on glass.
pub(super) fn group_fill(fill: Color) -> Color {
    ON.get().map_or(fill, |look| fill.scale_alpha(look.group))
}

/// The quietest text: `text_muted`, on glass `text_sub` (muted is under 4.5:1 on solid too).
pub(super) fn muted() -> Color {
    match ON.get() {
        Some(_) => c().text_sub,
        None => c().text_muted,
    }
}

/// Accent words: the accent, on glass taken towards the text colour until they read.
pub(super) fn accent() -> Color {
    ON.get().map_or(c().accent, |look| look.accent)
}

fn over(ink: Color, ground: Color) -> Color {
    mix(ground, Color { a: 1.0, ..ink }, ink.a)
}

impl Look {
    /// The look that reads whatever is behind (as if the worst were there).
    fn anywhere(strength: Strength) -> Look {
        let theme = current();
        let tint = Tint::of(strength, theme);
        let worst = if theme.light { 0.0 } else { 1.0 };
        let thick = tint.at(worst);
        let tray = mix(Color::from_rgb(worst, worst, worst), tint.track, thick);
        tint.look(tray, thick, &theme.c)
    }
}

/// How thick the tint is over each brightness (a grey, 0..=16 of white).
#[derive(Clone, Copy)]
struct Tint {
    steps: [f32; 17],
    track: Color,
    group: f32,
}

impl Tint {
    /// Worked out once per strength and theme (a dragged widget asks each frame).
    fn of(strength: Strength, theme: &Theme) -> Tint {
        thread_local! {
            static LAST: Cell<Option<(Strength, &'static str, Tint)>> = const { Cell::new(None) };
        }
        if let Some((_, _, tint)) = LAST.get().filter(|l| (l.0, l.1) == (strength, theme.id)) {
            return tint;
        }
        let tint = Tint::new(strength, theme);
        LAST.set(Some((strength, theme.id, tint)));
        tint
    }

    fn new(strength: Strength, theme: &Theme) -> Tint {
        let (least, group, _) = strength.tint();
        let c = &theme.c;
        let reads = |under: Color, a: f32| {
            let tray = mix(under, c.track, a);
            let group = mix(tray, c.widget, group);
            contrast(c.text, tray) >= READS
                && contrast(c.text, group) >= READS
                && contrast(over(c.text_sub, group), group) >= READS
        };
        let steps = std::array::from_fn(|i| {
            let v = i as f32 / 16.0;
            let under = Color::from_rgb(v, v, v);
            if reads(under, least) {
                return least;
            }
            let (mut low, mut high) = (least, 1.0);
            for _ in 0..7 {
                let mid = (low + high) / 2.0;
                match reads(under, mid) {
                    true => high = mid,
                    false => low = mid,
                }
            }
            high
        });
        Tint {
            steps,
            track: c.track,
            group,
        }
    }

    /// The tint over a place as bright as the grey `v` (0..1).
    fn at(&self, v: f32) -> f32 {
        let u = v.clamp(0.0, 1.0) * 16.0;
        let i = (u as usize).min(15);
        self.steps[i] + (self.steps[i + 1] - self.steps[i]) * (u - i as f32)
    }

    /// The look of what lies on a tray whose worst place, tinted, is `tray` (`thick` there).
    fn look(&self, tray: Color, thick: f32, c: &Colours) -> Look {
        Look {
            tray: thick,
            group: self.group,
            accent: accent_on(mix(tray, c.widget, self.group), c),
        }
    }
}

/// The accent, taken towards the text colour until it reads on its own soft tint over `ground`.
fn accent_on(ground: Color, c: &Colours) -> Color {
    // (the strongest it gets: under the pointer, `tile::tint_hover`)
    let ground = over(tile::tint_hover(), ground);
    (0..=10)
        .map(|i| mix(c.accent, c.text, i as f32 / 10.0))
        .find(|ink| contrast(*ink, ground) >= READS)
        .unwrap_or(c.text)
}

/// A tray's place in its window, physical px.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Px {
    x: i32,
    y: i32,
    w: usize,
    h: usize,
}

impl Px {
    fn of(r: Rectangle, s: f32) -> Option<Px> {
        let at = |v: f32| (v * s).round() as i32;
        let (x, y) = (at(r.x), at(r.y));
        let (w, h) = (at(r.x + r.width) - x, at(r.y + r.height) - y);
        (w > 0 && h > 0).then_some(Px {
            x,
            y,
            w: w as usize,
            h: h as usize,
        })
    }
}

/// A rounded rectangle: half its size and its radii (top left, top right, bottom right, bottom left).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shape {
    half: (f32, f32),
    r: [f32; 4],
}

impl Shape {
    fn new(px: Px, r: [f32; 4]) -> Shape {
        let half = (px.w as f32 / 2.0, px.h as f32 / 2.0);
        Shape {
            half,
            r: r.map(|r| r.clamp(0.0, half.0.min(half.1))),
        }
    }

    /// How deep (x, y) (from the middle) is inside, and the way out from there; `least`: the
    /// direction is taken as if the corner were at least this round (no seam in a wide band).
    fn depth(&self, x: f32, y: f32, least: f32) -> (f32, (f32, f32)) {
        let r = self.r[match (x < 0.0, y < 0.0) {
            (true, true) => 0,
            (false, true) => 1,
            (false, false) => 2,
            (true, false) => 3,
        }];
        let (hx, hy) = self.half;
        let dist = |r: f32| {
            let q = (x.abs() - (hx - r), y.abs() - (hy - r));
            match q.0 > 0.0 && q.1 > 0.0 {
                true => {
                    let l = q.0.hypot(q.1);
                    (l - r, (q.0 / l, q.1 / l))
                }
                false if q.0 > q.1 => (q.0 - r, (1.0, 0.0)),
                false => (q.1 - r, (0.0, 1.0)),
            }
        };
        let (_, n) = dist(r.max(least).min(hx.min(hy)));
        (-dist(r).0, (n.0.copysign(x), n.1.copysign(y)))
    }
}

type Rgb4 = [f32; 4];

/// The blurred picture: cells of `side` physical px (4 logical ones, so as many
/// at every scale) on a grid fixed to the window (so a dragged widget's patch doesn't
/// shimmer), the first at (`x`, `y`).
struct Cells {
    side: i32,
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    px: Vec<Rgb4>,
}

/// The picture's pixels read per cell, each way.
const TAPS: usize = 4;

impl Cells {
    fn copy(b: &Backdrop, px: Px, spread: i32) -> Option<Cells> {
        let Handle::Rgba {
            width,
            height,
            pixels,
            ..
        } = &b.picture
        else {
            return None;
        };
        let (fw, fh) = (*width as usize, *height as usize);
        if fw == 0 || fh == 0 || pixels.len() != fw * fh * 4 || b.at.width <= 0.0 {
            return None;
        }
        let cell = 4 * b.scale.round().max(1.0) as i32;
        let (x, y) = (
            px.x.div_euclid(cell) - spread,
            px.y.div_euclid(cell) - spread,
        );
        let end = |at: i32, n: usize| (at + n as i32).div_euclid(cell) + 1 + spread;
        let (w, h) = (
            (end(px.x, px.w) - x) as usize,
            (end(px.y, px.h) - y) as usize,
        );
        // the picture's column (row) under each of the window's, the edge ones repeated past it
        let under = |from: i32, n: usize, at: f32, len: f32, of: usize| -> Vec<usize> {
            let k = of as f32 / (len * b.scale);
            let step = cell as f32 / TAPS as f32;
            (0..n * TAPS)
                .map(|i| {
                    let d = (from * cell) as f32 + (i as f32 + 0.5) * step - at * b.scale;
                    ((d * k).max(0.0) as usize).min(of - 1)
                })
                .collect()
        };
        let cols = under(x, w, b.at.x, b.at.width, fw);
        let rows = under(y, h, b.at.y, b.at.height, fh);
        let mut sums = vec![[0u32; 3]; w * h];
        for (j, &row) in rows.iter().enumerate() {
            let line = &pixels[row * fw * 4..(row + 1) * fw * 4];
            let sums = &mut sums[j / TAPS * w..][..w];
            for (sum, cols) in sums.iter_mut().zip(cols.as_chunks::<TAPS>().0) {
                for &col in cols {
                    let p = &line[col * 4..col * 4 + 3];
                    for (s, &p) in sum.iter_mut().zip(p) {
                        *s += u32::from(p);
                    }
                }
            }
        }
        let clear = b.clear.map(|r| r * (b.scale / cell as f32));
        let px = sums.iter().enumerate().map(|(i, s)| {
            let at = Point::new(
                (x + (i % w) as i32) as f32 + 0.5,
                (y + (i / w) as i32) as f32 + 0.5,
            );
            let lit = match clear.is_some_and(|r| r.contains(at)) {
                true => 1.0,
                false => 1.0 - b.dim,
            };
            let k = lit / (TAPS * TAPS) as f32;
            [s[0] as f32 * k, s[1] as f32 * k, s[2] as f32 * k, 0.0]
        });
        let px = px.collect();
        Some(Cells {
            side: cell,
            x,
            y,
            w,
            h,
            px,
        })
    }

    /// One box blur of radius `r` across and one down.
    fn blur(&mut self, r: usize, spare: &mut Vec<Rgb4>) {
        let k = 1.0 / (2 * r + 1) as f32;
        spare.resize(self.px.len(), [0.0; 4]);
        let mut wide = vec![[0.0; 4]; self.w + 2 * r + 1];
        for (row, out) in (self.px.chunks_exact(self.w)).zip(spare.chunks_exact_mut(self.w)) {
            // (its edge cells repeated past it)
            wide[..r].fill(row[0]);
            wide[r..r + self.w].copy_from_slice(row);
            wide[r + self.w..].fill(row[self.w - 1]);
            let mut sum = [0.0; 4];
            for &p in &wide[..2 * r + 1] {
                add(&mut sum, p, 1.0);
            }
            for ((o, &last), &next) in out.iter_mut().zip(&wide).zip(&wide[2 * r + 1..]) {
                *o = sum.map(|v| v * k);
                add(&mut sum, next, 1.0);
                add(&mut sum, last, -1.0);
            }
        }
        // down: a row of sums at a time
        let w = self.w;
        let row = |i: isize| &spare[i.clamp(0, self.h as isize - 1) as usize * w..][..w];
        let r = r as isize;
        let mut sums = vec![[0.0; 4]; w];
        for i in -r..=r {
            for (s, &p) in sums.iter_mut().zip(row(i)) {
                add(s, p, 1.0);
            }
        }
        for (i, out) in self.px.chunks_exact_mut(w).enumerate() {
            let (next, last) = (row(i as isize + r + 1), row(i as isize - r));
            for (((o, s), &n), &l) in out.iter_mut().zip(&mut sums).zip(next).zip(last) {
                *o = s.map(|v| v * k);
                add(s, n, 1.0);
                add(s, l, -1.0);
            }
        }
    }

    /// The grid's place (cell, share of the next) for the physical px `v` (its middle).
    fn place(&self, v: f32, from: i32, n: usize) -> (usize, f32) {
        let u = (v / self.side as f32 - from as f32 - 0.5).clamp(0.0, (n - 1) as f32 - 0.001);
        (u as usize, u.fract())
    }

    /// The colour at (x, y) in the window's px.
    fn at(&self, x: f32, y: f32) -> Rgb4 {
        let ((i, fx), (j, fy)) = (self.place(x, self.x, self.w), self.place(y, self.y, self.h));
        let (a, b) = (&self.px[j * self.w + i..], &self.px[(j + 1) * self.w + i..]);
        lerp(lerp(a[0], a[1], fx), lerp(b[0], b[1], fx), fy)
    }
}

#[inline]
fn add(sum: &mut Rgb4, p: Rgb4, by: f32) {
    for (s, p) in sum.iter_mut().zip(p) {
        *s += p * by;
    }
}

#[inline]
fn lerp(a: Rgb4, b: Rgb4, t: f32) -> Rgb4 {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn bytes(c: Color) -> Rgb4 {
    [c.r * 255.0, c.g * 255.0, c.b * 255.0, 0.0]
}

/// The grey (0..1) as bright as `p` (gamma 2: close enough to sRGB's, on the bright side).
#[inline]
fn brightness(p: Rgb4) -> f32 {
    (0.2126 * p[0] * p[0] + 0.7152 * p[1] * p[1] + 0.0722 * p[2] * p[2]).sqrt() / 255.0
}

/// How far inwards the light is bent `t` of the way across a band `band` wide: the slope of a
/// squircle rim, then Snell's law over the glass's thickness (amazing-glass's `RimShift`).
fn bend(t: f32, band: f32) -> f32 {
    if t >= 1.0 {
        return 0.0;
    }
    let height = |t: f32| (1.0 - (1.0 - t).powi(4)).max(0.0).powf(0.25);
    let t = t.max(0.001);
    let thick = band * THICK;
    let slope = (height((t + 0.001).min(1.0)) - height(t)) / 0.001 * thick / band;
    let into = slope.atan();
    thick * (into - (into.sin() / 1.5).asin()).tan()
}

/// The edge's light by depth, in quarter px: the outline's share, the light line, its glow and the
/// far side's dark line.
struct Edge {
    steps: Vec<[f32; 4]>,
    colour: Rgb4,
    alpha: f32,
    gain: f32,
    dark: f32,
}

/// What the edge does to a pixel: white laid on, black laid on, the outline laid on.
#[derive(Clone, Copy)]
struct Rim {
    lit: f32,
    shade: f32,
    line: f32,
}

impl Edge {
    fn new(band: f32, s: f32, light: bool, edge: Color) -> Edge {
        let bell = |z: f32| (-z * z).exp();
        let steps = (0..=(band * 4.0) as usize + 1).map(|i| {
            let depth = i as f32 / 4.0;
            let d = depth - s; // (from the outline's inner side)
            [
                (s - depth + 0.5).clamp(0.0, 1.0),
                bell((d - 0.5 * s) / (0.8 * s)),
                (-d.max(0.0) / (0.25 * BAND * s)).exp() * 0.16,
                bell((d - 2.2 * s) / (1.2 * s)),
            ]
        });
        Edge {
            steps: steps.collect(),
            colour: bytes(edge),
            alpha: edge.a,
            gain: if light { 0.85 } else { 0.42 },
            dark: if light { 0.05 } else { 0.18 },
        }
    }

    /// The rim at `depth` physical px, facing `n`: the outline, and just inside it a light line,
    /// strongest towards the top left, with a soft glow; a faint dark line on the far side.
    fn at(&self, depth: f32, n: (f32, f32)) -> Rim {
        let u = (depth.max(0.0) * 4.0).min((self.steps.len() - 2) as f32);
        let (i, f) = (u as usize, u.fract());
        let [line, near, glow, far] = lerp(self.steps[i], self.steps[i + 1], f);
        let facing = -(n.0 + n.1) * std::f32::consts::FRAC_1_SQRT_2;
        let bright = |v: f32| v.max(0.0) * v.max(0.0).sqrt();
        let (lit, back) = (bright(facing), bright(-facing));
        let light = near * (0.22 + 0.78 * lit) + glow * lit;
        Rim {
            lit: (light * self.gain).min(1.0) * (1.0 - line),
            shade: far * back * self.dark,
            line: line * self.alpha,
        }
    }

    fn on(&self, p: Rgb4, rim: Rim) -> Rgb4 {
        let p = lerp(p, [255.0; 4], rim.lit);
        let p = lerp(p, [0.0; 4], rim.shade);
        lerp(p, self.colour, rim.line)
    }
}

/// A patch of `px`: its RGBA pixels, and the look of what is drawn on it.
fn make(
    b: &Backdrop,
    px: Px,
    shape: Shape,
    strength: Strength,
    theme: &Theme,
    edge: Color,
) -> Option<(Vec<u8>, Look)> {
    let s = b.scale;
    let r = strength.tint().2;
    let mut cells = Cells::copy(b, px, 3 * r as i32 + 1)?;
    let mut spare = Vec::new();
    for _ in 0..3 {
        cells.blur(r, &mut spare);
    }
    let tint = Tint::of(strength, theme);
    let track = bytes(theme.c.track);
    // livelier colours, tinted; and each channel's worst value for what is drawn on them
    let (start, worse): (f32, fn(f32, f32) -> f32) = match theme.light {
        true => (255.0, f32::min),
        false => (0.0, f32::max),
    };
    let (mut far, mut thickest) = ([start; 4], 0.0f32);
    for p in &mut cells.px {
        let grey = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
        let vivid = p.map(|v| (grey + (v - grey) * VIVID).clamp(0.0, 255.0));
        let thick = tint.at(brightness(vivid));
        *p = lerp(vivid, track, thick);
        thickest = thickest.max(thick);
        for (far, &v) in far.iter_mut().zip(p.iter()) {
            *far = worse(*far, v);
        }
    }
    let worst = Color::from_rgb(far[0] / 255.0, far[1] / 255.0, far[2] / 255.0);
    let look = tint.look(worst, thickest, &theme.c);
    Some((shade(&cells, px, shape, s, theme.light, edge), look))
}

/// The tinted `cells` enlarged into the shape, bent and lit along its edge.
fn shade(cells: &Cells, px: Px, shape: Shape, s: f32, light: bool, edge: Color) -> Vec<u8> {
    const STEPS: usize = 64;
    let band = (BAND * s).min(shape.half.0.min(shape.half.1));
    let bends: [f32; STEPS + 1] = std::array::from_fn(|i| bend(i as f32 / STEPS as f32, band));
    let bent = |depth: f32| {
        let u = (depth / band).clamp(0.0, 1.0) * STEPS as f32;
        let i = (u as usize).min(STEPS - 1);
        bends[i] + (bends[i + 1] - bends[i]) * (u - i as f32)
    };
    let edge = Edge::new(band, s, light, edge);
    let (w, h) = (px.w, px.h);
    // the corners' columns are worked out pixel by pixel; between them a row is one colour rule
    let side = |a: f32, b: f32| (a.max(b).max(band).ceil() as usize + 1).min(w.div_ceil(2));
    let (left, right) = (
        side(shape.r[0], shape.r[3]),
        w - side(shape.r[1], shape.r[2]).min(w / 2),
    );
    let cols: Vec<(usize, i32)> = (left..right)
        .map(|x| {
            let (i, f) = cells.place((px.x + x as i32) as f32 + 0.5, cells.x, cells.w);
            (i, (f * 256.0) as i32)
        })
        .collect();
    let mut fixed = vec![[0i32; 4]; cells.w];
    let mut line = vec![[0.0f32; 4]; cells.w];
    let mut out = vec![0u8; w * h * 4];
    // (a soft blur in 8 bits shows steps: half a level of ordered noise hides them)
    let grain = |x: usize, y: usize| {
        const M: [[f32; 4]; 4] = [
            [0.0, 8.0, 2.0, 10.0],
            [12.0, 4.0, 14.0, 6.0],
            [3.0, 11.0, 1.0, 9.0],
            [15.0, 7.0, 13.0, 5.0],
        ];
        (M[y % 4][x % 4] + 0.5) / 16.0
    };
    let put = |o: &mut [u8; 4], p: Rgb4, grain: f32, a: f32| {
        *o = [
            (p[0] + grain) as u8,
            (p[1] + grain) as u8,
            (p[2] + grain) as u8,
            (a * 255.0 + 0.5) as u8,
        ];
    };
    for (y, row) in out.chunks_exact_mut(w * 4).enumerate() {
        let row = row.as_chunks_mut::<4>().0;
        let from_mid = y as f32 + 0.5 - shape.half.1;
        for x in (0..left).chain(right..w) {
            let fx = x as f32 + 0.5 - shape.half.0;
            let (depth, n) = shape.depth(fx, from_mid, band);
            let cover = (depth + 0.5).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let shift = bent(depth);
            let at = |v: i32, d: f32, n: f32| (v as f32 + d) - n * shift;
            let p = cells.at(at(px.x + x as i32, 0.5, n.0), at(px.y + y as i32, 0.5, n.1));
            let p = match depth < band {
                true => edge.on(p, edge.at(depth, n)),
                false => p,
            };
            put(&mut row[x], p, grain(x, y), cover);
        }
        // between the corners: the row it reads, once, then along it
        let depth = shape.half.1 - from_mid.abs();
        let n = (0.0, 1.0f32.copysign(from_mid));
        let shift = if depth < band { bent(depth) } else { 0.0 };
        let v = (px.y + y as i32) as f32 + 0.5 - n.1 * shift;
        let (j, fy) = cells.place(v, cells.y, cells.h);
        let (a, b) = (&cells.px[j * cells.w..], &cells.px[(j + 1) * cells.w..]);
        let lit = (depth < band).then(|| edge.at(depth, n));
        for ((l, &a), &b) in line.iter_mut().zip(a).zip(b) {
            *l = lerp(a, b, fy);
            if let Some(rim) = lit {
                *l = edge.on(*l, rim);
            }
        }
        // (in 24.8 fixed point: this loop is most of the patch)
        for (q, l) in fixed.iter_mut().zip(&line) {
            *q = l.map(|v| (v * 256.0) as i32);
        }
        let noise: [i32; 4] = std::array::from_fn(|x| (grain(left + x, y) * 256.0) as i32);
        for (x, (o, &(i, f))) in row[left..right].iter_mut().zip(&cols).enumerate() {
            let (a, b, g) = (fixed[i], fixed[i + 1], noise[x % 4]);
            let q: [i32; 4] = std::array::from_fn(|c| (a[c] + (((b[c] - a[c]) * f) >> 8) + g) >> 8);
            *o = [q[0] as u8, q[1] as u8, q[2] as u8, 255];
        }
    }
    out
}

/// Makes the patch of a pill-shaped tray at `bounds` (the timings).
#[cfg(test)]
pub fn patch_for_timing(b: &Backdrop, bounds: Rectangle) -> usize {
    let px = Px::of(bounds, b.scale).unwrap();
    let shape = Shape::new(px, [f32::MAX; 4]);
    let edge = c().rim;
    make(b, px, shape, Strength::DEFAULT, current(), edge).map_or(0, |(p, _)| p.len())
}

/// How text reads on one patch, worst place of all: (its size, the tray's tint, `text`, `text_sub`,
/// the accent on its tint).
#[cfg(test)]
pub type Reading = ((u32, u32), f32, [f32; 3]);

/// The `Reading`s of the patches drawn last, from their pixels (6 px of the edge left out: no text
/// is there).
#[cfg(test)]
pub fn readings(scale: f32) -> Vec<Reading> {
    let c = c();
    KEPT.with(|k| {
        (k.borrow().iter())
            .map(|k| {
                let Handle::Rgba { pixels, .. } = &k.patch else {
                    unreachable!()
                };
                let (px, shape) = (k.key.px, k.key.shape);
                let mut worst = [f32::MAX; 3];
                for (i, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
                    let x = (i % px.w) as f32 + 0.5 - shape.half.0;
                    let y = (i / px.w) as f32 + 0.5 - shape.half.1;
                    if shape.depth(x, y, 0.0).0 < 6.0 * scale {
                        continue;
                    }
                    let tray = Color::from_rgb8(p[0], p[1], p[2]);
                    let group = mix(tray, c.widget, k.look.group);
                    let tint = over(tile::tint(), group);
                    let now = [
                        contrast(c.text, tray).min(contrast(c.text, group)),
                        contrast(over(c.text_sub, group), group),
                        contrast(k.look.accent, tint),
                    ];
                    for (w, n) in worst.iter_mut().zip(now) {
                        *w = w.min(n);
                    }
                }
                ((px.w as u32, px.h as u32), k.look.tray, worst)
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::super::surface::{self, Join};
    use super::super::testing::shot;
    use super::super::themes::{self, SAPPHIRE, THEMES};
    use super::super::tokens::radius;
    use super::*;

    const W: u32 = 400;
    const H: u32 = 160;

    fn backdrop(scale: f32, pixel: impl Fn(u32, u32) -> [u8; 3]) -> Backdrop {
        let rgba = (0..W * H).flat_map(|i| {
            let [r, g, b] = pixel(i % W, i / W);
            [r, g, b, 255]
        });
        Backdrop {
            window: window::Id::unique(),
            picture: Handle::from_rgba(W, H, rgba.collect::<Vec<u8>>()),
            at: Rectangle::with_size(Size::new(W as f32 / scale, H as f32 / scale)),
            scale,
            dim: 0.0,
            clear: None,
        }
    }

    fn bar<'a>(b: &Backdrop, x: f32) -> Element<'a, ()> {
        let empty = iced::widget::Space::new().width(240).height(60);
        let tray = surface::tray(false, radius::FULL, Join::None, empty);
        behind(
            b.clone(),
            iced::widget::pin(tray).position(Point::new(x, 40.0)).into(),
        )
    }

    /// Every text reads at 4.5:1 on glass over the worst pictures, in every theme and strength.
    #[test]
    fn text_reads_on_glass_over_anything() {
        let pictures = [
            backdrop(1.0, |_, _| [255; 3]),
            backdrop(1.0, |_, _| [0; 3]),
            backdrop(1.0, |x, _| [if x < 200 { 255 } else { 0 }; 3]),
            backdrop(1.0, |x, y| [(x * 7) as u8, (y * 5) as u8, 255 - x as u8]),
            backdrop(1.0, |x, y| match (x / 60 + y / 60) % 3 {
                0 => [255, 230, 0],
                1 => [0, 40, 255],
                _ => [255, 0, 80],
            }),
        ];
        for theme in THEMES {
            themes::set(theme);
            for strength in [Strength::Light, Strength::Strong] {
                set(Some(strength));
                for (i, b) in pictures.iter().enumerate() {
                    forget();
                    let _ = shot::render(bar(b, 60.0), W, H);
                    let read = readings(1.0);
                    assert_eq!(read.len(), 1, "one patch");
                    let worst = read[0].2.into_iter().fold(f32::MAX, f32::min);
                    let name = theme.id;
                    assert!(worst >= 4.5, "{name} {strength:?} picture {i}: {read:?}");
                }
            }
        }
        set(None);
        themes::set(&SAPPHIRE);
    }

    /// A patch is made once per place: the same one is drawn again, a moved widget gets its own
    /// and the old one goes.
    #[test]
    fn a_patch_is_made_once_per_place() {
        let b = backdrop(1.0, |x, y| [x as u8, y as u8, 90]);
        let kept = || KEPT.with(|k| k.borrow().iter().map(|k| k.patch.id()).collect::<Vec<_>>());
        set(Some(Strength::Strong));
        let _ = shot::render(bar(&b, 60.0), W, H);
        let first = kept();
        let _ = shot::render(bar(&b, 60.0), W, H);
        assert_eq!((first.len(), &kept()), (1, &first), "the same patch");
        let _ = shot::render(bar(&b, 63.0), W, H);
        let moved = kept();
        assert!(moved.len() == 1 && moved != first, "a new one, only it");
        set(None);
        assert!(kept().is_empty());
    }

    /// Nothing outside the round shape is touched, and off is solid.
    #[test]
    fn glass_keeps_the_trays_shape() {
        themes::set(&SAPPHIRE);
        let b = backdrop(1.0, |_, _| [250, 250, 250]);
        let at = |px: &[u8], x: usize, y: usize| px[(y * W as usize + x) * 4];
        set(None);
        let solid = shot::render(bar(&b, 60.0), W, H);
        set(Some(Strength::Light));
        let glass = shot::render(bar(&b, 60.0), W, H);
        set(None);
        let track = c().track.into_rgba8()[0];
        assert_eq!(at(&solid, 180, 70), track);
        assert!(at(&glass, 180, 70) > track + 20, "the picture shows");
        for (x, y) in [(61, 41), (298, 98), (62, 97), (180, 39), (180, 101)] {
            assert_eq!(at(&glass, x, y), at(&solid, x, y), "({x}, {y})");
        }
    }
}
