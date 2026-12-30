//! What the result cards show (the design's app-states cards: Recognised
//! text, Browser hand-off, Ask AI without a key), composed from kit parts
//! only, in the one result card frame (`kit::panel_frame::chat_frame`).
use crate::shared::kit::scale::len;
use std::sync::Arc;

use crate::shared::app_language::{S, fmt, tr};
use crate::t;

use iced::widget::tooltip::Position;
use iced::widget::{column, container, markdown as md, mouse_area, stack};
use iced::{Center, Element, Fill, Rectangle, Size};

use super::{AiChat, Copied, LOG, Msg, PICKS, State, classifier, picked};
use crate::app::keys;
use crate::features::ask_ai::ask::{Added, Chat, PRESETS, Setup, Status, Turn, Unread};
use crate::features::ask_ai::providers::{self, Preset};
use crate::features::ask_ai::screens::model_list;
use crate::features::ask_ai::{AiError, Fix};
use crate::shared::config::{self, StaysOpen};
use crate::shared::kit::bubble::bubble;
use crate::shared::kit::button::{Kind, button, cta_label, label};
use crate::shared::kit::chat as kit_chat;
use crate::shared::kit::chip::Tone;
use crate::shared::kit::dir;
use crate::shared::kit::dropdown::dropdown;
use crate::shared::kit::error_card::{ErrorCard, Words, error_card};
use crate::shared::kit::icon::Icon;
use crate::shared::kit::icon_button::{State as IconState, pill_icon};
use crate::shared::kit::markdown;
use crate::shared::kit::markdown::Act;
use crate::shared::kit::motion;
use crate::shared::kit::panel_frame::{self as frame, Event, Header};
use crate::shared::kit::scroll::scroll;
use crate::shared::kit::segmented::segmented;
use crate::shared::kit::spinner;
use crate::shared::kit::text::{self, error, sub};
use crate::shared::kit::text_area::text_area;
use crate::shared::kit::tokens::{Role, space};
use crate::shared::kit::tooltip::{Why, hint};
use crate::shared::kit::wrap::{Hook, wrap};
use crate::shared::kit::{chip, field};

/// A card's body and its footer.
type Part<'a> = (Element<'a, Msg>, Option<Element<'a, Msg>>);

/// The AI chat's title (the design's header).
const CHAT_TITLE: &str = "OpenCircle AI";
/// Between a chat's turns (`space-y-4`).
const TURN_GAP: f32 = 16.0;
/// Between a card's blocks (`.as-note` margins, the textarea's top).
const STACK: f32 = 10.0;
/// Between the actions of a row (`.as-actions` gap 8; a call to action
/// and quiet text, as the update card).
const ACTIONS_GAP: f32 = 16.0;
/// Between chips (`gap-2`).
const CHIPS_GAP: f32 = 8.0;
/// Between the header's buttons.
const HEAD_GAP: f32 = 8.0;
/// The start state's picture at its tallest, and the card's height without it.
const START_PICTURE: f32 = 280.0;
const START_REST: f32 = 450.0;

/// The result card for `header` at `at` on a `screen`: the kit's frame, with
/// no close button (Esc, or a click outside it). `hover`: the pointer is on
/// its resize edge.
#[allow(clippy::too_many_arguments)]
pub fn card<'a, M: Clone + 'a>(
    header: Header<'a>,
    body: impl Into<Element<'a, M>>,
    footer: Option<Element<'a, M>>,
    at: Rectangle,
    screen: Size,
    hover: bool,
    on: impl Fn(Event) -> M,
) -> Element<'a, M> {
    frame::chat_frame(header, None, body, footer, at, screen, hover, on)
}

/// The pages an answer used, as numbered chips: each opens its page; "+N"
/// shows the rest (W59).
fn sources<'a>(
    turn: usize,
    hits: &'a [crate::features::ask_ai::web::Hit],
    all: bool,
) -> Element<'a, Msg> {
    use crate::features::ask_ai::web::SHOWN;
    let shown = if all {
        hits.len()
    } else {
        hits.len().min(SHOWN)
    };
    let mut line: Vec<Element<'a, Msg>> = Vec::new();
    for (n, h) in hits[..shown].iter().enumerate() {
        let host = crate::shared::platform::sys::open::web_host(&h.url).unwrap_or_default();
        let title = crate::shared::platform::sys::open::visible(&h.title);
        let title = match title.is_empty() {
            true => host.strip_prefix("www.").unwrap_or(&host),
            false => &title,
        }
        .to_string();
        let open = Msg::Answer(Act::Link(h.url.clone()));
        line.push(kit_chat::source(n + 1, &title, host, open));
    }
    if shown < hits.len() {
        let more = format!("+{}", hits.len() - shown);
        line.push(button(
            label(more),
            Kind::Quiet,
            Some(Msg::AllSources(turn)),
        ));
    }
    iced::widget::row(dir::order(line))
        .spacing(len(6.0))
        .align_y(Center)
        .wrap()
        .into()
}

