//! Ask AI: a chat about the crop with the provider the user configured
//! (`crate::features::ask_ai`). Nothing is sent until the user asks a question.
use std::fmt;
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use crate::features::ask_ai::chats;
use crate::features::ask_ai::document::{self, Document};
use crate::features::ask_ai::{self, Role};
use crate::features::circle::actions::{Action, Key, Run};
use crate::shared::app_language::{S, fmt as say, tr};
use crate::shared::config::{AiConfig, Config, Provider};
use crate::shared::picture::Crop;
use crate::shared::secrets::{self, Secret};

pub const ACTION: Action = Action {
    id: "ai",
    label: S::nav_ai,
    key: Key {
        ctrl: false,
        letter: 'a',
    },
    // Nothing draws this: AI is the OpenCircle logo everywhere (owner, 2026-10-28).
    icon: '\u{e04e}', // lucide "arrow-up", neutral
    run: Run::AskAi,
};

const SYSTEM: &str = "The image is part of the user's screen that they selected. \
Answer their questions about it briefly and plainly, in the language they write in. \
Use Markdown only where it helps: short lists, tables, fenced code blocks. \
Write a formula as LaTeX: $...$ inside a sentence, $$...$$ on lines of its own for one with a \
fraction, a root, a sum, an integral or a matrix. Write amounts of money as plain text ($5).";

/// A suggested question: a chip in the Ask panel. ONE list for every provider: the
/// API providers send `prompt` with the picture, the browser provider puts it in
/// front of the text read from the selection.
#[derive(Debug, Clone, Copy)]
pub struct Preset {
    /// The chip's text (the string table); the prompt is what the model is asked, in English.
    pub label: S,
    /// `{lang}` = the translate target's language code (Settings).
    pub prompt: &'static str,
}

impl Preset {
    /// The question to ask, for translate target `lang`.
    pub fn text(&self, lang: &str) -> String {
        self.prompt.replace("{lang}", lang)
    }
}

/// The start state's suggestions; the first is what the Explain quick action asks.
pub const PRESETS: [Preset; 4] = [
    Preset {
        label: S::pre_explain,
        prompt: "Explain what this is and what it means, in simple words.",
    },
    Preset {
        label: S::pre_summarize,
        prompt: "Summarize this in a few short points.",
    },
    Preset {
        label: S::act_translate,
        prompt: "Translate all the text here into the language with the code \"{lang}\".",
    },
    Preset {
        label: S::pre_table,
        prompt: "Read the table in this picture and give it as one Markdown table, keeping its \
                 rows, columns and values exactly. Reply with the table only. If there is no \
                 table, say so.",
    },
];

/// What a chat needs: the provider settings, its key and the crop as PNG.
pub struct Setup {
    pub cfg: AiConfig,
    key: Option<Secret>,
    pub png: Vec<u8>,
}

impl fmt::Debug for Setup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Setup")
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

impl Setup {
    /// The no-key provider: questions open in Google AI Mode in the browser.
    pub fn browser(&self) -> bool {
        self.cfg.provider == Provider::Browser
    }
}

/// Reads the config and the key, encodes the crop. Blocking (file, keyring,
/// PNG): call off the UI thread. `Err` = what to tell the user, with the steps.
pub fn setup(crop: &Crop) -> Result<Setup, String> {
    setup_for(crate::shared::config::current().ai, crop)
}

fn setup_for(cfg: AiConfig, crop: &Crop) -> Result<Setup, String> {
    if cfg.provider == Provider::Browser {
        // No key, no API: Ask AI opens the browser (`ai_chat::hand_off`), which sends the crop itself.
        return Ok(Setup {
            cfg,
            key: None,
            png: Vec::new(),
        });
    }
    let (cfg, key) = credentials_for(cfg)?;
    let png = ai_picture(crop, ai_edge(&cfg.provider))?;
    Ok(Setup { cfg, key, png })
}

/// The long edge each provider takes of a picture (it scales larger ones down itself): Anthropic
/// 1568 px, an OpenAI-compatible one 2048 px.
pub fn ai_edge(provider: &Provider) -> u32 {
    match provider {
        Provider::Anthropic => 1568,
        _ => 2048,
    }
}

/// The crop as the in-app chat sends it: scaled to `edge` and, when it is fully opaque, a JPEG (q88);
/// one with see-through pixels stays a (fast) PNG, as JPEG would turn them white. Made ONCE per
/// capture (`Setup::png`, which every later turn reuses), never the full-size RGBA PNG.
/// `image_mime` tells the provider which it is.
pub fn ai_picture(crop: &Crop, edge: u32) -> Result<Vec<u8>, String> {
    let small = crate::shared::picture::thumbnail_long_edge(crop, edge)
        .ok_or("the picture has the wrong size")?;
    if crate::shared::picture::is_opaque(&small.rgba) {
        crate::shared::picture::encode_jpeg(&small, 88)
    } else {
        crate::shared::picture::encode_png_with(
            small.width,
            small.height,
            &small.rgba,
            png::Compression::Fast,
        )
    }
}

/// The provider settings and the key, checked. Blocking (file, keyring): call
/// off the UI thread. `Err` = what to tell the user (first line), then the steps.
pub fn credentials() -> Result<(AiConfig, Option<Secret>), String> {
    credentials_for(crate::shared::config::current().ai)
}

