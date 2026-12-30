//! The AI chat (DESIGN.md Flow step 5): Ask AI, docked, its answers as Markdown. One floating card (`kit::panel_frame::chat_frame`: on the side away from the
//! selection, a card at the bottom on narrow screens; dragged and resized by
//! its frame) over the frozen frame, so the selection stays visible. Slow work
//! runs on its own thread (`background`); its results arrive as `Msg`s.
//! Dropping a panel stops its running work. What it shows: `view`.
//!
//! The AI chat pins itself after a follow-up (or at once: `chat.stays_open`),
//! or by its pin button: the App then keeps it across overlays (`App::chat`).
//! Each answered chat is saved, text only (`store::chats`), while Keep chat
//! history is on. History takes the card's place; the drawer (the composer's model
//! button, or the logo) holds the chat's settings.
// `State` has one variant since Search in browser lost its card; flatten it later.
#![allow(irrefutable_let_patterns)]
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use iced::widget::{image, markdown, operation, text_editor};
use iced::{Task, task};

use crate::app::background::background;
use crate::app::keys;
use crate::features::ask_ai;
use crate::features::ask_ai::ask::{
    self, Added, Chat, PRESETS, Picture, Setup, Sound, Status, Unread,
};
use crate::features::ask_ai::document;
use crate::features::ask_ai::providers::{self, Preset};
use crate::features::ask_ai::screens::model_list::{self, ModelList};
use crate::features::ask_ai::sheet;

use crate::shared::app_language::{S, Said};
use crate::shared::config::{self, Provider, StaysOpen};
use crate::shared::kit::markdown::Act;
use crate::shared::kit::panel_frame::{self, Event};
use crate::shared::kit::{dropdown, motion, spinner};
use crate::{features::ask_ai::chats, shared::store};

mod view;
use crate::features::circle::actions;
use crate::shared::picture::Crop;
pub use view::{actions, ai_error, card, note, provider_name};

/// The follow-up input. Never focused by itself: until it is clicked, letters
/// are the overlay's action shortcuts.
pub(crate) const INPUT: &str = "panel-input";
/// The Ask AI conversation (scrolled to the end as the answer grows).
const LOG: &str = "panel-log";

/// The start state's picture of the crop (its long edge, px: twice what it is drawn at).
const SHOT: u32 = 856;

/// The most pictures one question takes.
// ponytail: a fixed cap (providers take 20 to 100 of them, each held in memory).
const MAX_ADDED: usize = 8;
/// What a drop takes, by its name (the decoder checks what is in it).
const PICTURE_FILES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "bmp", "gif"];
/// Sound files, and the format each is sent as.
const SOUND_FILES: [(&str, &str); 9] = [
    ("mp3", "mp3"),
    ("wav", "wav"),
    ("m4a", "m4a"),
    ("aac", "aac"),
    ("flac", "flac"),
    ("ogg", "ogg"),
    ("oga", "ogg"),
    ("opus", "ogg"),
    ("aiff", "aiff"),
];

/// Held while a picture file is open at full size: one in memory at a time.
static DECODING: Mutex<()> = Mutex::new(());

/// The picture file at `path` as `fit` leaves it (the full-size one is gone on return).
fn one_at_a_time<T>(path: &Path, fit: impl FnOnce(Crop) -> Result<T, String>) -> Result<T, String> {
    let _one = DECODING.lock().unwrap_or_else(PoisonError::into_inner);
    crate::shared::picture::read_file(path).and_then(fit)
}

/// The first `places` of `files`, each fitted to `edge` before the next is opened.
fn fit_files(files: &[PathBuf], places: usize, edge: u32) -> Result<Vec<Added>, String> {
    (files.iter().filter(|f| takes(f)).take(places))
        .map(|f| {
            if let Some(format) = sound(f) {
                return Sound::read(f, format).map(Added::Sound);
            }
            match is_picture(f) {
                true => read_picture(f, edge).map(Added::Picture),
                false => document::read(f).map(Added::File),
            }
        })
        .collect()
}

/// A picture file; an animated GIF as a few of its moments side by side.
fn read_picture(path: &Path, edge: u32) -> Result<Picture, String> {
    let moments = match has_ending(path, "gif") {
        true => crate::shared::picture::gif_moments(path)?,
        false => None,
    };
    match moments {
        Some(sheet) => {
            let picture = Picture::new(&sheet, edge)?;
            Ok(Picture {
                moments: true,
                ..picture
            })
        }
        None => one_at_a_time(path, |c| Picture::new(&c, edge)),
    }
}

/// The format a sound file is sent as (`None`: it is none).
pub(super) fn sound(path: &Path) -> Option<&'static str> {
    (SOUND_FILES.iter()).find_map(|(e, format)| has_ending(path, e).then_some(*format))
}

fn has_ending(path: &Path, ending: &str) -> bool {
    (path.extension().and_then(|e| e.to_str())).is_some_and(|e| e.eq_ignore_ascii_case(ending))
}

/// The endings of the files that can go with a question (the dialog's filter).
pub fn endings() -> Vec<&'static str> {
    (PICTURE_FILES.into_iter())
        .chain(SOUND_FILES.map(|(e, _)| e))
        .chain(document::endings())
        .collect()
}

/// Whether a file of this name can go with a question.
fn takes(path: &Path) -> bool {
    is_picture(path) || sound(path).is_some() || document::takes(path)
}

fn is_picture(path: &Path) -> bool {
    PICTURE_FILES.iter().any(|p| has_ending(path, p))
}

/// A provider the drawer's quick picker offers: Settings' own list
/// (`ask_ai::providers::PRESETS`, by real name), after the browser. Its key is that
/// provider's own keyring entry (`providers::key_of`, read by the reload).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pick(Option<Preset>);

impl std::fmt::Display for Pick {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(p) => p.fmt(f),
            None => f.write_str(crate::t!(chat_browser_name)),
        }
    }
}

/// The picker's choices: the browser, then every provider but Custom server
/// (its URL is typed in Settings; a Custom one shows as picked all the same).
pub(super) static PICKS: std::sync::LazyLock<Vec<Pick>> = std::sync::LazyLock::new(|| {
    let presets = providers::PRESETS.iter().filter(|p| !p.custom());
    std::iter::once(Pick(None))
        .chain(presets.map(|p| Pick(Some(*p))))
        .collect()
});

/// The pick the running config is (`None`: a value the file can't give).
pub(super) fn picked(cfg: &config::AiConfig) -> Option<Pick> {
    match cfg.provider {
        Provider::Browser => Some(Pick(None)),
        _ => Preset::of(cfg).map(|p| Pick(Some(p))),
    }
}

