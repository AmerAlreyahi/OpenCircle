//! The capture widget (D-07 final): Picture | Video | Audio in one pill at the bar's spot
//! (bottom centre by default, dragged by its grip, remembered with the main bar's spot).
//! [grip] [Picture P | Video V | Audio A] [Capture / Record] [x], straight on the tray: the switch
//! is the only group. Esc goes back to the main bar. The widget never grows (its size depends only
//! on the words of the app language).
use iced::widget::container;
use iced::{Center, Element, Size};

use crate::features::snip::screens::pick::Mode;
use crate::shared::kit::icon::Icon;
use crate::shared::kit::scale::len;
use crate::shared::kit::surface::{Join, tray};
use crate::shared::kit::text;
use crate::shared::kit::tokens::{Role, radius, space, widget_e};
use crate::shared::kit::tooltip::{Why, hint};
use crate::shared::kit::{button, dir, grip, icon_button, recording as parts, segmented};
use crate::shared::widget::scale;
use crate::t;

/// Its parts' labels, in switch order.
fn options() -> [(Mode, &'static str); 3] {
    [
        (Mode::Picture, t!(sn_mode_picture)),
        (Mode::Video, t!(sn_mode_video)),
        (Mode::Audio, t!(sn_mode_audio)),
    ]
}

/// The side of the close button.
const SIDE: f32 = widget_e::QUIET_X;

/// The end slot's labels: Capture (Picture) and Record (Video, Audio).
fn go_labels() -> [&'static str; 2] {
    [t!(sn_capture_go), t!(rec_record)]
}

/// The end slot's width: room for the widest start button (the red Record button: 14 px each
/// side, its dot (8) and the gap (7)), so the slot is never empty and the widget never grows.
fn slot() -> f32 {
    let role = Role::CONTROL;
    let widest = go_labels()
        .into_iter()
        .map(|l| text::width(l, text::size(role), text::font(role)).ceil())
        .fold(0.0, f32::max);
    widest + 2.0 * len(14.0) + len(8.0) + len(7.0)
}

/// The room at the tray's ends: the same as over a group's buttons in the main bar.
fn pad() -> f32 {
    len(widget_e::TRAY_PAD_X) + len(widget_e::ROOM)
}

/// The widget's size (logical px), as high as the main bar.
pub fn size() -> Size {
    scale::sized(|| {
        Size::new(
            2.0 * pad()
                + len(grip::SIZE.width)
                + segmented::keyed_width(&options())
                + slot()
                + len(SIDE)
                + 3.0 * len(space::GAP),
            len(widget_e::PILL_H) + 2.0 * len(widget_e::ROOM) + 2.0 * len(widget_e::TRAY_PAD_Y),
        )
    })
}

/// What the widget sends.
pub struct Send<M> {
    /// A press on the grip: the drag starts.
    pub grab: M,
    pub close: M,
    /// The end slot's start button (Picture: Capture; Video and Audio: Record).
    pub record: M,
}

pub fn view<'a, M: Clone + 'a>(
    mode: Mode,
    send: Send<M>,
    on_mode: impl Fn(Mode) -> M + 'a,
) -> Element<'a, M> {
    scale::drawn(scale::sized(|| view_sized(mode, send, on_mode)))
}

fn view_sized<'a, M: Clone + 'a>(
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
    let close = hint(
        icon_button::quiet_close(false, Some(send.close)),
        t!(sn_close),
        Why::Icon,
        below,
    );
    // never empty: Picture takes a screenshot, Video and Audio start recording
    let start: Element<'a, M> = match mode {
        Mode::Picture => button::regular_round(t!(sn_capture_go), true, Some(send.record)),
        Mode::Video | Mode::Audio => {
            parts::record_button(t!(rec_record), t!(rec_record), send.record)
        }
    };
    let grab = send.grab.clone();
    let end = container(start).width(slot()).center_x(slot());
    let row = dir::row(vec![
        grip::grip(send.grab),
        segmented::inline_keyed(&options(), &marks, mode, on_mode),
        end.into(),
        close,
    ])
    .spacing(len(space::GAP))
    .align_y(Center);
    let size = size();
    let tray = tray(false, radius::FULL, Join::None, row)
        .padding([0.0, pad()])
        .width(size.width)
        .height(size.height)
        .align_y(Center);
    // a press on its padding drags it too, like the bar's
    iced::widget::mouse_area(tray)
        .on_press(grab)
        .interaction(iced::mouse::Interaction::Grab)
        .into()
}
