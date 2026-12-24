//! Glass (roadmap G-02): a floating widget's tray (`surface::tray` and the menus) drawn as a
//! blurred patch of the picture we own under it, instead of its solid fill. The app says what lies
//! under a window's widgets (`behind`) and builds them in glass colours (`build`); off
//! (`set(None)`), or anywhere else, a tray is solid, pixel for pixel.
//!
//! A patch is the picture copied small, three box blurs, livelier colours, the theme's tint and a
//! faint light from the top, in the tray's round shape; no edge, no rim (owner, 2026-12-24). It is
//! made once per place and kept until the widget moves; its soft shadow once per size.
//!
//! What lies on a tray needs no code of its own: while its content is built and drawn, the theme
//! in use is the theme's glass one (`palette`): a group is a light veil, the chosen tool a clear
//! accent-toned fill, no edges. "One piece" is the same palette with no veil, and no gaps (`gap`).
//!
//! Text reads at 4.5:1 everywhere: `Tint` darkens (light theme: lightens) a patch only where the
//! blurred picture is too bright (too dark) for it, and only as far as it needs.
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use iced::advanced::image::{FilterMethod, Handle, Image, Renderer as _};
use iced::advanced::widget::Tree;
use iced::advanced::{Layout, Renderer as _, overlay, renderer};
use iced::{Color, Element, Point, Rectangle, Size, Vector, mouse, window};

use super::colour::mix;
use super::themes::{self, Theme, contrast, current, deep, grey_of, tint_of};
use super::wrap;

/// The contrast every text keeps on glass (WCAG's 4.5:1 and a little for strong colours, whose
/// brightness is judged as a grey's).
const READS: f32 = 4.65;
/// The shadow: how far down it falls, how soft it is (a CSS blur) and how dark (dark, light theme).
const SHADOW_DOWN: f32 = 14.0;
const SHADOW_BLUR: f32 = 34.0;
const SHADOW: (f32, f32) = (0.30, 0.20);
/// The light from the top fades out this far down the tray.
const SHEEN_TO: f32 = 0.70;

/// The recipe (the owner's pick, "Groups"): saturation, brightness, the tint's alpha, the light
/// from the top.
struct Recipe {
    vivid: f32,
    bright: f32,
    tint: f32,
    sheen: f32,
}

const DARK: Recipe = Recipe {
    vivid: 1.9,
    bright: 0.44,
    tint: 0.40,
    sheen: 0.05,
};
const LIGHT: Recipe = Recipe {
    vivid: 1.8,
    bright: 1.4,
    tint: 0.66,
    sheen: 0.45,
};

/// How the button groups on a glass bar look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pieces {
    /// Each group on a light veil.
    Groups,
    /// No veil and no gap: the bar is one piece.
    One,
}

/// The screen edge's glow over the picture (`circle::screens::edge`): its colour by whole physical
/// px of depth from the screen's edge.
#[derive(Debug, Clone, PartialEq)]
pub struct Glow {
    pub by_depth: Rc<[[u8; 4]]>,
    /// The screen, and its corners' radius (physical px).
    pub screen: Size,
    pub radius: f32,
    pub strength: f32,
}

/// What lies under a window's widgets.
#[derive(Debug, Clone)]
pub struct Backdrop {
    pub window: window::Id,
    /// The pictures and where each lies in the window (logical px), the lowest first: it covers
    /// the window.
    pub pictures: Vec<(Handle, Rectangle)>,
    /// The window's scale.
    pub scale: f32,
    /// The black laid over the lowest picture (its alpha), and the part it leaves clear.
    pub dim: f32,
    pub clear: Option<Rectangle>,
    pub glow: Option<Glow>,
}

#[derive(Clone)]
enum Under {
    Picture(Rc<Backdrop>),
    /// The system blurs what is behind the window.
    System,
}

struct Kept {
    window: window::Id,
    key: Key,
    picture: Handle,
    /// Draws since a tray last used it.
    idle: u8,
}

/// Everything a kept picture depends on.
#[derive(PartialEq)]
enum Key {
    Patch(PatchKey),
    /// A tray's shadow: its size and corners (px), the scale, the theme.
    Shadow(Shape, f32, &'static str),
}

#[derive(PartialEq)]
struct PatchKey {
    pictures: Vec<(iced::advanced::image::Id, Rectangle)>,
    scale: f32,
    dim: f32,
    clear: Option<Rectangle>,
    glow: Option<Glow>,
    px: Px,
    shape: Shape,
    theme: &'static str,
}

thread_local! {
    static PIECES: Cell<Option<Pieces>> = const { Cell::new(None) };
    static UNDER: RefCell<Option<Under>> = const { RefCell::new(None) };
    /// How far what is being drawn is moved from where it is laid out (`moved`).
    static MOVED: Cell<Vector> = const { Cell::new(Vector::ZERO) };
    static KEPT: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) };
    static PALETTES: RefCell<Vec<((&'static str, Pieces), &'static Theme)>> =
        const { RefCell::new(Vec::new()) };
}

/// Glass from now on, its groups as `pieces`; or the solid look (`None`, as at start).
pub fn set(pieces: Option<Pieces>) {
    PIECES.set(pieces);
    forget();
}

/// Whether trays over a picture are glass.
pub fn wanted() -> bool {
    PIECES.get().is_some()
}

/// The gap between a bar's groups: none in one piece.
pub fn gap(between: f32) -> f32 {
    match PIECES.get() {
        Some(Pieces::One) => 0.0,
        _ => between,
    }
}