/// `ai` set to `pick` (as Settings' Provider list does): its provider and
/// server, and its suggested model while the model is empty or another's.
pub(super) fn apply_pick(ai: &mut config::AiConfig, pick: Pick) {
    let Some(p) = pick.0 else {
        ai.provider = Provider::Browser;
        ai.base_url.clear();
        return;
    };
    ai.provider = p.provider();
    ai.base_url = p.base_url.to_string();
    if ai.model.trim().is_empty() || providers::PRESETS.iter().any(|x| x.model == ai.model) {
        ai.model = p.model.to_string();
    }
}

/// "AI chat stays open: Always": a chat is pinned from its first question.
pub(super) fn starts_pinned(stays: StaysOpen) -> bool {
    stays == StaysOpen::Always
}

/// The log glides to its end.
fn to_end() -> Task<Msg> {
    let glide = crate::shared::kit::scroll::glide::<Msg>(LOG, f32::INFINITY);
    iced::advanced::widget::operate(glide)
}

/// The log is at its end (within a few pixels): `content` tall, `view` shown, scrolled `y`.
fn at_end(content: f32, view: f32, y: f32) -> bool {
    content - view - y <= 24.0
}

/// A model id that names a safety / moderation classifier: it rates messages
/// instead of answering them (the drawer warns).
pub fn classifier(model: &str) -> bool {
    let m = model.to_lowercase();
    ["safety", "guard", "moderation"]
        .iter()
        .any(|w| m.contains(w))
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// The card's grip or corner was pressed (the App moves / resizes it).
    Card(panel_frame::Event),
    /// An edit in the composer (typing, a new line, a paste).
    Edit(text_editor::Action),
    /// A press in the composer's box beside its field: focus the field.
    FocusInput,
    /// Enter / send in the follow-up input.
    Submit,
    /// A suggestion chip (index into `PRESETS`).
    Preset(usize),
    Stop,
    Ready(Result<Arc<Setup>, String>),
    Delta(String),
    /// What web search found for the answer streaming in.
    Web(ask_ai::web::Web),
    /// The one-time question "Search the web?": on, or not now (both saved).
    WebSearch(bool),
    /// A turn's card: web search on, and that question asked again with it.
    WebAgain,
    Answered(Result<(), ask_ai::AiError>),
    /// The log scrolled (#128).
    Scrolled(iced::widget::scrollable::Viewport),
    /// "Jump to latest": back to the end, following again.
    JumpToLatest,
    /// The error card's Show / Hide details.
    Details,
    /// A turn's sources line: "+N" shows the rest.
    AllSources(usize),
    /// Search the crop with Lens (the chat's "Search the image with Lens").
    Search,
    /// What a link's click did (its note).
    Acted(Result<Said, Said>),
    /// The last question again, without the files the AI can't read.
    WithoutFiles,
    /// Copied: its button says so for a moment (`false`: that moment is over).
    Copied(Copied, bool),
    /// A focused field gave a key back (`keys`); the App handles it.
    Key(keys::Keyed),
    /// Ask AI: send the selection with the next question, or not.
    IncludeScreen,
    /// The composer's "+": pick picture files (the App, over this window).
    AddFiles,
    /// Ctrl+V: the clipboard's pictures, if it holds no text.
    PasteFiles,
    /// Picture files, picked or dropped.
    Files(Vec<PathBuf>),
    /// Pictures read and fitted (`Err`: one could not be), and the places
    /// held for them while they were read.
    Added(usize, Result<Vec<Added>, ()>),
    /// The x on the composer's picture `i`.
    RemoveAdded(usize),
    /// A file is held over the chat's window, was let go of it, or left.
    FileHovered(PathBuf),
    FileDropped(PathBuf),
    FilesLeft,
    /// A held picture's thumbnail for the drop zone.
    Preview(PathBuf, image::Handle),
    /// The crop's picture and thumbnail (`shots`).
    Shot(image::Handle, image::Handle),
    /// A table was written to the save folder and handed to its app (`false`: not).
    SheetSaved(bool),
    /// The composer's "Web": web search on or off (saved).
    WebToggle,
    /// An answer's "Search the web for this": that question again, with the web, once.
    WebOnce,
    /// The cursor came on turn `i`'s question, or left it (its Copy / Edit show).
    HoverTurn(Option<usize>),
    /// The cursor came on a History row, or left it (its star / delete show).
    HoverRow(Option<String>),
    /// Ask AI: an empty chat (the running answer stops).
    NewChat,
    /// A click in an answer: a link, or a code block's Copy.
    Answer(Act),
    /// Copy turn `i`'s answer (`false`: its question).
    CopyTurn(usize, bool),
    /// Put turn `i`'s question back in the input; sending replaces it and
    /// the turns after it.
    EditTurn(usize),
    /// Ask the last question again (also Retry after an error).
    Regenerate,
    /// The header's pin: pins the chat; on a pinned one, unpins it.
    Pin,
    /// The header's x: closes the chat (the App).
    Close,
    /// The settings drawer opens, or closes.
    Drawer(bool),
    /// The header's History: the saved chats in the card's place, or back.
    History,
    /// The drawer's "AI chat stays open".
    StaysOpen(StaysOpen),
    /// The drawer's quick provider picker.
    Pick(Pick),
    /// The drawer's Model list (`screens::model_list`, as Settings' own):
    /// opened, searched, Enter, a pick, "Load models" and its answer.
    ModelsOpened,
    ModelQuery(String),
    ModelFirst,
    ModelPick(String),
    LoadModels,
    ModelsLoaded(config::AiConfig, Result<usize, String>),
    /// An error card's "Choose another model": the drawer's Model list opens.
    ChooseModel,
    /// (Once the drawer is drawn: the list opens.)
    OpenModels,
    /// "Open AI settings →" (the App opens Settings > Ask AI).
    OpenAiSettings,
    /// History's list of saved chats (newest first).
    Listed(Vec<chats::Entry>),
    /// History's search field: chats whose title or text hold it.
    Find(String),
    /// Star a saved chat (a favourite, listed first), or not.
    Star(String, bool),
    /// Open a saved chat, delete one, or all.
    OpenSaved(String),
    Loaded(Result<chats::Saved, String>),
    DeleteSaved(String),
    ClearHistory,
    /// A summary of the chat's older messages, written at this many messages.
    Summarized(usize, Result<String, String>),
    /// A setting was saved (redraws the drawer).
    Saved,
    /// Ctrl+= / Ctrl+- / Ctrl+0: the text a step larger, smaller, or back to 100 %.
    Zoom(Zoom),
}

/// A zoom key (`Msg::Zoom`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zoom {
    In,
    Out,
    Reset,
}

