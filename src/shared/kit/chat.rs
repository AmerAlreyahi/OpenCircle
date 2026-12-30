//! The AI chat's own parts (the widget's four states, owner 2026-12-28): the
//! composer's mode pills and model button, a suggestion card, a source chip, a
//! History search box and row, a picture's thumbnail, the drop zone, and a table's box.
use iced::font::Weight;
use iced::widget::canvas::{self, Frame, LineDash, Path, Stroke};
use iced::widget::tooltip::Position;
use iced::widget::{button as iced_button, column, container, mouse_area, stack, text as plain};
use iced::{Border, Center, Element, Fill, Point, Rectangle, Renderer, Size, Theme, mouse};

use super::dir;
use super::icon::{Icon, icon};
use super::text::{font, size, weight};
use super::themes::c;
use super::tile;
use super::tokens::{Role, radius};

/// The pills' height, and the source chips'.
const PILL: f32 = 32.0;
const SOURCE: f32 = 28.0;
/// A thumbnail, and its remove button.
const THUMB: Size = Size::new(64.0, 46.0);
const REMOVE: f32 = 22.0;
/// A file's card.
const FILE_WIDTH: f32 = 150.0;
const FILE_PAD: f32 = 10.0;
const FILE_ICON: f32 = 20.0;
const FILE_GAP: f32 = 8.0;
/// The History search box's height.
const SEARCH: f32 = 42.0;

/// A filled pill that lights under the cursor (`on`: raised, as something chosen).
fn pill<'a, M: Clone + 'a>(
    content: impl Into<Element<'a, M>>,
    on: bool,
    height: f32,
    press: M,
) -> Element<'a, M> {
    super::focus::press(
        tile::button(container(content).center_y(Fill))
            .height(height)
            .padding([0, 11])
            .style(move |_, status| iced_button::Style {
                background: Some(
                    match (on, tile::hot(status)) {
                        (true, false) => tile::raised(),
                        (_, true) => tile::raised_hover(),
                        (false, false) => tile::veil(),
                    }
                    .into(),
                ),
                text_color: c().text,
                border: Border::default().rounded(radius::FULL),
                ..iced_button::Style::default()
            }),
        radius::FULL,
        Some(press),
    )
    .into()
}

/// A word on a pill, 12 px medium.
fn word<'a>(s: impl plain::IntoFragment<'a>) -> plain::Text<'a> {
    plain(s).size(size(Role::CONTROL)).font(font(Role::CONTROL))
}

/// The composer's "Screen" / "Web": its glyph and word, raised while on.
pub fn mode<'a, M: Clone + 'a>(glyph: Icon, label: &'a str, on: bool, press: M) -> Element<'a, M> {
    let line = crate::dir_row![icon(glyph, 14.0), word(label)]
        .spacing(6)
        .align_y(Center);
    pill(line, on, PILL, press)
}

/// A pill with a word alone (Clear all, a table's Copy).
pub fn plain_pill<'a, M: Clone + 'a>(label: &'a str, press: M) -> Element<'a, M> {
    pill(word(label), false, PILL, press)
}

/// The accent pill with a glyph (a table's "Open in Excel").
pub fn accent_pill<'a, M: Clone + 'a>(glyph: Icon, label: &'a str, press: M) -> Element<'a, M> {
    let line = crate::dir_row![
        icon(glyph, 14.0),
        word(label).font(weight(Weight::Semibold))
    ]
    .spacing(6)
    .align_y(Center);
    super::focus::press(
        tile::button(container(line).center_y(Fill))
            .height(PILL)
            .padding([0, 12])
            .style(|_, status| iced_button::Style {
                background: Some(
                    match tile::hot(status) {
                        true => super::button::faded(c().accent, 0.85),
                        false => c().accent,
                    }
                    .into(),
                ),
                text_color: super::themes::on(c().accent),
                border: Border::default().rounded(radius::FULL),
                ..iced_button::Style::default()
            }),
        radius::FULL,
        Some(press),
    )
    .into()
}

/// The composer's model button: the model's name and a chevron, quiet.
pub fn model<'a, M: Clone + 'a>(name: String, press: M) -> Element<'a, M> {
    let line = crate::dir_row![word(name), icon(Icon::ChevronDown, 13.0)]
        .spacing(4)
        .align_y(Center);
    super::focus::press(
        tile::button(container(line).center_y(Fill))
            .height(PILL)
            .padding([0, 4])
            .style(|_, status| iced_button::Style {
                text_color: match tile::hot(status) {
                    true => c().text,
                    false => c().text_sub,
                },
                border: Border::default().rounded(radius::FULL),
                ..iced_button::Style::default()
            }),
        radius::FULL,
        Some(press),
    )
    .into()
}

/// A start suggestion: its glyph in the accent, the title and a line under it.
pub fn suggestion<'a, M: Clone + 'a>(
    glyph: Icon,
    title: &'a str,
    line: String,
    press: M,
) -> Element<'a, M> {
    let words = column![
        super::text::text(Role::ROW_TITLE, title).font(weight(Weight::Semibold)),
        super::text::sub(Role::NOTE, line),
    ]
    .align_x(dir::start());
    let content = column![icon(glyph, 18.0).color(c().accent), words]
        .spacing(8)
        .width(Fill)
        .align_x(dir::start());
    super::focus::press(
        tile::button(content)
            .width(Fill)
            .padding(12)
            .style(|_, status| iced_button::Style {
                background: Some(
                    match tile::hot(status) {
                        true => tile::raised_hover(),
                        false => tile::veil(),
                    }
                    .into(),
                ),
                text_color: c().text,
                border: Border::default().rounded(radius::CHAT),
                ..iced_button::Style::default()
            }),
        radius::CHAT,
        Some(press),
    )
    .into()
}

/// A page an answer used: its number in the accent and its title, cut to 28
/// characters. The title is the page's own word; `host`, where the link really
/// goes, shows whole in the tooltip.
pub fn source<'a, M: Clone + 'a>(n: usize, title: &str, host: String, press: M) -> Element<'a, M> {
    let title = match title.chars().count() > 28 {
        true => format!("{}…", title.chars().take(27).collect::<String>()),
        false => title.to_string(),
    };
    let line = crate::dir_row![
        word(n.to_string())
            .font(weight(Weight::Semibold))
            .color(c().accent),
        word(title).font(weight(Weight::Normal)),
    ]
    .spacing(6)
    .align_y(Center);
    #[cfg(test)]
    super::tooltip::TIPS.with(|t| t.borrow_mut().push(host.clone()));
    super::tooltip::cut(pill(line, false, SOURCE, press), host)
}

