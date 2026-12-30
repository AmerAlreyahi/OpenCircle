//! A floating card (the design's `.as-card` on `.oc-widget`: the update card,
//! later the model download and error cards): a heading (an accent icon and
//! a 16 px title; pressing it drags the window), a body that scrolls when it
//! is long, and an actions row (a call to action's height). Fills its window,
//! padding 22; `height` sizes the window to its body (`.as-card` grows with
//! its content).
//!
//! The result card on the overlay (Search, Text, Ask AI, Translate, Song) is
//! the same `.as-card` floating over the frozen frame (`card`): where it goes,
//! how a drag moves or resizes it, the room it leaves free, and its frame. One
//! place, so every card floats, opens and moves the same way.
use iced::widget::{Space, column, container, mouse_area, opaque, pin, stack};
use iced::{Border, Center, Element, Fill, Length, Point, Rectangle, Size, Vector, mouse};

use super::icon::{Icon, icon};
use super::surface::{Material, hanging};
use super::text::text;
use super::themes::c;
use super::tokens::Role;

const PAD: f32 = 22.0;
/// Under the heading, above the actions (`.as-heading` 14, `.as-actions` 18).
const UNDER_HEADING: f32 = 14.0;
const ABOVE_ACTIONS: f32 = 18.0;
/// The AI chat's log to its composer: close, the composer is its own box
/// (owner, 2026-10-29).
const ABOVE_COMPOSER: f32 = 8.0;
/// The AI chat's own room (owner 2026-12-28): 12 px round the card, its header
/// and log 4 px further in at the start (10 px at the end), 10 px under the header.
const CHAT_PAD: f32 = 12.0;
const CHAT_IN: f32 = 4.0;
const CHAT_HEAD_END: f32 = 10.0;
const CHAT_UNDER_HEADING: f32 = 10.0;
/// From the chat card's edge to its log's words.
pub const CHAT_SIDE: f32 = CHAT_PAD + CHAT_IN;
const ICON: f32 = 20.0;
/// The heading row (the 20 px icon, the 16 px title).
const HEADING: f32 = 24.0;
const ICON_GAP: f32 = 10.0;
/// Between the window's edge and the card's content (`body` wraps at the
/// window's width less twice this).
pub const PADDING: f32 = PAD;

/// The card's height for a body `body` px tall, at most `max` (then the body scrolls).
pub fn height(body: f32, max: f32) -> f32 {
    let chrome = 2.0 * PAD + HEADING + UNDER_HEADING + ABOVE_ACTIONS + super::tokens::size::CTA_H;
    (chrome + body).ceil().min(max)
}

/// The card with corners of `radius` (the window's cut); `aside`: a muted note
/// at the heading's end ("Updated just now").
pub fn frame<'a, Message: Clone + 'a>(
    glyph: Icon,
    title: &'a str,
    aside: Option<&'a str>,
    body: impl Into<Element<'a, Message>>,
    actions: impl Into<Element<'a, Message>>,
    radius: f32,
    on_drag: Message,
) -> Element<'a, Message> {
    let heading = super::dir::row(
        [
            Some(icon(glyph, ICON).color(c().accent).into()),
            Some(
                container(text(Role::PAGE_TITLE, title))
                    .width(Fill)
                    .align_x(super::dir::start())
                    .into(),
            ),
            aside.map(|a| super::text::muted(Role::ROW_DESC, a).into()),
        ]
        .into_iter()
        .flatten(),
    )
    .spacing(ICON_GAP)
    .height(HEADING)
    .align_y(Center);
    let heading = mouse_area(container(heading).width(Fill).padding(iced::Padding {
        bottom: UNDER_HEADING,
        ..iced::Padding::ZERO
    }))
    .on_press(on_drag); // mouse only: drags the panel
    let body = super::scroll::scroll(body).height(Fill);
    let actions = container(actions).padding(iced::Padding {
        top: ABOVE_ACTIONS,
        ..iced::Padding::ZERO
    });
    hanging(Material::Tray, radius, column![heading, body, actions])
        .reading()
        .padding(PAD)
        .width(Fill)
        .height(Fill)
        .into()
}

