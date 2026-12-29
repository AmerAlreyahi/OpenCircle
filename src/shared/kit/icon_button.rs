//! `icon_button(glyph, state, on_press)`: `.oc-icon-btn`, 34x34, a 16 px glyph in
//! `text_sub`; its states are the kit tile's ([`tile::plain`]). Round in every floating bar;
//! `square` (the group's radius less the room) in a rectangular place. Pressed draws a 2 px
//! inset edge (no scale on the CPU renderer). Every state keeps the same layout.
use super::scale::{half, len};
use iced::widget::{button, container, text};
use iced::{Element, Fill};

use super::button::faded;
use super::icon::FONT;
use super::themes::c;
use super::tile;
use super::tokens::{radius, size, widget_e};

/// What the button shows besides hover and press.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct State {
    /// The one chosen (a tool, Live translate running).
    pub active: bool,
    /// Tab put the keyboard focus on it.
    pub focused: bool,
}

pub fn icon_button<'a, Message: Clone + 'a>(
    glyph: char,
    state: State,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    made(glyph_text(glyph), Look::ROUND, state, on_press)
}

/// The same button in a rectangular place (the Studio's rail, bar and panels, a card's x).
pub fn square<'a, Message: Clone + 'a>(
    glyph: char,
    state: State,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    made(glyph_text(glyph), Look::SQUARE, state, on_press)
}

/// A square button around a picture (a recent capture): no `on_press` = dimmed.
pub fn option<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    state: State,
    on_press: impl Into<Option<Message>>,
) -> Element<'a, Message> {
    made(content, Look::SQUARE, state, on_press.into())
}

/// `icon_button` around custom content (e.g. the OpenCircle logo).
pub fn round_option<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    state: State,
    on_press: impl Into<Option<Message>>,
) -> Element<'a, Message> {
    made(content, Look::ROUND, state, on_press.into())
}

/// The round button whose active state is "on" (`accent_soft` + `accent`): Translate
/// Original/Glossary, bar Live, Chat Pin, a live pin's click-through.
pub fn pill_icon<'a, Message: Clone + 'a>(
    glyph: char,
    state: State,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    made(
        glyph_text(glyph),
        Look {
            accent: true,
            ..Look::ROUND
        },
        state,
        on_press,
    )
}

/// Style E quiet close button (`.qx`): 28x28 round, `text_muted` at rest,
/// `hover` + `text` under the cursor, `accent_soft` when keyboard-focused.
pub fn quiet_close<'a, Message: Clone + 'a>(
    focused: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    quiet_close_sized(size::ICON, focused, on_press)
}

/// `quiet_close` with its x at `px` (the Snip bar's bigger icons).
pub fn quiet_close_sized<'a, Message: Clone + 'a>(
    px: f32,
    focused: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let look = Look {
        side: widget_e::QUIET_X,
        quiet: true,
        ..Look::ROUND
    };
    let state = State {
        active: false,
        focused,
    };
    made(
        super::icon::icon(super::icon::Icon::Close, px),
        look,
        state,
        on_press,
    )
}

/// Style E small quiet round button (Steps strip header `+` / `x`: 22x22,
/// 14 px glyph, `text_muted` at rest, `hover` + `text` under the cursor).
pub fn quiet_small<'a, Message: Clone + 'a>(
    glyph: char,
    focused: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let look = Look {
        side: widget_e::STRIP_HEAD_BTN,
        quiet: true,
        ..Look::ROUND
    };
    let state = State {
        active: false,
        focused,
    };
    made(
        text(glyph).font(FONT).size(len(size::ICON_SMALL)),
        look,
        state,
        on_press,
    )
}

fn glyph_text<'a>(glyph: char) -> iced::widget::Text<'a> {
    text(glyph).font(FONT).size(len(size::ICON))
}

/// How `made` draws a button (token values; `made` scales them): its corners and side; `accent`
/// shows the active one as "on" (not chosen); `quiet` rests in `text_muted`.
#[derive(Clone, Copy)]
struct Look {
    corner: f32,
    side: f32,
    accent: bool,
    quiet: bool,
}

impl Look {
    const ROUND: Look = Look::of(radius::FULL);
    const SQUARE: Look = Look::of(radius::CONTROL);

    const fn of(corner: f32) -> Look {
        Look {
            corner,
            side: size::ICON_BUTTON,
            accent: false,
            quiet: false,
        }
    }
}

fn made_style(look: Look, state: State, live: bool, status: button::Status) -> button::Style {
    let ink = match () {
        // off is dimmed by the tile, once
        _ if live && look.quiet => c().text_muted,
        _ => c().text_sub,
    };
    let tile = tile::State {
        chosen: state.active && !look.accent,
        on: state.active && look.accent,
        focused: state.focused,
        off: !live,
        ..tile::State::default()
    };
    tile::plain(tile, half(look.corner), ink, status)
}

