//! What's new, a widget of its own (owner, 2026-12-30: design 7): the tools this version changed on
//! the left, a dot on each not looked at yet; what changed in the open one on the right. Opened by the
//! "Updated" pill, or by itself after Restart now. The list is the version's own
//! (`shared::whats_new`). The chosen row glides, the right side rises in, the window fades.
use iced::widget::{Space, column, container};
use iced::{Center, Element, Fill, Size};

use crate::features::settings::Section;
use crate::shared::app_language::{S, fmt, tr};
use crate::shared::kit::button::{Kind as Button, button, dialog, dialog_width, label};
use crate::shared::kit::icon::{Icon, icon};
use crate::shared::kit::icon_button::{State as IconState, pill_icon};
use crate::shared::kit::nav_card::{Between, Entry, ITEM, tools};
use crate::shared::kit::news_card::{Line, news_card};
use crate::shared::kit::surface::{Material, hanging};
use crate::shared::kit::text::{font, lines, text};
use crate::shared::kit::tokens::{Role, radius, space};
use crate::shared::kit::{dir, logo, motion};
use crate::shared::whats_new::{Kind, Page, VERSION, on, pages};
use crate::t;

/// The corners the window is cut to.
pub const RADIUS: f32 = radius::DRAWER;
const WIDTH: f32 = 660.0;
const PAD: f32 = 16.0;
const GAP: f32 = 14.0;
const HEAD: f32 = 36.0;
const LOGO: f32 = 22.0;
const MORE_GAP: f32 = 6.0;
const FOOT: f32 = 32.0;
const TOOLS: f32 = 224.0;
/// The right side: its width, and its card's words (`news_card`: padding 16, dot 8, gap 10).
const RIGHT: f32 = WIDTH - 2.0 * PAD - GAP - TOOLS;
const WORDS: f32 = RIGHT - 32.0 - 18.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    open: Page,
    /// Looked at: no dot any more.
    seen: Vec<Page>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Msg {
    /// The heading was pressed: the window follows the pointer.
    Drag,
    Open(Page),
    /// "Open OpenCircle": the main window, at the open tool's page.
    App,
    /// "Full release notes".
    Notes,
    Close,
}

impl News {
    pub fn new() -> Option<News> {
        let open = *pages().first()?;
        Some(News {
            open,
            seen: vec![open],
        })
    }

    /// The main window's page of the open tool.
    pub fn section(&self) -> Section {
        section(self.open)
    }

    pub fn open(&mut self, page: Page) {
        self.open = page;
        if !self.seen.contains(&page) {
            self.seen.push(page);
        }
    }

    /// The window's size (logical px): high enough for every tool, so it stays put.
    pub fn size(&self) -> Size {
        let high = |page: &Page| {
            let words = on(*page).map(|c| {
                let n = lines(
                    tr(c.words),
                    Role::ROW_DESC.size,
                    font(Role::ROW_DESC),
                    WORDS,
                );
                n.max(1) as f32 * Role::ROW_DESC.size * 1.5 + 8.0
            });
            words.sum::<f32>()
        };
        let card = pages().iter().map(high).fold(0.0, f32::max) + 28.0 + 24.0;
        let right = card + space::GAP + FOOT;
        let left = pages().len() as f32 * (ITEM + 2.0);
        let body = right.max(left).ceil();
        Size::new(WIDTH, 2.0 * PAD + HEAD + GAP + body)
    }
}

fn section(page: Page) -> Section {
    match page {
        Page::General => Section::General,
        Page::Appearance => Section::Appearance,
        Page::Circle => Section::Look,
        Page::Ai => Section::Ai,
        Page::Translate => Section::Translate,
        Page::Capture => Section::Capture,
        Page::Help => Section::Help,
    }
}

/// The tool's name and glyph, as the main window's sidebar has them.
fn named(page: Page) -> (&'static str, char) {
    match page {
        Page::Help => (t!(nav_help), Icon::Help.glyph()),
        page => crate::features::settings::named(section(page)),
    }
}