/// Distance to the screen edges, the side card's least width, the smallest
/// a resize makes it, and below which width (or on a portrait screen) it
/// floats at the bottom instead.
pub const GAP: f32 = 20.0;
pub const SIDE_WIDTH: f32 = 420.0;
/// The side card's share of the screen width; the bottom card's width and
/// least height.
const SHARE: f32 = 0.4;
const BOTTOM_WIDTH: f32 = 640.0;
const BOTTOM_MIN: f32 = 260.0;
/// How far a card may overlap the selection before it opens on the other side.
const COVER_SLACK: f32 = 8.0;
pub const MIN: Size = Size::new(320.0, 220.0);
pub const NARROW: f32 = 900.0;
/// The resize strip along the inner edge, and its grip.
const EDGE: f32 = 10.0;
const GRIP: f32 = 40.0;
const GRIP_GIRTH: f32 = 4.0;
/// The result card's corners (`.as-card`).
pub const CARD_RADIUS: f32 = super::tokens::radius::DRAWER;
/// Its top row: the heading (and the AI chat's "+ New").
const TOP: f32 = super::tokens::size::ICON_BUTTON;

/// What a press on the card's frame does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drag {
    /// The heading: move it.
    Move,
    /// The inner edge: resize it.
    Resize,
}

/// What the card's frame reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Grab(Drag),
    /// The pointer is over the inner edge (its grip shows) or left it.
    Hover(bool),
    /// Double-click on the inner edge: back to the default place and size.
    Reset,
    /// The logo was pressed (`Header::menu`: the AI chat's drawer).
    Menu,
}

/// The card's edge facing the rest of the screen (the one that resizes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
}

/// Narrow or portrait: the card floats at the bottom.
fn bottom(screen: Size) -> bool {
    screen.width < NARROW || screen.height > screen.width
}

/// Where the card goes on a `screen`-sized overlay (logical px): where the
/// user holds it (`user`, kept on screen), else full height on the right, on
/// the left when the right would cover the `selection` and the left would
/// not; on a narrow / portrait screen at the bottom.
pub fn place(screen: Size, selection: Option<Rectangle>, user: Option<Rectangle>) -> Rectangle {
    let inner = Size::new(
        (screen.width - 2.0 * GAP).max(0.0),
        (screen.height - 2.0 * GAP).max(0.0),
    );
    if let Some(r) = user {
        let size = Size::new(
            r.width.clamp(MIN.width.min(inner.width), inner.width),
            r.height.clamp(MIN.height.min(inner.height), inner.height),
        );
        return keep_on(Rectangle::new(r.position(), size), screen);
    }
    if bottom(screen) {
        let width = inner.width.min(BOTTOM_WIDTH);
        let height = (screen.height / 2.0).max(BOTTOM_MIN).min(inner.height);
        let at = Point::new((screen.width - width) / 2.0, screen.height - GAP - height);
        return Rectangle::new(at, Size::new(width, height));
    }
    let width = (screen.width * SHARE).max(SIDE_WIDTH).min(inner.width);
    let size = Size::new(width, inner.height);
    let right = Rectangle::new(Point::new(screen.width - GAP - width, GAP), size);
    let left = Rectangle::new(Point::new(GAP, GAP), size);
    let covers = |card: Rectangle| {
        selection.is_some_and(|s| {
            let overlap = (card.x + card.width).min(s.x + s.width) - card.x.max(s.x);
            overlap > COVER_SLACK
        })
    };
    if covers(right) && !covers(left) {
        left
    } else {
        right
    }
}

/// Which edge of the card `at` resizes it: the one facing the screen's middle.
pub fn side(at: Rectangle, screen: Size) -> Side {
    if bottom(screen) {
        Side::Top
    } else if at.center_x() > screen.width / 2.0 {
        Side::Left
    } else {
        Side::Right
    }
}

/// `r` moved, or resized by its inner edge, by `by`; kept on the screen and
/// at least `MIN` big.
pub fn drag(r: Rectangle, how: Drag, by: Vector, screen: Size) -> Rectangle {
    if how == Drag::Move {
        return keep_on(r + by, screen);
    }
    let (x0, y0) = (r.x, r.y);
    let (x1, y1) = (r.x + r.width, r.y + r.height);
    let (x0, x1, y0) = match side(r, screen) {
        Side::Left => ((x0 + by.x).clamp(GAP, x1 - MIN.width), x1, y0),
        Side::Right => (
            x0,
            (x1 + by.x).clamp(x0 + MIN.width, screen.width - GAP),
            y0,
        ),
        Side::Top => (x0, x1, (y0 + by.y).clamp(GAP, y1 - MIN.height)),
    };
    Rectangle::new(Point::new(x0, y0), Size::new(x1 - x0, y1 - y0))
}

