//! A stand-in as tall as another element would be, drawing nothing: a column beside another
//! that must start where something of the other begins (Settings' preview column under the
//! page heading's height) measures it instead of knowing a number.
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::Tree;
use iced::advanced::{Widget, mouse, renderer};
use iced::{Element, Length, Rectangle, Size};

/// A zero-width, nothing-drawn box as tall as `of` laid out `wrap` px wide.
pub fn height_of<'a, Message: 'a>(of: Element<'a, Message>, wrap: f32) -> Element<'a, Message> {
    Element::new(HeightOf { of, wrap })
}

struct HeightOf<'a, Message> {
    of: Element<'a, Message>,
    wrap: f32,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for HeightOf<'_, Message> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.of)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.of));
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        _: &layout::Limits,
    ) -> layout::Node {
        let limits = layout::Limits::new(Size::ZERO, Size::new(self.wrap, f32::INFINITY));
        let node = self
            .of
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, &limits);
        layout::Node::new(Size::new(0.0, node.size().height))
    }

    fn draw(
        &self,
        _: &Tree,
        _: &mut iced::Renderer,
        _: &iced::Theme,
        _: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::kit::testing::shot;
    use iced::widget::{column, container};

    #[test]
    fn the_next_element_starts_one_height_down() {
        let tall: Element<'_, ()> = container(iced::widget::Space::new().height(30)).into();
        let v: Element<'_, ()> = container(column![
            height_of(tall, 100.0),
            container(iced::widget::Space::new().height(5)).id("x")
        ])
        .into();
        let r = shot::containers(v, Size::new(300.0, 300.0), "x");
        assert_eq!(r[0].y, 30.0);
    }
}
