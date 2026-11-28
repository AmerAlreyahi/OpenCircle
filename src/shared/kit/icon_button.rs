//! `icon_button(glyph, state, on_press)`: `.oc-icon-btn` round, 34x34, a
//! 16 px glyph in `text_sub`; under the cursor `text` on `hover`; `active`
//! (the one chosen) raised: `elevated` with its edge, `text`. Pressed draws a
//! 2 px inset edge (no scale on the CPU renderer); Tab's focus an
//! `accent_soft` fill (no ring); no `on_press` = dimmed,
//! no hover. Every state keeps the same layout.
use iced::widget::{button, container, text};
use iced::{Border, Color, Element, Fill};

use super::button::faded;
use super::icon::FONT;
use super::themes::c;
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

/// The same button with the design's square corners (r9): the editing
/// toolbar's tools, undo and redo, copy and save.
pub fn square<'a, Message: Clone + 'a>(
    glyph: char,
    state: State,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    made(glyph_text(glyph), Look::SQUARE, state, on_press)
}

/// A square button around any `content` (a letter, a sample): the text of
/// `content` takes the button's colours; no `on_press` = dimmed.
pub fn option<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    state: State,
    on_press: impl Into<Option<Message>>,
) -> Element<'a, Message> {
    made(content, Look::SQUARE, state, on_press.into())
}

/// Style E floating-widget icon button (`.ib`): 10 px corners,
/// `accent_soft` + `accent` when active (Translate Original/Glossary, bar Live,
/// Chat Pin), `hover` under the cursor.
pub fn pill_icon<'a, Message: Clone + 'a>(
    glyph: char,
    state: State,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    made(
        glyph_text(glyph),
        Look {
            accent: true,
            ..Look::SQUARE_E
        },
        state,
        on_press,
    )
}

/// Style E toolbar tool button (`.ib` with `.on`): 10 px corners, raised
/// `elevated` with its border when active (Snip tools).
pub fn tool_icon<'a, Message: Clone + 'a>(
    glyph: char,
    state: State,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    made(glyph_text(glyph), Look::SQUARE_E, state, on_press)
}

/// `tool_icon` around custom content (e.g. the OpenCircle logo).
pub fn tool_option<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    state: State,
    on_press: impl Into<Option<Message>>,
) -> Element<'a, Message> {
    made(content, Look::SQUARE_E, state, on_press.into())
}

/// Style E quiet close button (`.qx`): 28x28 round, `text_muted` at rest,
/// `hover` + `text` under the cursor, `accent_soft` when keyboard-focused.
pub fn quiet_close<'a, Message: Clone + 'a>(
    focused: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let look = Look {
        corner: radius::FULL,
        side: widget_e::QUIET_X,
        quiet: true,
        ..Look::SQUARE_E
    };
    let state = State {
        active: false,
        focused,
    };
    made(
        glyph_text(super::icon::Icon::Close.glyph()),
        look,
        state,
        on_press,
    )
}

/// `quiet_close` with another glyph (a Back arrow).
pub fn quiet_close_with<'a, Message: Clone + 'a>(
    glyph: char,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let look = Look {
        corner: radius::FULL,
        side: widget_e::QUIET_X,
        quiet: true,
        ..Look::SQUARE_E
    };
    made(glyph_text(glyph), look, State::default(), on_press)
}

/// Style E small quiet round button (Steps strip header `+` / `x`: 22x22,
/// 14 px glyph, `text_muted` at rest, `hover` + `text` under the cursor).
pub fn quiet_small<'a, Message: Clone + 'a>(
    glyph: char,
    focused: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let look = Look {
        corner: radius::FULL,
        side: widget_e::STRIP_HEAD_BTN,
        quiet: true,
        ..Look::SQUARE_E
    };
    let state = State {
        active: false,
        focused,
    };
    made(
        text(glyph).font(FONT).size(size::ICON_SMALL),
        look,
        state,
        on_press,
    )
}

/// A button on a style E tray whose active state is the soft `hover` tint
/// (the live pin's click-through, `.ib.hov`).
pub fn tray_tool<'a, Message: Clone + 'a>(
    glyph: char,
    active: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let look = Look {
        veil: true,
        ..Look::SQUARE_E
    };
    let state = State {
        active,
        focused: false,
    };
    made(glyph_text(glyph), look, state, on_press)
}

/// Quiet hover style shared across floating-widget controls (Snip toolbar, recording bar,
/// result widgets): transparent at rest, `c().hover` under the cursor, `c().accent_soft` +
/// `c().accent` only when `active` (ON), with the control's own `corner` radius and a 2 px
/// inset press border.
pub fn quiet_style(
    active: bool,
    open: bool,
    corner: f32,
    rest_ink: Color,
    status: button::Status,
) -> button::Style {
    use button::Status;
    let hot = matches!(status, Status::Hovered | Status::Pressed);
    let fill = if active {
        Some(c().accent_soft)
    } else if open || hot {
        Some(c().hover)
    } else {
        None
    };
    let text_color = if active {
        c().accent
    } else if open || hot {
        c().text
    } else {
        rest_ink
    };
    let (width, edge) = if status == Status::Pressed {
        (2.0, c().widget)
    } else {
        (0.0, c().widget)
    };
    button::Style {
        background: fill.map(Into::into),
        text_color,
        border: Border::default().rounded(corner).width(width).color(edge),
        ..button::Style::default()
    }
}