/// `r` moved inside the screen, `GAP` from its edges where it fits.
fn keep_on(r: Rectangle, screen: Size) -> Rectangle {
    let x = r.x.min(screen.width - GAP - r.width).max(GAP);
    let y = r.y.min(screen.height - GAP - r.height).max(GAP);
    Rectangle::new(Point::new(x, y), r.size())
}

/// The AI chat's card (`#widgetAiContainer`): `width` wide (the user's,
/// by its inner edge), else 35 % of the screen (340..640 px), never past the
/// screen; 95 % of the height above the taskbar (`taskbar` px at the bottom),
/// 16 px from the `side` (left or right; `Top` counts as right) and 14 px from
/// the top. A drag moves it, and where it is let go it docks (`widget::dock::nearest_side`).
pub fn docked(screen: Size, side: Side, taskbar: f32, width: Option<f32>) -> Rectangle {
    const SHARE: f32 = 0.35;
    const WIDE: (f32, f32) = (340.0, 640.0);
    const TALL: f32 = 0.95;
    const SIDE_GAP: f32 = 16.0;
    const TOP_GAP: f32 = 14.0;
    let room = (screen.width - 2.0 * SIDE_GAP).max(0.0);
    let width = width
        .unwrap_or((screen.width * SHARE).clamp(WIDE.0, WIDE.1))
        .max(WIDE.0)
        .min(room);
    let height = ((screen.height - taskbar) * TALL).min(screen.height - TOP_GAP);
    let x = match side {
        Side::Left => SIDE_GAP,
        _ => screen.width - SIDE_GAP - width,
    };
    Rectangle::new(Point::new(x, TOP_GAP), Size::new(width, height.max(0.0)))
}

/// The part of the screen the card at `at` leaves free (with `GAP` to it):
/// beside it, or above a card at the bottom. Floating bars and pills go there.
pub fn free(screen: Size, at: Option<Rectangle>) -> Rectangle {
    let all = Rectangle::with_size(screen);
    let Some(at) = at else { return all };
    match side(at, screen) {
        Side::Left => Rectangle::new(
            Point::ORIGIN,
            Size::new((at.x - GAP).max(0.0), screen.height),
        ),
        Side::Right => {
            let x = (at.x + at.width + GAP).min(screen.width);
            Rectangle::new(
                Point::new(x, 0.0),
                Size::new(screen.width - x, screen.height),
            )
        }
        Side::Top => Rectangle::new(
            Point::ORIGIN,
            Size::new(screen.width, (at.y - GAP).max(0.0)),
        ),
    }
}

/// The card's heading: the action's glyph (accent, 20 px) or, for AI, the
/// OpenCircle `logo` in its place, its name (`PAGE_TITLE`), and an optional
/// pill (the AI model).
pub struct Header<'a> {
    pub glyph: char,
    /// AI cards: the logo instead of the glyph (never a generic AI glyph).
    pub logo: Option<iced::widget::image::Handle>,
    pub title: &'a str,
    pub chip: Option<&'a str>,
    /// The logo is a button (`Event::Menu`): the AI chat's drawer.
    pub menu: bool,
    /// Picked up and dragged: the widget's accent edge (`Material::Held`,
    /// the solid stand-in for the design's dragging ring).
    pub held: bool,
    /// A card filling its own window (the AI chat's): the side of that window
    /// its inner edge is on, where the screen holds it (`None`: no edge).
    pub edge: Option<Side>,
}

