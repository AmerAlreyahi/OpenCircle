//! `SettingRow`: a title (13 px / 500, `title`) and a description (11.5 px,
//! `text_sub`) on the left, the control on the right, a hairline under it.
//! Every row's control sits in one column (owner, 2026-10-28): the same left
//! edge and width (`size::CONTROL_COLUMN`) on every page, centred on the
//! row, which is at least `size::ROW_MIN` tall inside the same padding.
use iced::widget::text::IntoFragment;
use iced::widget::{Id, Space, column, container};
use iced::{Element, Fill, Padding};

use super::divider::divider;
use super::tokens::{Role, size, space};

/// The id of the row `highlighting` marks (a search hit: the page scrolls to it).
pub const MARKED: &str = "setting-row-marked";

/// The description's gap under the title (`mt-0.5`).
const DESC_GAP: f32 = 2.0;
/// Between the text and the control (`gap-x-4`), and its right pad (`pr-2`).
const GAP: f32 = 16.0;
const TEXT_PAD: f32 = 8.0;
/// A block's gap between the text and its cards (`space-y-2`).
const BLOCK_GAP: f32 = 8.0;
/// The control column's container (the layout test finds every row's).
pub const CONTROL: &str = "setting-row-control";
/// A row's single button (`action`), for the harmony test.
pub const ACTION: &str = "setting-row-action";

/// A row's title: `ROW_TITLE` text.
pub fn title<'a, Message: 'a>(s: impl IntoFragment<'a>) -> Element<'a, Message> {
    let s = s.into_fragment();
    LAST_TITLE.with(|t| *t.borrow_mut() = s.to_string());
    super::text::text(Role::ROW_TITLE, s).into()
}

// ---- Settings search (F13): the rows' own words, no second list to keep ----

thread_local! {
    /// The title of the row being built (set by `title`).
    static LAST_TITLE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    /// While `harvest` runs: every (title, description) built.
    static HARVEST: std::cell::RefCell<Option<Vec<(String, String)>>> = const { std::cell::RefCell::new(None) };
    /// While `ruled_by_section` builds a section's rows: they draw no hairline of their own.
    static SECTION_RULES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The row title `highlighting` marks.
    static HIGHLIGHT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Runs `build` and returns what it built plus the (title, description) of every
/// `row` / `block` in it, in order. ponytail: a row built without `title` + `row` / `block`
/// is not listed; add when a page needs it.
pub fn harvest<T>(build: impl FnOnce() -> T) -> (T, Vec<(String, String)>) {
    HARVEST.with(|h| *h.borrow_mut() = Some(Vec::new()));
    let built = build();
    let found = HARVEST.with(|h| h.borrow_mut().take()).unwrap_or_default();
    (built, found)
}

/// Runs `build`; the row titled `title` is drawn marked (a search hit).
pub fn highlighting<T>(title: Option<&str>, build: impl FnOnce() -> T) -> T {
    HIGHLIGHT.with(|h| *h.borrow_mut() = title.map(str::to_string));
    let built = build();
    HIGHLIGHT.with(|h| *h.borrow_mut() = None);
    built
}

/// Runs `build` (a section's rows): every `row` and `block` in it draws no hairline, the section rules
/// between them (Settings round 2: no rule after the last row).
pub fn ruled_by_section<T>(build: impl FnOnce() -> T) -> T {
    let before = SECTION_RULES.replace(true);
    let built = build();
    SECTION_RULES.set(before);
    built
}

/// Notes the row just built: its title is the one `title` set for it (taken here, so
/// a row built without one is not given the last row's), for `harvest` and `highlighting`.
fn note(desc: &str) -> bool {
    let title = LAST_TITLE.with(|t| std::mem::take(&mut *t.borrow_mut()));
    HARVEST.with(|h| {
        if let Some(found) = h.borrow_mut().as_mut() {
            found.push((title.clone(), desc.to_string()));
        }
    });
    !title.is_empty() && HIGHLIGHT.with(|h| h.borrow().as_deref() == Some(title.as_str()))
}

/// A line of a page that is not a `row` (a Privacy table line, an About credit) but can be
/// found by the search: its title and words. Draws nothing.
pub fn indexed(title: &str, desc: &str) {
    HARVEST.with(|h| {
        if let Some(found) = h.borrow_mut().as_mut() {
            found.push((title.to_string(), desc.to_string()));
        }
    });
}

fn text_block<'a, Message: 'a>(
    title: Element<'a, Message>,
    desc: impl IntoFragment<'a>,
) -> iced::widget::Column<'a, Message> {
    let mut block = column![title]
        .spacing(DESC_GAP)
        .align_x(super::dir::start());
    let desc = desc.into_fragment();
    if !desc.is_empty() {
        block =
            block.push(super::text::sub(Role::ROW_DESC, desc).line_height(super::dir::line(1.6)));
    }
    block
}

fn ruled<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    marked: bool,
) -> Element<'a, Message> {
    ruled_with(content, marked, true)
}