/// The one gate every AI use passes (Ask AI, Explain, translate): an unknown
/// provider stops here, before the keyring, the network or the browser.
fn credentials_for(cfg: AiConfig) -> Result<(AiConfig, Option<Secret>), String> {
    let why = match &cfg.provider {
        Provider::Invalid(raw) => say(S::ai_bad_provider, &[raw]),
        Provider::Unreadable => tr(S::ai_unreadable).into(),
        _ => String::new(),
    };
    if !why.is_empty() {
        return Err(format!("{why}\n\n{}", tr(S::ai_nothing_sent)));
    }
    if cfg.provider == Provider::Browser {
        return Err(tr(S::ai_needs_key).into());
    }
    let key = match key_for(&secrets::Keyring, &cfg) {
        Ok(key) => key,
        // A local OpenAI-compatible server needs no key: go on without the keyring.
        Err(e) if cfg.provider == Provider::OpenaiCompatible => {
            crate::log!("keyring: {e}");
            None
        }
        Err(e) => return Err(format!("{e}\n\n{}", steps(&cfg))),
    };
    let missing = match cfg.provider {
        Provider::Anthropic if key.is_none() => Some(S::ai_no_key),
        Provider::OpenaiCompatible if cfg.base_url.trim().is_empty() => Some(S::ai_no_endpoint),
        _ if cfg.model.trim().is_empty() => Some(S::ai_no_model),
        _ => None,
    };
    if let Some(missing) = missing {
        return Err(format!(
            "{}\n\n{}",
            say(S::ai_not_set_up, &[&tr(missing)]),
            steps(&cfg)
        ));
    }
    Ok((cfg, key))
}

/// The key of the provider `cfg` sends to, from its own keyring entry (never
/// another provider's: a key goes only where it was saved for).
fn key_for(
    store: &dyn secrets::KeyStore,
    cfg: &AiConfig,
) -> Result<Option<Secret>, secrets::SecretsError> {
    let Some(owner) = crate::features::ask_ai::providers::key_of(cfg) else {
        return Ok(None);
    };
    Ok(store.read(owner)?.filter(|key| !key.is_empty()))
}

/// The exact steps to set the AI up by hand (until the Settings window does it).
fn steps(cfg: &AiConfig) -> String {
    let path = Config::path().map_or(tr(S::ai_config_file).into(), |p| p.display().to_string());
    let account =
        crate::features::ask_ai::providers::key_of(cfg).map_or_else(String::new, |k| k.entry());
    #[cfg(target_os = "linux")]
    let keyring = say(
        S::ai_keyring_linux,
        &[&format!(
            "secret-tool store --label=OpenCircle service opencircle username {account}"
        )],
    );
    #[cfg(windows)]
    let keyring = say(S::ai_keyring_windows, &[&account, &account]);
    #[cfg(not(any(target_os = "linux", windows)))]
    let keyring = say(S::ai_keyring_other, &[&account]);
    // the settings file's own lines: not words, never translated
    let toml = format!(
        "[ai]\nprovider = \"anthropic\"  (or \"openai_compatible\")\nmodel = \"{}\"\n\
         base_url = \"\"  (openai_compatible: e.g. http://localhost:11434/v1)",
        ask_ai::DEFAULT_ANTHROPIC_MODEL
    );
    say(S::ai_steps, &[&path, &toml, &keyring])
}

/// A picture the user added to a question: as it is sent, and its thumbnail.
/// Held in memory only (History is text only).
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub bytes: std::sync::Arc<[u8]>,
    pub thumb: iced::widget::image::Handle,
    /// It is a few moments of an animation, side by side.
    pub moments: bool,
}

/// A sound file: sent as it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub name: String,
    pub format: &'static str,
    pub bytes: std::sync::Arc<[u8]>,
}

impl Sound {
    /// The file at `path`, sent as `format`.
    pub fn read(path: &std::path::Path, format: &'static str) -> Result<Sound, String> {
        /// The biggest taken (providers take about this much in one message).
        const MOST: u64 = 15 << 20;
        if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > MOST {
            return Err("the sound file is too big".into());
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Ok(Sound {
            name: crate::shared::platform::sys::open::visible(&name),
            format,
            bytes: std::fs::read(path).map_err(|e| e.to_string())?.into(),
        })
    }
}

/// What an API with no place for sounds is taken to have said (`Turn::unread`).
pub fn no_sounds() -> ask_ai::AiError {
    ask_ai::AiError::Rejected(415, "no audio".into())
}

impl Picture {
    /// `crop` fitted for a provider taking `edge` px, as the screen's own crop is.
    pub fn new(crop: &Crop, edge: u32) -> Result<Picture, String> {
        let bytes = ai_picture(crop, edge)?.into();
        let thumb = thumbnail(crop).ok_or("the picture has the wrong size")?;
        Ok(Picture {
            bytes,
            thumb,
            moments: false,
        })
    }
}

/// What the user added to a question.
#[derive(Debug, Clone, PartialEq)]
pub enum Added {
    Picture(Picture),
    /// A file: its text goes under the question.
    File(Document),
    Sound(Sound),
}

impl Added {
    pub fn picture(&self) -> Option<&Picture> {
        match self {
            Added::Picture(p) => Some(p),
            _ => None,
        }
    }

    pub fn file(&self) -> Option<&Document> {
        match self {
            Added::File(f) => Some(f),
            _ => None,
        }
    }
}

/// A thumbnail's corners at 2x: the chat's own roundness (`kit::tokens::radius::CHAT`; a test).
pub const THUMB_CORNER: f32 = 32.0;

/// `crop` as the chat's 64x46 thumbnail (at 2x, its corners round).
pub fn thumbnail(crop: &Crop) -> Option<iced::widget::image::Handle> {
    let small = crate::shared::picture::cover_thumbnail(crop, (128, 92), THUMB_CORNER)?;
    Some(iced::widget::image::Handle::from_rgba(
        small.width,
        small.height,
        small.rgba,
    ))
}

/// What the AI in use can't read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    /// This sound file.
    Sound(String),
    Pictures,
}

/// One question and its answer so far.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub question: String,
    pub answer: String,
    /// The selection went with this question (Include screen was on).
    pub screen: bool,
    /// The picture first sent with this question (a pinned chat asks about
    /// several captures, each going once, with the question it came with).
    pub image: Option<std::sync::Arc<[u8]>>,
    /// The pictures and files the user added to this question.
    pub added: Vec<Added>,
    /// How long the model thought before answering, if it sent its reasoning.
    pub thought: Option<Duration>,
    /// The crop's size (physical px) when one went; `None` for a chat opened
    /// from History (its screenshots were not kept).
    pub shot: Option<(u32, u32)>,
    /// That picture, small, as the chat shows it over the question.
    pub thumb: Option<iced::widget::image::Handle>,
    /// The web pages the answer searched (web search on); not kept in History.
    pub sources: Vec<ask_ai::web::Hit>,
    /// Web search was on but no engine answered.
    pub web_down: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Status {
    #[default]
    Idle,
    Streaming,
    Done,
    /// The answer failed: shown as the calm error card (`kit::error_card`).
    Failed(ask_ai::AiError),
    /// Stopped by the user; the partial answer stays.
    Cancelled,
}

