//! The AI chat's composer (`ai-chat.js:379-411`): one `.oc-input` box (track,
//! a `rim` edge, radius 16, 10 px in, its parts 8 px apart) holding, top to
//! bottom, an optional line over the field (the attached screen's chip), the
//! message field (13 px, borderless, growing with its text up to `LINES`
//! lines, then scrolling) and its controls row. Enter is `on_enter`;
//! Shift+Enter and Ctrl+Enter break the line. As in the design, focus changes
//! nothing round the box (the caret shows it).
use super::tile;
use iced::keyboard::{self, key::Named};
use iced::widget::text_editor::{self, Action, Binding, Content, KeyPress, Status};
use iced::widget::{container, mouse_area, stack};
use iced::{Border, Color, Element, Fill};

use super::themes::c;
use super::tokens::{Role, radius};

/// It grows up to this many lines, then scrolls.
pub const LINES: f32 = 5.0;
const LINE_HEIGHT: f32 = 1.5;
/// The field's text room (`px-1.5`), the box's padding (`p-2.5`) and the gap
/// between its parts (`gap-2`).
const PAD: [f32; 2] = [0.0, 6.0];
const BOX_PAD: f32 = 10.0;
const GAP: f32 = 8.0;

/// Its text's height at most (`LINES` lines), logical px.
pub fn max_height() -> f32 {
    super::text::size(Role::CHAT) * LINE_HEIGHT * LINES
}

/// What a key does in it: Enter (no Shift / Ctrl) = `on_enter`, Shift / Ctrl +
/// Enter = a new line, the rest as any text field.
pub fn binding<M: Clone>(press: KeyPress, on_enter: &M) -> Option<Binding<M>> {
    if !matches!(press.status, Status::Focused { .. }) {
        return None;
    }
    let m = press.modifiers;
    match press.key.as_ref() {
        keyboard::Key::Named(Named::Enter) if !m.shift() && !m.control() => {
            Some(Binding::Custom(on_enter.clone()))
        }
        keyboard::Key::Named(Named::Enter) => Some(Binding::Enter),
        _ => Binding::from_key_press(press),
    }
}

/// The composer with `content` in its field (`id`, `placeholder`; `on_action`
/// edits it): `top` over the field, `controls` under it. A press anywhere in the
/// box that no part takes (its padding, beside the line) is `on_focus`: the caller
/// focuses the field (`operation::focus(id)`), so the whole box is the field.
#[allow(clippy::too_many_arguments)]
pub fn text_area<'a, M: Clone + 'a>(
    id: &'static str,
    placeholder: &'a str,
    content: &'a Content,
    on_action: impl Fn(Action) -> M + 'a,
    on_enter: M,
    top: Option<Element<'a, M>>,
    controls: Element<'a, M>,
    on_focus: M,
) -> Element<'a, M> {
    let field = text_editor::TextEditor::new(content)
        .id(id)
        // (right to left the editor's own placeholder would sit at the left:
        // an overlay below draws it from the start edge)
        .placeholder(if super::dir::rtl() { "" } else { placeholder })
        .on_action(on_action)
        .key_binding(move |press| binding(press, &on_enter))
        .font(super::text::font(Role::CHAT))
        .size(super::text::size(Role::CHAT))
        .line_height(LINE_HEIGHT)
        .padding(PAD)
        .height(iced::Shrink)
        .max_height(max_height())
        .style(|_, _| text_editor::Style {
            background: Color::TRANSPARENT.into(),
            border: Border::default(),
            placeholder: c().text_muted,
            value: c().text,
            selection: tile::tint(),
        });
    // The field's place in the widget tree never changes, so it keeps the
    // keyboard's focus while typing (W52): the placeholder's layer is pushed
    // only right to left while empty, after the field (a stack keeps its first
    // child's state), and the parts are keyed (the chip over the field comes
    // and goes: the attached screen is sent with the first answer).
    let placeholder = (super::dir::rtl() && content.is_empty()).then(|| {
        container(
            super::text::paragraph(
                super::text::muted(Role::CHAT, placeholder).line_height(LINE_HEIGHT),
            )
            .width(Fill),
        )
        .padding(PAD)
    });
    // An empty line has no glyph to put the caret by, so iced draws it at the
    // left: right to left it is moved to the right edge, where typing starts
    // (once there is text the caret follows it: vendor/iced_graphics `caret_x`).
    // Always wrapped, so the field's place in the tree stays (W52).
    let at_right = super::dir::rtl() && content.is_empty();
    let field = super::wrap::wrap(field, CaretAtRight(at_right));
    let field = stack![field].push(placeholder);
    let parts = iced::widget::keyed::Column::new()
        .push_maybe(0, top)
        .push(1, field)
        .push(2, controls)
        .spacing(GAP)
        .width(Fill);
    let boxed = container(parts)
        .padding(BOX_PAD)
        .width(Fill)
        .style(|_| container::Style {
            background: Some(super::glass::well(c().track).into()),
            border: Border::default()
                .rounded(radius::WINDOW)
                .width(1)
                .color(c().rim),
            ..container::Style::default()
        });
    mouse_area(boxed)
        .on_press(on_focus) // mouse only: a click focuses the editor; Tab reaches it as a field
        .interaction(iced::mouse::Interaction::Text)
        .into()
}