fn made<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    look: Look,
    state: State,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let live = on_press.is_some();
    let corner = half(look.corner);
    super::focus::press(
        super::tile::button(container(content).center(Fill))
            .width(len(look.side))
            .height(len(look.side))
            .padding(0)
            .chosen(state.active && !look.accent)
            .style(move |_, status| made_style(look, state, live, status)),
        corner,
        on_press,
    )
    .into()
}

/// The content of a button that carries [`group_mark`]: a px up and toward the start, clear of
/// the mark.
pub fn beside_mark<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let end = len(2.0);
    let (left, right) = match super::dir::rtl() {
        true => (end, 0.0),
        false => (0.0, end),
    };
    let padding = iced::Padding {
        top: 0.0,
        right,
        bottom: end,
        left,
    };
    container(content).padding(padding).into()
}

/// The "more inside" mark of a group button (Shapes, Hide, Pin): a tiny triangle in the
/// bottom end corner (the left one in right-to-left), over `button`. It takes no clicks.
pub fn group_mark<'a, Message: Clone + 'a>(button: Element<'a, Message>) -> Element<'a, Message> {
    use iced::widget::{canvas, stack};
    use iced::{Point, Rectangle, Renderer, Theme, mouse};
    struct Mark;
    impl<M> canvas::Program<M> for Mark {
        type State = ();
        fn draw(
            &self,
            _: &(),
            renderer: &Renderer,
            _: &Theme,
            bounds: Rectangle,
            _: mouse::Cursor,
        ) -> Vec<canvas::Geometry> {
            let mut frame = canvas::Frame::new(renderer, bounds.size());
            let (w, h) = (bounds.width, bounds.height);
            // a right triangle in the corner: the right angle at the bottom end
            let end = if super::dir::rtl() { 0.0 } else { w };
            let near = w - end;
            let tri = canvas::Path::new(|b| {
                b.move_to(Point::new(end, 0.0));
                b.line_to(Point::new(end, h));
                b.line_to(Point::new(near, h));
                b.close();
            });
            frame.fill(&tri, faded(c().text_sub, 0.9));
            vec![frame.into_geometry()]
        }
    }
    let mark = container(canvas(Mark).width(MARK).height(MARK))
        .width(Fill)
        .height(Fill)
        .padding(len(3.0))
        .align_x(if super::dir::rtl() {
            iced::alignment::Horizontal::Left
        } else {
            iced::alignment::Horizontal::Right
        })
        .align_y(iced::alignment::Vertical::Bottom);
    stack![button, mark].into()
}

/// The group mark's side.
const MARK: f32 = 6.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::kit::testing::shot;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};

    #[test]
    fn style_e_icon_buttons_render_and_fire() {
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            themes::set(theme);
            let close = quiet_close(false, Some(1u8));
            assert_eq!(
                shot::click(
                    close,
                    iced::Size::new(28.0, 28.0),
                    iced::Point::new(14.0, 14.0)
                ),
                vec![1]
            );
            let active = pill_icon(
                super::super::icon::Icon::Eye.glyph(),
                State {
                    active: true,
                    focused: false,
                },
                Some(2u8),
            );
            assert_eq!(
                shot::click(
                    active,
                    iced::Size::new(34.0, 34.0),
                    iced::Point::new(17.0, 17.0)
                ),
                vec![2]
            );
            let tool = icon_button(
                super::super::icon::Icon::Pin.glyph(),
                State {
                    active: true,
                    focused: false,
                },
                Some(3u8),
            );
            assert_eq!(
                shot::click(
                    tool,
                    iced::Size::new(34.0, 34.0),
                    iced::Point::new(17.0, 17.0)
                ),
                vec![3]
            );
        }
        themes::set(&SAPPHIRE);
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};

    /// F-04: a chosen or switched-on button never looks like a hovered one, whichever look it
    /// has (a live pin's click-through looked exactly like hover).
    #[test]
    fn f04_an_active_button_never_looks_like_a_hovered_one() {
        let (rest, active) = (
            State::default(),
            State {
                active: true,
                focused: false,
            },
        );
        let pill = Look {
            accent: true,
            ..Look::ROUND
        };
        let quiet = Look {
            quiet: true,
            ..Look::ROUND
        };
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            themes::set(theme);
            for look in [Look::ROUND, Look::SQUARE, pill, quiet] {
                let fill = |state, status| made_style(look, state, true, status).background;
                let hover = fill(rest, button::Status::Hovered);
                for status in [button::Status::Active, button::Status::Hovered] {
                    assert!(fill(active, status).is_some(), "{}", theme.id);
                    assert_ne!(fill(active, status), hover, "{}", theme.id);
                }
            }
        }
        themes::set(&SAPPHIRE);
    }
}