/// A picture's thumbnail (64x46, cut to it beforehand), `remove` a round x over its
/// top corner and its name.
pub fn picture<'a, M: Clone + 'a>(
    handle: iced::widget::image::Handle,
    remove: Option<(M, &'a str)>,
) -> Element<'a, M> {
    let picture = iced::widget::image(handle)
        .width(THUMB.width)
        .height(THUMB.height)
        .content_fit(iced::ContentFit::Fill);
    removable(picture.into(), THUMB.width, remove)
}

/// A file's thumbnail, as high as a picture's: its `glyph`, its name (cut) and its kind.
pub fn file<'a, M: Clone + 'a>(
    glyph: Icon,
    name: &str,
    remove: Option<(M, &'a str)>,
) -> Element<'a, M> {
    use super::text::{self, cut};
    let (stem, kind) = name.rsplit_once('.').unwrap_or((name, ""));
    let room = FILE_WIDTH - 2.0 * FILE_PAD - FILE_ICON - FILE_GAP;
    let stem = cut(stem, text::size(Role::NOTE), font(Role::NOTE), room);
    let words = column![
        text::text(Role::NOTE, stem).wrapping(iced::advanced::text::Wrapping::None),
        text::sub(Role::NOTE, kind.to_uppercase()),
    ]
    .align_x(dir::start());
    let sheet = container(icon(glyph, FILE_ICON)).style(|_| container::Style {
        text_color: Some(super::glass::link()),
        ..container::Style::default()
    });
    let card = container(
        dir::row([sheet.into(), words.into()])
            .spacing(FILE_GAP)
            .align_y(Center),
    )
    .width(FILE_WIDTH)
    .height(THUMB.height)
    .padding([0.0, FILE_PAD])
    .align_x(dir::start())
    .align_y(Center)
    .style(|_| container::Style {
        background: Some(super::glass::well(tile::veil()).into()),
        border: Border::default().rounded(radius::CHAT),
        ..container::Style::default()
    });
    removable(card.into(), FILE_WIDTH, remove)
}

/// `thumb`, `width` wide, with `remove`'s round x over its top corner.
fn removable<'a, M: Clone + 'a>(
    thumb: Element<'a, M>,
    width: f32,
    remove: Option<(M, &'a str)>,
) -> Element<'a, M> {
    let Some((msg, tip)) = remove else {
        return thumb;
    };
    let x = super::focus::press(
        tile::button(container(icon(Icon::Close, 11.0)).center(Fill))
            .width(REMOVE)
            .height(REMOVE)
            .padding(0)
            .style(|_, _| iced_button::Style {
                background: Some(c().text.into()),
                text_color: c().bg,
                border: Border::default()
                    .rounded(radius::FULL)
                    .width(2)
                    .color(c().track),
                ..iced_button::Style::default()
            }),
        radius::FULL,
        Some(msg),
    );
    let x = super::tooltip::hint(x, tip, super::tooltip::Why::Icon, Position::Top);
    let out = REMOVE / 3.0;
    let under = container(thumb).padding(iced::Padding {
        top: out,
        left: out,
        right: out,
        bottom: 0.0,
    });
    let over = container(x).width(width + 2.0 * out).align_x(dir::end());
    stack![under, over].into()
}