/// The result card at `at` on a `screen` (`.as-card`: the widget surface,
/// radius 18, 22 px in): `header` (pressing it moves the card), `ends` at
/// its end (the AI chat's "+ New"; there is no close button: Esc or a click
/// outside closes it), `body`, and
/// `footer` 18 px under it (`.as-actions`). The inner edge resizes it: its
/// grip shows while `hover`; a double-click there resets the card. Over
/// our own picture it is glass (`glass`), elsewhere solid and without a
/// shadow. Presses never reach the canvas below.
#[allow(clippy::too_many_arguments)]
pub fn chat_frame<'a, Message: Clone + 'a>(
    header: Header<'a>,
    ends: Option<Element<'a, Message>>,
    body: impl Into<Element<'a, Message>>,
    footer: Option<Element<'a, Message>>,
    at: Rectangle,
    screen: Size,
    hover: bool,
    on: impl Fn(Event) -> Message,
) -> Element<'a, Message> {
    let glyph: Element<'a, Message> = match header.logo {
        Some(logo) if header.menu => mouse_area(iced::widget::image(logo).width(ICON).height(ICON))
            .on_press(on(Event::Menu)) // mouse only: the chat logo menu (the chat window, not in a Tab scope)
            .interaction(mouse::Interaction::Pointer)
            .into(),
        Some(logo) => iced::widget::image(logo).width(ICON).height(ICON).into(),
        None => iced::widget::text(header.glyph)
            .font(super::icon::FONT)
            .size(ICON)
            .color(c().accent)
            .into(),
    };
    let heading = crate::dir_row![glyph, text(Role::PAGE_TITLE, header.title)];
    let heading = match header.chip {
        Some(chip) => heading.push(super::chip::pill(chip, false, None)),
        None => heading,
    }
    .spacing(ICON_GAP)
    .align_y(Center);
    let heading = mouse_area(
        container(heading)
            .width(Fill)
            .center_y(TOP)
            .align_x(super::dir::start()),
    )
    .on_press(on(Event::Grab(Drag::Move))) // mouse only: drags the panel
    .interaction(mouse::Interaction::Grab);
    let top = match ends {
        Some(ends) => crate::dir_row![heading, ends],
        None => crate::dir_row![heading],
    }
    .align_y(Center);
    // (the chat is the card with the drawer menu)
    let chat = header.menu;
    // `start` more room at the side the text starts, `end` at the other
    let sides = |start: f32, end: f32| {
        let (left, right) = match super::dir::rtl() {
            true => (end, start),
            false => (start, end),
        };
        iced::Padding {
            left,
            right,
            ..iced::Padding::ZERO
        }
    };
    let body = container(body).height(Fill);
    let (top, body, under) = match chat {
        true => (
            container(top).padding(sides(CHAT_IN, CHAT_HEAD_END - CHAT_PAD)),
            body.padding(sides(CHAT_IN, CHAT_IN)),
            CHAT_UNDER_HEADING,
        ),
        false => (container(top), body, UNDER_HEADING),
    };
    let mut parts = column![top, body].spacing(under);
    if let Some(footer) = footer {
        let above = match chat {
            true => ABOVE_COMPOSER,
            false => ABOVE_ACTIONS,
        };
        parts = column![parts.height(Fill), footer].spacing(above);
    }
    let material = match header.held {
        true => Material::TrayHeld,
        false => Material::Tray,
    };
    let card = hanging(material, CARD_RADIUS, parts)
        .reading()
        .padding(if chat { CHAT_PAD } else { PAD })
        .width(at.width)
        .height(at.height);
    // the inner edge: a thin strip, its grip only while hovered (a card
    // filling its own window: the side its owner says, W52)
    let own = at.size() == screen;
    let side = match own {
        true => header.edge,
        false => Some(side(at, screen)),
    };
    let side = side.unwrap_or(Side::Left);
    let (strip, grip, cursor, place) = match side {
        Side::Left | Side::Right => (
            Size::new(EDGE, at.height - 2.0 * CARD_RADIUS),
            Size::new(GRIP_GIRTH, GRIP),
            mouse::Interaction::ResizingHorizontally,
            match side {
                Side::Left => Point::new(0.0, CARD_RADIUS),
                _ => Point::new(at.width - EDGE, CARD_RADIUS),
            },
        ),
        Side::Top => (
            Size::new(at.width - 2.0 * CARD_RADIUS, EDGE),
            Size::new(GRIP, GRIP_GIRTH),
            mouse::Interaction::ResizingVertically,
            Point::new(CARD_RADIUS, 0.0),
        ),
    };
    let grip: Element<'a, Message> = match hover {
        true => container(Space::new().width(grip.width).height(grip.height))
            .style(|_| container::Style {
                background: Some(c().text_muted.into()),
                border: Border::default().rounded(GRIP_GIRTH / 2.0),
                ..container::Style::default()
            })
            .into(),
        false => Space::new().into(),
    };
    let edge = mouse_area(
        container(grip)
            .center_x(Length::Fixed(strip.width))
            .center_y(Length::Fixed(strip.height)),
    )
    .on_press(on(Event::Grab(Drag::Resize))) // mouse only: resizes the panel
    .on_double_click(on(Event::Reset))
    .on_enter(on(Event::Hover(true)))
    .on_exit(on(Event::Hover(false)))
    .interaction(cursor);
    // In layers of its own bounds (an empty first child: a stack draws the
    // rest in layers clipped to its container): dragged, the card redraws as
    // its old and new place, not as each of its parts.
    // a card filling a window of its own has an edge only where it is told
    let edge = (!own || header.edge.is_some()).then(|| pin(edge).position(place));
    let layers = stack![Space::new(), opaque(card)]
        .push(edge)
        .width(at.width)
        .height(at.height);
    let layers = container(layers).width(at.width).height(at.height);
    // (glass lets its soft shadow out)
    let layers = layers.clip(own || !super::glass::wanted());
    pin(layers).position(at.position()).into()
}