/// true = the field is drawn moved to its right edge (an empty field in a
/// right-to-left view: only its caret shows).
struct CaretAtRight(bool);

impl<M> super::wrap::Hook<M> for CaretAtRight {
    fn draw(
        &self,
        content: &Element<'_, M>,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let draw = |r: &mut iced::Renderer| {
            (content.as_widget()).draw(tree, r, theme, style, layout, cursor, viewport)
        };
        if self.0 {
            // the caret is 1 px wide, at the text's left edge
            let room = layout.bounds().width - 2.0 * PAD[1] - 1.0;
            renderer.with_translation(iced::Vector::new(room.max(0.0), 0.0), draw);
        } else {
            draw(renderer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::keyboard::{Modifiers, key::Physical};

    fn press(key: Named, modifiers: Modifiers) -> KeyPress {
        KeyPress {
            key: keyboard::Key::Named(key),
            modified_key: keyboard::Key::Named(key),
            physical_key: Physical::Code(keyboard::key::Code::Enter),
            modifiers,
            text: None,
            status: Status::Focused { is_hovered: false },
        }
    }

    #[test]
    fn enter_sends_and_shift_or_ctrl_enter_break_the_line() {
        let send = |m| binding(press(Named::Enter, m), &"send");
        assert!(matches!(
            send(Modifiers::empty()),
            Some(Binding::Custom("send"))
        ));
        assert!(matches!(send(Modifiers::SHIFT), Some(Binding::Enter)));
        assert!(matches!(send(Modifiers::CTRL), Some(Binding::Enter)));
        let mut unfocused = press(Named::Enter, Modifiers::empty());
        unfocused.status = Status::Active;
        assert!(binding(unfocused, &"send").is_none(), "only while focused");
    }

    #[test]
    fn a_press_anywhere_in_the_box_focuses_the_field() {
        // X11 (#172): a click above or beside the text line did nothing
        let content = Content::with_text("hi");
        let view = || {
            let controls = iced::widget::space::horizontal().height(28).into();
            text_area(
                "t",
                "",
                &content,
                |_| "edit",
                "send",
                None,
                controls,
                "focus",
            )
        };
        let size = iced::Size::new(400.0, 120.0);
        let pad =
            crate::shared::kit::testing::shot::click(view(), size, iced::Point::new(4.0, 4.0));
        assert_eq!(pad, ["focus"], "the box's padding focuses the field");
        let right =
            crate::shared::kit::testing::shot::click(view(), size, iced::Point::new(390.0, 40.0));
        assert_eq!(right, ["focus"], "beside the controls too");
    }

    /// Right to left (the Arabic UI) the empty field's placeholder starts at the
    /// right edge, like the text typed in it (iced's editor has no alignment of its own).
    #[test]
    fn the_placeholder_starts_at_the_right_edge_in_arabic() {
        let _ar = crate::shared::kit::testing::arabic();
        let ink = || {
            let content = Content::new();
            let controls = iced::widget::space::horizontal().height(28).into();
            let v = text_area(
                "t",
                "اسأل الذكاء",
                &content,
                |_| "e",
                "s",
                None,
                controls,
                "f",
            );
            let px = crate::shared::kit::testing::shot::render(v, 400, 120);
            let bg = px[(60 * 400 + 2) * 4];
            let xs: Vec<usize> = (12..40)
                .flat_map(|y| (14..386).map(move |x| (x, y)))
                .filter(|&(x, y)| (px[(y * 400 + x) * 4] as i32 - bg as i32).abs() > 40)
                .map(|(x, _)| x)
                .collect();
            (
                xs.iter().min().copied().unwrap(),
                xs.iter().max().copied().unwrap(),
            )
        };
        let (lo, hi) = ink();
        assert!(lo > 200 && hi > 360, "at the right: {lo}..{hi}");
    }

    /// W52: the field keeps the keyboard's focus while its box changes round
    /// it: the first letter typed right to left (the placeholder's layer goes)
    /// and the attached screen's chip leaving (the first answer took it).
    #[test]
    fn the_field_keeps_the_focus_while_the_box_changes() {
        use iced::advanced::widget::{Id, Operation, operation::Focusable, operation::focusable};
        use iced_runtime::user_interface::{Cache, UserInterface};
        struct Focused(bool);
        impl Operation for Focused {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }
            fn focusable(&mut self, _: Option<&Id>, _: iced::Rectangle, s: &mut dyn Focusable) {
                self.0 |= s.is_focused();
            }
        }
        let _ar = crate::shared::kit::testing::arabic();
        let (empty, typed) = (Content::new(), Content::with_text("م"));
        let view = |content: &'static Content, chip: bool| {
            let controls = iced::widget::space::horizontal().height(28).into();
            let top = chip.then(|| iced::widget::text("chip").into());
            text_area("t", "اسأل", content, |_| (), (), top, controls, ())
        };
        let (empty, typed): (&'static Content, &'static Content) =
            (Box::leak(Box::new(empty)), Box::leak(Box::new(typed)));
        let size = iced::Size::new(400.0, 160.0);
        let mut renderer = crate::shared::kit::testing::shot::renderer();
        let steps = [(empty, true), (typed, true), (typed, false), (empty, false)];
        let mut ui = UserInterface::build(
            view(steps[0].0, steps[0].1),
            size,
            Cache::default(),
            &mut renderer,
        );
        ui.operate(&renderer, &mut focusable::focus::<()>(Id::new("t")));
        for (i, (content, chip)) in steps.into_iter().enumerate().skip(1) {
            let cache = ui.into_cache();
            ui = UserInterface::build(view(content, chip), size, cache, &mut renderer);
            let mut found = Focused(false);
            ui.operate(&renderer, &mut found);
            assert!(found.0, "step {i}: the field lost the focus");
        }
    }