/// The History search box: a glyph and the borderless field, on the composer's fill.
pub fn search_box<'a, M: Clone + 'a>(field: iced::widget::TextInput<'a, M>) -> Element<'a, M> {
    let field = field
        .padding(0)
        .size(size(Role::CHAT))
        .font(font(Role::CHAT))
        .width(Fill)
        .style(|_, _| iced::widget::text_input::Style {
            background: iced::Color::TRANSPARENT.into(),
            border: Border::default(),
            icon: c().text_muted,
            placeholder: c().text_muted,
            value: c().text,
            selection: tile::tint(),
        });
    let line = crate::dir_row![icon(Icon::Search, 16.0).color(c().text_sub), field]
        .spacing(10)
        .align_y(Center);
    container(line)
        .padding([0, 14])
        .center_y(SEARCH)
        .width(Fill)
        .style(|_| container::Style {
            background: Some(super::glass::well(tile::veil()).into()),
            border: Border::default().rounded(radius::CHAT),
            ..container::Style::default()
        })
        .into()
}

/// A saved chat: its title over its time and size, `ends` (star, delete) after
/// them; filled while `lit` (under the cursor, or the open one). `hover(true)`
/// as the cursor comes on, `hover(false)` as it leaves.
pub struct Row<'a, M> {
    pub title: &'a str,
    pub meta: String,
    pub lit: bool,
    pub ends: Vec<Element<'a, M>>,
    pub open: M,
    pub enter: M,
    pub exit: M,
}

pub fn history_row<'a, M: Clone + 'a>(row: Row<'a, M>) -> Element<'a, M> {
    let lines = column![
        super::text::text(Role::ROW_TITLE, row.title)
            .wrapping(plain::Wrapping::None)
            .width(Fill)
            .align_x(dir::start()),
        super::text::sub(Role::NOTE, row.meta),
    ]
    .width(Fill)
    .align_x(dir::start());
    let open = super::focus::press(
        tile::button(container(lines).width(Fill).clip(true))
            .width(Fill)
            .padding([9, 12])
            .style(|_, _| iced_button::Style {
                text_color: c().text,
                ..iced_button::Style::default()
            }),
        radius::CHAT,
        Some(row.open),
    );
    let mut parts: Vec<Element<'a, M>> = vec![open.into()];
    parts.extend(row.ends);
    let line = dir::row(parts).align_y(Center);
    let lit = row.lit;
    let filled = container(line)
        .width(Fill)
        .style(move |_| container::Style {
            background: lit.then(|| tile::veil().into()),
            border: Border::default().rounded(radius::CHAT),
            ..container::Style::default()
        });
    mouse_area(filled)
        .on_enter(row.enter)
        .on_exit(row.exit)
        .into()
}

/// An answer's table on the composer's fill, its actions in a row under a line.
pub fn table_box<'a, M: 'a>(
    table: impl Into<Element<'a, M>>,
    actions: Vec<Element<'a, M>>,
) -> Element<'a, M> {
    let line = iced::widget::rule::horizontal(1).style(|_| iced::widget::rule::Style {
        color: c().divider,
        radius: 0.0.into(),
        fill_mode: iced::widget::rule::FillMode::Full,
        snap: true,
    });
    let actions = container(dir::row(actions).spacing(6)).padding(8);
    container(column![table.into(), line, actions].width(Fill))
        .width(Fill)
        .clip(true)
        .style(|_| container::Style {
            background: Some(super::glass::well(tile::veil()).into()),
            border: Border::default().rounded(radius::CHAT),
            ..container::Style::default()
        })
        .into()
}

/// The dashed accent box over the chat while files are held above it.
pub fn drop_zone<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    let dashes = iced::widget::canvas(Dashes).width(Fill).height(Fill);
    let content = container(content.into()).center(Fill).padding(16);
    stack![dashes, content].width(Fill).height(Fill).into()
}

struct Dashes;

impl<M> canvas::Program<M> for Dashes {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        const LINE: f32 = 2.0;
        let mut frame = Frame::new(renderer, bounds.size());
        let inner = Size::new(
            (bounds.width - LINE).max(0.0),
            (bounds.height - LINE).max(0.0),
        );
        let path = Path::rounded_rectangle(
            Point::new(LINE / 2.0, LINE / 2.0),
            inner,
            radius::CHAT.into(),
        );
        frame.fill(&path, super::button::faded(c().accent, 0.10));
        frame.stroke(
            &path,
            Stroke {
                line_dash: LineDash {
                    segments: &super::area::DASH,
                    offset: 0,
                },
                ..Stroke::default().with_color(c().accent).with_width(LINE)
            },
        );
        vec![frame.into_geometry()]
    }
}