impl Turn {
    /// The pictures that went with this question: the screen's first.
    fn sent(&self) -> Vec<Vec<u8>> {
        let screen = self.image.iter().map(|i| i.to_vec());
        screen.chain(pictures(&self.added)).collect()
    }

    /// The files the model said it can't take (`AiError::Rejected`): sounds, or pictures.
    pub fn unread(&self, e: &ask_ai::AiError) -> Option<Unread> {
        let ask_ai::AiError::Rejected(_, why) = e else {
            return None;
        };
        let why = why.to_lowercase();
        let says = |words: &[&str]| words.iter().any(|w| why.contains(w));
        let sound = self.added.iter().find_map(|a| match a {
            Added::Sound(s) => Some(s.name.clone()),
            _ => None,
        });
        match sound {
            Some(name) if says(&["audio", "mime", "media", "modalit"]) => Some(Unread::Sound(name)),
            _ if self.sent().is_empty() => None,
            _ => says(&["image", "vision", "media", "modalit"]).then_some(Unread::Pictures),
        }
    }
}

fn pictures(added: &[Added]) -> impl Iterator<Item = Vec<u8>> {
    (added.iter().filter_map(Added::picture)).map(|p| p.bytes.to_vec())
}

fn sounds(added: &[Added]) -> impl Iterator<Item = (&'static str, Vec<u8>)> {
    added.iter().filter_map(|a| match a {
        Added::Sound(s) => Some((s.format, s.bytes.to_vec())),
        _ => None,
    })
}

/// `question` with its files' texts, and what the model can't see by itself of the pictures.
fn asked(question: &str, added: &[Added]) -> String {
    let mut text = document::with_files(question, added.iter().filter_map(Added::file));
    if added.iter().any(|a| a.picture().is_some_and(|p| p.moments)) {
        text += "\n\n(One picture shows moments of a GIF animation, in reading order.)";
    }
    text
}

/// How many earlier messages (questions and answers) go with a question in
/// full; anything older goes as ONE short summary (`Summary`), never whole.
pub const WINDOW: usize = 20;
/// A summary is written once a chat has more than `WINDOW` messages, then
/// again every `REFRESH` messages.
pub const REFRESH: usize = 10;

const SUMMARY_SYSTEM: &str = "Summarize the conversation below in a few short sentences: \
the topics, facts and decisions the user may refer back to. Plain text, no preamble.";

/// The conversation in the Ask AI panel.
#[derive(Debug, Default)]
pub struct Chat {
    pub turns: Vec<Turn>,
    pub status: Status,
    /// The model began thinking (no text yet).
    thinking: Option<Instant>,
    /// Its saved file's name (`chats::chat`), once saved or opened from History.
    pub id: Option<String>,
    /// The older messages' summary (`WINDOW`), from the provider.
    pub summary: Option<chats::Summary>,
}

/// A summary is due for a chat of `messages` messages, the last written at `last`.
pub fn summary_due(messages: usize, last: Option<usize>) -> bool {
    messages > WINDOW && last.is_none_or(|at| messages >= at + REFRESH)
}

impl Chat {
    /// The answered turns: what was really asked and answered (and is sent again).
    fn answered(&self) -> impl Iterator<Item = &Turn> {
        self.turns.iter().filter(|t| !t.answer.is_empty())
    }

    /// The picture `png` goes with the next question (`ask`): there is one, and
    /// no answered turn the request carries took it already (again once the
    /// turn that took it left the window). The composer's "attached" chip.
    pub fn takes(&self, png: &[u8]) -> bool {
        let answered: Vec<&Turn> = self.answered().collect();
        let skip = answered.len().saturating_sub(WINDOW / 2);
        !png.is_empty()
            && !answered[skip..]
                .iter()
                .any(|t| t.image.as_deref() == Some(png))
    }

    /// Starts a turn and returns the conversation to send: the last `WINDOW` messages,
    /// the summary of any older ones, and the question. The crop `png`, if any, goes
    /// with this question unless an earlier answered one already took it. `None` while
    /// an answer streams, or for a blank question.
    pub fn ask(&mut self, question: &str, png: &[u8]) -> Option<Vec<ask_ai::Message>> {
        self.ask_with(question, png, &[])
    }

    /// `ask`, with what the user `added` to this question.
    pub fn ask_with(
        &mut self,
        question: &str,
        png: &[u8],
        added: &[Added],
    ) -> Option<Vec<ask_ai::Message>> {
        let question = question.trim();
        if question.is_empty() || self.status == Status::Streaming {
            return None;
        }
        // Earlier turns without an answer (failed at once) are shown, not sent.
        let answered: Vec<&Turn> = self.answered().collect();
        let mut messages = vec![ask_ai::Message::new(Role::System, SYSTEM)];
        let skip = answered.len().saturating_sub(WINDOW / 2);
        if let (true, Some(summary)) = (skip > 0, &self.summary) {
            let text = format!("Summary of the earlier conversation:\n{}", summary.text);
            messages.push(ask_ai::Message::new(Role::System, text));
        }
        for turn in &answered[skip..] {
            let mut said = ask_ai::Message::user(asked(&turn.question, &turn.added));
            said.images = turn.sent();
            said.sounds = sounds(&turn.added).collect();
            messages.push(said);
            messages.push(ask_ai::Message::new(Role::Assistant, &turn.answer));
        }
        let new = self.takes(png);
        let mut asked = ask_ai::Message::user(asked(question, added));
        // (the screen: none for a plain question, or sent already)
        asked.images = new.then(|| png.to_vec()).into_iter().collect();
        asked.images.extend(pictures(added));
        asked.sounds = sounds(added).collect();
        messages.push(asked);
        self.turns.push(Turn {
            question: question.into(),
            answer: String::new(),
            screen: new, // only the message that carries the picture gets its chip
            image: new.then(|| png.into()),
            added: added.to_vec(),
            thought: None,
            shot: None,
            thumb: None,
            sources: Vec::new(),
            web_down: false,
        });
        self.status = Status::Streaming;
        self.thinking = None;
        Some(messages)
    }