/// Drops the kept pictures (the overlay closed).
pub fn forget() {
    KEPT.with(|k| k.borrow_mut().clear());
}

/// Whether what is built or drawn now lies on glass: the theme in use is a glass one (only theirs
/// have clear menus).
pub(super) fn on() -> bool {
    current().c.dropdown.a == 0.0
}

/// The fill of a field: `own`, on glass a light well.
pub(super) fn well(own: Color) -> Color {
    match on() {
        true => current().c.track_glass,
        false => own,
    }
}

/// Runs `f` with `cell` set to `value`, then as it was (also after a panic).
fn with<V: Copy + 'static, T>(
    cell: &'static std::thread::LocalKey<Cell<V>>,
    value: V,
    f: impl FnOnce() -> T,
) -> T {
    struct Back<V: Copy + 'static>(&'static std::thread::LocalKey<Cell<V>>, V);
    impl<V: Copy + 'static> Drop for Back<V> {
        fn drop(&mut self) {
            self.0.set(self.1);
        }
    }
    let _back = Back(cell, cell.replace(value));
    f()
}

/// `build`s a window's widgets in glass colours while glass is on: what stands on its trays takes
/// some of its inks as it is built.
pub fn build<T>(build: impl FnOnce() -> T) -> T {
    match PIECES.get() {
        Some(pieces) => themes::scoped(palette(current(), pieces), build),
        None => build(),
    }
}

/// `build`s a part that stays solid inside a glass window (the AI chat, a result card).
pub fn solid<T>(build: impl FnOnce() -> T) -> T {
    let id = current().id;
    let own = themes::THEMES.into_iter().find(|t| t.id == id);
    themes::scoped(own.unwrap_or(current()), build)
}

/// `content` with `backdrop` under it: its trays are glass while glass is on.
pub fn behind<'a, M: 'a>(backdrop: Backdrop, content: Element<'a, M>) -> Element<'a, M> {
    wrap::wrap(content, Behind(Under::Picture(Rc::new(backdrop))))
}

/// `content` in a window the system blurs the back of: its trays let that through.
pub fn over_system<'a, M: 'a>(content: Element<'a, M>) -> Element<'a, M> {
    wrap::wrap(content, Behind(Under::System))
}

/// `content` drawn `by` away from where it is laid out (iced's `float`), its trays over what lies
/// where they are drawn.
pub fn moved<'a, M: 'a>(
    content: Element<'a, M>,
    by: impl Fn(Rectangle, Rectangle) -> Vector + 'a,
) -> Element<'a, M> {
    let to = Rc::new(Cell::new(Vector::ZERO));
    let content = wrap::wrap(content, Moved(to.clone()));
    iced::widget::float(content)
        .translate(move |laid, viewport| {
            to.set(by(laid, viewport));
            to.get()
        })
        .into()
}

struct Moved(Rc<Cell<Vector>>);

impl<M> wrap::Hook<M> for Moved {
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
        with(&MOVED, MOVED.get() + self.0.get(), || {
            (content.as_widget()).draw(tree, renderer, theme, style, layout, cursor, viewport);
        });
    }
}

#[derive(Clone)]
struct Behind(Under);

impl wrap::Scope for Behind {
    fn run<T>(&self, f: impl FnOnce() -> T) -> T {
        struct Back(Option<Under>);
        impl Drop for Back {
            fn drop(&mut self) {
                UNDER.set(self.0.take());
            }
        }
        let _back = Back(UNDER.replace(Some(self.0.clone())));
        f()
    }
}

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
        if let Under::Picture(b) = &self.0 {
            // (what no tray drew last time, here or in an overlay, is of a place left behind)
            KEPT.with(|k| {
                k.borrow_mut().retain_mut(|k| {
                    k.idle += u8::from(k.window == b.window);
                    k.idle <= 1
                });
            });
        }
        wrap::Scope::run(self, || {
            (content.as_widget()).draw(tree, renderer, theme, style, layout, cursor, viewport);
        });
    }

    fn overlay<'b>(
        &self,
        overlay: overlay::Element<'b, M, iced::Theme, iced::Renderer>,
    ) -> overlay::Element<'b, M, iced::Theme, iced::Renderer>
    where
        M: 'b,
    {
        wrap::overlay_in(self.clone(), overlay)
    }
}

/// A tray (`corners`: its radii) that is glass where something it can show lies under it.
pub(super) fn tray<'a, M: 'a>(
    content: Element<'a, M>,
    corners: iced::border::Radius,
) -> Element<'a, M> {
    wrap::wrap(content, Tray(corners))
}

struct Tray(iced::border::Radius);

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
        // (a tray on a glass tray is part of it)
        let Some((under, pieces)) = under.zip(PIECES.get()).filter(|_| !on()) else {
            return draw(renderer);
        };
        let own = current();
        if let Under::Picture(b) = &under
            && !self.patch(renderer, b, layout.bounds(), own)
        {
            return draw(renderer);
        }
        let content = |renderer: &mut iced::Renderer| {
            themes::scoped(palette(own, pieces), || draw(renderer));
        };
        match under {
            // (over the patch: a layer's pictures are drawn above its shapes)
            Under::Picture(_) => renderer.with_layer(layout.bounds(), content),
            Under::System => content(renderer),
        }
    }
}