/// The zoom step after `zoom` (percent) for `key` (`config::CHAT_ZOOM`).
pub fn zoomed(zoom: u16, key: Zoom) -> u16 {
    config::zoom_step(
        zoom,
        match key {
            Zoom::In => 1,
            Zoom::Out => -1,
            Zoom::Reset => 0,
        },
    )
}

pub struct AiChat {
    crop: Arc<Crop>,
    state: State,
    /// The follow-up input's text (one line, more with Shift / Ctrl+Enter).
    input: text_editor::Content,
    /// The input holds a question asked elsewhere: sent once ready.
    queued: bool,
    /// Pinned: outside clicks and Esc no longer close it (`App::chat`).
    pinned: bool,
    /// Picked up and dragged by its header (the App sets it).
    pub held: bool,
    /// In its own window: the side its inner edge (the width) is on (the App
    /// sets it where the window docks; `None` drawn by the overlay).
    pub edge: Option<panel_frame::Side>,
    /// The drawer is open (its Model list in `models`).
    drawer: bool,
    /// History shows: its list and what it was searched for.
    history: bool,
    listed: Vec<chats::Entry>,
    /// What the cursor is on: a question, a History row.
    hover_turn: Option<usize>,
    hover_row: Option<String>,
    /// The pictures the user added to the next question.
    added: Vec<Added>,
    /// "Table to Excel" was pressed: the answer's table opens as a sheet.
    sheet_next: bool,
    /// Each answer's tables, as cells (`sheet::tables`).
    tables: Vec<Vec<sheet::Rows>>,
    /// Places held by pictures still being read.
    reading: usize,
    /// The picture files held over the chat, with their thumbnails once read.
    held_files: Vec<(PathBuf, Option<image::Handle>)>,
    /// The crop as the start state shows it, and as a thumbnail.
    shot: Option<(image::Handle, image::Handle)>,
    find: String,
    models: ModelList,
    /// The older messages' summary being written; dropping it stops that.
    summarizing: Option<task::Handle>,
    /// The running stream; dropping the handle aborts it.
    work: Option<task::Handle>,
    /// What the last link click did (or why it could not).
    note: Option<Result<Said, Said>>,
    /// What was copied a moment ago.
    copied: Option<Copied>,
    /// The logo spinner while the AI has not answered yet: since when, and
    /// how far through its turn at the latest frame (`tick`).
    spin: Option<(Instant, f32)>,
    /// The error card shows its whole detail.
    details: bool,
    /// The turn whose sources line shows all its sources ("+N" pressed).
    all_sources: Option<usize>,
    /// The log shows its end: a growing answer is followed. Scrolled up, the
    /// view stays put and "Jump to latest" shows (#128).
    following: bool,
    /// How far down the log was at its last scroll.
    down: f32,
    /// The text zoom, percent (`[ai] chat_zoom`).
    zoom: u16,
    /// The turn count when "Not now" was clicked: no card under that turn.
    web_hidden: usize,
    /// The next `send` searches even before the saved setting is read back.
    web_now: bool,
}

/// A closed chat frees the code colours' syntaxes (loaded again by the next
/// code block: lightweight at rest).
impl Drop for AiChat {
    fn drop(&mut self) {
        crate::shared::kit::code_colors::release();
    }
}

enum State {
    Ask {
        /// `None` while loading the config and key.
        setup: Option<Result<Arc<Setup>, String>>,
        chat: Chat,
        /// Each turn's answer parsed as Markdown, and the text parsed so far
        /// (its formulas made readable, `ask_ai::math`).
        answers: Vec<(String, markdown::Content)>,
        /// The answer text each of `answers` was made from (its hash): a turn whose answer is
        /// the same is not made readable and compared again on every update.
        seen: Vec<u64>,
        /// The selection goes with the next question (on by default).
        include: bool,
        /// The question being edited (its turn).
        editing: Option<usize>,
    },
}

impl AiChat {
    /// Opens `kind` for `crop`. `question` (Ask AI only) is sent once ready:
    /// the user already pressed Enter on it elsewhere (Lens follow-up, the
    /// bar's AI field); `include`: its Include screen starts on.
    pub fn open(crop: Crop, question: Option<String>, include: bool) -> (AiChat, Task<Msg>) {
        let crop = Arc::new(crop);
        let mut panel = AiChat::new(crop, State::ask(Chat::default()));
        panel.input = text_editor::Content::with_text(question.as_deref().unwrap_or_default());
        panel.queued = question.is_some();
        if let State::Ask { include: on, .. } = &mut panel.state {
            *on = include;
        }
        panel.pinned = starts_pinned(config::current().chat.stays_open);
        let task = panel.load();
        (panel, task)
    }

    /// Reads the config and key and encodes the crop (`Ready`). No key (Google
    /// AI Mode): nothing to load (no keyring, no PNG), so a question goes at
    /// once, never "Getting ready…" before it.
    fn load(&mut self) -> Task<Msg> {
        let crop = self.crop.clone();
        if config::current().ai.provider == Provider::Browser {
            let ready = ask::setup(&crop).map(Arc::new);
            let shot = background(move |tx| {
                if let Some((big, small)) = shots(&crop) {
                    let _ = tx.unbounded_send(Msg::Shot(big, small));
                }
            });
            return Task::batch([self.update(Msg::Ready(ready)), shot]);
        }
        background(move |tx| prepare(&crop, tx))
    }

    /// A new capture while this chat stays open: its crop is what the next
    /// question asks about, and `question` (asked in the bar) goes into this
    /// same chat once the crop is ready. `include`: the bar's Include screen.
    pub fn ask_about(&mut self, crop: Crop, question: Option<String>, include: bool) -> Task<Msg> {
        self.crop = Arc::new(crop);
        if let State::Ask { include: on, .. } = &mut self.state {
            *on = include;
        }
        if let Some(question) = question {
            self.input = text_editor::Content::with_text(&question);
            self.queued = true;
        }
        (self.drawer, self.history) = (false, false);
        // always on a thread: the chat keeps its setup until the new one is ready
        let crop = self.crop.clone();
        background(move |tx| prepare(&crop, tx))
    }

    /// The chat (tests).
    #[cfg(test)]
    pub fn chat(&self) -> Option<&Chat> {
        match &self.state {
            State::Ask { chat, .. } => Some(chat),
        }
    }

    /// `text` in the composer for the user to go on from (nothing is sent).
    pub fn prefill(&mut self, text: &str) {
        self.input = text_editor::Content::with_text(text);
        self.input
            .perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
    }

    /// What is typed in the composer (tests).
    #[cfg(test)]
    pub fn draft(&self) -> String {
        self.input.text()
    }