/// A card's note (`.as-note`): 12 px secondary text.
pub fn note<'a>(line: impl iced::widget::text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    sub(Role::NOTE, line).line_height(1.65)
}

/// The call to action and the other choices of a card (`.as-actions`): the
/// first fills the row in the accent, the rest are quiet text.
pub fn actions<'a, M: Clone + 'a>(
    main: (&'a str, M),
    others: impl IntoIterator<Item = (&'a str, M)>,
) -> Element<'a, M> {
    let mut line = dir::row([button(cta_label(main.0, None), Kind::Accent, Some(main.1))])
        .spacing(len(ACTIONS_GAP))
        .align_y(Center);
    for (name, msg) in others {
        line = line.push(button(label(name), Kind::Quiet, Some(msg)));
    }
    line.into()
}

impl AiChat {
    /// The panel as the floating result card at `at` on a `screen`;
    /// `hover`: the pointer is on its resize edge. Its text at the chat's
    /// zoom (Ctrl+= / Ctrl+- / Ctrl+0 while its window, or the overlay it is
    /// drawn in, has the keyboard).
    pub fn view(&self, at: Rectangle, screen: Size, hover: bool) -> Element<'_, Msg> {
        let card = crate::shared::widget::scale::sized(|| {
            text::zoomed(f32::from(self.zoom) / 100.0, || {
                self.card(at, screen, hover)
            })
        });
        wrap(crate::shared::widget::scale::drawn(card), ZoomKeys)
    }

    fn card(&self, at: Rectangle, screen: Size, hover: bool) -> Element<'_, Msg> {
        let State::Ask {
            setup,
            chat,
            answers,
            include,
            ..
        } = &self.state;
        let (body, footer) = match self.history {
            true => self.history_view(),
            false => self.ask_view(setup.as_ref(), chat, answers, *include, at),
        };
        // (the chat and History, one coming in for the other)
        let body = motion::chat_in(body, u64::from(self.history));
        // files held over the chat: the drop zone takes the log's place
        let body = match self.held_files.is_empty() {
            true => body,
            false => self.drop_view(),
        };
        let header = Header {
            glyph: crate::features::ask_ai::ask::ACTION.icon,
            title: CHAT_TITLE,
            chip: None,
            logo: Some(crate::shared::kit::logo::logo(16)),
            menu: true,
            held: self.held,
            edge: self.edge,
        };
        // the header's end: a new chat, History, the pin (pins / unpins) and the x
        let end = |glyph: Icon, active, msg, tip| {
            let state = IconState {
                active,
                ..Default::default()
            };
            let button = pill_icon(glyph.glyph(), state, Some(msg));
            hint(button, tip, Why::Icon, Position::Bottom)
        };
        // pinned: "pin-off" on the filled (active) button, so it reads at a glance
        let (pin, pin_tip) = match self.pinned {
            true => (Icon::Unpin, t!(chat_unpin)),
            false => (Icon::Pin, t!(chat_pin)),
        };
        let ends = dir::row([
            end(Icon::Plus, false, Msg::NewChat, t!(chat_new_tip)),
            end(Icon::Clock, self.history, Msg::History, t!(nav_history)),
            end(pin, self.pinned, Msg::Pin, pin_tip),
            end(Icon::Close, false, Msg::Close, t!(chat_close)),
        ])
        .spacing(len(HEAD_GAP))
        .align_y(Center);
        let card = frame::chat_frame(
            header,
            Some(ends.into()),
            body,
            footer,
            at,
            screen,
            hover,
            Msg::Card,
        );
        match self.drawer {
            true => {
                let inside = self.drawer_view();
                stack![card, motion::chat_in(frame::drawer(inside, at), 0)]
                    .width(Fill)
                    .height(Fill)
                    .into()
            }
            false => card,
        }
    }

    fn ask_view<'a>(
        &'a self,
        setup: Option<&'a Result<Arc<Setup>, String>>,
        chat: &'a Chat,
        answers: &'a [(String, md::Content)],
        include: bool,
        at: Rectangle,
    ) -> Part<'a> {
        let Some(Ok(ready)) = setup else {
            let line: Element<'a, Msg> = match setup {
                Some(Err(steps)) => scroll(note(steps.as_str())).height(Fill).into(),
                _ => note(t!(chat_ready)).into(),
            };
            return (line, None);
        };

        let browser = ready.browser();
        let streaming = chat.status == Status::Streaming;
        let mut log = column![].spacing(len(TURN_GAP)).width(Fill);
        for (i, turn) in chat.turns.iter().enumerate() {
            let last = i + 1 == chat.turns.len();
            let question = self.question(i, turn, !streaming && !browser);
            log = log.push(motion::chat_in(question, 0));
            let mut answer = column![].spacing(len(STACK)).width(Fill);
            if let Some(thought) = turn.thought {
                let line = fmt(
                    S::chat_thought,
                    &[&crate::shared::app_language::decimal(thought.as_secs_f64())],
                );
                answer = answer.push(chip::logo(line, crate::shared::kit::logo::logo(14)));
            }
            let busy = last && streaming;
            if let (false, Some((_, parsed))) = (turn.answer.is_empty(), answers.get(i)) {
                let tables = markdown::Tables {
                    items: parsed.items(),
                    cells: self.tables.get(i).map_or(&[][..], Vec::as_slice),
                    open: t!(chat_open_excel),
                    copy: t!(chat_copy_table),
                    copied: t!(pill_copied),
                    done: match &self.copied {
                        Some(Copied::Act(act)) => Some(act),
                        _ => None,
                    },
                    ready: !busy,
                    room: at.width - 2.0 * frame::CHAT_SIDE,
                };
                answer = answer.push(markdown::answer(t!(c_copy), tables).map(Msg::Answer));
            } else if busy {
                answer = answer.push(match browser {
                    true => note(t!(chat_opening)).into(),
                    false => spinner::thinking(
                        crate::shared::kit::logo::logo(16),
                        self.spin.map_or(0.0, |(_, turn)| turn),
                        motion::reduced(),
                        t!(tp_thinking),
                    ),
                });
            }
            if !turn.sources.is_empty() {
                let line = sources(i, &turn.sources, self.all_sources == Some(i));
                answer = answer.push(motion::chat_in(line, 0));
            }
            if turn.web_down {
                answer = answer.push(note(t!(chat_web_down)));
            }
            // the user asked to search, or the model said it can't: offer it (W57)
            if last
                && !busy
                && !browser
                && chat.status == Status::Done
                && chat.turns.len() != self.web_hidden
                && config::current().ai.web_search != Some(true)
                && crate::features::ask_ai::ask::wants_web(&turn.question, &turn.answer)
            {
                let card = match config::current().ai.web_search {
                    None => column![
                        note(t!(chat_web_ask)),
                        iced::widget::row([
                            chip::action(t!(chat_web_on).to_string(), Msg::WebAgain),
                            chip::action(t!(chat_web_no).to_string(), Msg::WebSearch(false)),
                        ])
                        .spacing(len(CHIPS_GAP))
                    ],
                    Some(_) => column![
                        note(t!(chat_web_off)),
                        chip::action(t!(chat_web_turn_on).to_string(), Msg::WebAgain)
                    ],
                };
                answer = answer.push(card.spacing(len(STACK)));
            }
            if !turn.answer.is_empty() && !busy && !browser {
                answer = answer.push(motion::chat_in(tools(self.copy_turn(i, true), last), 0));
            }
            // nothing answered (a failed turn): no empty block, so no second gap
            if turn.thought.is_some() || !turn.answer.is_empty() || busy {
                // (the logo while it thinks, then the words: each comes in)
                log = log.push(motion::chat_in(answer, u64::from(!turn.answer.is_empty())));
            }
        }
        // Questions about the picture itself: Lens takes the crop (browser provider).
        if browser && chat.status == Status::Done {
            let lens = button(label(t!(chat_lens)), Kind::Quiet, Some(Msg::Search));
            log = log.push(lens);
        }
        match &chat.status {
            // (no error: the AI in use can't read what was added)
            Status::Failed(_) if self.unread().is_some() => log = log.push(self.go_on()),
            Status::Failed(e) => {
                let width = at.width - 2.0 * frame::CHAT_SIDE;
                let provider = provider_name(&ready.cfg);
                log = log.push(ai_error(
                    e,
                    &provider,
                    width,
                    self.details,
                    Msg::Details,
                    fix,
                ));
            }
            Status::Cancelled => log = log.push(note(t!(chat_stopped))),
            _ => {}
        }
        log = match &self.note {
            Some(Ok(done)) => log.push(note(tr(done.0))),
            Some(Err(e)) => log.push(error(Role::NOTE, tr(e.0))),
            None => log,
        };
        let input = self.composer(chat, include, ready, at);
        // a new chat: the crop and what to do with it, down by the composer
        if chat.turns.is_empty() {
            let start = column![self.start(include, at), log].spacing(len(TURN_GAP));
            let body = crate::shared::kit::scroll::quiet(start)
                .id(LOG)
                .anchor_bottom();
            let body = container(body).height(Fill).align_bottom(Fill);
            return (body.into(), Some(input));
        }
        // one selection over every answer (W52)
        let log = crate::shared::kit::scroll::quiet(markdown::selection(log))
            .id(LOG)
            .height(Fill)
            .on_scroll(Msg::Scrolled);
        let mut body = column![log].spacing(len(STACK)).align_x(Center);
        if streaming && !self.following {
            let label = t!(chat_jump);
            body = body.push(crate::shared::kit::button::compact(
                Icon::ChevronDown.glyph(),
                Some(label),
                crate::shared::kit::button::labelled_width(label),
                (false, false),
                Some(Msg::JumpToLatest),
            ));
        }
        (body.width(Fill).height(Fill).into(), Some(input))
    }

    /// "Drop to add N pictures", over two of them.
    fn drop_view(&self) -> Element<'_, Msg> {
        let held = self.held_files.iter().filter_map(|(path, thumb)| {
            let picture = thumb.clone().map(|t| kit_chat::picture(t, None));
            // (a picture's thumbnail is on its way; a file has its name)
            picture.or_else(|| {
                let name = path.file_name()?.to_string_lossy();
                let glyph = match super::sound(path) {
                    Some(_) => Icon::Music,
                    None => Icon::FileText,
                };
                (!super::is_picture(path)).then(|| kit_chat::file(glyph, &name, None))
            })
        });
        let thumbs = dir::row(held.take(2)).spacing(len(6.0));
        let files = self.held_files.iter().any(|(p, _)| !super::is_picture(p));
        let title = match self.held_files.len() {
            1 if files => t!(chat_drop_file).to_string(),
            n if files => fmt(S::chat_drop_files, &[&n]),
            1 => t!(chat_drop_one).to_string(),
            n => fmt(S::chat_drop_many, &[&n]),
        };
        let line = |s| sub(Role::NOTE, s).center().width(Fill);
        let words = column![
            thumbs,
            text::text(Role::PAGE_HEAD, title).center().width(Fill),
            column![line(t!(chat_drop_paste)), line(t!(chat_drop_send))],
        ]
        .spacing(len(14.0))
        .align_x(Center);
        kit_chat::drop_zone(words)
    }

    /// A new chat: the crop (while it goes along), what about it, and the suggestions.
    fn start(&self, include: bool, at: Rectangle) -> Element<'_, Msg> {
        let mut top = column![].spacing(len(12.0)).width(Fill);
        // the picture takes what the rest leaves (the composer, the words, the cards)
        let room = (at.height - START_REST).min(START_PICTURE);
        if let Some((big, _)) = self.shot.as_ref().filter(|_| include && room >= 60.0) {
            // no taller than the crop at the card's width: no empty bands round it
            let wide = (at.width - 2.0 * frame::CHAT_SIDE).max(0.0);
            let tall = wide * self.crop.height as f32 / self.crop.width.max(1) as f32;
            let picture = iced::widget::image(big.clone())
                .width(Fill)
                .height(room.min(tall))
                .content_fit(iced::ContentFit::Contain)
                .border_radius(crate::shared::kit::tokens::radius::CHAT);
            top = top.push(picture);
        }
        let words = column![
            text::text(Role::PAGE_HEAD, t!(chat_start_title)),
            sub(Role::NOTE, t!(chat_start_sub)),
        ]
        .width(Fill)
        .align_x(dir::start());
        let target = config::current().translate.target.clone();
        let target = crate::shared::app_language::name_in_sentence(&target);
        let lines = [
            (Icon::Info, t!(chat_ex_desc).to_string()),
            (Icon::List, t!(chat_sum_desc).to_string()),
            (Icon::Translate, fmt(S::chat_tr_desc, &[&target])),
            (Icon::Table, t!(chat_table_desc).to_string()),
        ];
        // (the browser hand-off can't bring a table back: no card for it)
        let browser = matches!(&self.state, State::Ask { setup: Some(Ok(s)), .. } if s.browser());
        let cards = PRESETS
            .iter()
            .zip(lines)
            .enumerate()
            .filter(|(_, (p, _))| !(browser && p.label == S::pre_table));
        let cards: Vec<Element<'_, Msg>> = cards
            .map(|(i, (p, (glyph, line)))| {
                kit_chat::suggestion(glyph, tr(p.label), line, Msg::Preset(i))
            })
            .collect();
        column![top.push(words), two_by_two(cards)]
            .spacing(len(TURN_GAP))
            .width(Fill)
            .into()
    }

    /// The user's turn `i`: the pictures that went with it, the bubble, and
    /// Copy / Edit beside it while the cursor is on it (`editable`: not while
    /// an answer streams).
    fn question<'a>(&'a self, i: usize, turn: &'a Turn, editable: bool) -> Element<'a, Msg> {
        let mut side = column![].spacing(len(6.0)).align_x(dir::end()).width(Fill);
        let screen = turn.thumb.iter();
        let screen = screen.map(|t| kit_chat::picture(t.clone(), None));
        let thumbs: Vec<_> = screen
            .chain(turn.added.iter().map(|a| added(a, None)))
            .collect();
        if !thumbs.is_empty() {
            let thumbs = iced::widget::row(dir::order(thumbs));
            side = side.push(thumbs.spacing(len(6.0)).wrap());
        } else if turn.screen && turn.image.is_none() {
            // (opened from History: the pictures were not kept)
            let gone = t!(chat_no_shot).to_string();
            side = side.push(chip::status(gone, Tone::Busy));
        }
        let mut line = dir::row([]).align_y(Center).spacing(len(2.0));
        if self.hover_turn == Some(i) {
            line = line.push(self.copy_turn(i, false));
            if editable {
                line = line.push(icon_action(Icon::Pencil, t!(c_edit), Msg::EditTurn(i)));
            }
        }
        side = side.push(
            line.push(bubble(&turn.question))
                .width(Fill)
                .align_y(Center),
        );
        mouse_area(side)
            .on_enter(Msg::HoverTurn(Some(i)))
            .on_exit(Msg::HoverTurn(None))
            .into()
    }

    /// The composer (the design's): the pictures going with the next message,
    /// the field (more lines with Shift / Ctrl+Enter), then Screen and Web,
    /// the model (its drawer) and Send (Stop while answering).
    fn composer<'a>(
        &'a self,
        chat: &'a Chat,
        include: bool,
        ready: &'a Setup,
        at: Rectangle,
    ) -> Element<'a, Msg> {
        use crate::shared::kit::button::compact_round;
        use crate::shared::kit::tokens::widget_e;
        let browser = ready.browser();
        let streaming = chat.status == Status::Streaming;
        // a new capture asked into an old chat: what goes with the next message
        let screen = include && !browser && !chat.turns.is_empty() && chat.takes(&ready.png);
        let thumbs = self.shot.as_ref().filter(|_| screen);
        let thumb = |handle: &iced::widget::image::Handle, msg| {
            let remove = (msg, t!(chat_remove_pic));
            kit_chat::picture(handle.clone(), Some(remove))
        };
        let screen = thumbs.map(|(_, small)| thumb(small, Msg::IncludeScreen));
        let mine = self.added.iter().enumerate();
        let mine = mine.map(|(i, a)| added(a, Some(Msg::RemoveAdded(i))));
        let shown: Vec<_> = screen.into_iter().chain(mine).collect();
        let top = (!shown.is_empty()).then(|| {
            let shown = iced::widget::row(dir::order(shown));
            motion::chat_in(shown.spacing(len(7.0)).wrap(), 0)
        });
        let add = (!browser).then(|| icon_action(Icon::Plus, t!(chat_add_files), Msg::AddFiles));
        let round = |icon: Icon, msg| compact_round(icon.glyph(), len(widget_e::SEND), msg);
        let send = match streaming {
            true => hint(
                round(Icon::Stop, Some(Msg::Stop)),
                t!(chat_stop),
                Why::Icon,
                Position::Top,
            ),
            false => hint(
                round(
                    Icon::Send,
                    (!self.input.text().trim().is_empty()).then_some(Msg::Submit),
                ),
                t!(chat_send),
                Why::Keys("Enter"),
                Position::Top,
            ),
        };
        let screen_pill =
            kit_chat::mode(Icon::Monitor, t!(chat_screen), include, Msg::IncludeScreen);
        let cfg = config::current();
        let web = (!browser).then(|| {
            let on = cfg.ai.web_search == Some(true);
            let pill = kit_chat::mode(Icon::Globe, t!(chat_web), on, Msg::WebToggle);
            hint(pill, t!(chat_web_tip), Why::Icon, Position::Top)
        });
        let model = match browser {
            true => "Google AI Mode".to_string(),
            // (a server's vendor prefix says nothing here)
            false => ready
                .cfg
                .model
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .into(),
        };
        // what the other controls leave (they are about 310 px)
        let room = (at.width - 330.0).max(40.0);
        let size = text::size(Role::CONTROL);
        let short = text::cut(&model, size, text::font(Role::CONTROL), room);
        let pick = kit_chat::model(short, Msg::Drawer(!self.drawer));
        let pick = hint(pick, t!(ai_model), Why::Icon, Position::Top);
        let controls = dir::row([])
            .push(add)
            .push(screen_pill)
            .push(web)
            .push(iced::widget::space::horizontal())
            .push(pick)
            .push(send)
            .spacing(len(6.0))
            .align_y(Center);
        let composer = text_area(
            super::INPUT,
            match self.added.len() + self.held_files.len() {
                _ if self.added.iter().any(|a| a.picture().is_none()) => t!(chat_ph_files),
                0 | 1 => placeholder(chat),
                _ => t!(chat_ph_pictures),
            },
            &self.input,
            Msg::Edit,
            Msg::Submit,
            top,
            controls.into(),
            Msg::FocusInput,
        );
        keys::guard(composer, Msg::Key)
    }

    /// The drawer: back, its title, "AI chat stays open" and the quick picker.
    fn drawer_view(&self) -> Element<'_, Msg> {
        let back = pill_icon(
            Icon::Back.glyph(),
            IconState::default(),
            Some(Msg::Drawer(false)),
        );
        let back = hint(back, t!(chat_back), Why::Icon, Position::Bottom);
        let top = crate::dir_row![
            back,
            container(text::text(Role::CARD_HEADING, t!(chat_workspace)))
                .width(Fill)
                .align_x(dir::start()),
        ]
        .spacing(len(space::GAP))
        .align_y(Center);
        column![top, scroll(self.settings_view()).height(Fill)]
            .spacing(len(STACK))
            .into()
    }

    /// History, in the card's place: the search box, the saved chats by day
    /// (favourites first), and what is kept with Clear all.
    fn history_view(&self) -> Part<'_> {
        let search = field::input(t!(chat_search), &self.find, false, false)
            .align_x(dir::start())
            .on_input(Msg::Find);
        let search = kit_chat::search_box(search);
        if !config::current().chat.keep_history {
            let off = column![search, note(t!(chat_hist_off))].spacing(len(STACK));
            return (container(off).height(Fill).into(), None);
        }
        let State::Ask { chat, .. } = &self.state;
        let now = crate::features::ask_ai::chats::now();
        let offset = utc_offset(&crate::features::circle::date_time().1, now);
        // (a test's own `now` has no local time beside it: the real clock's would move its days)
        #[cfg(test)]
        let offset = match crate::features::ask_ai::chats::NOW.get() {
            Some(_) => 0,
            None => offset,
        };
        let mut rows = column![].spacing(len(2.0)).width(Fill);
        let mut said = None;
        for entry in &self.listed {
            let (group, time) = when(entry.updated, now, offset);
            // favourites are listed first, whenever they were: no day over them
            let group = (!entry.star).then_some(group);
            if group.is_some() && group != said {
                said = group;
                let name = group.map_or("", Group::name);
                let heading = container(sub(Role::CARD_TITLE, name))
                    .width(Fill)
                    .align_x(dir::start())
                    .padding(iced::Padding {
                        top: 10.0,
                        left: 12.0,
                        right: 12.0,
                        bottom: 2.0,
                    });
                rows = rows.push(heading);
            }
            let meta = match entry.questions {
                1 => fmt(S::chat_q_one, &[&time]),
                n => fmt(S::chat_q_many, &[&time, &n]),
            };
            let open = chat.id.as_deref() == Some(entry.id.as_str());
            let lit = open || self.hover_row.as_deref() == Some(entry.id.as_str());
            let mut ends = Vec::new();
            if lit || entry.star {
                let star = IconState {
                    active: entry.star,
                    ..Default::default()
                };
                let msg = Msg::Star(entry.id.clone(), !entry.star);
                ends.push(pill_icon(Icon::Star.glyph(), star, Some(msg)));
            }
            if lit {
                ends.push(icon_action(
                    Icon::Trash,
                    t!(chat_del),
                    Msg::DeleteSaved(entry.id.clone()),
                ));
            }
            rows = rows.push(kit_chat::history_row(kit_chat::Row {
                title: &entry.title,
                meta,
                lit,
                ends,
                open: Msg::OpenSaved(entry.id.clone()),
                enter: Msg::HoverRow(Some(entry.id.clone())),
                exit: Msg::HoverRow(None),
            }));
        }
        let list: Element<'_, Msg> = match self.listed.is_empty() {
            true if self.find.trim().is_empty() => note(t!(chat_none)).into(),
            true => container(note(t!(chat_no_match))).center_x(Fill).into(),
            false => scroll(rows).height(Fill).into(),
        };
        let body = column![search, container(list).height(Fill)].spacing(len(STACK));
        let clear = kit_chat::plain_pill(t!(chat_clear), Msg::ClearHistory);
        let footer = crate::dir_row![
            container(sub(Role::NOTE, t!(chat_local)))
                .width(Fill)
                .align_x(dir::start()),
            clear
        ]
        .align_y(Center)
        .padding([0.0, 4.0]);
        (body.into(), Some(footer.into()))
    }

    /// "AI chat stays open", the quick provider / model picker, and the way to
    /// the full AI settings.
    fn settings_view(&self) -> Element<'_, Msg> {
        let cfg = config::current();
        let stays = segmented(
            &[
                (StaysOpen::FollowUp, t!(ai_stays_follow)),
                (StaysOpen::Always, t!(ai_stays_always)),
            ],
            cfg.chat.stays_open,
            Msg::StaysOpen,
        );
        let provider = dropdown(&PICKS[..], picked(&cfg.ai), t!(ai_prov_choose), Msg::Pick);
        let mut part = column![
            sub(Role::LABEL, t!(ai_stays)),
            stays,
            sub(Role::LABEL, t!(ai_prov)),
            provider,
        ]
        .spacing(len(STACK))
        .width(Fill)
        .align_x(dir::start());
        if cfg.ai.provider != config::Provider::Browser {
            let on = model_list::On {
                opened: Msg::ModelsOpened,
                query: Msg::ModelQuery,
                first: Msg::ModelFirst,
                pick: Msg::ModelPick,
                load: Msg::LoadModels,
            };
            let example = Preset::of(&cfg.ai)
                .filter(|p| !p.model.is_empty())
                .map_or(t!(ai_model_type).to_string(), |p| {
                    fmt(S::ai_model_eg, &[&p.model])
                });
            let model = self.models.view(&cfg.ai.model, &example, on);
            part = part.push(sub(Role::LABEL, t!(ai_model))).push(model);
            if classifier(&cfg.ai.model) {
                part = part.push(error(Role::NOTE, t!(chat_classifier)));
            }
        }
        part.push(crate::shared::kit::button::fill(
            label(t!(chat_open_ai)),
            Some(Msg::OpenAiSettings),
        ))
        .into()
    }
}