pub fn view(news: &News, radius: f32) -> Element<'_, Msg> {
    let title = container(text(Role::CARD_HEADING, fmt(S::wn_title, &[&VERSION])))
        .width(Fill)
        .align_x(dir::start());
    let close = pill_icon(Icon::Close.glyph(), IconState::default(), Some(Msg::Close));
    let head = dir::row([
        iced::widget::image(logo::logo(22))
            .width(LOGO)
            .height(LOGO)
            .into(),
        title.into(),
        close,
    ])
    .spacing(space::GAP)
    .height(HEAD)
    .align_y(Center);
    let head = iced::widget::mouse_area(head).on_press(Msg::Drag);

    let pages = pages();
    let rows: Vec<Entry<'_>> = (pages.iter())
        .map(|page| {
            let (label, glyph) = named(*page);
            Entry {
                label,
                glyph,
                tail: None,
                dot: !news.seen.contains(page),
                group: 0,
            }
        })
        .collect();
    let active = pages.iter().position(|p| *p == news.open);
    let left = container(tools(&rows, active, Between::Gap, |i| Msg::Open(pages[i]))).width(TOOLS);

    let changes: Vec<Line> = on(news.open)
        .map(|c| Line {
            text: tr(c.words),
            new: c.kind == Kind::New,
        })
        .collect();
    let (name, _) = named(news.open);
    let card = news_card(name.to_string(), &changes);
    let more = dir::row([icon(Icon::External, 13.0).into(), label(t!(wn_full)).into()])
        .spacing(MORE_GAP)
        .align_y(Center);
    let more = button(more, Button::Quiet, Some(Msg::Notes));
    let words = t!(wn_open);
    let app = dialog(words, dialog_width(&[words]), Button::Accent, Msg::App);
    let foot = dir::row([more, app]).spacing(GAP).align_y(Center);
    let right = column![
        motion::chat_in(card, news.open as u64),
        Space::new().height(Fill),
        container(foot).width(Fill).height(FOOT).align_x(dir::end()),
    ]
    .width(Fill);

    let body = dir::row([left.into(), right.into()]).spacing(GAP);
    hanging(Material::Tray, radius, column![head, body].spacing(GAP))
        .reading()
        .padding(PAD)
        .width(Fill)
        .height(Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::kit::testing::{golden, shot};

    /// Each tool with changes has its dot until it is opened; the right side is the open one's.
    #[test]
    fn a_tools_dot_goes_when_it_is_opened() {
        let mut news = News::new().unwrap();
        assert_eq!((news.open, news.seen.len()), (Page::Ai, 1));
        let size = news.size();
        let texts = shot::texts(view(&news, RADIUS));
        assert!(texts.iter().any(|t| t == "What's new in OpenCircle 1.2.0"));
        assert!(
            texts
                .iter()
                .any(|t| t == "Open a table from an answer in Excel")
        );
        news.open(Page::Capture);
        news.open(Page::Capture);
        assert_eq!(news.seen, [Page::Ai, Page::Capture]);
        let texts = shot::texts(view(&news, RADIUS));
        assert!(
            texts
                .iter()
                .any(|t| t == "A soft glow marks what you record")
        );
        assert_eq!(news.size(), size, "it stays put");
        let x = iced::Point::new(size.width - PAD - 14.0, PAD + HEAD / 2.0);
        assert_eq!(shot::click(view(&news, RADIUS), size, x), [Msg::Close]);
        let app = iced::Point::new(size.width - PAD - 30.0, size.height - PAD - FOOT / 2.0);
        assert_eq!(shot::click(view(&news, RADIUS), size, app), [Msg::App]);
        assert_eq!(news.section(), Section::Capture, "at the open tool's page");
    }

    #[test]
    fn whats_new_matches_its_golden_images() {
        let mut news = News::new().unwrap();
        news.open(Page::Capture);
        for ar in [false, true] {
            let _ar = ar.then(crate::shared::kit::testing::arabic);
            let ui = if ar { "-ar" } else { "" };
            golden::each_theme(|theme, failed| {
                let file = format!("whats-new{ui}-{}", theme.id);
                let draw = || view(&news, RADIUS);
                failed.extend(golden::check("screens", &file, news.size(), &[1.0], draw));
            });
        }
    }

    #[test]
    fn l01_whats_new_is_readable_in_every_language() {
        let bad = crate::shared::kit::testing::every_language(|| {
            let mut news = News::new().unwrap();
            let pages = pages().into_iter();
            pages
                .flat_map(|page| {
                    news.open(page);
                    shot::unreadable(|| view(&news, RADIUS), news.size())
                })
                .collect()
        });
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