impl Tray {
    /// Draws the shadow and the patch of a tray laid out at `bounds`, kept or new.
    fn patch(
        &self,
        renderer: &mut iced::Renderer,
        b: &Backdrop,
        bounds: Rectangle,
        theme: &'static Theme,
    ) -> bool {
        let (s, moved) = (b.scale, MOVED.get());
        let Some(px) = Px::of(bounds + moved, s) else {
            return false;
        };
        let shape = Shape::new(px, <[f32; 4]>::from(self.0).map(|r| r * s));
        let key = PatchKey {
            pictures: (b.pictures.iter()).map(|(p, at)| (p.id(), *at)).collect(),
            scale: s,
            dim: b.dim,
            clear: b.clear,
            glow: b.glow.clone(),
            px,
            shape,
            theme: theme.id,
        };
        let patch = kept(b.window, Key::Patch(key), || {
            let rgba = make(b, px, shape, theme)?;
            Some(Handle::from_rgba(px.w as u32, px.h as u32, rgba))
        });
        let Some(patch) = patch else {
            return false;
        };
        let (room, down) = shadow_room(s);
        let shadow = kept(b.window, Key::Shadow(shape, s, theme.id), || {
            let (w, h) = (px.w + 2 * room, px.h + 2 * room);
            let rgba = shadow(px, shape, s, theme);
            Some(Handle::from_rgba(w as u32, h as u32, rgba))
        });
        // pixel for pixel (a quarter pixel in, against float error: as `overlay::Frozen`)
        let mut place = |picture: Handle, x: i32, y: i32, w: usize, h: usize| {
            let at = Point::new((x as f32 + 0.25) / s, (y as f32 + 0.25) / s) - moved;
            let at = Rectangle::new(at, Size::new(w as f32 / s, h as f32 / s));
            let image = Image::new(picture).filter_method(FilterMethod::Nearest);
            renderer.draw_image(image, at, at.expand(1.0));
        };
        if let Some(shadow) = shadow {
            let side = room as i32;
            let (w, h) = (px.w + 2 * room, px.h + 2 * room);
            place(shadow, px.x - side, px.y - side + down, w, h);
        }
        place(patch, px.x, px.y, px.w, px.h);
        true
    }
}

/// The kept picture for `key` in `window`, or the one `make` makes.
fn kept(window: window::Id, key: Key, make: impl FnOnce() -> Option<Handle>) -> Option<Handle> {
    let found = KEPT.with(|k| {
        let mut kept = k.borrow_mut();
        let k = (kept.iter_mut()).find(|k| k.window == window && k.key == key)?;
        k.idle = 0;
        Some(k.picture.clone())
    });
    found.or_else(|| {
        #[cfg(test)]
        if matches!(key, Key::Patch(_)) {
            MADE.set(MADE.get() + 1);
        }
        let picture = make()?;
        KEPT.with(|k| {
            k.borrow_mut().push(Kept {
                window,
                key,
                picture: picture.clone(),
                idle: 0,
            })
        });
        Some(picture)
    })
}

/// The `fill` and `edge` of a tray: clear where its patch is drawn, see-through over the system's
/// blur (thick enough for the text whatever is behind).
pub(super) fn tray_look(fill: Color, edge: Color) -> (Color, Color) {
    if !on() {
        return (fill, edge);
    }
    let system = UNDER.with(|u| matches!(&*u.borrow(), Some(Under::System)));
    match system {
        true => (veil_for_anything(current()), Color::TRANSPARENT),
        false => (Color::TRANSPARENT, Color::TRANSPARENT),
    }
}

/// What a tray over the system's blur is filled with: the thinnest coat the text reads on over the
/// worst that can be behind.
fn veil_for_anything(glass: &'static Theme) -> Color {
    let (worst, coat) = match glass.light_mode() {
        true => (Color::BLACK, deep(glass)),
        false => (Color::WHITE, deep(glass)),
    };
    let a = least(|a| reads(mix(worst, coat, a), glass));
    Color { a, ..coat }
}

/// The least share (0..1, in steps of 1/128) that `is_enough`, which holds from some share on.
pub(super) fn least(is_enough: impl Fn(f32) -> bool) -> f32 {
    if is_enough(0.0) {
        return 0.0;
    }
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..7 {
        let mid = (low + high) / 2.0;
        match is_enough(mid) {
            true => high = mid,
            false => low = mid,
        }
    }
    high
}

/// `ink` laid over the opaque `ground`.
pub(super) fn over(ink: Color, ground: Color) -> Color {
    mix(ground, Color { a: 1.0, ..ink }, ink.a)
}

/// Every text of the glass theme `glass` reads on `tray`, bare and through a group's veil, at rest
/// and under the pointer.
fn reads(tray: Color, glass: &'static Theme) -> bool {
    let c = &glass.c;
    let group = over(c.widget, tray);
    let hot = over(themes::scoped(glass, super::tile::hover), group);
    [tray, group, hot].into_iter().all(|ground| {
        contrast(over(c.text_sub, ground), ground) >= READS && contrast(c.text, ground) >= READS
    })
}

// ---- the glass colours ----

impl Theme {
    /// The theme is a light one (a glass theme, too: `palette` marks them all dark, because the
    /// kit's light themes edge and tint by rules that glass has none of).
    fn light_mode(&self) -> bool {
        themes::THEMES.iter().any(|t| t.id == self.id && t.light)
    }
}