/// A round icon button with its name in a tooltip.
fn icon_action<'a>(glyph: Icon, tip: &'a str, msg: Msg) -> Element<'a, Msg> {
    let button = pill_icon(glyph.glyph(), IconState::default(), Some(msg));
    hint(button, tip, Why::Icon, Position::Top)
}

/// What was added to a question, as its thumbnail (`remove`: with a round x).
fn added<'a>(what: &Added, remove: Option<Msg>) -> Element<'a, Msg> {
    match what {
        Added::Picture(p) => kit_chat::picture(
            p.thumb.clone(),
            remove.map(|msg| (msg, t!(chat_remove_pic))),
        ),
        Added::File(f) => {
            let remove = remove.map(|msg| (msg, t!(chat_remove_file)));
            kit_chat::file(Icon::FileText, &f.name, remove)
        }
        Added::Sound(s) => {
            let remove = remove.map(|msg| (msg, t!(chat_remove_file)));
            kit_chat::file(Icon::Music, &s.name, remove)
        }
    }
}

impl AiChat {
    /// The AI in use can't read what was added: said calmly, with the way on.
    fn go_on(&self) -> Element<'_, Msg> {
        let line = match self.unread() {
            Some(Unread::Sound(name)) => fmt(S::chat_cant_read, &[&name]),
            _ => t!(chat_cant_see).to_string(),
        };
        let ways = iced::widget::row(dir::order(vec![
            chip::action(t!(chat_go_on).to_string(), Msg::WithoutFiles),
            chip::action(t!(chat_other_model).to_string(), Msg::Drawer(true)),
        ]));
        column![note(line), ways.spacing(len(6.0)).wrap()]
            .spacing(len(8.0))
            .width(Fill)
            .into()
    }

    /// Copy a turn's question, or its answer: a tick once it is.
    fn copy_turn(&self, i: usize, answer: bool) -> Element<'_, Msg> {
        let msg = Msg::CopyTurn(i, answer);
        match self.copied == Some(Copied::Turn(i, answer)) {
            true => icon_action(Icon::Check, t!(pill_copied), msg),
            false if answer => icon_action(Icon::Copy, t!(chat_copy_answer), msg),
            false => icon_action(Icon::Copy, t!(c_copy), msg),
        }
    }
}