    /// Pinned: it stays open over other apps until its pin closes it.
    pub fn pinned(&self) -> bool {
        self.pinned
    }

    /// The App's chat takes in another (the translate word card's): its turns
    /// follow this chat's (one chat only).
    pub fn append(&mut self, mut other: Chat) {
        other.cancel();
        if let State::Ask { chat, .. } = &mut self.state
            && chat.status != Status::Streaming
        {
            chat.turns.append(&mut other.turns);
        }
        self.sync();
    }

    /// A panel in `state` on `crop`, nothing typed, nothing running.
    fn new(crop: Arc<Crop>, state: State) -> AiChat {
        AiChat {
            crop,
            state,
            input: text_editor::Content::new(),
            queued: false,
            pinned: false,
            held: false,
            edge: None,
            drawer: false,
            history: false,
            listed: Vec::new(),
            hover_turn: None,
            hover_row: None,
            added: Vec::new(),
            reading: 0,
            sheet_next: false,
            tables: Vec::new(),
            held_files: Vec::new(),
            shot: None,
            find: String::new(),
            models: ModelList::default(),
            summarizing: None,
            work: None,
            note: None,
            copied: None,
            spin: None,
            details: false,
            all_sources: None,
            following: true,
            down: 0.0,
            zoom: config::current().ai.chat_zoom,
            web_hidden: usize::MAX,
            web_now: false,
        }
    }

    /// Ask AI, continuing `chat` (e.g. the translate word card's explanation).
    pub fn open_chat(crop: Crop, mut chat: Chat, include: bool) -> (AiChat, Task<Msg>) {
        chat.cancel(); // a stream still running belonged to the card; it stopped
        let (mut panel, task) = AiChat::open(crop, None, include);
        if let State::Ask { chat: open, .. } = &mut panel.state {
            *open = chat;
        }
        panel.sync();
        (panel, task)
    }

    /// Ask AI's Include screen (`None`: not Ask AI).
    pub fn include(&self) -> Option<bool> {
        match self.state {
            State::Ask { include, .. } => Some(include),
        }
    }

    /// Asked, and the AI has not written anything yet (thinking, or waiting
    /// for its first words): the logo spinner shows.
    pub fn waiting(&self) -> bool {
        matches!(&self.state, State::Ask { chat, setup: Some(Ok(setup)), .. }
            if !setup.browser()
                && chat.status == Status::Streaming
                && chat.turns.last().is_some_and(|t| t.answer.is_empty()))
    }

    /// The spinner turns (frames wanted): waiting, and motion not reduced.
    pub fn spinning(&self) -> bool {
        self.waiting() && !motion::reduced()
    }

    /// A frame at `now`: the spinner's turn (one per `spinner::TURN`,
    /// steady), or none once the answer streams.
    pub fn tick(&mut self, now: Instant) {
        self.spin = match (self.spinning(), self.spin) {
            (false, _) => None,
            (true, None) => Some((now, 0.0)),
            (true, Some((start, _))) => {
                Some((start, spinner::turn(now.saturating_duration_since(start))))
            }
        };
    }

    /// Empties the follow-up input and returns what was in it.
    pub fn take_input(&mut self) -> String {
        std::mem::replace(&mut self.input, text_editor::Content::new()).text()
    }