fn glyph_text<'a>(glyph: char) -> iced::widget::Text<'a> {
    text(glyph).font(FONT).size(size::ICON)
}

/// How `made` draws a button: its corners and side; `accent` shows the active one
/// as `accent_soft` + `accent` (not raised); `quiet` rests in `text_muted`.
#[derive(Clone, Copy)]
struct Look {
    corner: f32,
    side: f32,
    accent: bool,
    quiet: bool,
    /// The active one shows as the `hover` tint (a tray's `.ib.hov`), not raised.
    veil: bool,
}

impl Look {
    const ROUND: Look = Look::square(size::ICON_BUTTON / 2.0);
    const SQUARE: Look = Look::square(radius::CONTROL);
    const SQUARE_E: Look = Look::square(radius::TRACK);

    const fn square(corner: f32) -> Look {
        Look {
            corner,
            side: size::ICON_BUTTON,
            accent: false,
            quiet: false,
            veil: false,
        }
    }
}

/// `made`'s look: `quiet_style` is the one hover rule; the raised (`active`) and the focused
/// one only add their fill.
fn made_style(look: Look, state: State, live: bool, status: button::Status) -> button::Style {
    use button::Status;
    let corner = look.corner;
    let tinted = state.active && look.accent;
    let veiled = state.active && look.veil;
    let rest = match () {
        _ if !live => faded(c().text_muted, 0.6),
        _ if look.quiet => c().text_muted,
        _ => c().text_sub,
    };
    let mut style = quiet_style(
        tinted,
        veiled,
        corner,
        rest,
        if live { status } else { Status::Active },
    );
    if !tinted && !veiled && (state.active || state.focused) {
        style.background = Some(
            if state.active {
                c().elevated
            } else {
                c().accent_soft
            }
            .into(),
        );
        if live {
            style.text_color = c().text;
        }
        if state.active && !(live && status == Status::Pressed) {
            style.border = style.border.width(1.0).color(c().elevated_border);
        }
    }
    if !live {
        style.text_color = rest;
    }
    style
}

fn made<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    look: Look,
    state: State,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let live = on_press.is_some();
    let corner = look.corner;
    super::focus::press(
        button(container(content).center(Fill))
            .width(look.side)
            .height(look.side)
            .padding(0)
            .style(move |_, status| made_style(look, state, live, status)),
        corner,
        on_press,
    )
    .into()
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
        .padding(5)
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
    fn u04_1_quiet_style_is_transparent_at_rest_hover_on_cursor_accent_only_when_on() {
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            themes::set(theme);
            let rest = quiet_style(
                false,
                false,
                radius::FULL,
                c().text_sub,
                button::Status::Active,
            );
            assert!(
                rest.background.is_none(),
                "{}: rest must have no fill",
                theme.id
            );
            assert_eq!(rest.text_color, c().text_sub);
            assert_eq!(rest.border.radius, radius::FULL.into());

            let hovered = quiet_style(
                false,
                false,
                radius::FULL,
                c().text_sub,
                button::Status::Hovered,
            );
            assert_eq!(hovered.background, Some(c().hover.into()));
            assert_eq!(hovered.text_color, c().text);
            assert_eq!(hovered.border.radius, radius::FULL.into());

            let on_rest = quiet_style(
                true,
                false,
                radius::FULL,
                c().text_sub,
                button::Status::Active,
            );
            assert_eq!(on_rest.background, Some(c().accent_soft.into()));
            assert_eq!(on_rest.text_color, c().accent);

            let on_hover = quiet_style(
                true,
                false,
                radius::FULL,
                c().text_sub,
                button::Status::Hovered,
            );
            assert_eq!(on_hover.background, Some(c().accent_soft.into()));
            assert_eq!(on_hover.text_color, c().accent);
        }
        themes::set(&SAPPHIRE);
    }

    /// U04B-5: every icon button's hover is `quiet_style`'s (one rule, no copy of it in `made`);
    /// the raised one keeps its own fill at rest and the dimmed one never reacts.
    #[test]
    fn u04b_5_made_hover_is_the_quiet_style_hover() {
        use button::Status;
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            themes::set(theme);
            for look in [Look::ROUND, Look::SQUARE, Look::SQUARE_E] {
                for status in [Status::Active, Status::Hovered, Status::Pressed] {
                    let plain = State::default();
                    let got = made_style(look, plain, true, status);
                    let want = quiet_style(false, false, look.corner, c().text_sub, status);
                    assert_eq!(got.background, want.background);
                    assert_eq!(got.text_color, want.text_color);
                    assert_eq!(got.border, want.border);
                }
                let raised = State {
                    active: true,
                    focused: false,
                };
                let r = made_style(look, raised, true, Status::Active);
                assert_eq!(r.background, Some(c().elevated.into()));
                let dim = made_style(look, State::default(), false, Status::Hovered);
                assert_eq!(dim.background, None, "dimmed: no hover");
            }
        }
        themes::set(&SAPPHIRE);
    }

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
            let tool = tool_icon(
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