    /// A summary is due (`summary_due`): the chat's message count and the request
    /// that writes it (text only: the messages before the last `WINDOW`, and the
    /// summary so far). Not while an answer streams.
    pub fn summary_request(&self) -> Option<(usize, Vec<ask_ai::Message>)> {
        let answered: Vec<&Turn> = self.answered().collect();
        let count = 2 * answered.len();
        if self.status == Status::Streaming
            || !summary_due(count, self.summary.as_ref().map(|s| s.at))
        {
            return None;
        }
        let mut text = String::new();
        if let Some(summary) = &self.summary {
            text += &format!("Earlier summary: {}\n\n", summary.text);
        }
        for turn in &answered[..answered.len() - WINDOW / 2] {
            text += &format!("User: {}\nAssistant: {}\n\n", turn.question, turn.answer);
        }
        let messages = vec![
            ask_ai::Message::new(Role::System, SUMMARY_SYSTEM),
            ask_ai::Message::user(text),
        ];
        Some((count, messages))
    }

    /// The chat as History keeps it: text only (a screenshot leaves only its marker).
    /// Gets its id on the first save.
    pub fn saved(&mut self) -> chats::Saved {
        let id = self.id.get_or_insert_with(chats::new_id).clone();
        chats::Saved {
            id,
            updated: chats::now(),
            turns: (self.turns.iter())
                .map(|t| chats::Turn {
                    question: t.question.clone(),
                    answer: t.answer.clone(),
                    screen: t.screen || t.added.iter().any(|a| a.picture().is_some()),
                })
                .collect(),
            summary: self.summary.clone(),
            crop: self.turns.iter().rev().find_map(|t| t.shot),
        }
    }

    /// A chat opened from History, to go on with (its screenshots were not kept).
    pub fn from_saved(saved: chats::Saved) -> Chat {
        Chat {
            turns: (saved.turns.into_iter())
                .map(|t| Turn {
                    question: t.question,
                    answer: t.answer,
                    screen: t.screen,
                    image: None,
                    added: Vec::new(),
                    thought: None,
                    shot: None,
                    thumb: None,
                    sources: Vec::new(),
                    web_down: false,
                })
                .collect(),
            status: Status::Done,
            thinking: None,
            id: Some(saved.id),
            summary: saved.summary,
        }
    }

    /// A piece of the answer; an empty one = the model is thinking (`ask_ai::ask_stream`).
    pub fn delta(&mut self, piece: &str) {
        if let (Status::Streaming, Some(turn)) = (&self.status, self.turns.last_mut()) {
            if piece.is_empty() {
                self.thinking.get_or_insert_with(Instant::now);
            } else if let Some(since) = self.thinking.take() {
                turn.thought = Some(since.elapsed());
            }
            turn.answer.push_str(piece);
        }
    }

    /// What web search found (or that it was down) for the answer streaming in.
    pub fn web(&mut self, web: ask_ai::web::Web) {
        if let (Status::Streaming, Some(turn)) = (&self.status, self.turns.last_mut()) {
            match web {
                ask_ai::web::Web::Sources(hits) => turn.sources = hits,
                ask_ai::web::Web::Unavailable => turn.web_down = true,
            }
        }
    }

    /// Takes turn `i` and every turn after it back out of the chat, and
    /// returns its question: to edit it, or to ask it again (Regenerate).
    /// `None` while an answer streams.
    pub fn take_back(&mut self, i: usize) -> Option<String> {
        if self.status == Status::Streaming || i >= self.turns.len() {
            return None;
        }
        let question = self.turns[i].question.clone();
        self.turns.truncate(i);
        self.status = Status::Idle;
        Some(question)
    }

    pub fn finish(&mut self, result: Result<(), ask_ai::AiError>) {
        if self.status == Status::Streaming {
            self.status = result.map_or_else(Status::Failed, |()| Status::Done);
        }
    }

    pub fn cancel(&mut self) {
        if self.status == Status::Streaming {
            self.status = Status::Cancelled;
        }
    }
}

/// Writes a chat's summary (`Chat::summary_request`) with the user's own provider:
/// one normal request, text only. Blocking (network): call off the UI thread.
pub fn summarize(setup: &Setup, messages: &[ask_ai::Message]) -> Result<String, String> {
    if setup.browser() {
        return Err("no API provider".into());
    }
    ask_ai::ask_stream(&setup.cfg, setup.key.as_ref(), messages, |_| {
        ControlFlow::Continue(())
    })
    .map(|text| text.trim().to_string())
    .map_err(|e| e.to_string())
}

/// Streams the answer to `messages`; `on_delta` gets each piece and returns
/// `false` to stop. Blocking (network): call off the UI thread.
///
/// The browser provider calls no API: the last message (the question, already
/// holding any text read from the selection) opens in Google AI Mode in the
/// user's browser, and `on_delta` gets one line saying so.
pub fn stream(
    setup: &Setup,
    messages: &[ask_ai::Message],
    on_delta: impl FnMut(&str) -> bool,
) -> Result<(), ask_ai::AiError> {
    stream_with(setup, messages, on_delta, None)
}