    /// Messages for the panel itself (the App handles Search
    /// and the Lens follow-up first).
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        let task = self.on(msg);
        self.sync();
        task
    }

    /// The answers' Markdown follows the chat: new text parsed on; a turn
    /// taken back or replaced, or a formula that just closed (its LaTeX made
    /// readable, `ask_ai::math`), parsed anew.
    fn sync(&mut self) {
        let State::Ask {
            chat,
            answers,
            seen,
            ..
        } = &mut self.state
        else {
            return;
        };
        answers.truncate(chat.turns.len());
        self.tables.truncate(chat.turns.len());
        seen.truncate(chat.turns.len());
        for (i, turn) in chat.turns.iter().enumerate() {
            if answers.len() == i {
                answers.push((String::new(), markdown::Content::new()));
                seen.push(0);
                self.tables.truncate(i);
                self.tables.push(Vec::new());
            }
            let now = {
                use std::hash::{Hash, Hasher};
                let mut h = std::hash::DefaultHasher::new();
                turn.answer.hash(&mut h);
                h.finish()
            };
            // (a new turn's empty answer hashes to something else than its 0)
            if seen[i] == now {
                continue;
            }
            seen[i] = now;
            let (parsed, md) = &mut answers[i];
            let text = ask_ai::math::readable(&turn.answer, crate::shared::kit::formula::draws);
            if !text.starts_with(parsed.as_str()) {
                (*parsed, *md) = (String::new(), markdown::Content::new());
            }
            let new = &text[parsed.len()..];
            md.push_str(new);
            parsed.push_str(new);
            self.tables[i] = sheet::tables(parsed);
        }
    }

    fn on(&mut self, msg: Msg) -> Task<Msg> {
        let takes = self.takes_files();
        match (&mut self.state, msg) {
            (_, Msg::Edit(action)) => self.input.perform(action),
            (_, Msg::FocusInput) => return operation::focus(INPUT),
            (_, Msg::Pin) => self.pinned = !self.pinned,
            (_, Msg::Close) => {} // the App closes it
            (State::Ask { .. }, Msg::Card(Event::Menu)) => {
                return self.on(Msg::Drawer(!self.drawer));
            }
            (State::Ask { .. }, Msg::Drawer(open)) => {
                self.drawer = open;
                self.models = ModelList::of(&config::current().ai);
            }
            (_, Msg::History) => {
                (self.history, self.drawer) = (!self.history, false);
                self.hover_row = None;
                if self.history {
                    return list_saved(&self.find);
                }
            }
            (_, Msg::PasteFiles) if takes && !self.history && !self.drawer => {
                return self.read_added(MAX_ADDED, |places, edge| {
                    let (picture, files) = crate::features::circle::clipboard::read_pictures();
                    match picture {
                        Some(c) if places > 0 => {
                            Picture::new(&c, edge).map(|p| vec![Added::Picture(p)])
                        }
                        _ => fit_files(&files, places, edge),
                    }
                });
            }
            (_, Msg::Files(files)) if takes => {
                return self.read_added(files.len(), move |places, edge| {
                    fit_files(&files, places, edge)
                });
            }
            (_, Msg::Added(places, result)) => {
                self.reading = self.reading.saturating_sub(places);
                match result {
                    Ok(mut new) if takes => {
                        new.truncate(MAX_ADDED.saturating_sub(self.added.len()));
                        self.added.append(&mut new);
                    }
                    Ok(_) => {}
                    Err(()) => self.note = Some(Err(Said(S::chat_file_failed))),
                }
            }
            (_, Msg::RemoveAdded(i)) if i < self.added.len() => {
                self.added.remove(i);
            }
            (_, Msg::FileHovered(path)) if takes && self::takes(&path) => {
                (self.history, self.drawer) = (false, false);
                self.held_files.push((path.clone(), None));
                // (two thumbnails are drawn)
                if self.held_files.len() <= 2 && is_picture(&path) {
                    return background(move |tx| {
                        let small = one_at_a_time(&path, |c| Ok(shots(&c)));
                        if let Ok(Some((_, small))) = small {
                            let _ = tx.unbounded_send(Msg::Preview(path, small));
                        }
                    });
                }
            }
            (_, Msg::Preview(path, thumb)) => {
                if let Some(file) = self.held_files.iter_mut().find(|(p, _)| *p == path) {
                    file.1 = Some(thumb);
                }
            }
            (_, Msg::FilesLeft) => self.held_files.clear(),
            (_, Msg::FileDropped(path)) => {
                self.held_files.clear();
                if self::takes(&path) {
                    return self.on(Msg::Files(vec![path]));
                }
            }
            (_, Msg::Shot(big, small)) => self.shot = Some((big, small)),
            (_, Msg::HoverTurn(turn)) => self.hover_turn = turn,
            (_, Msg::HoverRow(row)) => self.hover_row = row,
            (_, Msg::WebToggle) => {
                let on = config::current().ai.web_search != Some(true);
                return save_config(move |c| c.ai.web_search = Some(on), None);
            }
            (State::Ask { .. }, Msg::WebOnce) => {
                self.web_now = true;
                return self.again();
            }
            (_, Msg::Listed(all)) => self.listed = all,
            (_, Msg::Find(find)) => {
                self.find = find;
                return list_saved(&self.find);
            }
            (_, Msg::Star(id, on)) => {
                // at once on the card; the list sorts again once written
                if let Some(entry) = self.listed.iter_mut().find(|e| e.id == id) {
                    entry.star = on;
                }
                let Some(db) = store::path() else {
                    return Task::none();
                };
                let find = self.find.clone();
                return background(move |tx| {
                    if let Err(e) = chats::star(&db, &id, on) {
                        crate::log!("[opencircle] {e}");
                    }
                    let _ = tx.unbounded_send(Msg::Listed(chats::list(&db, &find)));
                });
            }
            (_, Msg::OpenSaved(id)) => {
                let Some(db) = store::path() else {
                    return Task::none();
                };
                return background(move |tx| {
                    let _ = tx.unbounded_send(Msg::Loaded(chats::load(&db, &id)));
                });
            }
            (State::Ask { chat, editing, .. }, Msg::Loaded(Ok(saved))) => {
                (*chat, *editing) = (Chat::from_saved(saved), None);
                (self.work, self.summarizing) = (None, None);
                (self.drawer, self.history) = (false, false);
                self.added.clear();
            }
            (_, Msg::Loaded(Err(e))) => {
                crate::log!("[opencircle] a saved chat did not open: {e}");
                self.note = Some(Err(Said(S::chat_load_failed)));
            }
            (_, Msg::DeleteSaved(id)) => {
                let Some(db) = store::path() else {
                    return Task::none();
                };
                if let State::Ask { chat, .. } = &mut self.state
                    && chat.id.as_deref() == Some(id.as_str())
                {
                    chat.id = None; // this chat, if saved again, is a new one
                }
                let find = self.find.clone();
                return background(move |tx| {
                    if let Err(e) = chats::delete(&db, &id) {
                        crate::log!("[opencircle] {e}");
                    }
                    let _ = tx.unbounded_send(Msg::Listed(chats::list(&db, &find)));
                });
            }
            (_, Msg::ClearHistory) => {
                self.listed.clear();
                if let State::Ask { chat, .. } = &mut self.state {
                    chat.id = None;
                }
                return clear_saved();
            }
            (State::Ask { .. }, Msg::StaysOpen(how)) => {
                self.pinned |= how == StaysOpen::Always;
                return save_config(move |c| c.chat.stays_open = how, None);
            }
            (State::Ask { .. }, Msg::Pick(pick)) => {
                self.models = ModelList::default(); // the new provider's, once saved
                return save_config(
                    move |c| apply_pick(&mut c.ai, pick),
                    Some(self.crop.clone()),
                );
            }
            (_, Msg::Saved) => self.models.refresh(&config::current().ai),
            (_, Msg::Zoom(key)) => {
                let zoom = zoomed(self.zoom, key);
                if zoom != self.zoom {
                    self.zoom = zoom;
                    return save_config(move |c| c.ai.chat_zoom = zoom, None);
                }
            }
            (_, Msg::ModelsOpened) => return operation::focus(model_list::SEARCH),
            (_, Msg::ModelQuery(q)) => self.models.query = q,
            (State::Ask { .. }, Msg::ModelPick(id)) => {
                let model = self.models.pick(&id);
                return self.save_model(model);
            }
            (State::Ask { .. }, Msg::ModelFirst) => {
                if let Some(model) = self.models.pick_first() {
                    return self.save_model(model);
                }
            }
            (_, Msg::LoadModels) => {
                let ai = config::current().ai;
                let owner = providers::key_of(&ai);
                let store: Arc<dyn crate::shared::secrets::KeyStore> =
                    Arc::new(crate::shared::secrets::Keyring);
                if let Some(job) = self.models.load(&ai, store, owner) {
                    return background(move |tx| {
                        let (ai, n) = job.run();
                        let _ = tx.unbounded_send(Msg::ModelsLoaded(ai, n));
                    });
                }
            }
            (_, Msg::ModelsLoaded(ai, n)) => self.models.loaded(&config::current().ai, &ai, n),
            (State::Ask { .. }, Msg::ChooseModel) => {
                let _ = self.on(Msg::Drawer(true));
                // the drawer is drawn first; then its list opens
                return Task::done(Msg::OpenModels);
            }
            (_, Msg::OpenModels) => {
                return dropdown::open(model_list::SEARCH)
                    .chain(operation::focus(model_list::SEARCH));
            }
            (State::Ask { chat, .. }, Msg::Summarized(at, result)) => {
                self.summarizing = None;
                match result {
                    Ok(text) if !text.is_empty() => {
                        chat.summary = Some(chats::Summary { text, at });
                        return keep(chat);
                    }
                    Ok(_) => {}
                    Err(e) => crate::log!("[opencircle] chat summary: {e}"),
                }
            }
            // Not ready or still answering: the question stays in the input.
            (
                State::Ask {
                    chat,
                    setup: Some(Ok(_)),
                    ..
                },
                Msg::Submit,
            ) if chat.status != Status::Streaming => {
                let question = self.take_input();
                if let State::Ask { chat, editing, .. } = &mut self.state
                    && let Some(i) = editing.take()
                    && !question.trim().is_empty()
                {
                    chat.take_back(i);
                }
                return self.send(&question);
            }
            (State::Ask { include, .. }, Msg::IncludeScreen) => *include = !*include,
            (State::Ask { chat, editing, .. }, Msg::NewChat) => {
                (*chat, *editing) = (Chat::default(), None);
                (self.work, self.summarizing) = (None, None);
                (self.drawer, self.history) = (false, false);
                self.input = text_editor::Content::new();
                self.added.clear();
                self.note = None;
            }
            (State::Ask { .. }, Msg::Answer(act)) => {
                return match act {
                    // Only on a click, and only a web link (`open_link`).
                    Act::Link(url) => background(move |tx| {
                        let done = crate::shared::platform::sys::open::open_link(&url)
                            .map(|()| Said(S::chat_opened))
                            .map_err(|e| {
                                crate::log!("[opencircle] a link did not open: {e}");
                                Said(S::pill_no_browser)
                            });
                        let _ = tx.unbounded_send(Msg::Acted(done));
                    }),
                    Act::Copy(ref code) => copy(code.clone(), Copied::Act(act)),
                    Act::Table { rows, open: true } => open_sheet(rows),
                    Act::Table {
                        ref rows,
                        open: false,
                    } => copy_table(rows.clone(), Copied::Act(act)),
                };
            }
            (State::Ask { chat, .. }, Msg::CopyTurn(i, answer)) => {
                if let Some(turn) = chat.turns.get(i) {
                    let text = match answer {
                        true => turn.answer.clone(),
                        false => turn.question.clone(),
                    };
                    return copy(text, Copied::Turn(i, answer));
                }
            }
            (State::Ask { chat, editing, .. }, Msg::EditTurn(i))
                if chat.status != Status::Streaming =>
            {
                if let Some(turn) = chat.turns.get(i) {
                    self.input = text_editor::Content::with_text(&turn.question);
                    self.added = turn.added.clone();
                    *editing = Some(i);
                    return operation::focus(INPUT);
                }
            }
            (State::Ask { .. }, Msg::Regenerate) => return self.again(),
            (State::Ask { .. }, Msg::WithoutFiles) => return self.without_files(),
            (State::Ask { include, .. }, Msg::Preset(i)) => {
                if let Some(preset) = PRESETS.get(i) {
                    // the table is read from the picture: it goes along, by this press
                    let sheet = preset.label == S::pre_table;
                    *include |= sheet;
                    let task = self.send(&preset.text(&config::current().translate.target));
                    self.sheet_next = sheet;
                    return task;
                }
            }
            (State::Ask { chat, .. }, Msg::Stop) => {
                chat.cancel();
                self.work = None;
            }
            (State::Ask { setup, .. }, Msg::Ready(result)) => {
                let ready = result.is_ok();
                *setup = Some(result);
                // only a question asked elsewhere, never a draft in the composer
                if ready && std::mem::take(&mut self.queued) && !self.input.text().trim().is_empty()
                {
                    let question = self.take_input();
                    return self.send(&question);
                }
            }
            (State::Ask { chat, .. }, Msg::Delta(piece)) => {
                chat.delta(&piece);
                // Follow the answer while the view is at its end. (anchor_bottom() hid
                // short content in iced 0.14, and would move text being read.)
                if self.following {
                    return to_end();
                }
            }
            (_, Msg::Scrolled(v)) => {
                let y = v.absolute_offset().y;
                // (gliding down to the end, it is still followed)
                self.following = at_end(v.content_bounds().height, v.bounds().height, y)
                    || (self.following && y >= self.down);
                self.down = y;
            }
            (_, Msg::JumpToLatest) => {
                self.following = true;
                return to_end();
            }
            (State::Ask { chat, .. }, Msg::Web(web)) => chat.web(web),
            (State::Ask { .. }, Msg::WebAgain) => {
                self.web_now = true;
                let save = save_config(|c| c.ai.web_search = Some(true), None);
                return Task::batch([save, self.again()]);
            }
            (_, Msg::WebSearch(on)) => {
                if let State::Ask { chat, .. } = &self.state {
                    self.web_hidden = chat.turns.len();
                }
                return save_config(move |c| c.ai.web_search = Some(on), None);
            }
            (_, Msg::Details) => self.details = !self.details,
            (_, Msg::AllSources(i)) => self.all_sources = Some(i),
            (State::Ask { chat, .. }, Msg::Answered(result)) => {
                self.details = false;
                let whole = result.is_ok();
                chat.finish(result);
                self.work = None;
                let table = std::mem::take(&mut self.sheet_next)
                    .then(|| chat.turns.last().map(|t| sheet::tables(&t.answer)))
                    .flatten()
                    .and_then(|tables| tables.into_iter().next())
                    .filter(|_| whole);
                let save = self.answered();
                return match table {
                    Some(rows) => Task::batch([save, open_sheet(rows)]),
                    None => save,
                };
            }
            (_, Msg::Acted(note)) => self.note = Some(note),
            (_, Msg::Copied(what, true)) => (self.copied, self.note) = (Some(what), None),
            (_, Msg::Copied(what, false)) => {
                // (another one since: its own moment)
                self.copied.take_if(|now| *now == what);
            }
            (_, Msg::SheetSaved(saved)) => {
                self.note = Some(match saved {
                    true => Ok(Said(S::chat_sheet_saved)),
                    false => Err(Said(S::pill_not_saved)),
                });
            }
            _ => {}
        }
        Task::none()
    }

    /// An answer came: the chat is saved (text only), and once it is long its
    /// older messages' summary is written (`ask::summary_due`) by the same
    /// provider, with the user's own key.
    fn answered(&mut self) -> Task<Msg> {
        let State::Ask {
            chat,
            setup: Some(Ok(setup)),
            ..
        } = &mut self.state
        else {
            return Task::none();
        };
        if setup.browser() {
            return Task::none(); // a hand-off to the browser: no conversation to keep
        }
        let mut tasks = vec![keep(chat)];
        if let (None, Some((at, messages))) = (&self.summarizing, chat.summary_request()) {
            let setup = setup.clone();
            let (task, handle) = background(move |tx| {
                let summary = ask::summarize(&setup, &messages);
                let _ = tx.unbounded_send(Msg::Summarized(at, summary));
            })
            .abortable();
            self.summarizing = Some(handle.abort_on_drop());
            tasks.push(task);
        }
        Task::batch(tasks)
    }

    /// Saves `model` as the one the chat asks (an empty one is not saved).
    fn save_model(&self, model: String) -> Task<Msg> {
        if model.is_empty() {
            return Task::none();
        }
        save_config(move |c| c.ai.model = model, Some(self.crop.clone()))
    }

    /// Pictures can go with a question: the API providers take them; the
    /// browser hand-off carries the screen alone.
    fn takes_files(&self) -> bool {
        matches!(&self.state, State::Ask { setup: Some(Ok(s)), .. } if !s.browser())
    }

    /// Reads up to `want` pictures on a thread (`read` gets the places free for
    /// them and the size to fit), holding those places until they arrive.
    fn read_added(
        &mut self,
        want: usize,
        read: impl FnOnce(usize, u32) -> Result<Vec<Added>, String> + Send + 'static,
    ) -> Task<Msg> {
        let free = MAX_ADDED.saturating_sub(self.added.len() + self.reading);
        let places = want.min(free);
        if places == 0 {
            return Task::none();
        }
        self.reading += places;
        background(move |tx| {
            let edge = ask::ai_edge(&config::current().ai.provider);
            let fitted = read(places, edge).map_err(|e| {
                crate::log!("[opencircle] a picture or file was not read: {e}");
            });
            let _ = tx.unbounded_send(Msg::Added(places, fitted));
        })
    }

    /// The last question asked again, with its own pictures (the composer's
    /// draft ones stay).
    fn again(&mut self) -> Task<Msg> {
        let State::Ask { chat, .. } = &mut self.state else {
            return Task::none();
        };
        let Some(i) = chat.turns.len().checked_sub(1) else {
            return Task::none();
        };
        let added = chat.turns[i].added.clone();
        let Some(question) = chat.take_back(i) else {
            return Task::none();
        };
        let draft = std::mem::replace(&mut self.added, added);
        let task = self.send(&question);
        self.added = draft;
        task
    }

    /// What of the last question the AI can't read.
    pub(super) fn unread(&self) -> Option<Unread> {
        let State::Ask { chat, .. } = &self.state;
        match &chat.status {
            Status::Failed(e) => chat.turns.last()?.unread(e),
            _ => None,
        }
    }

    fn without_files(&mut self) -> Task<Msg> {
        let Some(unread) = self.unread() else {
            return Task::none();
        };
        let State::Ask { chat, include, .. } = &mut self.state;
        if let Some(turn) = chat.turns.last_mut() {
            turn.added.retain(|a| match unread {
                Unread::Sound(_) => !matches!(a, Added::Sound(_)),
                Unread::Pictures => a.picture().is_none(),
            });
        }
        // (the screen is a picture too)
        *include &= unread != Unread::Pictures;
        self.again()
    }

    /// Asks `question`; the answer streams in on a thread. Nothing is sent before this.
    fn send(&mut self, question: &str) -> Task<Msg> {
        self.following = true; // a new question always follows
        self.sheet_next = false;
        // a second question in the same chat pins it
        if let State::Ask { chat, .. } = &self.state
            && !chat.turns.is_empty()
            && !question.trim().is_empty()
        {
            self.pinned = true;
        }
        let size = (self.crop.width, self.crop.height);
        let State::Ask {
            setup: Some(Ok(setup)),
            chat,
            include,
            ..
        } = &mut self.state
        else {
            return Task::none();
        };
        if setup.browser() {
            let question = question.trim();
            if question.is_empty() || chat.status == Status::Streaming {
                return Task::none();
            }
            let include = *include;
            return self.browse(question.into(), include);
        }
        // Include screen off: the question goes without the picture.
        let png: &[u8] = if *include { &setup.png } else { &[] };
        let Some(messages) = chat.ask_with(question, png, &self.added) else {
            return Task::none();
        };
        let sound = self.added.iter().any(|a| matches!(a, Added::Sound(_)));
        self.added.clear();
        if sound && setup.cfg.provider == Provider::Anthropic {
            // (its messages have no place for a sound: said at once, nothing is sent)
            chat.finish(Err(ask::no_sounds()));
            return Task::none();
        }
        if let Some(turn) = chat.turns.last_mut().filter(|t| t.screen) {
            turn.shot = Some(size);
            turn.thumb = self.shot.as_ref().map(|(_, small)| small.clone());
        }
        let setup = setup.clone();
        // only once the user said yes (the chat asks once: `Msg::WebSearch`)
        let web =
            std::mem::take(&mut self.web_now) || config::current().ai.web_search == Some(true);
        let (task, handle) = background(move |tx| {
            let found = tx.clone();
            let mut on_web = move |w| {
                let _ = found.unbounded_send(Msg::Web(w));
            };
            let on_web: Option<&mut dyn FnMut(ask_ai::web::Web)> = match web {
                true => Some(&mut on_web),
                false => None,
            };
            let result = ask::stream_with(
                &setup,
                &messages,
                |piece| tx.unbounded_send(Msg::Delta(piece.into())).is_ok(),
                on_web,
            );
            let _ = tx.unbounded_send(Msg::Answered(result));
        })
        .abortable();
        self.work = Some(handle.abort_on_drop());
        task
    }

    /// Browser provider: open `prompt` in the user's browser (`open_in_browser`).
    fn browse(&mut self, prompt: String, include: bool) -> Task<Msg> {
        let State::Ask {
            setup: Some(Ok(_)),
            chat,
            ..
        } = &mut self.state
        else {
            return Task::none();
        };
        chat.ask_with(&prompt, &[], &[]); // the turn (and "busy"); nothing is sent by this
        let crop = self.crop.clone();
        let (task, handle) = background(move |tx| {
            // The user pressed Send: the browser opens, with their own question.
            let line = open_in_browser(&crop, &prompt, include).unwrap_or_else(|e| e);
            let _ = tx.unbounded_send(Msg::Delta(line));
            let _ = tx.unbounded_send(Msg::Answered(Ok(())));
        })
        .abortable();
        self.work = Some(handle.abort_on_drop());
        task
    }
}

