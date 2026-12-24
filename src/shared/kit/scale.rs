//! The widget size's factor while a floating widget's view (or its window size) is being
//! built, like `text::zoomed` is for the chat's text: every widget length, radius and text
//! size is read through `len` / `half`, so one factor scales the whole widget, and a Settings
//! window built outside the scope reads 1 and stays as it is. Which factor is chosen is
//! `widget::scale`'s business (the kit knows no config).
use std::cell::Cell;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Clipboard, Overlay, Shell, overlay, renderer};
use iced::{Element, mouse};

use super::wrap;

thread_local! {
    static PERCENT: Cell<Option<u32>> = const { Cell::new(None) };
}

/// `build` with every `len` / `half` times `percent` / 100 (whole percent, so that a value
/// halfway between two px, 6.5 or 701.5, always rounds the same way).
pub fn scoped<T>(percent: u32, build: impl FnOnce() -> T) -> T {
    // (a guard, so a panic in `build` puts the percent back too)
    struct Restore(Option<u32>);
    impl Drop for Restore {
        fn drop(&mut self) {
            PERCENT.set(self.0);
        }
    }
    let _restore = Restore(PERCENT.replace(Some(percent)));
    build()
}

/// A `scoped` is open on this thread.
pub fn open() -> bool {
    PERCENT.get().is_some()
}

/// The percent being built with (100 outside a scope).
pub fn percent() -> u32 {
    PERCENT.get().unwrap_or(100)
}

/// A length (a gap, a padding, a side, a width) to whole px: M is today's value untouched.
pub fn len(x: f32) -> f32 {
    match percent() {
        100 => x,
        p => (f64::from(x) * f64::from(p) / 100.0).round() as f32,
    }
}

/// A radius or a text size to 0.5 px.
pub fn half(x: f32) -> f32 {
    match percent() {
        100 => x,
        p => ((f64::from(x) * f64::from(p) / 50.0).round() / 2.0) as f32,
    }
}

/// `content` (built in a `scoped(percent, ..)`) drawn, laid out and updated in the same scope:
/// a style closure reads `len` / `half` when iced DRAWS, long after the view was built.
/// Its overlays (a tooltip, a list) are drawn in it too.
pub fn drawn<'a, M: 'a>(percent: u32, content: Element<'a, M>) -> Element<'a, M> {
    wrap::wrap(content, Scaled(percent))
}

struct Scaled(u32);

impl<M> wrap::Hook<M> for Scaled {
    fn layout(
        &mut self,
        content: &mut Element<'_, M>,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        scoped(self.0, || {
            content.as_widget_mut().layout(tree, renderer, limits)
        })
    }

    fn update(
        &mut self,
        content: &mut Element<'_, M>,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &iced::Rectangle,
    ) {
        scoped(self.0, || {
            content.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            )
        });
    }

    fn draw(
        &self,
        content: &Element<'_, M>,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        scoped(self.0, || {
            (content.as_widget()).draw(tree, renderer, theme, style, layout, cursor, viewport)
        });
    }

    fn mouse_interaction(
        &self,
        content: &Element<'_, M>,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        scoped(self.0, || {
            (content.as_widget()).mouse_interaction(tree, layout, cursor, viewport, renderer)
        })
    }

    fn overlay<'b>(
        &self,
        overlay: overlay::Element<'b, M, iced::Theme, iced::Renderer>,
    ) -> overlay::Element<'b, M, iced::Theme, iced::Renderer>
    where
        M: 'b,
    {
        overlay::Element::new(Box::new(ScaledOverlay(self.0, overlay)))
    }
}

/// An overlay drawn in the widget's scale (iced draws overlays apart from their widget).
struct ScaledOverlay<'b, M>(u32, overlay::Element<'b, M, iced::Theme, iced::Renderer>);

impl<'b, M: 'b> Overlay<M, iced::Theme, iced::Renderer> for ScaledOverlay<'b, M> {
    fn layout(&mut self, renderer: &iced::Renderer, bounds: iced::Size) -> layout::Node {
        scoped(self.0, || self.1.as_overlay_mut().layout(renderer, bounds))
    }
    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        scoped(self.0, || {
            self.1
                .as_overlay()
                .draw(renderer, theme, style, layout, cursor)
        });
    }
    fn operate(
        &mut self,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.1.as_overlay_mut().operate(layout, renderer, operation);
    }
    fn update(
        &mut self,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
    ) {
        scoped(self.0, || {
            self.1
                .as_overlay_mut()
                .update(event, layout, cursor, renderer, clipboard, shell)
        });
    }
    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.1
            .as_overlay()
            .mouse_interaction(layout, cursor, renderer)
    }
    fn overlay<'a>(
        &'a mut self,
        layout: Layout<'a>,
        renderer: &iced::Renderer,
    ) -> Option<overlay::Element<'a, M, iced::Theme, iced::Renderer>> {
        let percent = self.0;
        let nested = self.1.as_overlay_mut().overlay(layout, renderer)?;
        Some(overlay::Element::new(Box::new(ScaledOverlay(
            percent, nested,
        ))))
    }
    fn index(&self) -> f32 {
        self.1.as_overlay().index()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// W02-1: outside a scope nothing changes, at any value.
    #[test]
    fn w02_1_outside_a_scope_the_value_is_untouched() {
        for x in [0.0, 2.0, 7.5, 11.5, 33.3] {
            assert_eq!((len(x), half(x)), (x, x));
        }
        assert!(!open());
    }

    /// W02-2: lengths round to whole px, radii and text to 0.5 px, scopes nest and end.
    #[test]
    fn w02_2_len_rounds_to_px_and_half_to_half_px() {
        scoped(115, || {
            assert!(open());
            assert_eq!((len(34.0), half(9.0), half(11.5)), (39.0, 10.5, 13.0));
            scoped(100, || assert_eq!(len(34.0), 34.0));
            assert_eq!(len(34.0), 39.0);
        });
        assert_eq!(len(34.0), 34.0);
    }

    /// W02-21: a panic inside a scope puts the percent back (a guard, not a line after the build).
    #[test]
    fn w02_21_a_panic_in_a_scope_restores_the_percent() {
        let caught = std::panic::catch_unwind(|| scoped(130, || panic!("in a scope")));
        assert!(caught.is_err());
        assert!(!open() && percent() == 100);
    }
}