/// `theme`'s glass colours: made once per theme and kind.
fn palette(theme: &'static Theme, pieces: Pieces) -> &'static Theme {
    let id = (theme.id, pieces);
    PALETTES.with(|p| {
        if let Some((_, glass)) = p.borrow().iter().find(|(k, _)| *k == id) {
            return *glass;
        }
        let own = themes::THEMES.into_iter().find(|t| t.id == theme.id);
        let glass = themes::glass_of(own.unwrap_or(theme), pieces);
        let glass: &'static Theme = Box::leak(Box::new(glass));
        p.borrow_mut().push((id, glass));
        glass
    })
}

// ---- a patch ----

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

    /// How deep (x, y), from the middle, is inside.
    fn depth(&self, x: f32, y: f32) -> f32 {
        let r = self.r[match (x < 0.0, y < 0.0) {
            (true, true) => 0,
            (false, true) => 1,
            (false, false) => 2,
            (true, false) => 3,
        }];
        let q = (x.abs() - self.half.0 + r, y.abs() - self.half.1 + r);
        r - q.0.max(0.0).hypot(q.1.max(0.0)) - q.0.max(q.1).min(0.0)
    }

    /// How much of the pixel at (x, y), from the top left, it covers.
    fn covers(&self, x: usize, y: usize) -> f32 {
        let (x, y) = (x as f32 + 0.5 - self.half.0, y as f32 + 0.5 - self.half.1);
        (self.depth(x, y) + 0.5).clamp(0.0, 1.0)
    }
}

type Rgb4 = [f32; 4];

/// A small picture: cells of `side` physical px, the first at (`x`, `y`) cells.
struct Cells {
    side: i32,
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    px: Vec<Rgb4>,
}

/// The pixels read per cell, each way.
const TAPS: usize = 4;
/// A patch's cell, logical px, and its blur in cells: three box blurs of radius 3 are a Gaussian
/// of 27 px (the design's blur is 26).
const CELL: f32 = 8.0;
const BLUR: usize = 3;