/// Under an answer: copy it, and for the last one try again, or with the web.
fn tools<'a>(copy: Element<'a, Msg>, last: bool) -> Element<'a, Msg> {
    let mut tools = vec![copy];
    if last {
        tools.push(icon_action(
            Icon::Refresh,
            t!(chat_regenerate),
            Msg::Regenerate,
        ));
        tools.push(icon_action(Icon::Globe, t!(chat_web_this), Msg::WebOnce));
    }
    dir::row(tools).spacing(len(2.0)).into()
}

/// The suggestions, two to a row (mirrored right to left).
fn two_by_two<'a>(cards: Vec<Element<'a, Msg>>) -> Element<'a, Msg> {
    let mut grid = column![].spacing(len(CHIPS_GAP)).width(Fill);
    let mut cards = cards.into_iter();
    while let Some(first) = cards.next() {
        let second = cards
            .next()
            .unwrap_or_else(|| iced::widget::space().width(Fill).into());
        grid = grid.push(dir::row([first, second]).spacing(len(CHIPS_GAP)));
    }
    grid.into()
}

/// History's day groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    Today,
    Yesterday,
    Week,
    Older,
}

impl Group {
    fn name(self) -> &'static str {
        match self {
            Group::Today => t!(chat_hist_today),
            Group::Yesterday => t!(chat_yesterday),
            Group::Week => t!(chat_hist_week),
            Group::Older => t!(chat_hist_older),
        }
    }
}

