//! The capture widget (D-07 final): Picture | Video | Audio in one pill at the bar's spot
//! (bottom centre by default, dragged by its grip, remembered with the main bar's spot).
//! [grip] [Back] [Picture P | Video V | Audio A] [x]. The Back arrow is always at the start
//! edge; the widget never grows (its size depends only on the words of the app language).
use iced::widget::{Space, container};
use iced::{Center, Element, Size};

use crate::features::snip::screens::pick::Mode;
use crate::shared::kit::icon::Icon;
use crate::shared::kit::surface::{Material, surface};
use crate::shared::kit::text;
use crate::shared::kit::tokens::{Role, radius, space};
use crate::shared::kit::tooltip::{Why, hint};
use crate::shared::kit::{dir, grip, icon_button, recording as parts, segmented};
use crate::t;

/// Its parts' labels, in switch order.
fn options() -> [(Mode, &'static str); 3] {
    [
        (Mode::Picture, t!(sn_mode_picture)),
        (Mode::Video, t!(sn_mode_video)),
        (Mode::Audio, t!(sn_mode_audio)),
    ]
}

/// The side of the Back and close buttons.
const SIDE: f32 = 28.0;

/// The end slot's width: room for the red Record button, kept empty unless Audio is chosen,
/// so the widget never grows.
fn slot() -> f32 {
    let role = Role::CONTROL;
    let label = t!(rec_record);
    // the button: 14 px each side, its dot (8) and the gap (7)
    text::width(label, text::size(role), text::font(role)).ceil() + 2.0 * 14.0 + 8.0 + 7.0
}

/// The widget's size (logical px).
pub fn size() -> Size {
    let width = grip::SIZE.width + 2.0 * SIDE + segmented::keyed_width(&options()) + slot();
    Size::new(
        width + 4.0 * space::GAP + 2.0 * space::BAR_PAD,
        segmented::TRACK_H + 2.0 * space::BAR_PAD + 4.0,
    )
}

/// What the widget sends.
pub struct Send<M> {
    /// A press on the grip: the drag starts.
    pub grab: M,
    pub back: M,
    pub close: M,
    /// Audio's Record button.
    pub record: M,
}

pub fn view<'a, M: Clone + 'a>(
    mode: Mode,
    send: Send<M>,
    on_mode: impl Fn(Mode) -> M + 'a,
) -> Element<'a, M> {
    let below = iced::widget::tooltip::Position::Top;
    let marks = [
        (Icon::Camera, "P"),
        (Icon::Video, "V"),
        (Icon::Waveform, "A"),
    ];
    let back = hint(
        icon_button::quiet_close_with(Icon::Back.directed().glyph(), false, Some(send.back)),
        t!(sn_capture_back),
        Why::Keys("Esc"),
        below,
    );
    let close = hint(
        icon_button::quiet_close(false, Some(send.close)),
        t!(sn_close),
        Why::Icon,
        below,
    );
    let end: Element<'a, M> = match mode {
        Mode::Audio => container(parts::record_button(t!(rec_record), send.record))
            .width(slot())
            .center_x(slot())
            .into(),
        _ => Space::new().width(slot()).into(),
    };
    let items = vec![
        grip::grip(send.grab),
        back,
        segmented::inline_keyed(&options(), &marks, mode, on_mode),
        end,
        close,
    ];
    let size = size();
    let row = dir::row(items).spacing(space::GAP).align_y(Center);
    surface(
        Material::Tray,
        radius::FULL,
        container(row).center_y(size.height),
    )
    .padding([0.0, space::BAR_PAD])
    .width(size.width)
    .height(size.height)
    .into()
}
