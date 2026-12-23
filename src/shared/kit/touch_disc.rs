//! A-01: the floating touch button's face: a solid round disc in the widget colour with our
//! logo. The same circle at rest, under the pointer and held down: only the fill and the
//! outline change (`tile::disc`), no shadow and no box.
use iced::widget::{button::Status, container, image, mouse_area};
use iced::{Element, mouse};

use super::logo::logo;
use super::tile;

/// `d` logical px square; `status` as a button's: resting, `Hovered` or `Pressed`.
pub fn touch_disc<'a, Message: Clone + 'a>(d: f32, status: Status) -> Element<'a, Message> {
    mouse_area(face(d, status))
        .interaction(mouse::Interaction::Pointer)
        .into()
}

/// The disc with no pointer of its own, for drawing over something that takes the click: a
/// layer with a pointer shape hides the mouse from the layers under it (iced's `stack`).
pub fn face<'a, Message: 'a>(d: f32, status: Status) -> Element<'a, Message> {
    let mark = (d * 0.54).round();
    container(image(logo(mark as u32)).width(mark).height(mark))
        .center_x(d)
        .center_y(d)
        .style(move |_| tile::disc(status, d / 2.0))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::kit::scale;
    use crate::shared::kit::testing::golden;

    /// A-01: rest, hover and pressed, S and XL, Sapphire and Daylight, match their goldens.
    #[test]
    fn a01_the_touch_button_matches_its_golden_images() {
        golden::each_theme(|theme, failed| {
            for (percent, name) in [(85, "s"), (130, "xl")] {
                for (status, state) in [
                    (Status::Active, "rest"),
                    (Status::Hovered, "hover"),
                    (Status::Pressed, "pressed"),
                ] {
                    scale::scoped(percent, || {
                        let d = scale::len(52.0);
                        let file = format!("touch-button-{name}-{state}-{}", theme.id);
                        failed.extend(golden::check(
                            "screens",
                            &file,
                            iced::Size::new(d, d),
                            &[1.0, 2.0],
                            || touch_disc::<()>(d, status),
                        ));
                    });
                }
            }
        });
    }
}
