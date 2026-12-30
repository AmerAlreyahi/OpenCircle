//! Glass (roadmap G-02): a floating widget's tray (`surface::tray` and the menus) drawn as a
//! blurred patch of the picture we own under it, instead of its solid fill. The app says what lies
//! under a window's widgets (`behind`) and builds them in glass colours (`build`); off
//! (`set(None)`), or anywhere else, a tray is solid, pixel for pixel.
//!
//! A patch is the picture copied small, three box blurs, livelier colours, the theme's tint and a
//! faint light from the top; no edge, no rim (owner, 2026-12-24). It is made once per place and
//! kept until the widget moves (not per piece of an answer streaming in); its soft shadow once per
//! size. Both stay small pictures: the renderer spreads them over the tray's round shape. Under
//! long text the tint is thicker (`Tray::reading`).
//!
//! What lies on a tray needs no code of its own: while its content is built and drawn, the theme
//! in use is the theme's glass one (`palette`): a group is a light veil, the chosen tool a clear
//! accent-toned fill, no edges. "One piece" is the same palette with no veil, and no gaps (`gap`).
//!
//! How see-through it is, is the user's (`set_solid`): `SOLID_OWN` is the recipe as picked, below it
//! the tint thins out, above it the tray fills up to its solid colour.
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
use super::themes::{self, BRIGHTEST, Theme, contrast, current, deep, grey_of, tint_of};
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
#[derive(Clone, Copy)]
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

/// The tint under long text (the AI chat, a result card), dark and light: thicker, so the picture's
/// light and dark places stay quiet behind whole paragraphs.
const READING_TINT: (f32, f32) = (0.66, 0.82);

impl Recipe {
    fn of(theme: &Theme, reading: bool) -> Recipe {
        let (recipe, thick) = match theme.light {
            true => (LIGHT, READING_TINT.1),
            false => (DARK, READING_TINT.0),
        };
        match reading {
            true => Recipe {
                tint: thick,
                ..recipe
            },
            false => recipe,
        }
    }
}

/// How solid the recipe is, 0 (see-through) to 100 (solid). (The setting starts at 25.)
pub const SOLID_OWN: u8 = 50;

/// How far the glass is from its own look: towards see-through and towards solid, 0..1 each.
fn away() -> (f32, f32) {
    let (now, own) = (f32::from(SOLID.get().min(100)), f32::from(SOLID_OWN));
    (
        ((own - now) / own).max(0.0),
        ((now - own) / (100.0 - own)).max(0.0),
    )
}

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
    pieces: Rc<[Piece]>,
    /// Draws since a tray last used it.
    idle: u8,
}

/// A part of a kept picture and its small pixels, spread over it. A big tray's shadow is kept in
/// parts, for what lies under the tray need not be drawn.
type Piece = (Part, Handle);

/// A part of a picture, physical px: its first column and row, its size.
type Part = [usize; 4];

/// Everything a kept picture depends on.
#[derive(PartialEq)]
enum Key {
    Patch(PatchKey),
    /// A tray's shadow: its size and corners (px), the scale, the theme.
    Shadow(Shape, f32, &'static str),
}

#[derive(PartialEq)]
struct PatchKey {
    solid: u8,
    pictures: Vec<(iced::advanced::image::Id, Rectangle)>,
    scale: f32,
    dim: f32,
    clear: Option<Rectangle>,
    glow: Option<Glow>,
    px: Px,
    shape: Shape,
    theme: &'static str,
    reading: bool,
}

/// What is being drawn is moved and scaled from where it is laid out: `k` times, then `by` away.
#[derive(Clone, Copy)]
struct Shift {
    k: f32,
    by: Vector,
}

impl Shift {
    const NONE: Shift = Shift {
        k: 1.0,
        by: Vector::ZERO,
    };

    /// `inner`, then this one.
    fn after(self, inner: Shift) -> Shift {
        Shift {
            k: self.k * inner.k,
            by: inner.by * self.k + self.by,
        }
    }
}

thread_local! {
    #[cfg(test)]
    static MADE: Cell<usize> = const { Cell::new(0) };
    static PIECES: Cell<Option<Pieces>> = const { Cell::new(None) };
    static SOLID: Cell<u8> = const { Cell::new(SOLID_OWN) };
    /// Whether the system blurs behind our floating windows now (`set_system`).
    static SYSTEM: Cell<fn() -> bool> = const { Cell::new(|| false) };
    /// The trays drawn over the system's blur since `first` (its bounds; each: radius).
    static TRAYS: RefCell<Trays> = const { RefCell::new((Size::ZERO, Vec::new())) };
    /// The trays drawn so far in this frame of the window: one in the middle of another is a layer.
    static DRAWN: RefCell<Vec<Rectangle>> = const { RefCell::new(Vec::new()) };
    static SYSTEM_INKS: Inks = const { Inks(Cell::new(None)) };
    static UNDER: RefCell<Option<Under>> = const { RefCell::new(None) };
    static MOVED: Cell<Shift> = const { Cell::new(Shift::NONE) };
    static KEPT: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) };
    static PALETTES: RefCell<Vec<((&'static str, Pieces), &'static Theme)>> =
        const { RefCell::new(Vec::new()) };
}