/// The slide-over drawer on the card at `at` (the AI chat's "Workspace"): the
/// widget surface, `DRAWER_SHARE` of the card wide, inset `DRAWER_INSET` from
/// its left, top and bottom edges, `content` padded in it. Presses stay on it.
pub fn drawer<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    at: Rectangle,
) -> Element<'a, Message> {
    let size = Size::new(
        drawer_room(at) + 2.0 * DRAWER_PAD,
        (at.height - 2.0 * DRAWER_INSET).max(0.0),
    );
    let panel = hanging(Material::Tray, CARD_RADIUS, content)
        .reading()
        .padding(DRAWER_PAD)
        .width(size.width)
        .height(size.height);
    // slides over from the side the text starts
    let x = match super::dir::rtl() {
        true => at.width - DRAWER_INSET - size.width,
        false => DRAWER_INSET,
    };
    pin(opaque(panel))
        .position(at.position() + Vector::new(x, DRAWER_INSET))
        .into()
}

/// How wide the drawer's content is on the card at `at` (inside its padding).
pub fn drawer_room(at: Rectangle) -> f32 {
    let width = (at.width * DRAWER_SHARE).max(MIN.width.min(at.width) - 2.0 * DRAWER_INSET);
    (width - 2.0 * DRAWER_PAD).max(0.0)
}