/// How far local time is from UTC, from the local clock's "HH-MM-SS" at `now`.
// ponytail: today's offset for every saved time (a chat from before a clock
// change shows an hour off), and a zone below -10 h reads as a day ahead.
pub(super) fn utc_offset(local: &str, now: u64) -> i64 {
    let local = local
        .split('-')
        .fold(0, |sum, part| sum * 60 + part.parse::<i64>().unwrap_or(0));
    let mut offset = local - (now % DAY) as i64;
    if offset > 14 * 3600 {
        offset -= DAY as i64;
    } else if offset < -10 * 3600 {
        offset += DAY as i64;
    }
    (offset as f64 / 60.0).round() as i64 * 60
}

const DAY: u64 = 86400;

/// When a saved chat last changed, as History says it (`now`: unix seconds):
/// its day group, and its time today or yesterday, its weekday in the last
/// week, its date before that.
pub(super) fn when(then: u64, now: u64, offset: i64) -> (Group, String) {
    let local = |t: u64| t.saturating_add_signed(offset);
    let (day, today) = (local(then) / DAY, local(now) / DAY);
    let time = || {
        let s = local(then) % DAY;
        format!("{:02}:{:02}", s / 3600, s / 60 % 60)
    };
    match today.saturating_sub(day) {
        0 => (Group::Today, time()),
        1 => (Group::Yesterday, time()),
        2..=7 => {
            // 1970-01-01 was a Thursday
            let names = [
                t!(chat_wd_sun),
                t!(chat_wd_mon),
                t!(chat_wd_tue),
                t!(chat_wd_wed),
                t!(chat_wd_thu),
                t!(chat_wd_fri),
                t!(chat_wd_sat),
            ];
            (Group::Week, names[((day + 4) % 7) as usize].into())
        }
        _ => (Group::Older, crate::shared::log::date(local(then))),
    }
}