impl State {
    /// A new Ask AI chat (`chat`), getting ready.
    fn ask(chat: Chat) -> State {
        State::Ask {
            setup: None,
            chat,
            answers: Vec::new(),
            seen: Vec::new(),
            include: true,
            editing: None,
        }
    }
}

/// Saves `chat` (text only) while Keep chat history is on; nothing otherwise.
fn keep(chat: &mut Chat) -> Task<Msg> {
    keep_in(store::path(), config::current().chat.keep_history, chat)
}

/// `keep` into the database `db`, if any, when `on`.
fn keep_in(db: Option<std::path::PathBuf>, on: bool, chat: &mut Chat) -> Task<Msg> {
    let Some(db) = db.filter(|_| on) else {
        return Task::none();
    };
    let (saved, generation) = (chat.saved(), chats::generation());
    background(move |_| {
        if let Err(e) = chats::save(&db, &saved, generation) {
            crate::log!("[opencircle] {e}");
        }
    })
}

/// The saved chats holding `find` (all when blank), favourites then newest
/// first (`Listed`).
fn list_saved(find: &str) -> Task<Msg> {
    let Some(db) = store::path() else {
        return Task::none();
    };
    let find = find.to_string();
    background(move |tx| {
        let _ = tx.unbounded_send(Msg::Listed(chats::list(&db, &find)));
    })
}