/// The drawer's share of the card's width, its inset and padding (the design's).
const DRAWER_SHARE: f32 = 0.75;
const DRAWER_INSET: f32 = 8.0;
const DRAWER_PAD: f32 = 14.0;

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Size = Size::new(1920.0, 1080.0);

    fn inside(r: Rectangle, screen: Size) -> bool {
        r.x >= GAP - 0.01
            && r.y >= GAP - 0.01
            && r.x + r.width <= screen.width - GAP + 0.01
            && r.y + r.height <= screen.height - GAP + 0.01
    }

    fn sel(x: f32) -> Option<Rectangle> {
        Some(Rectangle::new(
            Point::new(x, 300.0),
            Size::new(200.0, 100.0),
        ))
    }

    #[test]
    fn it_floats_on_the_users_side_unless_it_would_cover_the_selection() {
        // the default side (right), 40 % wide, inset all round
        let r = place(SCREEN, sel(200.0), None);
        assert_eq!(r.width, 768.0);
        assert_eq!(r.x, SCREEN.width - GAP - 768.0);
        assert_eq!((r.y, r.height), (GAP, SCREEN.height - 2.0 * GAP));
        assert!(inside(r, SCREEN));
        assert_eq!(side(r, SCREEN), Side::Left, "it resizes by its inner edge");
        // right of the middle but clear of the card: still right (as Google's card)
        assert_eq!(place(SCREEN, sel(860.0), None).x, r.x);
        // under the card: the other side, for this one only
        assert_eq!(place(SCREEN, sel(1100.0), None).x, GAP);
        assert_eq!(place(SCREEN, sel(1500.0), None).x, GAP);
        assert_eq!(side(place(SCREEN, sel(1500.0), None), SCREEN), Side::Right);
        // a small screen: at least SIDE_WIDTH wide
        let small = Size::new(1000.0, 700.0);
        assert_eq!(place(small, None, None).width, SIDE_WIDTH);
    }

    #[test]
    fn narrow_or_portrait_screens_get_a_card_at_the_bottom() {
        for screen in [
            Size::new(600.0, 1000.0),
            Size::new(1080.0, 1920.0),
            Size::new(800.0, 400.0),
            Size::new(300.0, 200.0),
        ] {
            let r = place(screen, sel(100.0), None);
            assert!(inside(r, screen), "{screen:?} -> {r:?}");
            assert!((r.y + r.height - (screen.height - GAP)).abs() < 0.01);
            assert!((r.center_x() - screen.width / 2.0).abs() < 0.01, "centred");
            assert!(r.width <= 640.0);
            assert_eq!(side(r, screen), Side::Top);
        }
    }

    #[test]
    fn a_moved_or_resized_card_stays_where_put_and_on_screen() {
        let r = place(SCREEN, None, None); // right side: resizes by its left edge
        let moved = drag(r, Drag::Move, Vector::new(-300.0, -10.0), SCREEN);
        assert!(inside(moved, SCREEN));
        assert_eq!(place(SCREEN, sel(1500.0), Some(moved)), moved, "remembered");
        let far = drag(r, Drag::Move, Vector::new(5000.0, 5000.0), SCREEN);
        assert!(inside(far, SCREEN), "{far:?}");
        // the left edge out: wider, the right edge stays
        let wider = drag(r, Drag::Resize, Vector::new(-100.0, 0.0), SCREEN);
        assert_eq!((wider.x, wider.width), (r.x - 100.0, r.width + 100.0));
        assert_eq!(wider.x + wider.width, r.x + r.width);
        // never under MIN, never past the screen
        let thin = drag(r, Drag::Resize, Vector::new(5000.0, 0.0), SCREEN);
        assert_eq!(thin.width, MIN.width);
        let huge = drag(r, Drag::Resize, Vector::new(-5000.0, 0.0), SCREEN);
        assert!(inside(huge, SCREEN), "{huge:?}");
        // a card on the left grows by its right edge; one at the bottom by its top
        let left = place(SCREEN, sel(1500.0), None);
        let grown = drag(left, Drag::Resize, Vector::new(50.0, 0.0), SCREEN);
        assert_eq!((grown.x, grown.width), (left.x, left.width + 50.0));
        let phone = Size::new(600.0, 1000.0);
        let b = place(phone, None, None);
        let taller = drag(b, Drag::Resize, Vector::new(0.0, -100.0), phone);
        assert_eq!((taller.y, taller.height), (b.y - 100.0, b.height + 100.0));
        // a remembered card on a smaller screen shrinks to fit
        let small_screen = Size::new(1280.0, 600.0);
        let fit = place(small_screen, None, Some(huge));
        assert!(inside(fit, small_screen), "{fit:?}");
    }

    #[test]
    fn the_chat_docks_left_or_right_at_the_designs_size() {
        // 1920: 35 % = 672, capped at 640; 95 % of the height over a 48 px taskbar
        let right = docked(SCREEN, Side::Right, 48.0, None);
        assert_eq!(right.size(), Size::new(640.0, (1080.0 - 48.0) * 0.95));
        assert_eq!((right.x + right.width, right.y), (1920.0 - 16.0, 14.0));
        let left = docked(SCREEN, Side::Left, 48.0, None);
        assert_eq!((left.x, left.width), (16.0, 640.0));
        // 1440: 504 wide (the design's measure); a small screen: 340, inside it
        assert_eq!(
            docked(Size::new(1440.0, 900.0), Side::Left, 48.0, None).width,
            504.0
        );
        assert_eq!(
            docked(Size::new(800.0, 600.0), Side::Left, 0.0, None).width,
            340.0
        );
        let tiny = docked(Size::new(300.0, 200.0), Side::Right, 0.0, None);
        assert!(tiny.x >= 0.0 && tiny.y + tiny.height <= 200.0, "{tiny:?}");
        // the user's width, kept 340 wide and inside the screen
        let wide = docked(SCREEN, Side::Right, 48.0, Some(900.0));
        assert_eq!((wide.width, wide.x + wide.width), (900.0, 1920.0 - 16.0));
        assert_eq!(docked(SCREEN, Side::Left, 48.0, Some(10.0)).width, 340.0);
        assert_eq!(
            docked(SCREEN, Side::Left, 48.0, Some(5000.0)).width,
            1920.0 - 32.0
        );
    }

    #[test]
    fn the_free_part_is_beside_or_above_the_card() {
        assert_eq!(free(SCREEN, None), Rectangle::with_size(SCREEN));
        let right = place(SCREEN, sel(200.0), None);
        let f = free(SCREEN, Some(right));
        assert_eq!((f.x, f.width), (0.0, right.x - GAP));
        assert!(f.intersection(&right).is_none());
        let left = place(SCREEN, sel(1500.0), None);
        let f = free(SCREEN, Some(left));
        assert_eq!(f.x, left.x + left.width + GAP);
        assert!(f.intersection(&left).is_none());
        let phone = Size::new(600.0, 1000.0);
        let b = place(phone, None, None);
        let f = free(phone, Some(b));
        assert_eq!(f.height, b.y - GAP);
    }
}
