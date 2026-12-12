//! Settings round 2: the floating card both the sidebar and the page sit on, over the window's calm
//! pane (`themes::Colours::sidebar`): the `widget` fill and rounded corners, no edge line (owner,
//! 2026-12-12: none in any theme, as in light mode) and no drawn shadow (`arch_tests::no_drawn_shadows`):
//! the fill alone lifts it from the pane.
use iced::widget::{Container, container};
use iced::{Border, Element};

use super::themes::c;
use super::tokens::settings::CARD_RADIUS;

/// `content` on the floating card; the caller sizes and pads it.
pub fn floating_card<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> Container<'a, Message> {
    container(content).style(|_| container::Style {
        background: Some(c().widget.into()),
        border: Border::default().rounded(CARD_RADIUS),
        ..container::Style::default()
    })
}

/// The calm pane the cards float on: a window's body (or a dialog's, `radius` its corners) in `sidebar`, with the 1 px rim.
pub fn pane<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    radius: f32,
) -> Container<'a, Message> {
    container(content).style(move |_| container::Style {
        background: Some(c().sidebar.into()),
        border: Border::default().rounded(radius).width(1).color(c().rim),
        ..container::Style::default()
    })
}

#[cfg(test)]
mod tests {
    use super::super::themes::{self, THEMES};

    fn lum(c: iced::Color) -> f32 {
        let f = |v: f32| match v <= 0.04045 {
            true => v / 12.92,
            false => ((v + 0.055) / 1.055).powf(2.4),
        };
        0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    }

    /// Polish 3: with no edge line the floating card is told from the pane by its fill alone, in
    /// every theme: the two fills differ (Midnight OLED and Obsidian included).
    #[test]
    fn the_card_without_an_edge_still_differs_from_its_pane_in_every_theme() {
        for t in THEMES {
            themes::set(t);
            let c = themes::c();
            let ratio = (lum(c.widget).max(lum(c.sidebar)) + 0.05)
                / (lum(c.widget).min(lum(c.sidebar)) + 0.05);
            eprintln!("{}: card/pane contrast {ratio:.3}", t.id);
            assert!(ratio >= 1.03, "{}: {ratio}", t.id);
            // and no line at its edge: the outermost mid-height pixel is the fill
            let size = iced::Size::new(80.0, 60.0);
            let card: iced::Element<'_, ()> = super::floating_card(iced::widget::Space::new())
                .width(iced::Fill)
                .height(iced::Fill)
                .into();
            let img = super::super::testing::shot::render(card, 80, 60);
            let at = |x: usize, y: usize| img[(y * size.width as usize + x) * 4..][..3].to_vec();
            let fill = at(40, 30);
            assert_eq!(at(0, 30), fill, "{}: an edge line", t.id);
        }
        themes::set(&themes::SAPPHIRE);
    }

    /// The window `pane` (Settings body, Studio Preferences dialog) keeps its 1 px rim in every
    /// theme: only the floating cards lost their edge (owner, 2026-12-12).
    #[test]
    fn the_pane_keeps_its_rim_in_every_theme() {
        for t in THEMES {
            themes::set(t);
            let pane: iced::Element<'_, ()> = super::pane(iced::widget::Space::new(), 0.0)
                .width(iced::Fill)
                .height(iced::Fill)
                .into();
            let img = super::super::testing::shot::render(pane, 80, 60);
            let at = |x: usize, y: usize| img[(y * 80 + x) * 4..][..3].to_vec();
            assert_ne!(at(0, 30), at(40, 30), "{}: the pane lost its rim", t.id);
        }
        themes::set(&themes::SAPPHIRE);
    }
}