    /// The focused field's caret column (the x of the leftmost and rightmost
    /// ink in the text's row; an empty field without a placeholder shows only
    /// its caret).
    fn caret_of_empty(arabic: bool) -> (usize, usize) {
        let _ar = arabic.then(crate::shared::kit::testing::arabic);
        let content = Content::new();
        let view = || {
            let controls = iced::widget::space::horizontal().height(28).into();
            text_area("t", "", &content, |_| (), (), None, controls, ())
        };
        let px =
            crate::shared::kit::testing::shot::after_focus(view, iced::Size::new(400.0, 120.0));
        let bg = px[(60 * 400 + 12) * 4];
        let xs: Vec<usize> = (14..30)
            .flat_map(|y| (12..388).map(move |x| (x, y)))
            .filter(|&(x, y)| (px[(y * 400 + x) * 4] as i32 - bg as i32).abs() > 40)
            .map(|(x, _)| x)
            .collect();
        (*xs.iter().min().unwrap(), *xs.iter().max().unwrap())
    }

    /// W64: right to left an empty field's caret waits at the right edge,
    /// where typing starts; left to right at the left, as before.
    #[test]
    fn an_empty_fields_caret_is_at_the_start_edge() {
        let (lo, hi) = caret_of_empty(true);
        assert!(lo > 370 && hi - lo <= 2, "Arabic: at the right: {lo}..{hi}");
        let (lo, hi) = caret_of_empty(false);
        assert!(hi < 30 && hi - lo <= 2, "English: at the left: {lo}..{hi}");
    }

    /// W64: after typing, the caret is at the end of what was typed: the
    /// left end of an Arabic line (laid out from the right), the right end
    /// of an English one (iced summed widths from the left: Arabic's caret
    /// stayed at the left edge, far from the text).
    #[test]
    fn the_caret_follows_the_typed_texts_direction() {
        use iced::advanced::graphics::text::Editor;
        use iced::advanced::text::editor::{Action, Editor as _, Motion, Selection};
        use iced::advanced::text::highlighter::PlainText;
        crate::shared::kit::text::load();
        let caret = |text: &str, motion: Motion| {
            let mut e = Editor::with_text(text);
            let mut h = PlainText;
            e.update(
                iced::Size::new(300.0, 100.0),
                super::super::text::font(Role::CHAT),
                iced::Pixels(13.0),
                iced::widget::text::LineHeight::Relative(1.5),
                iced::widget::text::Wrapping::Word,
                &mut h,
            );
            e.perform(Action::Move(motion));
            match e.selection() {
                Selection::Caret(p) => p.x,
                Selection::Range(_) => panic!("a caret"),
            }
        };
        let (end, start) = (Motion::DocumentEnd, Motion::DocumentStart);
        let ar = "مرحبا بالعالم";
        assert!(caret(ar, start) > 290.0, "Arabic starts at the right");
        let x = caret(ar, end);
        assert!(x > 150.0 && x < 260.0, "Arabic ends left of its start: {x}");
        assert!(
            caret("Hello world", start) < 1.0,
            "English starts at the left"
        );
        let x = caret("Hello world", end);
        assert!(x > 40.0 && x < 120.0, "English ends at its right: {x}");
    }

    #[test]
    fn it_grows_to_five_lines_then_scrolls() {
        let line = Role::CHAT.size * LINE_HEIGHT;
        assert_eq!(max_height(), 5.0 * line);
    }
}