/// Where an error card's fix goes: the drawer's model picker, Settings > Ask
/// AI (the key, the setup), or the question again.
pub(super) fn fix(fix: Fix) -> Msg {
    match fix {
        Fix::Model => Msg::ChooseModel,
        Fix::Key | Fix::Settings => Msg::OpenAiSettings,
        Fix::Retry => Msg::Regenerate,
    }
}

/// The provider's name as Settings shows it ("" when the file names none).
pub fn provider_name(cfg: &config::AiConfig) -> String {
    match providers::Preset::of(cfg) {
        Some(p) if !p.custom() => p.to_string(),
        _ => String::new(),
    }
}

/// An AI error as the kit's calm card (`kit::error_card`): its headline,
/// the provider's own message and the kind's fix (`on`), with Retry beside
/// a fix that is not Retry itself. `width`: the card's.
pub fn ai_error<'a, M: Clone + 'a>(
    e: &'a AiError,
    provider: &str,
    width: f32,
    open: bool,
    on_details: M,
    on: impl Fn(Fix) -> M,
) -> Element<'a, M> {
    let fix = e.fix();
    let retry = matches!(fix, Some(f) if f != Fix::Retry);
    error_card(ErrorCard {
        headline: e.headline(provider),
        hint: String::new(),
        detail: e.detail(),
        width,
        open,
        on_details,
        fix: fix.map(|f| (f.label(), on(f))),
        retry: retry.then(|| on(Fix::Retry)),
        words: Words {
            show: t!(err_details),
            hide: t!(err_hide),
            retry: t!(fix_retry),
        },
    })
}