/// Every saved chat goes ("Clear all history"); a save on its way writes nothing.
fn clear_saved() -> Task<Msg> {
    chats::forget_all();
    Task::done(Msg::Listed(Vec::new()))
}

/// Saves a drawer setting (`edit` on the config as it is now, on a thread);
/// with `crop`, the chat then reloads its provider and key for it (`Ready`).
fn save_config(
    edit: impl FnOnce(&mut config::Config) + Send + 'static,
    crop: Option<Arc<Crop>>,
) -> Task<Msg> {
    background(move |tx| {
        if let Err(e) = config::update(edit) {
            crate::log!("[opencircle] settings not saved: {e}");
        }
        let _ = tx.unbounded_send(Msg::Saved);
        if let Some(crop) = crop {
            prepare(&crop, tx);
        }
    })
}

/// What a chat needs of `crop`, on this thread: its pictures first (a queued
/// question is sent as soon as the setup arrives, with the thumbnail).
fn prepare(crop: &Crop, tx: &iced::futures::channel::mpsc::UnboundedSender<Msg>) {
    if let Some((big, small)) = shots(crop) {
        let _ = tx.unbounded_send(Msg::Shot(big, small));
    }
    let _ = tx.unbounded_send(Msg::Ready(ask::setup(crop).map(Arc::new)));
}