impl Cells {
    /// The picture under `px`, on a grid fixed to the window (a dragged widget's patch doesn't
    /// shimmer). Only what is under the tray counts, as a browser's `backdrop-filter`.
    fn copy(b: &Backdrop, px: Px) -> Option<Cells> {
        let side = (CELL * b.scale).round().max(1.0) as i32;
        let (x, y) = (px.x.div_euclid(side), px.y.div_euclid(side));
        let end = |at: i32, n: usize| (at + n as i32 - 1).div_euclid(side) + 1;
        let (w, h) = (
            (end(px.x, px.w) - x) as usize,
            (end(px.y, px.h) - y) as usize,
        );
        // the taps' places in the window, kept inside the tray
        let step = side as f32 / TAPS as f32;
        let taps = |from: i32, n: usize, at: i32, len: usize| -> Vec<f32> {
            let (low, high) = (at as f32 + 0.5, (at + len as i32) as f32 - 0.5);
            (0..n * TAPS)
                .map(|i| ((from * side) as f32 + (i as f32 + 0.5) * step).clamp(low, high))
                .collect()
        };
        let (xs, ys) = (taps(x, w, px.x, px.w), taps(y, h, px.y, px.h));
        let mut seen = vec![[0u8; 4]; xs.len() * ys.len()];
        for (i, (picture, at)) in b.pictures.iter().enumerate() {
            let read = lay(&mut seen, &xs, &ys, picture, *at * b.scale, i == 0);
            if !read && i == 0 {
                return None;
            }
        }
        // (the dim lies on the lowest picture only: the others are the picked area's)
        let clear = b.clear.map(|r| r * b.scale);
        let mut cells = vec![[0.0f32; 4]; w * h];
        for (j, row) in seen.chunks_exact(xs.len()).enumerate() {
            for (cell, taps) in cells[j / TAPS * w..][..w]
                .iter_mut()
                .zip(row.as_chunks::<TAPS>().0)
            {
                for p in taps {
                    for (sum, &v) in cell.iter_mut().zip(p) {
                        *sum += f32::from(v);
                    }
                }
            }
        }
        for (i, p) in cells.iter_mut().enumerate() {
            let (cx, cy) = ((i % w) * TAPS + TAPS / 2, (i / w) * TAPS + TAPS / 2);
            let at = Point::new(xs[cx], ys[cy]);
            let lit = match clear.is_some_and(|r| r.contains(at)) {
                true => 1.0,
                false => 1.0 - b.dim,
            };
            *p = p.map(|v| v * lit / (TAPS * TAPS) as f32);
            if let Some(glow) = &b.glow {
                *p = glow.over(*p, at);
            }
            p[3] = 0.0;
        }
        let px = cells;
        Some(Cells {
            side,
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

    /// Where the physical px `v` (its middle) lies among `n` cells from `from`: the cell, and the
    /// share of the next.
    fn place(&self, v: f32, from: i32, n: usize) -> (usize, usize, f32) {
        let u = (v / self.side as f32 - from as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        let i = u as usize;
        (i, (i + 1).min(n - 1), u.fract())
    }

    /// Calls `each` with every row (`ys`) of the picture enlarged, `cells` still small across, and
    /// the places its pixels (`xs`) take in it.
    fn enlarge(
        &self,
        (x, xs): (i32, usize),
        (y, ys): (i32, usize),
        mut each: impl FnMut(usize, &mut [Rgb4], &[(usize, usize, f32)]),
    ) {
        let cols: Vec<_> = (0..xs)
            .map(|i| self.place((x + i as i32) as f32 + 0.5, self.x, self.w))
            .collect();
        let mut line = vec![[0.0; 4]; self.w];
        for i in 0..ys {
            let (a, b, f) = self.place((y + i as i32) as f32 + 0.5, self.y, self.h);
            let (a, b) = (&self.px[a * self.w..], &self.px[b * self.w..]);
            for ((l, &a), &b) in line.iter_mut().zip(a).zip(b) {
                *l = lerp(a, b, f);
            }
            each(i, &mut line, &cols);
        }
    }
}

/// Reads `picture`, which lies `at` (physical px), at the window's places `xs` x `ys` into `seen`,
/// where it covers them (`all`: its edge repeated past it). `false`: it can't be read.
fn lay(
    seen: &mut [[u8; 4]],
    xs: &[f32],
    ys: &[f32],
    picture: &Handle,
    at: Rectangle,
    all: bool,
) -> bool {
    let Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = picture
    else {
        return false;
    };
    let (w, h) = (*width as usize, *height as usize);
    if w == 0 || h == 0 || pixels.len() != w * h * 4 || at.width <= 0.0 || at.height <= 0.0 {
        return false;
    }
    let place = |v: f32, from: f32, len: f32, n: usize| {
        let u = ((v - from) * n as f32 / len).floor();
        (all || (u >= 0.0 && u < n as f32)).then_some((u.max(0.0) as usize).min(n - 1))
    };
    let cols: Vec<Option<usize>> = (xs.iter()).map(|&x| place(x, at.x, at.width, w)).collect();
    for (&y, out) in ys.iter().zip(seen.chunks_exact_mut(xs.len())) {
        let Some(row) = place(y, at.y, at.height, h) else {
            continue;
        };
        let line = pixels[row * w * 4..(row + 1) * w * 4].as_chunks::<4>().0;
        for (o, col) in out.iter_mut().zip(&cols) {
            if let Some(p) = col.map(|c| line[c]).filter(|p| p[3] > 0) {
                *o = p;
            }
        }
    }
    true
}

impl Glow {
    /// The glow laid over `p`, at `at` (physical px).
    fn over(&self, p: Rgb4, at: Point) -> Rgb4 {
        let half = (self.screen.width / 2.0, self.screen.height / 2.0);
        let shape = Shape {
            half,
            r: [self.radius; 4],
        };
        let depth = shape.depth(at.x - half.0, at.y - half.1).max(0.0) as usize;
        let Some(&[r, g, b, a]) = self.by_depth.get(depth) else {
            return p;
        };
        let light = [r, g, b, 0].map(f32::from);
        lerp(p, light, f32::from(a) / 255.0 * self.strength)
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

/// The grey (0..1) as bright as `p` (gamma 2: close enough to sRGB's).
#[inline]
fn brightness(p: Rgb4) -> f32 {
    (0.2126 * p[0] * p[0] + 0.7152 * p[1] * p[1] + 0.0722 * p[2] * p[2]).sqrt() / 255.0
}

/// How much of the theme's `deep` tone a place needs for its text, by
/// how bright it is (a grey, 0..=64 of white).
#[derive(Clone, Copy)]
struct Tint {
    steps: [f32; 65],
    coat: Rgb4,
}

impl Tint {
    /// Worked out once per theme (a dragged widget asks each frame).
    fn of(theme: &'static Theme) -> Tint {
        thread_local! {
            static LAST: Cell<Option<(&'static str, Tint)>> = const { Cell::new(None) };
        }
        if let Some((_, tint)) = LAST.get().filter(|l| l.0 == theme.id) {
            return tint;
        }
        let coat = deep(theme);
        // (the veil makes a dark theme's groups the harder ground, so they count for both kinds: a
        // light one's bare tray is, and is in both)
        let glass = palette(theme, Pieces::Groups);
        let sheen = if theme.light { 0.0 } else { DARK.sheen };
        let steps = std::array::from_fn(|i| {
            let v = i as f32 / 64.0;
            let under = Color::from_rgb(v, v, v);
            least(|a| reads(mix(mix(under, coat, a), Color::WHITE, sheen), glass))
        });
        let tint = Tint {
            steps,
            coat: bytes(coat),
        };
        LAST.set(Some((theme.id, tint)));
        tint
    }

    fn on(&self, p: Rgb4) -> Rgb4 {
        let u = (brightness(p) * 64.0).clamp(0.0, 63.999);
        let i = u as usize;
        let need = self.steps[i] + (self.steps[i + 1] - self.steps[i]) * (u - i as f32);
        lerp(p, self.coat, need)
    }
}

/// Half a level of ordered noise (0..1): it hides the steps a soft blur shows in 8 bits.
fn grain(x: usize, y: usize) -> f32 {
    const M: [[f32; 4]; 4] = [
        [0.0, 8.0, 2.0, 10.0],
        [12.0, 4.0, 14.0, 6.0],
        [3.0, 11.0, 1.0, 9.0],
        [15.0, 7.0, 13.0, 5.0],
    ];
    (M[y % 4][x % 4] + 0.5) / 16.0
}

/// A patch of `px`: its RGBA pixels (straight alpha: only the corners' edges are see-through).
fn make(b: &Backdrop, px: Px, shape: Shape, theme: &'static Theme) -> Option<Vec<u8>> {
    let mut cells = Cells::copy(b, px)?;
    let mut spare = Vec::new();
    for _ in 0..3 {
        cells.blur(BLUR, &mut spare);
    }
    let recipe = if theme.light { &LIGHT } else { &DARK };
    let (tone, need) = (tint_of(theme), Tint::of(theme));
    let tint = bytes(tone);
    // a dark glass also colours the light that comes through, a little: over white, too, each
    // theme keeps its character
    // (and its depth: charcoal lets less light through than slate, black less than both)
    let clear = (2.7 * grey_of(tone)).powf(1.6).clamp(0.45, 1.0);
    let filter = |v: f32| match theme.light {
        true => recipe.bright,
        false => recipe.bright * clear * (1.0 + (v / grey_of(tone) - 1.0) * 0.22),
    };
    let filter = [tone.r, tone.g, tone.b, 0.0].map(filter);
    for p in &mut cells.px {
        let grey = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
        // (each step ends in what a screen can show, as a browser's filters do)
        let vivid = p.map(|v| (grey + (v - grey) * recipe.vivid).clamp(0.0, 255.0));
        let lit = std::array::from_fn(|i| (vivid[i] * filter[i]).min(255.0));
        *p = need.on(lerp(lit, tint, recipe.tint));
    }
    let r = shape.r.iter().fold(0.0f32, |a, &r| a.max(r)).ceil() as usize;
    let mut out = vec![0u8; px.w * px.h * 4];
    let mut fixed = vec![[0i32; 4]; cells.w];
    cells.enlarge((px.x, px.w), (px.y, px.h), |y, line, cols| {
        let down = (y as f32 + 0.5) / px.h as f32;
        let sheen = recipe.sheen * (1.0 - down / SHEEN_TO).max(0.0);
        // (in 24.8 fixed point: this loop is most of the patch)
        for (q, l) in fixed.iter_mut().zip(line) {
            *q = lerp(*l, [255.0; 4], sheen).map(|v| (v * 256.0) as i32);
        }
        let noise: [i32; 4] = std::array::from_fn(|x| (grain(x, y) * 256.0) as i32);
        let row = out[y * px.w * 4..][..px.w * 4].as_chunks_mut::<4>().0;
        for (x, (o, &(i, j, f))) in row.iter_mut().zip(cols).enumerate() {
            let (a, b, f, g) = (fixed[i], fixed[j], (f * 256.0) as i32, noise[x % 4]);
            let q: [i32; 4] =
                std::array::from_fn(|c| (a[c] + (((b[c] - a[c]) * f) >> 8) + g).min(65_535) >> 8);
            *o = [q[0] as u8, q[1] as u8, q[2] as u8, 255];
        }
        // the round corners (the rows between them have none)
        if y < r || y + r >= px.h {
            for x in (0..r.min(px.w)).chain(px.w - r.min(px.w)..px.w) {
                row[x][3] = (shape.covers(x, y) * 255.0 + 0.5) as u8;
            }
        }
    });
    Some(out)
}

// ---- the shadow ----

/// The room a shadow takes on each side of its tray, and how far down it lies (physical px).
fn shadow_room(s: f32) -> (usize, i32) {
    let room = (SHADOW_BLUR * s).ceil() as usize;
    (room, (SHADOW_DOWN * s).round() as i32)
}

/// The soft shadow of a tray of `px` (its size only), `shadow_room` wider on every side; nothing
/// under the tray itself, where the patch lies.
fn shadow(px: Px, shape: Shape, s: f32, theme: &Theme) -> Vec<u8> {
    let (room, down) = shadow_room(s);
    let (w, h) = (px.w + 2 * room, px.h + 2 * room);
    // the tray's shape, small; a CSS blur of `b` is a Gaussian of `b / 2`
    let side = (4.0 * s).round().max(1.0) as usize;
    let cells = (w.div_ceil(side), h.div_ceil(side));
    let covers = |x: usize, y: usize| match (x.checked_sub(room), y.checked_sub(room)) {
        (Some(x), Some(y)) if x < px.w && y < px.h => shape.covers(x, y),
        _ => 0.0,
    };
    let mut small = Cells {
        side: side as i32,
        x: 0,
        y: 0,
        w: cells.0,
        h: cells.1,
        px: (0..cells.0 * cells.1)
            .map(|i| {
                let at = |i: usize| i * side + side / 2;
                [covers(at(i % cells.0), at(i / cells.0)), 0.0, 0.0, 0.0]
            })
            .collect(),
    };
    let mut spare = Vec::new();
    for _ in 0..3 {
        small.blur(4, &mut spare);
    }
    let (peak, [r, g, b, _]) = match theme.light {
        true => (SHADOW.1, theme.c.text.into_rgba8()),
        false => (SHADOW.0, [0; 4]),
    };
    // (what is left of it at the picture's edge, two levels, taken off all of it: a smaller picture
    // is less to redraw while the tray is dragged, and it still ends in nothing)
    let tail = 0.5 * 0.045;
    let mut out = vec![0u8; w * h * 4];
    small.enlarge((0, w), (0, h), |y, line, cols| {
        let row = out[y * w * 4..][..w * 4].as_chunks_mut::<4>().0;
        for (x, (o, &(i, j, f))) in row.iter_mut().zip(cols).enumerate() {
            let dark = line[i][0] + (line[j][0] - line[i][0]) * f;
            // (the tray lies `down` px higher)
            let under = match y.checked_add_signed(down as isize) {
                Some(y) => covers(x, y),
                None => 0.0,
            };
            let a = match under >= 1.0 {
                true => 0.0,
                false => (dark - tail).max(0.0) * peak * 255.0 + grain(x, y),
            };
            *o = [r, g, b, a as u8];
        }
    });
    out
}

/// How text reads on one patch, worst place of all: its size, and the contrast of the text bare,
/// on a group, on a group under the pointer and on the chosen fill.
#[cfg(test)]
pub type Reading = ((u32, u32), [f32; 4]);

/// The `Reading`s of the patches drawn last, from their pixels.
#[cfg(test)]
pub fn readings() -> Vec<Reading> {
    let c = &palette(current(), Pieces::Groups).c;
    let of = |rgba: &[u8]| {
        let mut worst = [f32::MAX; 4];
        let mut seen = std::collections::HashSet::new();
        for p in rgba.as_chunks::<4>().0 {
            if p[3] < 255 || !seen.insert([p[0] / 2, p[1] / 2, p[2] / 2]) {
                continue;
            }
            let tray = Color::from_rgb8(p[0], p[1], p[2]);
            let group = over(c.widget, tray);
            let grounds = [
                tray,
                group,
                over(super::tile::hover(), group),
                over(super::tile::chosen(), group),
            ];
            for (i, (w, ground)) in worst.iter_mut().zip(grounds).enumerate() {
                let quiet = if i == 3 { c.text } else { c.text_sub };
                *w = (w.min(contrast(over(quiet, ground), ground))).min(contrast(c.text, ground));
            }
        }
        worst
    };
    themes::scoped(palette(current(), Pieces::Groups), || {
        KEPT.with(|k| {
            (k.borrow().iter())
                .filter_map(|k| match (&k.key, &k.picture) {
                    (Key::Patch(key), Handle::Rgba { pixels, .. }) => {
                        Some(((key.px.w as u32, key.px.h as u32), of(pixels)))
                    }
                    _ => None,
                })
                .collect()
        })
    })
}

#[cfg(test)]
thread_local! {
    static MADE: Cell<usize> = const { Cell::new(0) };
}

/// Tests: the patches this thread has blurred so far.
#[cfg(test)]
pub fn patches_made() -> usize {
    MADE.get()
}

/// Makes the patch of a pill-shaped tray at `bounds` (the timings).
#[cfg(test)]
pub fn patch_for_timing(b: &Backdrop, bounds: Rectangle) -> usize {
    let px = Px::of(bounds, b.scale).unwrap();
    let shape = Shape::new(px, [f32::MAX; 4]);
    make(b, px, shape, current()).map_or(0, |p| p.len())
}

#[cfg(test)]
mod tests {
    use super::super::surface::{self, Join};
    use super::super::testing::shot;
    use super::super::themes::{SAPPHIRE, THEMES};
    use super::super::tokens::radius;
    use super::*;

    const W: u32 = 400;
    const H: u32 = 160;

    fn backdrop(pixel: impl Fn(u32, u32) -> [u8; 3]) -> Backdrop {
        let rgba = (0..W * H).flat_map(|i| {
            let [r, g, b] = pixel(i % W, i / W);
            [r, g, b, 255]
        });
        let picture = Handle::from_rgba(W, H, rgba.collect::<Vec<u8>>());
        let all = Rectangle::with_size(Size::new(W as f32, H as f32));
        Backdrop {
            window: window::Id::unique(),
            pictures: vec![(picture, all)],
            scale: 1.0,
            dim: 0.0,
            clear: None,
            glow: None,
        }
    }

    fn bar<'a>(b: &Backdrop, x: f32) -> Element<'a, ()> {
        let empty = iced::widget::Space::new().width(240).height(60);
        let tray = surface::tray(false, radius::FULL, Join::None, empty);
        let tray = iced::widget::pin(tray).position(Point::new(x, 40.0));
        behind(b.clone(), tray.into())
    }

    fn at(px: &[u8], x: usize, y: usize) -> [u8; 3] {
        std::array::from_fn(|i| px[(y * W as usize + x) * 4 + i])
    }

    /// Every text reads at 4.5:1 on glass over the worst pictures, in every theme: bare, on a
    /// group, under the pointer and on the chosen fill.
    #[test]
    fn text_reads_on_glass_over_anything() {
        let pictures = [
            backdrop(|_, _| [255; 3]),
            backdrop(|_, _| [0; 3]),
            backdrop(|x, _| [if x < 200 { 255 } else { 0 }; 3]),
            backdrop(|x, y| [(x * 7) as u8, (y * 5) as u8, 255 - x as u8]),
            backdrop(|x, y| match (x / 60 + y / 60) % 3 {
                0 => [255, 230, 0],
                1 => [0, 40, 255],
                _ => [255, 0, 80],
            }),
            backdrop(|x, _| match x / 80 {
                0 => [0, 255, 0],
                1 => [255, 0, 0],
                2 => [0, 0, 255],
                _ => [0, 255, 255],
            }),
        ];
        set(Some(Pieces::Groups));
        for theme in THEMES {
            themes::set(theme);
            for (i, b) in pictures.iter().enumerate() {
                forget();
                let _ = shot::render(bar(b, 60.0), W, H);
                let read = readings();
                assert_eq!(read.len(), 1, "one patch");
                let worst = read[0].1.into_iter().fold(f32::MAX, f32::min);
                assert!(worst >= 4.5, "{} picture {i}: {read:?}", theme.id);
            }
        }
        set(None);
        themes::set(&SAPPHIRE);
    }

    /// CIE Lab distance: about 2 is just told apart side by side.
    fn apart(a: [u8; 3], b: [u8; 3]) -> f32 {
        let lab = |c: [u8; 3]| {
            let [r, g, b] = c.map(|v| {
                let v = f32::from(v) / 255.0;
                match v <= 0.04045 {
                    true => v / 12.92,
                    false => ((v + 0.055) / 1.055).powf(2.4),
                }
            });
            let f = |t: f32| match t > 0.008_856 {
                true => t.cbrt(),
                false => 7.787 * t + 16.0 / 116.0,
            };
            let x = f((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.9505);
            let y = f(0.2126 * r + 0.7152 * g + 0.0722 * b);
            let z = f((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.089);
            [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
        };
        let (a, b) = (lab(a), lab(b));
        a.iter()
            .zip(b)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f32>()
            .sqrt()
    }

    /// The glass takes the theme's own colour (owner, 2026-12-24): any two themes' trays are told
    /// apart, also over black, grey and white, where the picture gives no colour.
    #[test]
    fn every_theme_has_glass_of_its_own() {
        set(Some(Pieces::Groups));
        for grey in [0u8, 128, 255] {
            let b = backdrop(|_, _| [grey; 3]);
            let trays = THEMES.map(|theme| {
                themes::set(theme);
                (theme.id, at(&shot::render(bar(&b, 60.0), W, H), 180, 88))
            });
            for (i, (one, a)) in trays.iter().enumerate() {
                for (other, b) in &trays[i + 1..] {
                    let d = apart(*a, *b);
                    assert!(d >= 5.0, "over {grey}: {one} {a:?} and {other} {b:?}: {d}");
                }
            }
        }
        set(None);
        themes::set(&SAPPHIRE);
    }

    /// Another theme recolours the glass that is up at its next draw: no kept patch of the old one.
    #[test]
    fn a_new_theme_recolours_the_glass_on_screen() {
        set(Some(Pieces::Groups));
        let b = backdrop(|x, _| [x as u8, 128, 60]);
        let shown = |theme| {
            themes::set(theme);
            shot::render(bar(&b, 60.0), W, H)
        };
        let before = shown(&themes::SAPPHIRE);
        let after = shown(&themes::ROSE);
        assert!(apart(at(&before, 180, 88), at(&after, 180, 88)) > 4.0);
        forget();
        assert_eq!(after, shown(&themes::ROSE), "as if it had opened in it");
        set(None);
        themes::set(&SAPPHIRE);
    }

    /// A patch is made once per place: the same one is drawn again, a moved widget gets its own
    /// and the old one goes; its shadow is kept.
    #[test]
    fn a_patch_is_made_once_per_place() {
        let b = backdrop(|x, y| [x as u8, y as u8, 90]);
        let kept = |patch: bool| {
            KEPT.with(|k| {
                (k.borrow().iter())
                    .filter(|k| matches!(k.key, Key::Patch(_)) == patch)
                    .map(|k| k.picture.id())
                    .collect::<Vec<_>>()
            })
        };
        set(Some(Pieces::Groups));
        let _ = shot::render(bar(&b, 60.0), W, H);
        let (first, shadow) = (kept(true), kept(false));
        let _ = shot::render(bar(&b, 60.0), W, H);
        assert_eq!((first.len(), &kept(true)), (1, &first), "the same patch");
        for x in [63.0, 66.0, 69.0] {
            let _ = shot::render(bar(&b, x), W, H);
        }
        assert!(kept(true).len() <= 2 && !kept(true).contains(&first[0]));
        assert_eq!((shadow.len(), kept(false)), (1, shadow), "one shadow");
        set(None);
        assert!(kept(true).is_empty() && kept(false).is_empty());
    }

    /// Off is solid; on, the round corners show the picture (in the shadow), never a tray's fill.
    #[test]
    fn glass_keeps_the_trays_shape() {
        themes::set(&SAPPHIRE);
        let b = backdrop(|_, _| [250; 3]);
        set(None);
        let solid = shot::render(bar(&b, 60.0), W, H);
        set(Some(Pieces::Groups));
        let glass = shot::render(bar(&b, 60.0), W, H);
        set(None);
        let track = SAPPHIRE.c.track.into_rgba8();
        let page = SAPPHIRE.c.bg.into_rgba8();
        assert_eq!(at(&solid, 180, 70), track[..3]);
        assert!(at(&glass, 180, 70)[0] > track[0] + 20, "the picture shows");
        for (x, y) in [(61, 41), (298, 98), (62, 97)] {
            let p = at(&glass, x, y);
            assert_eq!(at(&solid, x, y), page[..3], "({x}, {y})");
            assert!((0..3).all(|i| p[i] <= page[i]), "({x}, {y}): shadow only");
        }
    }

    /// The marks laid over the lowest picture, and the screen edge's glow, are in the patch.
    #[test]
    fn what_is_drawn_under_a_tray_is_in_it() {
        themes::set(&SAPPHIRE);
        set(Some(Pieces::Groups));
        let plain = backdrop(|_, _| [30; 3]);
        let shown = |b: &Backdrop| at(&shot::render(bar(b, 60.0), W, H), 180, 88);
        let bare = shown(&plain);
        let mut marked = plain.clone();
        let red = Handle::from_rgba(2, 2, [250, 20, 20, 255].repeat(4));
        let area = Rectangle::new(Point::new(100.0, 40.0), Size::new(160.0, 60.0));
        marked.pictures.push((red, area));
        assert!(shown(&marked)[0] > bare[0] + 20, "a mark");
        let mut lit = plain.clone();
        lit.glow = Some(Glow {
            by_depth: vec![[20, 20, 250, 200]; 90].into(),
            screen: Size::new(W as f32, H as f32),
            radius: 14.0,
            strength: 1.0,
        });
        assert!(shown(&lit)[2] > bare[2] + 20, "the edge's glow");
        set(None);
    }
}