/// The composer's placeholder: a first message, then a follow-up.
pub(super) fn placeholder(chat: &Chat) -> &'static str {
    match chat.turns.is_empty() {
        true => t!(chat_ph_first),
        false => t!(chat_ph_follow),
    }
}

/// Ctrl+= (or +) / Ctrl+- / Ctrl+0 that no widget took: `Msg::Zoom`; Ctrl+V:
/// the clipboard's pictures.
struct ZoomKeys;

impl Hook<Msg> for ZoomKeys {
    fn update(
        &mut self,
        content: &mut Element<'_, Msg>,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
        if let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            ..
        }) = event
            && modifiers.command()
        {
            let key = key.to_latin(*physical_key);
            // the field pasted its text already; a picture is added beside it
            if key == Some('v') {
                shell.publish(Msg::PasteFiles);
            } else if !shell.is_event_captured()
                && let Some(zoom) = zoom_key(key)
            {
                shell.publish(Msg::Zoom(zoom));
                shell.capture_event();
            }
        }
    }
}

/// The zoom a key asks for (with Ctrl held), if any.
pub(super) fn zoom_key(key: Option<char>) -> Option<super::Zoom> {
    match key? {
        '=' | '+' => Some(super::Zoom::In),
        '-' => Some(super::Zoom::Out),
        '0' => Some(super::Zoom::Reset),
        _ => None,
    }
}