/// `crop` as the start state shows it, and as a turn's thumbnail.
fn shots(crop: &Crop) -> Option<(image::Handle, image::Handle)> {
    let big = crate::shared::picture::thumbnail_long_edge(crop, SHOT)?;
    let small = ask::thumbnail(&big)?;
    Some((
        image::Handle::from_rgba(big.width, big.height, big.rgba),
        small,
    ))
}

/// Writes `rows` as an `.xlsx` in the save folder and opens it in the system's app.
fn open_sheet(rows: sheet::Rows) -> Task<Msg> {
    background(move |tx| {
        let saved = crate::features::circle::save_file("xlsx", &sheet::xlsx(&rows));
        let opened = saved.is_ok_and(|path| {
            // (saved either way: an app that won't start is only logged)
            if let Err(e) = crate::shared::platform::sys::open::open_file(&path) {
                crate::log!("[opencircle] the sheet did not open: {e}");
            }
            true
        });
        let _ = tx.unbounded_send(Msg::SheetSaved(opened));
    })
}

/// Puts `rows` on the clipboard as a table (on a thread); its note says so.
fn copy_table(rows: sheet::Rows, what: Copied) -> Task<Msg> {
    background(move |tx| {
        let done = crate::features::circle::clipboard::table(sheet::html(&rows), sheet::tsv(&rows));
        say_copied(tx, done.is_ok(), what);
    })
}

/// Puts `text` on the clipboard (on a thread); `what`'s button says so.
fn copy(text: String, what: Copied) -> Task<Msg> {
    background(move |tx| {
        let done =
            actions::copy::text(text).map_err(|e| crate::log!("[opencircle] copy failed: {e}"));
        say_copied(tx, done.is_ok(), what);
    })
}

/// What was copied: whose button says "Copied".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Copied {
    /// A code block or a table of an answer.
    Act(Act),
    /// A turn's question or whole answer (`true`).
    Turn(usize, bool),
}

/// How long a button says "Copied".
const COPIED_FOR: std::time::Duration = std::time::Duration::from_millis(1600);

fn say_copied(tx: &iced::futures::channel::mpsc::UnboundedSender<Msg>, done: bool, what: Copied) {
    if !done {
        let _ = tx.unbounded_send(Msg::Acted(Err(Said(S::pill_copy_failed))));
        return;
    }
    let _ = tx.unbounded_send(Msg::Copied(what.clone(), true));
    std::thread::sleep(COPIED_FOR);
    let _ = tx.unbounded_send(Msg::Copied(what, false));
}

/// Browser provider (no key): Ask AI only hands the question to the user's
/// browser; no chat, no chat history (the owner, 2026-10-28). Blocking: the
/// pill's text, or why not.
pub fn hand_off(crop: &Crop, question: Option<String>, include: bool) -> Result<String, String> {
    let target = config::current().translate.target;
    let prompt = question
        .filter(|q| !q.trim().is_empty())
        .unwrap_or_else(|| PRESETS[0].text(&target));
    open_in_browser(crop, &prompt, include)
}

/// Opens `prompt` in the user's own browser and says what was sent. Include
/// screen on: Google Lens gets the selection with the question (the owner,
/// 2026-11-08: the circled part goes along), so Google answers about the
/// picture; off: Google AI Mode gets the question alone, no Lens page.
fn open_in_browser(crop: &Crop, prompt: &str, include: bool) -> Result<String, String> {
    open_in_browser_with(
        crop,
        prompt,
        include,
        actions::search_in_browser::open_asking,
        ask_ai::browser::ask,
    )
}

/// [`open_in_browser`] with the two launchers given (the tests': no browser).
fn open_in_browser_with(
    crop: &Crop,
    prompt: &str,
    include: bool,
    lens: impl FnOnce(&Crop, &str) -> Result<(), String>,
    ai_mode: impl FnOnce(&str) -> Result<String, String>,
) -> Result<String, String> {
    let prompt = ask_ai::browser::question(prompt, None); // trimmed
    if !include {
        ai_mode(&prompt)?;
        return Ok(crate::t!(chat_opened_short).into());
    }
    lens(crop, &prompt)?;
    Ok(crate::t!(chat_opened_sel).into())
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
mod follow_tests {
    use super::at_end;

    #[test]
    fn follows_only_near_the_end() {
        assert!(at_end(1000.0, 400.0, 600.0));
        assert!(at_end(1000.0, 400.0, 580.0));
        assert!(!at_end(1000.0, 400.0, 500.0));
        assert!(at_end(300.0, 400.0, 0.0)); // short content
    }
}