/// Glass from now on, its groups as `pieces`; or the solid look (`None`, as at start).
pub fn set(pieces: Option<Pieces>) {
    if PIECES.replace(pieces) != pieces {
        forget();
    }
}

/// How solid glass is from now on (0..=100, `SOLID_OWN`: its own look).
pub fn set_solid(solid: u8) {
    SOLID.set(solid);
}

/// Trays over the system's blur, each with its corners' radius, and the size of the window they
/// were drawn in.
pub type Trays = (Size, Vec<(Rectangle, f32)>);

/// The trays the window drawn last drew over the system's blur; asked once.
pub fn trays() -> Trays {
    TRAYS.take()
}

/// A floating window's whole `view`: from its first draw on, `trays` are its own.
pub fn first<'a, M: 'a>(view: Element<'a, M>) -> Element<'a, M> {
    struct First;
    impl<M> wrap::Hook<M> for First {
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
            TRAYS.set((viewport.size(), Vec::new()));
            (content.as_widget()).draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }
    wrap::wrap(view, First)
}

/// Who says whether the system blurs what is behind a floating window now.
pub fn set_system(now: fn() -> bool) {
    SYSTEM.set(now);
}

/// A floating widget over other apps is glass now.
pub fn system() -> bool {
    wanted() && SYSTEM.get()()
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

/// The fill of a switch that is a bar's own group: `own`, none in one piece.
pub(super) fn group(own: Color) -> Color {
    match on() && current().c.widget.a == 0.0 {
        true => Color::TRANSPARENT,
        false => own,
    }
}

/// The keyboard's fill on glass (`tile::focus`): the accent. On dark glass a deep one, for a bright
/// accent over bright glass takes the text with it; deeper than the text needs, so it is told from
/// the chosen fill.
pub(super) fn focus() -> Color {
    let (c, light) = (&current().c, current().light_mode());
    let fill = |k: f32| Color {
        a: if light { 0.40 } else { 0.95 },
        ..mix(c.accent, Color::BLACK, k)
    };
    let reads = |k: f32| light || contrast(c.text, over(fill(k), BRIGHTEST)) >= 8.0;
    fill(least(reads))
}

/// A link's ink: the accent, on light glass as deep as it needs to read (Sandstone's amber).
pub(super) fn link() -> Color {
    match on() {
        true => link_on(current()),
        false => current().c.accent,
    }
}

fn link_on(glass: &Theme) -> Color {
    let (c, coat) = (&glass.c, deep(glass));
    let ink = |a: f32| mix(c.accent, c.text, a);
    // (a little more than `READS`: the coat is never the whole of a patch)
    ink(least(|a| contrast(ink(a), coat) >= READS + 0.3))
}

/// The ink of a red line: on glass the text's own, no red reads on all of it.
pub(super) fn danger() -> Color {
    match on() {
        true => current().c.text,
        false => super::tokens::fixed::DANGER,
    }
}

/// A thin edge in `own` colour: none on glass.
pub(super) fn edge(own: Color) -> Color {
    match on() {
        true => Color::TRANSPARENT,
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

/// `content` with `backdrop` under it: its trays are glass while glass is on.
pub fn behind<'a, M: 'a>(backdrop: Backdrop, content: Element<'a, M>) -> Element<'a, M> {
    wrap::wrap(content, Behind(Under::Picture(Rc::new(backdrop))))
}

/// A widget `build`t for a window over other apps: glass while the system blurs the back of it,
/// solid otherwise.
pub fn over_system<'a, M: 'a>(widget: impl FnOnce() -> Element<'a, M>) -> Element<'a, M> {
    match system() {
        true => wrap::wrap(build(widget), Behind(Under::System)),
        false => widget(),
    }
}

/// `content` drawn `by` away from where it is laid out (iced's `float`), its trays over what lies
/// where they are drawn.
pub fn moved<'a, M: 'a>(
    content: Element<'a, M>,
    by: impl Fn(Rectangle, Rectangle) -> Vector + 'a,
) -> Element<'a, M> {
    scaled(content, 1.0, by)
}

/// `moved`, and drawn `k` times as big about its own middle.
pub fn scaled<'a, M: 'a>(
    content: Element<'a, M>,
    k: f32,
    by: impl Fn(Rectangle, Rectangle) -> Vector + 'a,
) -> Element<'a, M> {
    let to = Rc::new(Cell::new(Shift::NONE));
    let content = wrap::wrap(content, Moved(to.clone()));
    iced::widget::float(content)
        .scale(k)
        .translate(move |laid, viewport| {
            let by = by(laid, viewport);
            let middle = laid.center() - Point::ORIGIN;
            // (`float` leaves a smaller one that isn't moved alone)
            to.set(match k > 1.0 || by != Vector::ZERO {
                true => Shift {
                    k,
                    by: middle * (1.0 - k) + by,
                },
                false => Shift::NONE,
            });
            by
        })
        .into()
}

/// A sample of the glass, for its settings: `content` in a tray over `picture`, `pieces` and `solid`
/// as they would be. (In its own place in the `window`, so it scrolls with what is around it.)
pub fn sample<'a, M: 'a>(
    window: window::Id,
    picture: Handle,
    (pieces, solid): (Pieces, u8),
    content: impl FnOnce() -> Element<'a, M>,
) -> Element<'a, M> {
    let content = with(&PIECES, Some(pieces), || {
        with(&SOLID, solid, || build(content))
    });
    wrap::wrap(
        content,
        Sample {
            window,
            picture,
            pieces,
            solid,
        },
    )
}

struct Sample {
    window: window::Id,
    picture: Handle,
    pieces: Pieces,
    solid: u8,
}

impl<M> wrap::Hook<M> for Sample {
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
        let at = layout.bounds();
        let picture = Image {
            filter_method: FilterMethod::Linear,
            ..Image::new(self.picture.clone())
        };
        renderer.draw_image(picture, at, at);
        let under = Behind(Under::Picture(Rc::new(Backdrop {
            window: self.window,
            pictures: vec![(self.picture.clone(), at)],
            scale: 1.0,
            dim: 0.0,
            clear: None,
            glow: None,
        })));
        with(&PIECES, Some(self.pieces), || {
            with(&SOLID, self.solid, || {
                // (the bar's shadow stays in the picture)
                renderer.with_layer(at, |renderer| {
                    wrap::Hook::<M>::draw(
                        &under, content, tree, renderer, theme, style, layout, cursor, viewport,
                    );
                });
            })
        });
    }
}

struct Moved(Rc<Cell<Shift>>);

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
        with(&MOVED, MOVED.get().after(self.0.get()), || {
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
        DRAWN.take();
        if let Under::System = &self.0 {
            TRAYS.set((viewport.size(), Vec::new()));
        }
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
    reading: bool,
) -> Element<'a, M> {
    wrap::wrap(content, Tray { corners, reading })
}

struct Tray {
    corners: iced::border::Radius,
    /// Long text lies on it.
    reading: bool,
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
        let at = layout.bounds() * MOVED.get().k + MOVED.get().by;
        let layer = DRAWN.with_borrow_mut(|d| {
            let layer = d.iter().any(|below| below.contains(at.center()));
            d.push(at);
            layer
        });
        let content = |renderer: &mut iced::Renderer| {
            themes::scoped(palette(own, pieces), || draw(renderer));
            // a tray on another one has a fine edge: glass on the same glass has no end to see
            if layer {
                let border = iced::Border {
                    color: own.c.rim,
                    width: super::scale::len(1.0),
                    radius: self.corners,
                };
                let quad = renderer::Quad {
                    bounds: layout.bounds(),
                    border,
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(quad, Color::TRANSPARENT);
            }
        };
        match under {
            // (over the patch: a layer's pictures are drawn above its shapes)
            Under::Picture(_) => renderer.with_layer(layout.bounds(), content),
            Under::System => {
                let Shift { k, by } = MOVED.get();
                let r = layout.bounds() * k + by;
                let radius = <[f32; 4]>::from(self.corners)
                    .into_iter()
                    .fold(0.0, f32::max)
                    * k;
                let radius = radius.min(r.width.min(r.height) / 2.0);
                TRAYS.with_borrow_mut(|t| t.1.push((r, radius)));
                content(renderer);
            }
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
        let (s, Shift { k, by }) = (b.scale, MOVED.get());
        let Some(px) = Px::of(bounds * k + by, s) else {
            return false;
        };
        let shape = Shape::new(px, <[f32; 4]>::from(self.corners).map(|r| r * s * k));
        let key = PatchKey {
            solid: SOLID.get(),
            pictures: (b.pictures.iter()).map(|(p, at)| (p.id(), *at)).collect(),
            scale: s,
            dim: b.dim,
            clear: b.clear,
            glow: b.glow.clone(),
            px,
            shape,
            theme: theme.id,
            reading: self.reading,
        };
        let patch = kept(b.window, Key::Patch(key), || {
            make(b, px, theme, self.reading)
        });
        let Some(patch) = patch else {
            return false;
        };
        let (room, down) = shadow_room(s);
        let shadow = kept(b.window, Key::Shadow(shape, s, theme.id), || {
            Some(shadow(px, shape, s, theme))
        });
        // on whole pixels (a quarter pixel in, against float error: as `overlay::Frozen`), spread
        // smoothly by the renderer
        let mut place = |pieces: &[Piece], x: i32, y: i32, border_radius: iced::border::Radius| {
            for ([left, top, w, h], picture) in pieces {
                let (x, y) = (x + *left as i32, y + *top as i32);
                let at = Point::new((x as f32 + 0.25) / s, (y as f32 + 0.25) / s) - by;
                let size = Size::new(*w as f32 / s, *h as f32 / s);
                let at = Rectangle::new(at, size) * (1.0 / k);
                let image = Image {
                    filter_method: FilterMethod::Linear,
                    border_radius,
                    ..Image::new(picture.clone())
                };
                renderer.draw_image(image, at, at.expand(1.0));
            }
        };
        if let Some(shadow) = shadow {
            let side = room as i32;
            place(&shadow, px.x - side, px.y - side + down, SPREAD.into());
        }
        place(&patch, px.x, px.y, self.corners);
        true
    }
}

/// The kept picture for `key` in `window`, or the one `make` makes.
fn kept(
    window: window::Id,
    key: Key,
    make: impl FnOnce() -> Option<Vec<Piece>>,
) -> Option<Rc<[Piece]>> {
    let found = KEPT.with(|k| {
        let mut kept = k.borrow_mut();
        let k = (kept.iter_mut()).find(|k| k.window == window && k.key == key)?;
        k.idle = 0;
        Some(k.pieces.clone())
    });
    found.or_else(|| {
        let pieces: Rc<[Piece]> = make()?.into();
        #[cfg(test)]
        MADE.set(MADE.get() + 1);
        #[cfg(test)]
        if matches!(key, Key::Patch(_)) {
            PATCHES.set(PATCHES.get() + 1);
        }
        KEPT.with(|k| {
            k.borrow_mut().push(Kept {
                window,
                key,
                pieces: pieces.clone(),
                idle: 0,
            })
        });
        Some(pieces)
    })
}

/// The `fill` and `edge` of a tray: clear where its patch is drawn, see-through over the system's
/// blur (thick enough for the text whatever is behind).
pub(super) fn tray_look(fill: Color, edge: Color) -> (Color, Color) {
    if !on() {
        return (fill, edge);
    }
    let system = UNDER.with(|u| matches!(&*u.borrow(), Some(Under::System)));
    let coat = |c: Color| Color { a: -c.a, ..c };
    match system {
        // (alpha below 0: our renderer puts it in the place of what is there. Laid over it, a drawer
        // or a list on another tray would show that tray's text through; owner, 2026-12-30)
        true => (coat(self::coat(current())), Color::TRANSPARENT),
        false => (Color::TRANSPARENT, Color::TRANSPARENT),
    }
}

/// The tint over the system's blur: how thick, and the inks that depend on it. (The text needs
/// most of it: the thinnest is `COAT_THIN`.)
const COAT: f32 = 0.70;
const COAT_THIN: f32 = 0.63;

fn coat_alpha() -> f32 {
    let (clear, solid) = away();
    COAT + (COAT_THIN - COAT) * clear + (1.0 - COAT) * solid
}

/// What a tray over the system's blur is filled with: the theme's own tint, as deep (a light theme:
/// as light) as the text needs over the worst that can be behind. Opaque once the system draws no
/// blur any more, whenever the widget was built.
fn coat(glass: &'static Theme) -> Color {
    Color {
        a: if system() { coat_alpha() } else { 1.0 },
        ..SYSTEM_INKS.with(|s| s.of(glass).0)
    }
}

/// The ink of a word that acts, or is marked, in the accent (Save, Undo): on glass the accent only
/// as strong as reads on the hardest ground there is.
pub(super) fn word() -> Color {
    match on() {
        true => SYSTEM_INKS.with(|s| s.of(current()).1),
        false => current().c.accent,
    }
}

/// `coat`'s colour and `word`, worked out once per theme and solidity (every draw asks).
struct Inks(Cell<Option<(&'static Theme, u8, Color, Color)>>);

impl Inks {
    fn of(&self, glass: &'static Theme) -> (Color, Color) {
        let solid = SOLID.get();
        let known =
            |k: &(&'static Theme, u8, Color, Color)| std::ptr::eq(k.0, glass) && k.1 == solid;
        if let Some((_, _, coat, word)) = self.0.get().filter(known) {
            return (coat, word);
        }
        let own = themes::THEMES.into_iter().find(|t| t.id == glass.id);
        let tone = tint_of(own.unwrap_or(glass));
        let (worst, end) = match glass.light_mode() {
            true => (Color::BLACK, Color::WHITE),
            false => (Color::WHITE, Color::BLACK),
        };
        let thick = coat_alpha();
        let coat = |k: f32| mix(tone, end, k);
        let k = least(|k| reads(mix(worst, coat(k), thick), glass, false));
        let (coat, ground) = (coat(k), mix(worst, coat(k), thick));
        let word = |a: f32| mix(glass.c.accent, glass.c.text, a);
        let grounds = grounds(ground, glass);
        let word = word(least(|a| {
            (grounds.iter()).all(|on| contrast(word(a), *on) >= READS)
        }));
        self.0.set(Some((glass, solid, coat, word)));
        (coat, word)
    }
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
/// and under the pointer; under long text (`reading`) its links, in the accent, too.
fn reads(tray: Color, glass: &'static Theme, reading: bool) -> bool {
    let c = &glass.c;
    if reading && contrast(link_on(glass), tray) < READS {
        return false;
    }
    grounds(tray, glass).into_iter().all(|ground| {
        contrast(over(c.text_sub, ground), ground) >= READS && contrast(c.text, ground) >= READS
    })
}

/// What a text can lie on in a `tray`: it, a group in it, that under the pointer.
fn grounds(tray: Color, glass: &'static Theme) -> [Color; 3] {
    let group = over(glass.c.widget, tray);
    let hot = over(themes::scoped(glass, super::tile::hover), group);
    [tray, group, hot]
}

// ---- the glass colours ----

impl Theme {
    /// The theme is a light one (a glass theme, too: `palette` marks them all dark, because the
    /// kit's light themes edge and tint by rules that glass has none of).
    pub(super) fn light_mode(&self) -> bool {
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
        match q.0 > 0.0 && q.1 > 0.0 {
            true => r - q.0.hypot(q.1),
            false => r - q.0.max(q.1),
        }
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

/// A patch's cell, logical px, and its blur in cells: three box blurs of radius 3 are a Gaussian
/// of 27 px (the design's blur is 26).
const CELL: f32 = 8.0;
const BLUR: usize = 3;
/// Under a tray of this many pixels fewer are read per cell (a dragged chat would read a million).
const BIG: usize = 300_000;
/// A radius too small to see: the renderer spreads what has one.
const SPREAD: f32 = 0.01;
/// From this many rows (and columns) the middle of a picture is worth a piece of its own.
const MANY: usize = 128;

impl Cells {
    /// The picture under `px`, on a grid fixed to the window (a dragged widget's patch doesn't
    /// shimmer). Only what is under the tray counts, as a browser's `backdrop-filter`. `TAPS`
    /// pixels are read per cell, each way.
    fn copy<const TAPS: usize>(b: &Backdrop, px: Px) -> Option<Cells> {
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

    /// The cells laid on the `part` of the picture whose first pixel lies at (`x`, `y`), as many
    /// as lie under it, for the renderer to spread over it: `each` makes a pixel of one, given how
    /// far down the part it lies (physical px).
    fn piece(&self, (x, y): (i32, i32), part: Part, each: impl Fn(Rgb4, f32) -> [u8; 4]) -> Piece {
        let [left, top, w, h] = part;
        let n = |len: usize| len.div_ceil(self.side as usize);
        let at = |i: usize, len: usize| (i as f32 + 0.5) * len as f32 / n(len) as f32;
        let cols: Vec<_> = (0..n(w))
            .map(|i| self.place((x + left as i32) as f32 + at(i, w), self.x, self.w))
            .collect();
        let mut out = Vec::with_capacity(n(w) * n(h) * 4);
        for j in 0..n(h) {
            let down = at(j, h);
            let (a, b, f) = self.place((y + top as i32) as f32 + down, self.y, self.h);
            let (a, b) = (&self.px[a * self.w..], &self.px[b * self.w..]);
            for &(l, r, g) in &cols {
                let p = lerp(lerp(a[l], a[r], g), lerp(b[l], b[r], g), f);
                out.extend(each(p, down));
            }
        }
        (part, Handle::from_rgba(n(w) as u32, n(h) as u32, out))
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
    /// Worked out once per theme and kind (a dragged widget asks each frame).
    fn of(theme: &'static Theme, reading: bool) -> Tint {
        thread_local! {
            static LAST: Cell<[Option<(&'static str, Tint)>; 2]> = const { Cell::new([None; 2]) };
        }
        let mut last = LAST.get();
        if let Some((_, tint)) = last[usize::from(reading)].filter(|l| l.0 == theme.id) {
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
            least(|a| {
                reads(
                    mix(mix(under, coat, a), Color::WHITE, sheen),
                    glass,
                    reading,
                )
            })
        });
        let tint = Tint {
            steps,
            coat: bytes(coat),
        };
        last[usize::from(reading)] = Some((theme.id, tint));
        LAST.set(last);
        tint
    }

    fn on(&self, p: Rgb4) -> Rgb4 {
        let u = (brightness(p) * 64.0).clamp(0.0, 63.999);
        let i = u as usize;
        let need = self.steps[i] + (self.steps[i + 1] - self.steps[i]) * (u - i as f32);
        lerp(p, self.coat, need)
    }
}

/// A patch of `px`: its small cells, for the renderer to spread over the tray.
fn make(b: &Backdrop, px: Px, theme: &'static Theme, reading: bool) -> Option<Vec<Piece>> {
    let mut cells = match px.w * px.h > BIG {
        true => Cells::copy::<2>(b, px)?,
        false => Cells::copy::<4>(b, px)?,
    };
    let mut spare = Vec::new();
    for _ in 0..3 {
        cells.blur(BLUR, &mut spare);
    }
    let (recipe, (clear, solid)) = (Recipe::of(theme, reading), away());
    let full = bytes(deep(theme));
    let (tone, need) = (tint_of(theme), Tint::of(theme, reading));
    let tint = bytes(tone);
    // a dark glass also colours the light that comes through, a little: over white, too, each
    // theme keeps its character
    // (and its depth: charcoal lets less light through than slate, black less than both)
    let through = (2.7 * grey_of(tone)).powf(1.6).clamp(0.45, 1.0);
    let filter = |v: f32| match theme.light {
        true => recipe.bright,
        false => recipe.bright * through * (1.0 + (v / grey_of(tone) - 1.0) * 0.22),
    };
    let filter = [tone.r, tone.g, tone.b, 0.0].map(filter);
    for p in &mut cells.px {
        let grey = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
        // (each step ends in what a screen can show, as a browser's filters do)
        let vivid = p.map(|v| (grey + (v - grey) * recipe.vivid).clamp(0.0, 255.0));
        let lit = std::array::from_fn(|i| (vivid[i] * filter[i]).min(255.0));
        let own = lerp(lit, tint, recipe.tint);
        // (see-through: the blurred picture as it is)
        let mut seen = need.on(lerp(own, *p, clear));
        if clear > 0.0 {
            // (a strong colour, not yet toned down: the grey as bright asks for too little)
            seen = need.on(seen);
        }
        *p = lerp(seen, full, solid);
    }
    let piece = cells.piece((px.x, px.y), [0, 0, px.w, px.h], |p, down| {
        let sheen = recipe.sheen * (1.0 - solid) * (1.0 - down / px.h as f32 / SHEEN_TO).max(0.0);
        let [r, g, b, _] = lerp(p, [255.0; 4], sheen).map(|v| (v + 0.5) as u8);
        [r, g, b, 255]
    });
    Some(vec![piece])
}

// ---- the shadow ----

/// The room a shadow takes on each side of its tray, and how far down it lies (physical px).
fn shadow_room(s: f32) -> (usize, i32) {
    let room = (SHADOW_BLUR * s).ceil() as usize;
    (room, (SHADOW_DOWN * s).round() as i32)
}

/// The soft shadow of a tray of `px` (its size only), `shadow_room` wider on every side: round a
/// big one the four strips its patch leaves of it.
fn shadow(px: Px, shape: Shape, s: f32, theme: &Theme) -> Vec<Piece> {
    let (room, down) = shadow_room(s);
    let (w, h) = (px.w + 2 * room, px.h + 2 * room);
    // the tray's shape, small; a CSS blur of `b` is a Gaussian of `b / 2`: three boxes of radius 2
    let side = (7.0 * s).round() as usize;
    let cells = (w.div_ceil(side), h.div_ceil(side));
    // how much of a cell it covers, by how deep the cell's middle is in it
    let covers = |i: usize, j: usize| {
        let at = |i: usize, half: f32| ((i * side + side / 2) as f32 - room as f32) - half;
        let depth = shape.depth(at(i, shape.half.0), at(j, shape.half.1));
        (depth / side as f32 + 0.5).clamp(0.0, 1.0)
    };
    let mut small = Cells {
        side: side as i32,
        x: 0,
        y: 0,
        w: cells.0,
        h: cells.1,
        px: (0..cells.0 * cells.1)
            .map(|i| [covers(i % cells.0, i / cells.0), 0.0, 0.0, 0.0])
            .collect(),
    };
    let mut spare = Vec::new();
    for _ in 0..3 {
        small.blur(2, &mut spare);
    }
    let (peak, [r, g, b, _]) = match theme.light {
        true => (SHADOW.1, theme.c.text.into_rgba8()),
        false => (SHADOW.0, [0; 4]),
    };
    // (what is left of it at the picture's edge, two levels, taken off all of it: a smaller picture
    // is less to redraw while the tray is dragged, and it still ends in nothing)
    let tail = 0.5 * 0.045;
    let piece = |part: Part| {
        small.piece((0, 0), part, |p, _| {
            let a = (p[0] - tail).max(0.0) * peak * 255.0;
            [r, g, b, (a + 0.5) as u8]
        })
    };
    let round = shape.r.iter().fold(0.0f32, |a, &r| a.max(r)).ceil() as usize;
    if px.w.min(px.h) <= 2 * round + MANY {
        return vec![piece([0, 0, w, h])];
    }
    // (between its corners the tray covers the middle)
    let (top, side) = (room - down as usize + round, room + round);
    let tall = px.h - 2 * round;
    [
        [0, 0, w, top],
        [0, top, side, tall],
        [w - side, top, side, tall],
        [0, top + tall, w, h - top - tall],
    ]
    .map(piece)
    .into()
}

/// How text reads on one patch, worst place of all: its size, and the contrast of the text bare,
/// on a group, on a group under the pointer, on the chosen fill and on the keyboard's; of a link
/// (long text only, else infinite), of a dimmed label and of a red one.
#[cfg(test)]
pub type Reading = ((u32, u32), [f32; 8]);

/// The `Reading`s of the patches drawn last, from their pixels.
#[cfg(test)]
pub fn readings() -> Vec<Reading> {
    let c = &palette(current(), Pieces::Groups).c;
    let of = |rgba: &[u8], reading: bool| {
        let mut worst = [f32::INFINITY; 8];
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
                over(super::tile::focus(), group),
            ];
            for (i, (w, ground)) in worst.iter_mut().zip(grounds).enumerate() {
                let quiet = if i >= 3 { c.text } else { c.text_sub };
                *w = (w.min(contrast(over(quiet, ground), ground))).min(contrast(c.text, ground));
            }
            let ink = |ink: Color, on: Color| contrast(over(ink, on), on);
            let dimmed = Color {
                a: 0.38,
                ..c.text_sub
            };
            let danger = super::tokens::fixed::DANGER;
            if reading {
                worst[5] = worst[5].min(ink(link(), tray));
            }
            worst[6] = worst[6].min(ink(dimmed, tray)).min(ink(dimmed, group));
            worst[7] = worst[7].min(ink(danger, tray));
        }
        worst
    };
    themes::scoped(palette(current(), Pieces::Groups), || {
        KEPT.with(|k| {
            (k.borrow().iter())
                .filter_map(|k| match &k.key {
                    Key::Patch(key) => {
                        let read = k.pieces.iter().map(|(_, picture)| match picture {
                            Handle::Rgba { pixels, .. } => of(pixels, key.reading),
                            _ => unreachable!(),
                        });
                        let read = read.fold([f32::INFINITY; 8], |a, b| {
                            std::array::from_fn(|i| a[i].min(b[i]))
                        });
                        Some(((key.px.w as u32, key.px.h as u32), read))
                    }
                    _ => None,
                })
                .collect()
        })
    })
}

#[cfg(test)]
thread_local! {
    static PATCHES: Cell<usize> = const { Cell::new(0) };
}

/// Tests: the patches this thread has blurred so far.
#[cfg(test)]
pub fn patches_made() -> usize {
    PATCHES.get()
}

/// How many pictures (patches, shadows) this thread has made.
#[cfg(test)]
pub fn made() -> usize {
    MADE.get()
}

/// Makes the patch of a pill-shaped tray at `bounds` (the timings).
#[cfg(test)]
pub fn patch_for_timing(b: &Backdrop, bounds: Rectangle) -> usize {
    let px = Px::of(bounds, b.scale).unwrap();
    make(b, px, current(), false).map_or(0, |p| p.len())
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
    const SOLIDS: [u8; 5] = [0, 25, SOLID_OWN, 75, 100];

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
        placed(b, x, tray)
    }

    fn placed<'a>(b: &Backdrop, x: f32, tray: surface::Tray<'a, ()>) -> Element<'a, ()> {
        let tray = iced::widget::pin(tray).position(Point::new(x, 40.0));
        behind(b.clone(), tray.into())
    }

    fn at(px: &[u8], x: usize, y: usize) -> [u8; 3] {
        std::array::from_fn(|i| px[(y * W as usize + x) * 4 + i])
    }

    /// Every text reads at 4.5:1 on glass over the worst pictures, in every theme: bare, on a
    /// group, under the pointer, on the chosen fill and the keyboard's; a link in long text.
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
        for (theme, solid) in THEMES.into_iter().flat_map(|t| SOLIDS.map(|s| (t, s))) {
            themes::set(theme);
            set_solid(solid);
            for (i, b) in pictures.iter().enumerate() {
                for reading in [false, true] {
                    forget();
                    let empty = iced::widget::Space::new().width(240).height(60);
                    let tray = surface::tray(false, radius::FULL, Join::None, empty);
                    let tray = if reading { tray.reading() } else { tray };
                    let _ = shot::render(placed(b, 60.0, tray), W, H);
                    let read = readings();
                    assert_eq!(read.len(), 1, "one patch");
                    let worst = read[0].1[..6].iter().copied().fold(f32::MAX, f32::min);
                    assert!(worst >= 4.5, "{} {solid} % picture {i}: {read:?}", theme.id);
                    println!("{} {i} {reading} {:.2?}", theme.id, read[0].1);
                }
            }
        }
        set(None);
        set_solid(SOLID_OWN);
        themes::set(&SAPPHIRE);
    }

    /// The scale does what it says: less of the picture shows with every step (where the text needs
    /// no help), nothing of it at 100.
    #[test]
    fn the_scale_goes_from_see_through_to_solid() {
        set(Some(Pieces::Groups));
        for theme in THEMES {
            themes::set(theme);
            let shows = SOLIDS.map(|solid| {
                set_solid(solid);
                let grey = |v: u8| {
                    let b = backdrop(|_, _| [v; 3]);
                    f32::from(at(&shot::render(bar(&b, 60.0), W, H), 180, 88)[1])
                };
                match theme.light {
                    true => grey(240) - grey(190),
                    false => grey(70) - grey(20),
                }
            });
            println!("{} {shows:?}", theme.id);
            assert!(
                shows.windows(2).all(|w| w[0] >= w[1]),
                "{} {shows:?}",
                theme.id
            );
            assert!(
                shows[0] > shows[2] && shows[4] == 0.0,
                "{} {shows:?}",
                theme.id
            );
        }
        set(None);
        set_solid(SOLID_OWN);
        themes::set(&SAPPHIRE);
    }

    /// Over other apps too, a layer on another shows nothing of it, whichever kind it is: the same
    /// pixels as with nothing below, still see-through (owner, 2026-12-30: the chat's drawer).
    #[test]
    fn a_layer_over_other_apps_hides_the_one_below() {
        use super::super::surface::{Material, hanging, surface};
        use iced::widget::{Space, container, pin, stack};
        set_system(|| true);
        set(Some(Pieces::Groups));
        for theme in THEMES {
            themes::set(theme);
            for kind in 0..6 {
                let shown = |below: Color| {
                    let widget: Element<'_, ()> = over_system(|| {
                        let full = || Space::new().width(200).height(120);
                        let filled = move |_: &iced::Theme| container::background(below);
                        let content = container(full()).style(filled);
                        let small = || Space::new().width(100).height(60);
                        let layer: Element<'_, ()> = match kind {
                            0 => surface::tray(false, 12.0, Join::None, small()).into(),
                            1 => hanging(Material::Tray, 12.0, small()).reading().into(),
                            2 => hanging(Material::Menu, 12.0, small()).into(),
                            3 => hanging(Material::Widget, 12.0, small()).into(),
                            4 => surface(Material::Menu, 12.0, small()).into(),
                            _ => surface(Material::Widget, 12.0, small()).into(),
                        };
                        let layers = stack![content, pin(layer).x(20).y(20)];
                        // on its tray, as a drawer in a panel
                        surface::tray(false, 12.0, Join::None, layers).into()
                    });
                    let px = shot::render(widget, W, H);
                    let at = ((50 * W + 70) * 4) as usize;
                    <[u8; 4]>::try_from(&px[at..at + 4]).unwrap()
                };
                let (white, red) = (shown(Color::WHITE), shown(Color::from_rgb8(255, 0, 0)));
                assert_eq!(white, red, "{} {kind}", theme.id);
            }
        }
    }

    /// Over other apps: whatever is behind, the texts and the words in the accent read at 4.5:1 in
    /// every theme; the tray says where it is and how round, for the blur; and it is opaque as soon
    /// as the system blurs no more, though built as glass.
    #[test]
    fn a_widget_over_other_apps_reads_and_is_never_bare() {
        thread_local!(static BLURS: Cell<bool> = const { Cell::new(true) });
        set_system(|| BLURS.get());
        set(Some(Pieces::Groups));
        for (theme, solid) in THEMES.into_iter().flat_map(|t| SOLIDS.map(|s| (t, s))) {
            BLURS.set(true);
            themes::set(theme);
            set_solid(solid);
            let build = || {
                let empty = iced::widget::Space::new().width(200).height(40);
                surface::tray(false, 30.0, Join::None, empty).into()
            };
            let widget: Element<'_, ()> = over_system(build);
            let _ = shot::render(widget, W, H);
            let (size, drawn) = trays();
            assert_eq!(size, Size::new(W as f32, H as f32));
            assert_eq!(drawn.len(), 1);
            let (at, radius) = drawn[0];
            assert!(radius > 0.0 && radius <= at.height / 2.0, "{radius} {at:?}");

            let glass = palette(theme, Pieces::Groups);
            let (coat, word) = themes::scoped(glass, || (coat(glass), word()));
            assert_eq!(coat.a == 1.0, solid == 100);
            let mut worst = (f32::MAX, f32::MAX);
            for behind in [Color::WHITE, Color::BLACK, Color::from_rgb8(255, 230, 0)] {
                for ground in grounds(over(coat, behind), glass) {
                    let sub = contrast(over(glass.c.text_sub, ground), ground);
                    worst.0 = worst.0.min(sub).min(contrast(glass.c.text, ground));
                    worst.1 = worst.1.min(contrast(word, ground));
                }
            }
            println!(
                "{} {solid} text {:.2} word {:.2}",
                theme.id, worst.0, worst.1
            );
            assert!(
                worst.0 >= 4.5 && worst.1 >= 4.5,
                "{} {solid} {worst:?}",
                theme.id
            );

            BLURS.set(false);
            assert_eq!(themes::scoped(glass, || super::coat(glass).a), 1.0);
        }
        set_solid(SOLID_OWN);
    }

    /// The keyboard's fill is told from rest, chosen, hover and "on" in every theme.
    #[test]
    fn focus_is_told_apart_on_glass() {
        use super::super::tile;
        for theme in THEMES {
            themes::scoped(palette(theme, Pieces::Groups), || {
                let accent = current().c.accent;
                let read = contrast(themes::on(accent), tile::focus_on(accent));
                assert!(read >= 4.5, "{} call to action: {read}", theme.id);
            });
            let greys = match theme.light {
                true => [0.7f32, 0.85, 1.0],
                false => [0.05, 0.25, 0.45],
            };
            themes::scoped(palette(theme, Pieces::Groups), || {
                for grey in greys {
                    let ground = over(current().c.widget, Color::from_rgb(grey, grey, grey));
                    let on = |fill: Color| {
                        let [r, g, b, _] = over(fill, ground).into_rgba8();
                        [r, g, b]
                    };
                    let others = [
                        ("rest", Color::TRANSPARENT),
                        ("chosen", tile::chosen()),
                        ("hover", tile::hover()),
                        ("on", tile::tint()),
                    ];
                    for (name, other) in others {
                        let d = apart(on(tile::focus()), on(other));
                        assert!(d >= 4.5, "{} over {grey}: {name} is {d} away", theme.id);
                    }
                }
            });
        }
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
                    assert!(d >= 4.8, "over {grey}: {one} {a:?} and {other} {b:?}: {d}");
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
                    .map(|k| k.pieces[0].1.id())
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
