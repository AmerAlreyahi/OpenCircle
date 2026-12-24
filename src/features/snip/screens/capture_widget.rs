//! The capture widget (D-07 final): Picture | Video | Audio in one pill at the bar's spot
//! (bottom centre by default, dragged by its grip, remembered with the main bar's spot).
//! [grip] [Back] [Picture P | Video V | Audio A] [x]. The Back arrow is always at the start
//! edge; the widget never grows (its size depends only on the words of the app language).
use iced::widget::container;
use iced::{Center, Element, Size};

use crate::features::snip::screens::pick::Mode;
use crate::shared::kit::glass::gap;
use crate::shared::kit::icon::Icon;
use crate::shared::kit::scale::len;
use crate::shared::kit::surface::{Join, segment_row, tray};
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

/// The side of the Back and close buttons.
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

/// The widget's size (logical px): the main bar's height and tray padding, its parts in raised
/// segments like the bar's.
pub fn size() -> Size {
    scale::sized(|| {
        let seg = 2.0 * len(widget_e::ROOM);
        let lead = seg
            + len(SIDE)
            + segmented::keyed_width(&options())
            + slot()
            + 2.0 * len(widget_e::SEGMENT_GAP);
        let tail = seg + len(SIDE);
        Size::new(
            2.0 * len(widget_e::TRAY_PAD_X)
                + len(grip::SIZE.width)
                + lead
                + tail
                + 2.0 * gap(len(space::GAP)),
            len(widget_e::PILL_H) + 2.0 * len(widget_e::ROOM) + 2.0 * len(widget_e::TRAY_PAD_Y),
        )
    })
}

/// What the widget sends.
pub struct Send<M> {
    /// A press on the grip: the drag starts.
    pub grab: M,
    pub back: M,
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
    // never empty: Picture takes a screenshot, Video and Audio start recording
    let start: Element<'a, M> = match mode {
        Mode::Picture => button::regular_round(t!(sn_capture_go), true, Some(send.record)),
        Mode::Video | Mode::Audio => {
            parts::record_button(t!(rec_record), t!(rec_record), send.record)
        }
    };
    let grab = send.grab.clone();
    let end = container(start).width(slot()).center_x(slot());
    let lead = segment_row(vec![
        back,
        segmented::inline_keyed(&options(), &marks, mode, on_mode),
        end.into(),
    ]);
    let row = dir::row(vec![grip::grip(send.grab), lead, segment_row(vec![close])])
        .spacing(gap(len(space::GAP)))
        .align_y(Center);
    let size = size();
    let tray = tray(false, radius::FULL, Join::None, row)
        .padding([0.0, len(widget_e::TRAY_PAD_X)])
        .width(size.width)
        .height(size.height)
        .align_y(Center);
    // a press on its padding drags it too, like the bar's
    iced::widget::mouse_area(tray)
        .on_press(grab)
        .interaction(iced::mouse::Interaction::Grab)
        .into()
}