/// `stream`, with web search when `on_web` is given (`ask_ai::web::answer`):
/// it gets the sources. Only the question's text goes to the search engines.
pub fn stream_with(
    setup: &Setup,
    messages: &[ask_ai::Message],
    mut on_delta: impl FnMut(&str) -> bool,
    on_web: Option<&mut dyn FnMut(ask_ai::web::Web)>,
) -> Result<(), ask_ai::AiError> {
    if setup.browser() {
        let question = messages.last().map_or("", |m| m.text.as_str());
        on_delta(&ask_ai::browser::ask(question).map_err(ask_ai::AiError::Browser)?);
        return Ok(());
    }
    let mut stopped = false;
    let piece = |piece: &str| {
        if on_delta(piece) {
            ControlFlow::Continue(())
        } else {
            stopped = true;
            ControlFlow::Break(())
        }
    };
    let (cfg, key) = (&setup.cfg, setup.key.as_ref());
    let answer = match on_web {
        Some(on_web) => {
            use ask_ai::web;
            web::answer(
                cfg,
                key,
                messages,
                piece,
                on_web,
                web::search,
                web::page::open,
            )
        }
        None => ask_ai::ask_stream(cfg, key, messages, piece).map(|_| ()),
    };
    match answer {
        // stopped before any text: Stopped, not an empty answer
        Ok(_) | Err(ask_ai::AiError::Empty) if stopped => {
            Err(ask_ai::AiError::Network("Stopped.".into()))
        }
        Ok(_) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Whether a turn calls for the web: the user asked to search / look up /
/// get the latest news, or the model said it cannot browse (W57). Words, EN + AR.
pub fn wants_web(question: &str, answer: &str) -> bool {
    let q = question.to_lowercase();
    let asked = q.split(|c: char| !c.is_alphanumeric()).any(|t| {
        matches!(
            t,
            "search"
                | "searching"
                | "google"
                | "latest"
                | "news"
                | "lookup"
                | "ابحث"
                | "ابحثي"
                | "دور"
                | "دوّر"
                | "بحث"
        )
    }) || [
        "look up",
        "find online",
        "on the web",
        "online",
        "آخر الأخبار",
        "آخر اخبار",
        "اخر الاخبار",
        "أخبار",
    ]
    .iter()
    .any(|p| q.contains(p));
    let a = answer.to_lowercase().replace('\u{2019}', "'");
    let said = [
        "can't browse",
        "cannot browse",
        "can't search",
        "cannot search",
        "unable to search",
        "unable to browse",
        "don't have access to the internet",
        "no access to the internet",
        "can't access the internet",
        "cannot access the internet",
        "real-time information",
        "لا أستطيع البحث",
        "لا يمكنني البحث",
        "لا أستطيع تصفح",
        "لا يمكنني تصفح",
        "ليس لدي وصول إلى الإنترنت",
        "لا أملك القدرة على البحث",
    ]
    .iter()
    .any(|p| a.contains(p));
    asked || said
}

#[cfg(test)]
mod key_tests {
    use super::*;
    use crate::shared::secrets::{AiKey, KeyStore, MemoryStore};

    fn cfg(provider: Provider, base_url: &str) -> AiConfig {
        AiConfig {
            provider,
            base_url: base_url.into(),
            model: "m".into(),
            ..AiConfig::default()
        }
    }

    /// A request carries only the key of the provider it goes to: another
    /// provider's, or a Custom server's URL, never gets OpenRouter's.
    #[test]
    fn a_request_only_ever_carries_its_own_providers_key() {
        let store = MemoryStore::default();
        // built at run time: no key-shaped literal in the source
        let key = Secret::new(format!("fake-openrouter-{:x}", std::process::id()));
        store.set(AiKey("openrouter"), &key).unwrap();
        let openrouter = cfg(Provider::OpenaiCompatible, "https://openrouter.ai/api/v1");
        let got = key_for(&store, &openrouter).unwrap();
        assert_eq!(got.as_ref().map(Secret::expose), Some(key.expose()));
        for other in [
            cfg(
                Provider::OpenaiCompatible,
                "https://generativelanguage.googleapis.com/v1beta/openai",
            ),
            cfg(Provider::OpenaiCompatible, "https://api.openai.com/v1"),
            cfg(Provider::OpenaiCompatible, "https://evil.example/v1"),
            cfg(
                Provider::OpenaiCompatible,
                "https://openrouter.ai.evil.example/api/v1",
            ),
            cfg(Provider::Anthropic, ""),
            cfg(Provider::Browser, ""),
        ] {
            assert!(key_for(&store, &other).unwrap().is_none(), "{other:?}");
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    #[test]
    fn presets_are_the_suggestions_in_order() {
        let labels: Vec<_> = PRESETS
            .iter()
            .map(|p| crate::shared::app_language::tr(p.label))
            .collect();
        assert_eq!(
            labels,
            ["Explain", "Summarise", "Translate", "Table to Excel"]
        );
        for (i, p) in PRESETS.iter().enumerate() {
            assert!(
                p.prompt.len() > crate::shared::app_language::tr(p.label).len(),
                "{:?}",
                p.label
            );
            assert!(!p.text("ar").contains("{lang}"), "{:?}", p.label);
            assert!(PRESETS[i + 1..].iter().all(|q| q.label != p.label));
        }
        // Only Translate names a language, and it gets the configured one.
        assert!(PRESETS[2].text("pt-BR").contains("\"pt-BR\""));
        assert_eq!(PRESETS[0].text("ar"), PRESETS[0].prompt);
        // The browser provider puts the same text in front of the selection's text.
        let q = ask_ai::browser::question(&PRESETS[1].text("ar"), Some("You won! Pay now"));
        assert!(q.starts_with("Summarize this") && q.ends_with("Pay now"));
    }

    #[test]
    fn chat_goes_idle_streaming_done() {
        let mut chat = Chat::default();
        assert_eq!(chat.status, Status::Idle);
        assert!(chat.ask("   ", b"png").is_none(), "blank question");
        let sent = chat.ask(" What is this? ", b"png").unwrap();
        assert_eq!(chat.status, Status::Streaming);
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].role, Role::System);
        assert_eq!(sent[1].text, "What is this?");
        assert_eq!(sent[1].images, [b"png".to_vec()]);
        assert!(chat.ask("again", b"png").is_none(), "one answer at a time");
        chat.delta("A tram");
        chat.delta(" in Lisbon.");
        chat.finish(Ok(()));
        assert_eq!(chat.status, Status::Done);
        assert_eq!(chat.turns[0].answer, "A tram in Lisbon.");
        chat.delta("late piece");
        assert_eq!(chat.turns[0].answer, "A tram in Lisbon.");

        // A follow-up resends the history; the image stays on the first question only.
        let sent = chat.ask("Where does it go?", b"png").unwrap();
        let texts: Vec<_> = sent.iter().map(|m| (m.role, m.text.as_str())).collect();
        assert_eq!(
            texts[1..],
            [
                (Role::User, "What is this?"),
                (Role::Assistant, "A tram in Lisbon."),
                (Role::User, "Where does it go?"),
            ]
        );
        assert!(sent[3].images.is_empty());
    }

    #[test]
    fn chat_records_errors_and_cancels() {
        let mut chat = Chat::default();
        chat.ask("Explain", b"png").unwrap();
        let e = ask_ai::AiError::Auth(401, String::new());
        chat.finish(Err(e.clone()));
        assert_eq!(chat.status, Status::Failed(e));
        // A failed turn with no answer is not resent.
        let sent = chat.ask("Summarize", b"png").unwrap();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].text, "Summarize");
        assert!(!sent[1].images.is_empty());
        chat.delta("partial");
        chat.cancel();
        assert_eq!(chat.status, Status::Cancelled);
        chat.finish(Ok(())); // the stopped stream's end changes nothing
        assert_eq!(chat.status, Status::Cancelled);
        assert_eq!(chat.turns[1].answer, "partial");
        chat.cancel();
        assert_eq!(chat.status, Status::Cancelled);
        assert!(chat.ask("Next", b"png").is_some(), "can ask again");
    }

    #[test]
    fn edit_and_regenerate_take_turns_back() {
        let mut chat = Chat::default();
        for q in ["One", "Two", "Three"] {
            chat.ask(q, b"png").unwrap();
            chat.delta(&format!("{q}!"));
            assert!(chat.take_back(0).is_none(), "not while streaming");
            chat.finish(Ok(()));
        }
        // Regenerate: the last question again, the earlier history kept.
        let last = chat.turns.len() - 1;
        let again = chat.take_back(last).unwrap();
        assert_eq!(again, "Three");
        let sent = chat.ask(&again, b"png").unwrap();
        let texts: Vec<_> = sent[1..].iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["One", "One!", "Two", "Two!", "Three"]);
        chat.finish(Ok(()));
        // Edit the second: it and what came after go; the edited one is resent.
        assert_eq!(chat.take_back(1).unwrap(), "Two");
        assert_eq!(chat.turns.len(), 1);
        let sent = chat.ask("Two, edited", b"png").unwrap();
        let texts: Vec<_> = sent[1..].iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["One", "One!", "Two, edited"]);
        assert!(chat.take_back(9).is_none());
    }

    #[test]
    fn the_screen_goes_only_when_included_and_thinking_is_timed() {
        let mut chat = Chat::default();
        // Include screen off: no image anywhere in the request.
        let sent = chat.ask("Hi", &[]).unwrap();
        assert!(sent.iter().all(|m| m.images.is_empty()));
        assert!(!chat.turns[0].screen);
        chat.delta(""); // thinking
        std::thread::sleep(Duration::from_millis(5));
        chat.delta("Hello");
        chat.delta("");
        chat.finish(Ok(()));
        assert_eq!(chat.turns[0].answer, "Hello");
        assert!(chat.turns[0].thought.unwrap() >= Duration::from_millis(5));
        // On again: the picture goes with this request.
        let sent = chat.ask("And now?", b"png").unwrap();
        assert_eq!(sent.iter().filter(|m| !m.images.is_empty()).count(), 1);
        assert!(chat.turns[1].screen && chat.turns[1].thought.is_none());
        chat.delta("A crop");
        chat.finish(Ok(()));
        // A follow-up on the same crop: the picture went already, so no chip
        // (and History saves no "had an image" for it).
        let sent = chat.ask("And then?", b"png").unwrap();
        assert!(sent.last().unwrap().images.is_empty());
        assert!(!chat.turns[2].screen);
    }

    /// `n` answered turns ("Q i" / "A i"), the first with the picture.
    fn long_chat(n: usize) -> Chat {
        let mut chat = Chat::default();
        for i in 0..n {
            chat.ask(&format!("Q {i}"), b"png").unwrap();
            chat.delta(&format!("A {i}"));
            chat.finish(Ok(()));
        }
        chat
    }

    /// Never the whole conversation: the last `WINDOW` messages in full and ONE
    /// summary of the older ones (once written), then the question.
    #[test]
    fn a_long_chat_sends_the_last_twenty_messages_and_one_summary() {
        let mut chat = long_chat(15); // 30 messages
        chat.summary = Some(chats::Summary {
            text: "They talked about Q 0 to Q 4.".into(),
            at: 22,
        });
        let sent = chat.ask("Next?", b"png").unwrap();
        let talk: Vec<_> = sent.iter().filter(|m| m.role != Role::System).collect();
        assert_eq!(
            talk.len(),
            WINDOW + 1,
            "20 earlier messages and the question"
        );
        assert_eq!(talk[0].text, "Q 5");
        let summaries: Vec<_> = sent[1..]
            .iter()
            .filter(|m| m.role == Role::System)
            .collect();
        assert_eq!(summaries.len(), 1);
        assert!(summaries[0].text.contains("Q 0 to Q 4"));
        // the picture once: with a turn still in the window (it went again
        // when the first turn holding it left the window)
        assert_eq!(talk.iter().filter(|m| !m.images.is_empty()).count(), 1);
        // short chats: everything, no summary
        let mut short = long_chat(3);
        let sent = short.ask("Next?", b"png").unwrap();
        assert_eq!(sent.len(), 1 + 6 + 1);
    }

    /// The summary is written once a chat passes 20 messages, then every 10.
    #[test]
    fn the_summary_is_due_past_twenty_then_every_ten_messages() {
        assert!(!summary_due(20, None));
        assert!(summary_due(22, None));
        assert!(!summary_due(30, Some(22)));
        assert!(summary_due(32, Some(22)));
        let chat = long_chat(10);
        assert!(
            chat.summary_request().is_none(),
            "20 messages: all go in full"
        );
        let mut chat = long_chat(11);
        let (at, request) = chat.summary_request().unwrap();
        assert_eq!(at, 22);
        // text only: the older turns, never a picture
        assert!(request.iter().all(|m| m.images.is_empty()));
        assert!(request[1].text.contains("User: Q 0") && !request[1].text.contains("Q 1\n"));
        chat.summary = Some(chats::Summary {
            text: "s".into(),
            at,
        });
        assert!(chat.summary_request().is_none(), "not again until 10 more");
    }

    /// A one-shot OpenAI-compatible server on 127.0.0.1 that streams `pieces`.
    pub(crate) fn stub(pieces: &'static [&'static str]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                if line == "\r\n" {
                    break;
                }
            }
            reader
                .by_ref()
                .take(length)
                .read_to_end(&mut Vec::new())
                .unwrap();
            let mut out = reader.into_inner();
            let _ = out.write_all(
                b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n",
            );
            for piece in pieces {
                let chunk = serde_json::json!({"choices": [{"delta": {"content": piece}}]});
                let _ = write!(out, "data: {chunk}\n\n");
                let _ = out.flush();
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let _ = out.write_all(b"data: [DONE]\n\n");
        });
        url
    }

    /// Like [`stub`], but hands back the request body it received.
    fn capture() -> (String, std::sync::mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = String::new();
            reader
                .by_ref()
                .take(length)
                .read_to_string(&mut body)
                .unwrap();
            let _ = tx.send(body);
            let mut out = reader.into_inner();
            let _ = out.write_all(
                b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n\
                  data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n",
            );
        });
        (url, rx)
    }

    /// The API-key path, over a real socket (a "Custom server", no key): the
    /// request carries the circled picture as an image part with Include
    /// screen on, and no image at all with it off.
    #[test]
    fn the_request_carries_the_picture_only_when_include_screen_is_on() {
        let png = b"\x89PNG-test-picture".to_vec();
        for include in [true, false] {
            let (url, body) = capture();
            let setup = Setup {
                png: png.clone(),
                ..local_setup(url)
            };
            let mut chat = Chat::default();
            let sent: &[u8] = if include { &setup.png } else { &[] };
            let messages = chat.ask("What is this?", sent).unwrap();
            assert_eq!(stream(&setup, &messages, |_| true), Ok(()));
            let body: serde_json::Value = serde_json::from_str(&body.recv().unwrap()).unwrap();
            let user = body["messages"].as_array().unwrap().last().unwrap().clone();
            let parts = user["content"].as_array();
            let image = parts.and_then(|p| p.iter().find(|p| p["type"] == "image_url"));
            assert_eq!(image.is_some(), include, "{user}");
            if let Some(image) = image {
                let want = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &png);
                assert_eq!(
                    image["image_url"]["url"],
                    format!("data:image/png;base64,{want}")
                );
            }
        }
    }

    /// P4 item 1: the chat's picture is the crop scaled to the providers' long edge, a JPEG made
    /// once, sent as `image/jpeg`.
    #[test]
    fn p4_1_the_picture_is_scaled_and_a_jpeg_and_sent_as_one() {
        let crop = crate::shared::picture::screenshot_like(2880, 1800, 1);
        let jpeg = ai_picture(&crop, ai_edge(&Provider::Anthropic)).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "a JPEG");
        let read = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((read.width(), read.height()), (1568, 980));
        // an OpenAI-compatible provider keeps its 2048 px
        let wide = ai_picture(&crop, ai_edge(&Provider::OpenaiCompatible)).unwrap();
        assert_eq!(image::load_from_memory(&wide).unwrap().width(), 2048);
        let full = crate::shared::picture::encode_png(2880, 1800, &crop.rgba).unwrap();
        assert!(jpeg.len() < full.len(), "{} vs {}", jpeg.len(), full.len());
        // a small crop stays as it is, in size
        let small = crate::shared::picture::screenshot_like(300, 200, 2);
        let read = image::load_from_memory(&ai_picture(&small, 2048).unwrap()).unwrap();
        assert_eq!((read.width(), read.height()), (300, 200));
        // see-through pixels stay a PNG (JPEG would turn them white) with their alpha
        let mut clear = small.clone();
        clear.rgba[3] = 0;
        let png = ai_picture(&clear, 2048).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        assert_eq!(
            image::load_from_memory(&png).unwrap().into_rgba8().as_raw()[3],
            0
        );
        // what the request says it is
        let (url, body) = capture();
        let setup = Setup {
            png: jpeg,
            ..local_setup(url)
        };
        let messages = Chat::default().ask("What is this?", &setup.png).unwrap();
        assert_eq!(stream(&setup, &messages, |_| true), Ok(()));
        let body = body.recv().unwrap();
        assert!(body.contains("data:image/jpeg;base64,"), "{body:.200}");
    }

    pub(crate) fn local_setup(base_url: String) -> Setup {
        Setup {
            cfg: AiConfig {
                provider: Provider::OpenaiCompatible,
                base_url,
                model: "stub".into(),
                ..AiConfig::default()
            },
            key: None,
            png: b"png".to_vec(),
        }
    }

    /// Runs the browser provider end to end with a fake browser (a script that
    /// records its one argument): the URL, and no call to any API server.
    #[cfg(all(unix, debug_assertions))]
    #[test]
    fn browser_provider_opens_ai_mode_and_calls_no_api() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("oc-ask-browser-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-browser.sh");
        let seen = dir.join("url.txt");
        std::fs::write(
            &script,
            format!(
                // only this test's own questions: other tests running beside it
                // (the AI chat's) open the browser provider too
                "#!/bin/sh\ncase \"$1\" in *Pastel*|*q=hi) printf '%s' \"$1\" > '{0}.tmp' && mv '{0}.tmp' '{0}';; esac\n",
                seen.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: the only test that touches this variable.
        unsafe { std::env::set_var("OPENCIRCLE_TEST_BROWSER", &script) };

        // A server that would answer, if the API client were used.
        let api = TcpListener::bind("127.0.0.1:0").unwrap();
        api.set_nonblocking(true).unwrap();
        let setup = Setup {
            cfg: AiConfig {
                provider: Provider::Browser,
                base_url: format!("http://{}/v1", api.local_addr().unwrap()),
                model: "stub".into(),
                ..AiConfig::default()
            },
            key: None,
            png: Vec::new(),
        };
        assert!(setup.browser());
        let question = ask_ai::browser::question("Explain", Some("Pastel de nata\n1,40 €"));
        let mut lines = Vec::new();
        let result = stream(&setup, &[ask_ai::Message::user(question)], |piece| {
            lines.push(piece.to_string());
            true
        });
        assert_eq!(result, Ok(()));
        assert_eq!(lines, ["Opened in your browser."]);

        let mut url = String::new();
        for _ in 0..100 {
            if let Ok(u) = std::fs::read_to_string(&seen) {
                url = u;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        println!("SAMPLE URL: {url}");
        assert_eq!(
            url,
            "https://www.google.com/search?udm=50&q=Explain%0A%0AText%20from%20my%20screen%3A%0A\
             Pastel%20de%20nata%0A1%2C40%20%E2%82%AC"
        );
        assert!(
            matches!(api.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock),
            "the API server was contacted"
        );

        // An unknown provider ("antropic") or a broken config file, with the same
        // fake browser and server: no URL opened, no HTTP request, both through
        // the real gate (setup) and even if a Setup were built by hand.
        std::fs::remove_file(&seen).unwrap();
        let broken = Config::parse("[ai]\nprovider = \"anthropic\"\nmodel = = =\n").0;
        for (provider, why) in [
            (Provider::Invalid("antropic".into()), "\"antropic\""),
            (broken.ai.provider, "couldn't be read"),
        ] {
            let cfg = AiConfig {
                provider,
                ..setup.cfg.clone()
            };
            let crop = Crop {
                width: 1,
                height: 1,
                rgba: vec![0; 4],
            };
            assert!(setup_for(cfg.clone(), &crop).unwrap_err().contains(why));
            let invalid = Setup {
                cfg,
                key: None,
                png: b"png".to_vec(),
            };
            assert!(!invalid.browser());
            let mut got = Vec::new();
            let result = stream(&invalid, &[ask_ai::Message::user("hi")], |piece| {
                got.push(piece.to_string());
                true
            });
            assert!(result.is_err() && got.is_empty(), "{result:?} {got:?}");
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!seen.exists(), "the browser was opened");
        assert!(
            matches!(api.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock),
            "the API server was contacted"
        );

        // A launcher that cannot start is reported, not swallowed.
        unsafe { std::env::set_var("OPENCIRCLE_TEST_BROWSER", dir.join("missing")) };
        let result = stream(&setup, &[ask_ai::Message::user("hi")], |_| true);
        assert!(
            result
                .unwrap_err()
                .to_string()
                .starts_with("Could not open the browser")
        );
        unsafe { std::env::remove_var("OPENCIRCLE_TEST_BROWSER") };
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A ready Browser-provider setup (no keyring, no config file).
    pub(crate) fn browser_setup() -> Setup {
        let cfg = AiConfig {
            provider: Provider::Browser,
            ..AiConfig::default()
        };
        setup_for(
            cfg,
            &Crop {
                width: 1,
                height: 1,
                rgba: vec![0; 4],
            },
        )
        .unwrap()
    }

    /// The message Ask AI, Explain and translate show for an unknown provider.
    pub(crate) fn invalid_provider_error() -> String {
        let cfg = AiConfig {
            provider: Provider::Invalid("antropic".into()),
            ..AiConfig::default()
        };
        let crop = Crop {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        };
        setup_for(cfg, &crop).unwrap_err()
    }

    #[test]
    fn unknown_provider_stops_before_keyring_network_or_browser() {
        let msg = invalid_provider_error();
        assert!(
            msg.starts_with(
                "Your AI provider setting \"antropic\" isn't recognised. Fix it in Settings > Ask AI."
            ),
            "{msg}"
        );
        // translate (`actions::translate::deps`) goes through the same gate.
        let cfg = AiConfig {
            provider: Provider::Invalid("antropic".into()),
            ..AiConfig::default()
        };
        assert_eq!(credentials_for(cfg).unwrap_err(), msg);
        // A config file that is there but broken: AI off, not Browser.
        let broken = Config::parse("theme = = =").0.ai;
        assert!(credentials_for(broken).unwrap_err().starts_with(
            "Your settings file couldn't be read; AI is off until you fix it in Settings > Ask AI."
        ));
        // A known provider is unchanged: Browser still needs no key and sends no image.
        let crop = Crop {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        };
        let browser = setup_for(AiConfig::default(), &crop).unwrap();
        assert!(browser.browser() && browser.png.is_empty());
    }

    #[test]
    fn streams_from_a_local_server_and_stops_on_request() {
        let setup = local_setup(stub(&["Hello", ", ", "world"]));
        let mut chat = Chat::default();
        let messages = chat.ask("Explain", &setup.png).unwrap();
        let result = stream(&setup, &messages, |piece| {
            chat.delta(piece);
            true
        });
        chat.finish(result);
        assert_eq!(chat.status, Status::Done);
        assert_eq!(chat.turns[0].answer, "Hello, world");

        let setup = local_setup(stub(&["one", "two", "three"]));
        let mut got = Vec::new();
        let result = stream(&setup, &messages, |piece| {
            got.push(piece.to_string());
            false // the panel is gone
        });
        assert_eq!(result, Err(ask_ai::AiError::Network("Stopped.".into())));
        assert_eq!(got, ["one"]);
    }

    #[test]
    fn break_ends_the_stream_with_the_text_so_far() {
        let setup = local_setup(stub(&["one", "two", "three"]));
        let messages = Chat::default().ask("Explain", &setup.png).unwrap();
        let mut got = Vec::new();
        // No unwinding: the caller gets the partial answer back as a normal Ok.
        let text = ask_ai::ask_stream(&setup.cfg, setup.key.as_ref(), &messages, |piece| {
            got.push(piece.to_string());
            ControlFlow::Break(())
        });
        assert_eq!(text.unwrap(), "one");
        assert_eq!(got, ["one"]);
    }
}