fn highlight<'a, Message: 'a>(
    row: iced::widget::Container<'a, Message>,
) -> iced::widget::Container<'a, Message> {
    row.id(Id::new(MARKED))
        .style(|_| iced::widget::container::Style {
            background: Some(super::themes::c().accent_soft.into()),
            border: iced::Border::default().rounded(super::tokens::radius::CONTROL),
            ..Default::default()
        })
}

/// A part of a page that is not a `row` (an `indexed` line), drawn marked when the search
/// hit is one of `titles`.
pub fn found<'a, Message: 'a>(
    titles: &[&str],
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let hit = HIGHLIGHT.with(|h| (h.borrow().as_deref()).is_some_and(|t| titles.contains(&t)));
    match hit {
        true => highlight(container(content)).into(),
        false => content.into(),
    }
}

fn ruled_with<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    marked: bool,
    rule: bool,
) -> Element<'a, Message> {
    let in_section = SECTION_RULES.get();
    let rule = rule && !in_section;
    let pad_y = if in_section {
        super::tokens::settings::ROW_PAD_Y
    } else {
        space::ROW_Y
    };
    let row = container(content).padding([pad_y, 0.0]);
    let row = match marked {
        true => highlight(row.padding([pad_y, space::GAP])),
        false => row,
    };
    match rule {
        true => column![row, divider()].into(),
        false => row.into(),
    }
}

/// The text, then the control in the page's control column.
pub fn row<'a, Message: 'a>(
    title: Element<'a, Message>,
    desc: impl IntoFragment<'a>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    row_with(title, desc, control, true)
}

/// `row` without its hairline: for `card`, which rules between its rows only.
pub fn plain<'a, Message: 'a>(
    title: Element<'a, Message>,
    desc: impl IntoFragment<'a>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    row_with(title, desc, control, false)
}

fn row_with<'a, Message: 'a>(
    title: Element<'a, Message>,
    desc: impl IntoFragment<'a>,
    control: impl Into<Element<'a, Message>>,
    rule: bool,
) -> Element<'a, Message> {
    let desc = desc.into_fragment();
    let marked = note(&desc);
    let text = container(text_block(title, desc))
        .width(Fill)
        .align_x(super::dir::start())
        .padding(super::dir::pad(Padding::ZERO.right(TEXT_PAD)));
    let control = container(control)
        .id(Id::new(CONTROL))
        .width(size::CONTROL_COLUMN);
    ruled_with(
        // (the strut keeps a short row at the least height)
        crate::dir_row![
            Space::new().height(size::ROW_MIN),
            text,
            Space::new().width(GAP),
            control
        ]
        .align_y(iced::Center),
        marked,
        rule,
    )
}

/// A row whose control is one button (owner, 2026-11-11): it fills the control
/// column, as tall as the segmented control beside it, its label centred. The
/// secondary look (`Elevated`); a quiet or removing kind keeps its own look, centred.
/// Two buttons in one row: `dir_row![action(..), action(..)].spacing(space::GAP)`
/// (each takes half the column).
pub fn action<'a, Message: Clone + 'a>(
    label: &'a str,
    kind: super::button::Kind,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    action_with(super::button::label(label), kind, on_press)
}

/// `action` with its own content (a label in another colour, a glyph).
pub fn action_with<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    kind: super::button::Kind,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    use super::button::{Kind, button, control};
    let h = super::segmented::TRACK_H;
    let one = match kind {
        Kind::Elevated => control(content, h, on_press),
        _ => container(button(content, kind, on_press))
            .center(Fill)
            .height(h)
            .into(),
    };
    container(one).id(Id::new(ACTION)).width(Fill).into()
}

/// A question's Cancel as a row's `action` (Elevated): focused when the
/// question opens (`focus::CANCEL`), so Enter cancels.
pub fn cancel<'a, Message: Clone + 'a>(label: &'a str, on_press: Message) -> Element<'a, Message> {
    let h = super::segmented::TRACK_H;
    let stop = super::button::control_stop(super::button::label(label), h, Some(on_press));
    container(stop.id(super::focus::CANCEL))
        .id(Id::new(ACTION))
        .width(Fill)
        .into()
}

/// A row control of a field and its buttons on one line, within the
/// control column (the field takes what the buttons leave): every "field +
/// buttons" control (the save folder, a key), so its row keeps the normal
/// height.
pub fn field_with<'a, Message: 'a>(
    field: impl Into<Element<'a, Message>>,
    buttons: impl IntoIterator<Item = Element<'a, Message>>,
) -> super::dir::DirRow<'a, Message> {
    let field: Element<'a, Message> = container(field).width(Fill).into();
    super::dir::row(std::iter::once(field).chain(buttons))
        .spacing(super::tokens::space::GAP)
        .align_y(iced::Center)
}

/// A block of cards (`py-2.5 space-y-2`): the text, then `content` across
/// the row under it.
pub fn block<'a, Message: 'a>(
    title: Element<'a, Message>,
    desc: &'a str,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let marked = note(desc);
    let gap = if SECTION_RULES.get() {
        super::tokens::settings::BLOCK_GAP
    } else {
        BLOCK_GAP
    };
    ruled(
        column![text_block(title, desc), content.into()]
            .spacing(gap)
            .align_x(super::dir::start()),
        marked,
    )
}
