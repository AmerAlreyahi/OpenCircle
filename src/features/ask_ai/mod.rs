//! AI: exactly two API clients, picked by `config.ai.provider`: the Anthropic
//! Messages API (`anthropic`) and OpenAI-compatible chat completions
//! (`openai`: OpenAI, Gemini's OpenAI endpoint, OpenRouter, Ollama, LM Studio).
//! The third provider, `browser`, has no client: it opens Google AI Mode in the
//! user's own browser and nothing comes back.
//!
//! Blocking (ureq + rustls), no async runtime: call from a worker thread.
//! Nothing here runs unless the caller does; the key comes from
//! `crate::shared::secrets` and never appears in an error, a log or a `Debug`.

pub mod anthropic;
pub(crate) mod app;
pub(crate) mod ask;
pub mod browser;
pub(crate) mod chats;
pub(crate) mod document;
pub(crate) mod math;
pub mod models;
pub mod openai;
pub mod providers;
pub(crate) mod screens;
pub(crate) mod sheet;
pub mod sign_in;
mod sign_in_page;
pub(crate) mod web;

use crate::shared::app_language::{S, english, fmt, tr};
use std::fmt;
use std::io::BufRead;
use std::ops::ControlFlow;

use serde_json::Value;

use crate::shared::config::{AiConfig, Provider};
use crate::shared::secrets::Secret;

/// Selected text as the chat's context ("Text from my screen:" and the lines), no question of ours
/// (the right-click menu's Ask AI attaches this, not the picture; the user types the question).
pub fn text_context(text: &str) -> String {
    browser::question("", Some(text)).trim_start().to_string()
}

/// The one place default model ids live. Anthropic: current Sonnet (DESIGN.md);
/// an OpenAI-compatible server has no sensible default, the user picks one.
pub const DEFAULT_ANTHROPIC_MODEL: &str = "claude-sonnet-5-5";
/// Sent as `anthropic-version`.
pub const ANTHROPIC_API_VERSION: &str = "2026-10-21";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Instructions. Anthropic: the top-level `system` field; OpenAI: a system message.
    System,
    User,
    Assistant,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub text: String,
    /// Pictures (PNG or JPEG), sent inline (base64). Only the caller decides to attach them.
    pub images: Vec<Vec<u8>>,
    /// Sound files: their format ("mp3") and bytes. Only the OpenAI shape carries them.
    pub sounds: Vec<(&'static str, Vec<u8>)>,
    /// An assistant turn that called tools, exactly as the provider sent it
    /// (`Reply::native`): sent back unchanged (Anthropic's thinking blocks must be).
    pub native: Option<Value>,
    /// Tool results (call id, text): a user turn answering the turn before.
    pub results: Vec<(String, String)>,
}

impl Message {
    pub fn new(role: Role, text: impl Into<String>) -> Self {
        Message {
            role,
            text: text.into(),
            images: Vec::new(),
            sounds: Vec::new(),
            native: None,
            results: Vec::new(),
        }
    }

    pub fn user(text: impl Into<String>) -> Self {
        Self::new(Role::User, text)
    }

    #[cfg(test)]
    pub fn with_image(mut self, png: Vec<u8>) -> Self {
        self.images.push(png);
        self
    }
}

impl fmt::Debug for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let images: Vec<String> = (self.images.iter())
            .map(|i| format!("<{} bytes>", i.len()))
            .collect();
        f.debug_struct("Message")
            .field("role", &self.role)
            .field("text", &self.text)
            .field("images", &images)
            .field("sounds", &self.sounds.len())
            .field("native", &self.native.is_some())
            .field("results", &self.results.len())
            .finish()
    }
}

/// Ask AI's own reasons (`NotConfigured` carries the English, for the log).
const REASONS: [S; 9] = [
    S::ai_why_browser,
    S::ai_why_invalid,
    S::ai_why_unreadable,
    S::ai_why_url,
    S::ai_why_plain,
    S::ai_why_server,
    S::ai_why_model,
    S::ai_why_provider,
    S::ai_why_key,
];

/// `why` in the app's language when it is one of `REASONS`, else as it is.
fn in_app_language(why: &str) -> String {
    for s in REASONS {
        match english(s).split_once("{}") {
            Some((before, after)) => {
                let arg = why.strip_prefix(before).and_then(|r| r.strip_suffix(after));
                if let Some(arg) = arg {
                    return fmt(s, &[&arg]);
                }
            }
            None if english(s) == why => return tr(s).into(),
            None => {}
        }
    }
    why.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiError {
    /// Something the user must set first (key, model, endpoint).
    NotConfigured(String),
    /// 401 / 403. Each HTTP error keeps the provider's own (key-scrubbed)
    /// reason, "" when it gave none.
    Auth(u16, String),
    /// 429.
    RateLimited(String),
    /// 5xx (including Anthropic's 529 "overloaded").
    Server(u16, String),
    /// Any other HTTP error.
    Rejected(u16, String),
    /// The model declined to answer (`stop_reason: refusal`).
    Refused,
    /// The model's answer had no text at all (a turn never ends empty).
    Empty,
    /// Could not reach the provider (offline, DNS, refused, unreachable).
    Network(String),
    /// The connection broke: before the answer and still after the silent
    /// retries (`send`), or while the answer streamed in.
    Dropped(String),
    /// The provider answered, but not in the expected shape.
    BadResponse(String),
    /// The offline translation engine (`crate::features::translate::mt`) failed; no AI involved.
    Offline(String),
    /// A translation model is on disk but would not load or run (what the
    /// engine said), for the pair (source, target). The one-shot card decides
    /// Try again or Repair model from the pair's files (W116).
    LocalFailed {
        why: String,
        pair: (&'static str, &'static str),
    },
    /// No offline model translates `source` ("auto" = detected) into `target`.
    NoModel {
        source: &'static str,
        target: &'static str,
    },
    /// The offline pair that would do it is not downloaded.
    NotDownloaded {
        source: &'static str,
        target: &'static str,
    },
    /// Nothing to translate: the text is in the target already (its code).
    /// Not a failure: shown as a quiet note, never an error card.
    AlreadyIn(&'static str),
    /// The browser provider could not open the browser (its reason).
    Browser(String),
}

/// The one way out an error card offers (`AiError::fix`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// The model list (the chat drawer's model picker).
    Model,
    /// Settings > Ask AI, where the key is.
    Key,
    /// Settings > Ask AI (something is not set up).
    Settings,
    Retry,
}

impl Fix {
    pub fn label(self) -> &'static str {
        use crate::t;
        match self {
            Fix::Model => t!(fix_model),
            Fix::Key => t!(fix_key),
            Fix::Settings => t!(fix_settings),
            Fix::Retry => t!(fix_retry),
        }
    }
}

impl AiError {
    /// The error card's headline: short and plain, by kind. `provider`: the
    /// provider's name as Settings shows it ("" when unknown).
    pub fn headline(&self, provider: &str) -> String {
        use crate::shared::app_language::{S, fmt};
        use crate::t;
        let who = match provider.is_empty() {
            true => t!(err_the_provider),
            false => provider,
        };
        let busy = |key: S| fmt(key, &[&who]);
        match self {
            AiError::NotConfigured(_) => t!(err_unset).into(),
            AiError::Auth(..) => t!(err_auth).into(),
            AiError::RateLimited(_) => t!(err_limit).into(),
            AiError::Server(..) => busy(S::err_busy),
            AiError::Rejected(404, _) => t!(err_no_model).into(),
            AiError::Rejected(..) => busy(S::err_turned_down),
            AiError::Refused => t!(err_blocked).into(),
            AiError::Empty => busy(S::err_empty),
            AiError::Network(_) => t!(err_no_conn).into(),
            AiError::Dropped(_) => t!(err_dropped).into(),
            AiError::BadResponse(_) => busy(S::err_unreadable),
            AiError::Offline(_)
            | AiError::LocalFailed { .. }
            | AiError::NoModel { .. }
            | AiError::NotDownloaded { .. } => t!(err_local).into(),
            AiError::AlreadyIn(code) => {
                let name = crate::shared::app_language::name_in_sentence(code);
                fmt(S::err_already, &[&name])
            }
            AiError::Browser(_) => t!(err_browser).into(),
        }
    }

    /// The card's detail: the provider's own (key-scrubbed) message, with
    /// its HTTP status; else what went wrong in our words.
    pub fn detail(&self) -> String {
        match self {
            AiError::Auth(code, why)
            | AiError::Server(code, why)
            | AiError::Rejected(code, why) => http(*code, why),
            AiError::RateLimited(why) => http(429, why),
            AiError::Refused => crate::t!(err_declined).into(),
            AiError::Empty => crate::t!(err_empty_detail).into(),
            AiError::NotConfigured(why) => in_app_language(why),
            AiError::Network(why)
            | AiError::Dropped(why)
            | AiError::BadResponse(why)
            | AiError::Offline(why)
            | AiError::LocalFailed { why, .. }
            | AiError::Browser(why) => why.clone(),
            AiError::NoModel { source, target } => {
                crate::features::translate::mt::unavailable_words(source, target)
            }
            AiError::NotDownloaded { source, target } => {
                use crate::shared::app_language::{fmt, name_in_sentence as name};
                let (source, target) = (name(source), name(target));
                match crate::shared::config::current().translate_key() {
                    Some(key) => fmt(S::tp_not_downloaded, &[&source, &target, &key]),
                    None => fmt(S::tp_not_downloaded_nokey, &[&source, &target]),
                }
            }
            AiError::AlreadyIn(_) => String::new(),
        }
    }

    /// The card's one fix for this kind (`None`: nothing the user can do here).
    pub fn fix(&self) -> Option<Fix> {
        match self {
            AiError::NotConfigured(_) => Some(Fix::Settings),
            AiError::Auth(..) => Some(Fix::Key),
            AiError::Rejected(404, _) | AiError::Refused => Some(Fix::Model),
            AiError::AlreadyIn(_) => None,
            _ => Some(Fix::Retry),
        }
    }
}

impl fmt::Display for AiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AiError::NotConfigured(what) => {
                write!(f, "AI is not set up yet: {}.", what.trim_end_matches('.'))
            }
            AiError::Auth(code, why) => write!(
                f,
                "The AI provider rejected the API key ({}). Check the key and that it may use this model.",
                http(*code, why)
            ),
            AiError::RateLimited(why) => write!(
                f,
                "The AI provider says you are sending too much or the quota is used up ({}). Wait a moment and try again.",
                http(429, why)
            ),
            AiError::Server(code, why) => write!(
                f,
                "The AI provider has a problem right now ({}). Try again shortly.",
                http(*code, why)
            ),
            // a model the provider retired or never had: its list has the ones it has now
            AiError::Rejected(404, why) => write!(
                f,
                "The AI provider rejected the request ({}). Choose another model from the list (Settings, Ask AI, Model).",
                http(404, why)
            ),
            AiError::Rejected(code, why) => write!(
                f,
                "The AI provider rejected the request ({}).",
                http(*code, why)
            ),
            AiError::Refused => f.write_str("The AI model declined to answer this request."),
            AiError::Empty => f.write_str("The AI model sent an empty answer."),
            AiError::Network(why) => write!(f, "Could not reach the AI provider: {why}"),
            AiError::Dropped(why) => {
                write!(f, "The connection to the AI provider dropped: {why}")
            }
            AiError::BadResponse(why) => {
                write!(f, "The AI provider sent an unexpected answer: {why}")
            }
            AiError::Offline(why) => write!(f, "Local translation failed: {why}"),
            // (logs: the card's own words are built by the view)
            AiError::LocalFailed { why, .. } => write!(f, "Local translation model failed: {why}"),
            AiError::NoModel { source, target } => write!(
                f,
                "Local translation failed: {}",
                crate::features::translate::mt::unavailable(source, target)
            ),
            AiError::NotDownloaded { source, target } => {
                let with = crate::shared::config::current()
                    .translate_key()
                    .map_or(String::new(), |key| format!(" with {key}"));
                write!(
                    f,
                    "Local translation failed: {} → {} local translation isn't downloaded yet. \
                     Translate once{with} to download it, or set up AI in Settings > Ask AI",
                    crate::features::translate::lang::name(source),
                    crate::features::translate::lang::name(target)
                )
            }
            AiError::AlreadyIn(code) => write!(
                f,
                "Already in {}",
                crate::features::translate::lang::name(code)
            ),
            AiError::Browser(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for AiError {}

/// "HTTP 503", or "HTTP 503: <the provider's reason>".
fn http(code: u16, why: &str) -> String {
    match why.trim_end_matches('.') {
        "" => format!("HTTP {code}"),
        why => format!("HTTP {code}: {why}"),
    }
}

/// A fully built request. Not `Debug` on purpose: the headers hold the key.
pub(crate) struct HttpRequest {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Value,
}

/// A tool the model may call (`web`): its name, what it does, and its JSON
/// Schema for the arguments.
pub(crate) struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
}

/// One tool call the model asked for: its id, the tool's name and the raw
/// JSON arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToolCall {
    pub id: String,
    pub name: String,
    pub args: String,
}

/// A whole answer: its text and, when the model called tools, the calls and
/// the assistant turn to send back with their results.
#[derive(Debug, Default)]
pub(crate) struct Reply {
    pub text: String,
    pub calls: Vec<ToolCall>,
    pub native: Option<Value>,
}

/// The pieces of an answer a parser keeps besides its text: tool calls
/// (OpenAI) or content blocks (Anthropic), by stream index.
#[derive(Debug, Default)]
pub(crate) struct Pending {
    pub blocks: Vec<Value>,
    /// An ignored index was logged already (once per stream).
    warned: bool,
}

/// How far past the last block a stream event may point (real streams count 0, 1, 2, ...).
const MAX_GAP: usize = 64;
/// The most blocks one answer may hold, however slowly a server grows them.
const MAX_BLOCKS: usize = 1024;

impl Pending {
    /// The block at `index`, created as `empty` when new. A provider's `index` is untrusted: one
    /// far past the end (`4000000000`) would reserve gigabytes, so it is ignored (None) and logged.
    pub fn at(&mut self, index: usize, empty: impl Fn() -> Value) -> Option<&mut Value> {
        if index >= MAX_BLOCKS || index > self.blocks.len() + MAX_GAP {
            if !std::mem::replace(&mut self.warned, true) {
                crate::log!("ask ai: stream index {index} ignored");
            }
            return None;
        }
        while self.blocks.len() <= index {
            self.blocks.push(empty());
        }
        self.blocks.get_mut(index)
    }
}

/// Appends `piece` to the string at `v[key]`.
pub(crate) fn append(v: &mut Value, key: &str, piece: &str) {
    let old = v[key].as_str().unwrap_or_default();
    v[key] = Value::String(format!("{old}{piece}"));
}

/// What one SSE event means.
pub(crate) enum Event {
    Delta(String),
    /// The model is reasoning before it answers (its text is not shown).
    Thinking,
    Done,
    Skip,
}

/// Streams the answer; `on_delta` gets each new piece of text and returns `Break`
/// to stop (the connection is dropped). An empty piece means the model is
/// thinking (the provider streams its reasoning, which is not shown). Returns
/// the text so far; an answer with no text is `AiError::Empty` (never an
/// empty turn).
pub fn ask_stream(
    cfg: &AiConfig,
    key: Option<&Secret>,
    messages: &[Message],
    on_delta: impl FnMut(&str) -> ControlFlow<()>,
) -> Result<String, AiError> {
    let text = stream(cfg, key, messages, None, &[], on_delta)?.text;
    if text.trim().is_empty() {
        let e = AiError::Empty;
        logged(cfg, &e);
        return Err(e);
    }
    Ok(text)
}

/// Like `ask_stream`, with `tools` the model may call: the reply carries its calls.
pub(crate) fn ask_tools(
    cfg: &AiConfig,
    key: Option<&Secret>,
    messages: &[Message],
    tools: &[Tool],
    on_delta: impl FnMut(&str) -> ControlFlow<()>,
) -> Result<Reply, AiError> {
    stream(cfg, key, messages, None, tools, on_delta)
}

/// Like `ask_stream`, for short mechanical answers (translation): the answer is capped
/// at `max_tokens` and the provider is asked not to "think" first. Only the
/// request differs; the answer is read the same way.
pub(crate) fn ask_fast(
    cfg: &AiConfig,
    key: Option<&Secret>,
    messages: &[Message],
    max_tokens: u32,
) -> Result<String, AiError> {
    stream(cfg, key, messages, Some(max_tokens), &[], |_| {
        ControlFlow::Continue(())
    })
    .map(|r| r.text)
}

fn stream(
    cfg: &AiConfig,
    key: Option<&Secret>,
    messages: &[Message],
    fast: Option<u32>,
    tools: &[Tool],
    on_delta: impl FnMut(&str) -> ControlFlow<()>,
) -> Result<Reply, AiError> {
    let answer = match &cfg.provider {
        Provider::Browser => Err(AiError::NotConfigured(english(S::ai_why_browser).into())),
        Provider::Invalid(raw) => Err(AiError::NotConfigured(
            english(S::ai_why_invalid).replace("{}", raw),
        )),
        Provider::Unreadable => Err(AiError::NotConfigured(english(S::ai_why_unreadable).into())),
        Provider::Anthropic => anthropic::ask_stream(cfg, key, messages, fast, tools, on_delta),
        Provider::OpenaiCompatible => openai::ask_stream(cfg, key, messages, fast, tools, on_delta),
    };
    if let Err(e) = &answer {
        logged(cfg, e);
    }
    answer
}

/// Every provider error goes to the log, so Copy diagnostics carries it: the
/// provider's name and the error as shown (key-scrubbed, never the prompt).
pub(crate) fn logged(cfg: &AiConfig, e: &AiError) {
    let who = providers::Preset::of(cfg).map_or("AI", |p| p.name);
    crate::log!("[ai] {who}: {e}");
}

/// Translate many on-screen lines in ONE call. The answer must be a JSON array
/// of exactly `lines.len()` strings, in order, or this fails (never a silent
/// shift of lines onto the wrong boxes). `extra_instructions` ("" = none) is
/// added to the rules (e.g. translate's markup for highlighted names).
pub fn translate_lines(
    cfg: &AiConfig,
    key: Option<&Secret>,
    lines: &[String],
    source: &str,
    target: &str,
    extra_instructions: &str,
) -> Result<Vec<String>, AiError> {
    let cap = translate_max_tokens(lines);
    translate_with(lines, source, target, extra_instructions, |msgs| {
        ask_fast(cfg, key, msgs, cap)
    })
}

/// Answer cap for a translation: about the input's size (the JSON array is
/// roughly as long as its source in bytes; Arabic needs more tokens than
/// English, so this is generous) plus room for the brackets and quotes.
/// Clamped to 256..=4096 so one huge screen can't run away.
pub(crate) fn translate_max_tokens(lines: &[String]) -> u32 {
    let bytes: usize = lines.iter().map(String::len).sum();
    (bytes + 256).clamp(256, 4096) as u32
}

pub(crate) fn translate_with(
    lines: &[String],
    source: &str,
    target: &str,
    extra_instructions: &str,
    ask: impl FnOnce(&[Message]) -> Result<String, AiError>,
) -> Result<Vec<String>, AiError> {
    if lines.is_empty() {
        return Ok(Vec::new());
    }
    let input = serde_json::to_string(lines).map_err(|e| AiError::BadResponse(e.to_string()))?;
    let mut system = translate_system_prompt(source, target, lines.len());
    if !extra_instructions.is_empty() {
        system = format!("{system}\n{extra_instructions}");
    }
    let msgs = [Message::new(Role::System, system), Message::user(input)];
    parse_translation(&ask(&msgs)?, lines.len())
}

/// The languages by their English names (the table's), with the code: any
/// target works, a code outside the table is sent as is. Source "auto" = the
/// model detects it.
fn translate_system_prompt(source: &str, target: &str, n: usize) -> String {
    use crate::features::translate::lang;
    let from = match source {
        lang::AUTO => String::new(),
        s => format!(" written in {} (\"{s}\")", lang::name(s)),
    };
    let to = lang::name(target);
    format!(
        "You translate on-screen text{from} from video games and apps into {to} (language code \"{target}\"). \
The user message is a JSON array of {n} strings. Each string is one separate text element read from the SAME screen \
(subtitle, menu label, item name, button, tooltip, ...), in reading order.\n\
Rules:\n\
- Translate each element on its own; never merge, split, reorder, add or drop elements.\n\
- Be consistent: the same source term (character name, place, item, skill, UI label) gets the same translation everywhere in the array. \
Keep proper names and made-up game terms in their usual transliteration or untranslated form.\n\
- Keep numbers, symbols, key names, placeholders (like {{0}}, %s, $name$) and markup tags exactly as they are.\n\
- Keep UI labels short; a translation should not be much longer than its source.\n\
- Elements that are not translatable text (numbers, codes, already in the target language, OCR noise) come back unchanged.\n\
Answer with ONLY a JSON array of exactly {n} strings, in the same order. No commentary, no code fences."
    )
}

/// Accepts the array alone or wrapped in prose/code fences (first `[` to last `]`).
fn parse_translation(answer: &str, expected: usize) -> Result<Vec<String>, AiError> {
    let json = match (answer.find('['), answer.rfind(']')) {
        (Some(a), Some(b)) if a < b => &answer[a..=b],
        _ => {
            return Err(AiError::BadResponse(
                "the translation was not a JSON array".into(),
            ));
        }
    };
    let out: Vec<String> = serde_json::from_str(json).map_err(|_| {
        AiError::BadResponse("the translation was not a JSON array of strings".into())
    })?;
    if out.len() != expected {
        return Err(AiError::BadResponse(format!(
            "expected {expected} translated lines, got {}",
            out.len()
        )));
    }
    Ok(out)
}

// ---- shared HTTP plumbing ----

/// POST, check the status, then feed each SSE `data:` payload to `parse` and
/// pass text deltas to `on_delta` (`Break` ends the stream). Returns the concatenated text.
pub(crate) fn run_stream(
    req: &HttpRequest,
    key: Option<&Secret>,
    mut on_delta: impl FnMut(&str) -> ControlFlow<()>,
    parse: fn(&str, &mut Pending) -> Result<Event, AiError>,
) -> Result<(String, Pending), AiError> {
    let body = serde_json::to_string(&req.body).map_err(|e| AiError::BadResponse(e.to_string()))?;
    let post = || {
        send(key, |agent| {
            let mut builder = agent.post(&req.url);
            for (name, value) in &req.headers {
                builder = builder.header(*name, value.as_str());
            }
            builder.send(body.as_str())
        })
    };
    let mut resp = post()?;
    // busy (503) or overloaded (529): once more after a moment, silently
    if matches!(resp.status().as_u16(), 503 | 529) {
        std::thread::sleep(RETRY_AFTER);
        resp = post()?;
    }
    let status = resp.status().as_u16();
    if status >= 400 {
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        return Err(map_status(status, &text, key));
    }

    let mut full = String::new();
    let mut pending = Pending::default();
    let mut failure = None;
    let reader = std::io::BufReader::new(resp.into_body().into_reader());
    read_sse(reader, |data| match parse(data, &mut pending) {
        Ok(Event::Delta(piece)) => {
            full.push_str(&piece);
            on_delta(&piece).is_continue()
        }
        Ok(Event::Thinking) => on_delta("").is_continue(),
        Ok(Event::Skip) => true,
        Ok(Event::Done) => false,
        Err(e) => {
            failure = Some(e);
            false
        }
    })
    // the answer had started: never sent again (no repeated text)
    .map_err(|e| AiError::Dropped(scrub(&e.to_string(), key)))?;
    match failure {
        Some(e) => Err(e),
        None => Ok((full, pending)),
    }
}

/// Every AI request goes out here. `request` builds it on the agent it is
/// given. A connection that drops before any answer (`net::dropped`: a reset,
/// often a provider closing it under load) is retried silently, at most
/// `DROP_RETRIES.len()` times, each on a new agent (a new connection): nothing
/// was received, so nothing repeats. Each agent lives for this call only, so
/// no idle pooled connection is ever reused across calls.
pub(crate) fn send(
    key: Option<&Secret>,
    mut request: impl FnMut(&ureq::Agent) -> Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<ureq::http::Response<ureq::Body>, AiError> {
    let mut waits = DROP_RETRIES.iter();
    loop {
        match request(&crate::shared::net::agent(crate::shared::net::AI)) {
            Ok(resp) => return Ok(resp),
            Err(e) if crate::shared::net::dropped(&e) => {
                let why = scrub(&e.to_string(), key);
                let Some(wait) = waits.next() else {
                    return Err(AiError::Dropped(why));
                };
                crate::log!("[ai] connection dropped ({why}); sending again");
                std::thread::sleep(*wait);
            }
            Err(e) => return Err(AiError::Network(scrub(&e.to_string(), key))),
        }
    }
}

/// The waits before each resend of a dropped request.
#[cfg(not(test))]
const DROP_RETRIES: [std::time::Duration; 2] = [
    std::time::Duration::from_millis(300),
    std::time::Duration::from_millis(1000),
];
#[cfg(test)]
const DROP_RETRIES: [std::time::Duration; 2] = [std::time::Duration::from_millis(5); 2];

/// Server-sent events: calls `on_data` with each event's joined `data:` lines;
/// stops when it returns false. Other fields (`event:`, `id:`, comments) are ignored.
pub(crate) fn read_sse(
    reader: impl BufRead,
    mut on_data: impl FnMut(&str) -> bool,
) -> std::io::Result<()> {
    let mut data = String::new();
    let mut has_data = false;
    for line in reader.lines() {
        let line = line?;
        if line.is_empty() {
            if has_data && !on_data(&data) {
                return Ok(());
            }
            data.clear();
            has_data = false;
        } else if let Some(rest) = line.strip_prefix("data:") {
            if has_data {
                data.push('\n');
            }
            data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
            has_data = true;
        }
    }
    if has_data {
        on_data(&data);
    }
    Ok(())
}

/// How long a busy provider gets before the one retry.
#[cfg(not(test))]
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(2);
#[cfg(test)]
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_millis(20);

/// Readable message for an HTTP error status, with the provider's own reason
/// (one line, key removed).
pub(crate) fn map_status(status: u16, body: &str, key: Option<&Secret>) -> AiError {
    let why = scrub(&reason(body), key);
    match status {
        401 | 403 => AiError::Auth(status, why),
        429 => AiError::RateLimited(why),
        500..=599 => AiError::Server(status, why),
        _ => AiError::Rejected(status, why),
    }
}

/// The provider's reason in an error body: `{"error": {"message"}}` (OpenAI,
/// Anthropic, most others), the same in an array (Google), `{"error": "..."}`
/// (Ollama), `{"message"}`; "" for anything else (an HTML page, nothing).
fn reason(body: &str) -> String {
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return String::new();
    };
    ["/error/message", "/0/error/message", "/error", "/message"]
        .iter()
        .find_map(|p| v.pointer(p).and_then(Value::as_str))
        .unwrap_or_default()
        .to_string()
}

/// One line, at most 300 chars, with the key (if it appears) replaced.
pub(crate) fn scrub(text: &str, key: Option<&Secret>) -> String {
    let mut s = text.to_string();
    if let Some(k) = key.filter(|k| !k.is_empty()) {
        s = s.replace(k.expose(), "[key]");
    }
    let one_line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    one_line.chars().take(300).collect()
}

/// The one transport check, run by both clients before any key header exists.
/// Scheme is matched case-insensitively. `https://` always passes; `http://`
/// only for this machine (host `localhost` / `*.localhost`, or an IP literal
/// that `is_loopback()`) or the local network (`lan_http`), unless there is
/// no key to leak; any other scheme fails.
pub(crate) fn check_endpoint(url: &str, has_key: bool) -> Result<(), AiError> {
    let bad = |why: S| Err(AiError::NotConfigured(english(why).into()));
    let Some((scheme, _)) = url.split_once("://") else {
        return bad(S::ai_why_url);
    };
    if scheme.eq_ignore_ascii_case("https") || (!has_key && scheme.eq_ignore_ascii_case("http")) {
        return Ok(());
    }
    match http_host(url) {
        None => bad(S::ai_why_url),
        Some(HttpHost::ThisPc | HttpHost::Lan) => Ok(()),
        Some(HttpHost::Public) => bad(S::ai_why_plain),
    }
}

/// A plain `http://` server on the local network (not this PC): allowed with
/// a key, with a warning under the URL (#56).
pub(crate) fn lan_http(url: &str) -> bool {
    http_host(url) == Some(HttpHost::Lan)
}

#[derive(Debug, PartialEq, Eq)]
enum HttpHost {
    ThisPc,
    /// A private IP literal (10/8, 172.16/12, 192.168/16, fc00::/7) or an
    /// mDNS `*.local` name.
    Lan,
    Public,
}

/// Where an `http://` URL's host is (`None`: not http).
fn http_host(url: &str) -> Option<HttpHost> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let host = match host_port.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host_port.split(':').next().unwrap_or_default(),
    };
    let host_lc = host.to_ascii_lowercase();
    let ip = host.parse::<std::net::IpAddr>().ok();
    // Backslashes and spaces are parsed differently by different URL parsers: refuse.
    Some(if authority.contains(['\\', ' ']) {
        HttpHost::Public
    } else if host_lc == "localhost"
        || host_lc.ends_with(".localhost")
        || ip.is_some_and(|ip| ip.is_loopback())
    {
        HttpHost::ThisPc
    } else if ip.is_some_and(|ip| match ip {
        std::net::IpAddr::V4(v4) => v4.is_private(),
        std::net::IpAddr::V6(v6) => v6.segments()[0] & 0xfe00 == 0xfc00,
    }) || (ip.is_none() && host_lc.len() > ".local".len() && host_lc.ends_with(".local"))
    {
        HttpHost::Lan
    } else {
        HttpHost::Public
    })
}

/// `base` without trailing slashes.
pub(crate) fn join_url(base: &str, path: &str) -> String {
    format!("{}{path}", base.trim_end_matches('/'))
}

/// The media type of the picture a message carries (`images` hold PNGs or JPEGs: the
/// chat's picture is scaled and sent as a JPEG, `ask::ai_picture`).
pub(crate) fn image_mime(bytes: &[u8]) -> &'static str {
    match bytes.starts_with(&[0xFF, 0xD8]) {
        true => "image/jpeg",
        false => "image/png",
    }
}

pub(crate) fn png_b64(png: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(png)
}

/// A provider on 127.0.0.1 for tests: answers each connection with the next
/// canned reply and hands back each request's head (request line + headers).
#[cfg(test)]
pub(crate) mod mock {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::{Receiver, channel};

    pub fn reply(status: u16, body: &str) -> String {
        format!(
            "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    pub fn stream(sse: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n{sse}"
        )
    }

    /// The connection is closed at once, unread (the client sees a reset or
    /// an early EOF), and no head is handed back.
    pub const DROP: &str = "";

    /// An answer that breaks off after `sse`: the body is promised longer.
    pub fn cut(sse: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: 100000\r\n\r\n{sse}"
        )
    }

    /// The base URL (`http://127.0.0.1:<port>/v1`) and each request (head, a blank line, body).
    pub fn serve(replies: Vec<String>) -> (String, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for reply in replies {
                let Ok((stream, _)) = listener.accept() else {
                    return;
                };
                if reply == DROP {
                    continue;
                }
                let mut reader = BufReader::new(stream);
                let (mut head, mut length) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap_or(0);
                    }
                    head.push_str(&line);
                }
                let mut body = Vec::new();
                let _ = reader.by_ref().take(length).read_to_end(&mut body);
                head.push_str("\r\n");
                head.push_str(&String::from_utf8_lossy(&body));
                let _ = tx.send(head);
                let mut out = reader.into_inner();
                let _ = out.write_all(reply.as_bytes());
                let _ = out.flush();
            }
        });
        (url, rx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each kind's error card: its plain headline, the provider's own message
    /// as the detail, and its one fix.
    #[test]
    fn every_error_kind_has_its_headline_detail_and_fix() {
        let gone = "This model models/old is no longer available.";
        let cases = [
            (
                AiError::NotConfigured("add a key".into()),
                "AI isn't set up yet",
                "add a key",
                Some(Fix::Settings),
            ),
            (
                AiError::Auth(401, "API key not valid".into()),
                "The API key was rejected",
                "HTTP 401: API key not valid",
                Some(Fix::Key),
            ),
            (
                AiError::RateLimited(String::new()),
                "Too many requests, wait a moment",
                "HTTP 429",
                Some(Fix::Retry),
            ),
            (
                AiError::Server(503, "Overloaded".into()),
                "Groq is busy right now",
                "HTTP 503: Overloaded",
                Some(Fix::Retry),
            ),
            (
                AiError::Rejected(404, gone.into()),
                "This model isn't available",
                "HTTP 404: This model models/old is no longer available",
                Some(Fix::Model),
            ),
            (
                AiError::Rejected(400, String::new()),
                "Groq turned the request down",
                "HTTP 400",
                Some(Fix::Retry),
            ),
            (
                AiError::Refused,
                "The answer was blocked",
                "The model declined to answer this request.",
                Some(Fix::Model),
            ),
            (
                AiError::Network("dns failed".into()),
                "No connection",
                "dns failed",
                Some(Fix::Retry),
            ),
            (
                AiError::Dropped("io: reset".into()),
                "The connection dropped",
                "io: reset",
                Some(Fix::Retry),
            ),
            (
                AiError::BadResponse("no choices".into()),
                "Groq sent an answer OpenCircle can't read",
                "no choices",
                Some(Fix::Retry),
            ),
            (
                AiError::Browser("no browser".into()),
                "Couldn't open your browser",
                "no browser",
                Some(Fix::Retry),
            ),
            (AiError::AlreadyIn("en"), "Already in English", "", None),
        ];
        for (e, headline, detail, fix) in cases {
            assert_eq!(e.headline("Groq"), headline, "{e:?}");
            assert_eq!(e.detail(), detail, "{e:?}");
            assert_eq!(e.fix(), fix, "{e:?}");
        }
        // no provider name (Custom server): plain words
        assert_eq!(
            AiError::Server(502, String::new()).headline(""),
            "The AI provider is busy right now"
        );
    }

    fn lines(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("line {i}")).collect()
    }

    #[test]
    fn endpoint_check_with_a_key() {
        for ok in [
            "https://api.anthropic.com",
            "HTTPS://api.openai.com/v1",
            "http://localhost:11434/v1",
            "HTTP://LOCALHOST/v1",
            "http://app.localhost/v1",
            "http://127.0.0.1:1234",
            "http://127.1.2.3/v1",
            "http://[::1]:11434",
            "http://user:pw@127.0.0.1:1234/v1",
        ] {
            assert!(check_endpoint(ok, true).is_ok(), "{ok}");
        }
        for bad in [
            "HTTP://example.com",
            "http://example.com/v1",
            "http://127.evil.com",
            "http://localhost.evil.com",
            "http://localhost@evil.com/v1",
            "http://127.0.0.1@evil.com/v1",
            "http://127.0.0.1\\@evil.com/v1",
            "http://[2001:db8::1]/v1",
            "http://0.0.0.0:1234",
            "http://192.168.1.1.evil.com/v1",
            "http://10.0.0.1.nip.io/v1",
            "http://192.168.1.5@evil.com/v1",
            "http://evil.local.com/v1",
            "http://.local/v1",
            "http://8.8.8.8/v1",
            "http://172.32.0.1/v1",
            "http://192.168.1.5\\@evil.com/v1",
            "ftp://x",
            "file:///etc/passwd",
            "api.anthropic.com",
            "",
        ] {
            assert!(check_endpoint(bad, true).is_err(), "{bad}");
            assert!(!lan_http(bad), "{bad}");
        }
    }

    /// #56: a server on the local network over plain http, with a warning.
    #[test]
    fn endpoint_check_allows_the_local_network_and_says_so() {
        for lan in [
            "http://192.168.1.5:1234/v1",
            "HTTP://10.0.0.7/v1",
            "http://172.16.0.1:8080",
            "http://172.31.255.254/v1",
            "http://[fd00::12]:11434/v1",
            "http://gpu-box.local:11434/v1",
            "http://user@192.168.1.5/v1",
        ] {
            assert!(check_endpoint(lan, true).is_ok(), "{lan}");
            assert!(lan_http(lan), "{lan}");
        }
        for not_lan in ["http://localhost:11434/v1", "https://192.168.1.5/v1"] {
            assert!(!lan_http(not_lan), "{not_lan}");
        }
    }

    #[test]
    fn endpoint_check_without_a_key_only_needs_http_or_https() {
        assert!(check_endpoint("http://192.168.1.5:1234/v1", false).is_ok());
        assert!(check_endpoint("HTTP://example.com", false).is_ok());
        assert!(check_endpoint("ftp://x", false).is_err());
    }

    #[test]
    fn translate_rejects_wrong_length() {
        let err =
            translate_with(&lines(3), "auto", "ar", "", |_| Ok(r#"["a","b"]"#.into())).unwrap_err();
        assert!(
            matches!(err, AiError::BadResponse(ref m) if m.contains("expected 3") && m.contains("got 2")),
            "{err}"
        );
        assert!(
            translate_with(&lines(1), "auto", "ar", "", |_| Ok(r#"["a","b"]"#.into())).is_err()
        );
    }

    #[test]
    fn translate_rejects_non_arrays() {
        for bad in ["I cannot", "[1,2]", r#"{"a":"b"}"#, "[\"a\""] {
            assert!(
                translate_with(&lines(2), "auto", "ar", "", |_| Ok(bad.into())).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn translate_accepts_fenced_answer_and_keeps_order() {
        let out = translate_with(&lines(2), "auto", "ar", "", |_| {
            Ok("```json\n[\"واحد\", \"two\"]\n```".into())
        })
        .unwrap();
        assert_eq!(out, vec!["واحد".to_string(), "two".to_string()]);
    }

    #[test]
    fn translate_request_is_one_call_with_json_input() {
        let mut seen = Vec::new();
        let input = vec!["Start Game".to_string(), "Potion \"X\"".to_string()];
        translate_with(&input, "fr", "ar", "", |m| {
            seen = m.to_vec();
            Ok(r#"["a","b"]"#.into())
        })
        .unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].role, Role::System);
        assert!(
            seen[0].text.contains("into Arabic (language code \"ar\")"),
            "{}",
            seen[0].text
        );
        assert!(seen[0].text.contains("written in French (\"fr\")"));
        assert!(seen[0].text.contains("exactly 2 strings"));
        assert!(seen[0].text.contains("consistent"));
        assert_eq!(
            serde_json::from_str::<Vec<String>>(&seen[1].text).unwrap(),
            input
        );
    }

    #[test]
    fn translate_prompt_names_the_languages() {
        let auto = translate_system_prompt("auto", "ja", 1);
        assert!(auto.contains("text from video games") && !auto.contains("written in"));
        assert!(
            auto.contains("into Japanese (language code \"ja\")"),
            "{auto}"
        );
        // a code outside the table goes as is
        let other = translate_system_prompt("ar-EG", "sw", 1);
        assert!(other.contains("written in Arabic (\"ar-EG\")") && other.contains("into sw"));
    }

    #[test]
    fn translate_cap_grows_with_input_and_is_clamped() {
        assert_eq!(translate_max_tokens(&["Hi".into()]), 258);
        assert_eq!(translate_max_tokens(&[]), 256);
        assert_eq!(translate_max_tokens(&["x".repeat(100_000)]), 4096);
    }

    #[test]
    fn empty_input_makes_no_call() {
        assert_eq!(
            translate_with(&[], "auto", "ar", "", |_| panic!("no call expected")).unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn error_mapping_is_readable_and_never_echoes_the_key() {
        let key = Secret::new("sk-FAKE-SECRET-123456");
        let echo = r#"{"error":{"message":"Incorrect API key provided: sk-FAKE-SECRET-123456."}}"#;
        let said = "Incorrect API key provided: [key].".to_string();
        assert_eq!(map_status(401, echo, Some(&key)), AiError::Auth(401, said));
        assert!(matches!(
            map_status(403, echo, Some(&key)),
            AiError::Auth(403, _)
        ));
        assert_eq!(
            map_status(429, "", Some(&key)),
            AiError::RateLimited(String::new())
        );
        assert_eq!(
            map_status(500, "oops", None),
            AiError::Server(500, String::new())
        );
        assert_eq!(
            map_status(529, "", None),
            AiError::Server(529, String::new())
        );
        // A 400 keeps the provider's message, minus the key, on one line.
        let e = map_status(
            400,
            r#"{"error":{"message":"bad key sk-FAKE-SECRET-123456\nmodel: x"}}"#,
            Some(&key),
        );
        assert_eq!(e, AiError::Rejected(400, "bad key [key] model: x".into()));
        for e in [
            map_status(401, echo, Some(&key)),
            e,
            map_status(404, "not json", None),
            AiError::Network(scrub("boom sk-FAKE-SECRET-123456", Some(&key))),
        ] {
            let shown = e.to_string();
            assert!(!shown.contains("FAKE-SECRET"), "{shown}");
            assert!(!shown.is_empty());
        }
        assert!(
            AiError::RateLimited(String::new())
                .to_string()
                .contains("429")
        );
        assert!(
            AiError::Auth(401, String::new())
                .to_string()
                .contains("API key")
        );
    }

    /// Google's bodies as recorded (2026-11-10): an array around the error.
    const BUSY: &str = r#"[{"error":{"code":503,"message":"This model is currently experiencing high demand. Spikes in demand are usually temporary.","status":"UNAVAILABLE"}}]"#;
    const GONE: &str = r#"[{"error":{"code":404,"message":"This model models/gemini-2.0-flash is no longer available.","status":"NOT_FOUND"}}]"#;

    /// A 5xx says the provider's own reason, a 404 points at the model list.
    #[test]
    fn a_server_error_shows_the_providers_reason() {
        let busy = map_status(503, BUSY, None).to_string();
        assert!(
            busy.contains("HTTP 503: This model is currently experiencing high demand"),
            "{busy}"
        );
        let gone = map_status(404, GONE, None).to_string();
        assert!(gone.contains("no longer available"), "{gone}");
        assert!(
            gone.contains("Choose another model from the list"),
            "{gone}"
        );
        // Ollama's plain string, a bare message, an HTML page
        let ollama = map_status(404, r#"{"error":"model \"x\" not found"}"#, None);
        assert_eq!(
            ollama,
            AiError::Rejected(404, "model \"x\" not found".into())
        );
        let bare = map_status(500, r#"{"message":"boom"}"#, None);
        assert_eq!(bare, AiError::Server(500, "boom".into()));
        let page = map_status(502, "<html>Bad gateway</html>", None).to_string();
        assert!(page.contains("(HTTP 502)"), "{page}");
    }

    /// A fake key made at run time (never a key-shaped literal in the source).
    pub(crate) fn fake_key() -> Secret {
        Secret::new(format!("{}-{}", "test", "k3y9z-w45-not-real"))
    }

    /// Every provider error is in the log (the provider's name, the reason
    /// as shown), with the key gone even when the provider echoes it.
    #[test]
    fn a_provider_error_is_logged_without_the_key() {
        let key = fake_key();
        let body = format!(
            r#"{{"error":{{"message":"w45 unique reason for {}"}}}}"#,
            key.expose()
        );
        let url = mock::serve(vec![mock::reply(400, &body)]).0;
        let cfg = AiConfig {
            provider: Provider::OpenaiCompatible,
            base_url: url,
            model: "m".into(),
            ..AiConfig::default()
        };
        let err = ask_stream(&cfg, Some(&key), &[Message::user("secret prompt")], |_| {
            ControlFlow::Continue(())
        })
        .unwrap_err();
        assert!(matches!(err, AiError::Rejected(400, _)), "{err}");
        let line = crate::shared::log::tail(200)
            .into_iter()
            .find(|l| l.contains("w45 unique reason"))
            .expect("the error is logged");
        assert!(
            line.contains("[ai] Custom server:") && line.contains("HTTP 400"),
            "{line}"
        );
        assert!(
            !line.contains(key.expose()) && !line.contains("secret prompt"),
            "{line}"
        );
    }

    /// A busy provider (503) is asked once more, silently; a second 503 shows.
    #[test]
    fn a_busy_provider_is_retried_once() {
        let ok = "data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\ndata: [DONE]\n\n";
        let (url, seen) = mock::serve(vec![mock::reply(503, BUSY), mock::stream(ok)]);
        let cfg = AiConfig {
            provider: Provider::OpenaiCompatible,
            base_url: url,
            model: "m".into(),
            ..AiConfig::default()
        };
        let go = |cfg: &AiConfig| {
            ask_stream(cfg, None, &[Message::user("q")], |_| {
                ControlFlow::Continue(())
            })
        };
        assert_eq!(go(&cfg).unwrap(), "Hi");
        assert_eq!(seen.try_iter().count(), 2);
        // twice busy: the reason shows, and no third try
        let (url, seen) = mock::serve(vec![mock::reply(503, BUSY), mock::reply(503, BUSY)]);
        let err = go(&AiConfig {
            base_url: url,
            ..cfg
        })
        .unwrap_err();
        assert!(err.to_string().contains("high demand"), "{err}");
        assert_eq!(seen.try_iter().count(), 2);
    }

    /// A connection reset before any answer (a provider dropping it) is sent
    /// again on a new connection, silently, at most twice; a reset after the
    /// answer started is shown, and nothing is sent again (no repeated text).
    #[test]
    fn a_dropped_connection_is_resent_but_never_mid_answer() {
        let ok = "data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\ndata: [DONE]\n\n";
        let cfg = |base_url| AiConfig {
            provider: Provider::OpenaiCompatible,
            base_url,
            model: "m".into(),
            ..AiConfig::default()
        };
        let ask = |cfg: &AiConfig, pieces: &mut Vec<String>| {
            ask_stream(cfg, None, &[Message::user("q")], |p| {
                pieces.push(p.to_string());
                ControlFlow::Continue(())
            })
        };
        let drop = || mock::DROP.to_string();
        let (url, seen) = mock::serve(vec![drop(), drop(), mock::stream(ok)]);
        let mut pieces = vec![];
        assert_eq!(ask(&cfg(url), &mut pieces).unwrap(), "Hi");
        assert_eq!(pieces, ["Hi"]);
        assert_eq!(seen.try_iter().count(), 1);
        // dropped three times: the card says so (not "No connection")
        let (url, _) = mock::serve(vec![drop(), drop(), drop()]);
        let err = ask(&cfg(url), &mut vec![]).unwrap_err();
        assert!(matches!(err, AiError::Dropped(_)), "{err:?}");
        assert_eq!(err.headline(""), "The connection dropped");
        // mid-answer: the part so far was shown once, the error follows, no resend
        let half = "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n";
        let (url, seen) = mock::serve(vec![mock::cut(half), mock::stream(ok)]);
        let mut pieces = vec![];
        let err = ask(&cfg(url), &mut pieces).unwrap_err();
        assert!(matches!(err, AiError::Dropped(_)), "{err:?}");
        assert_eq!(pieces, ["Hel"]);
        assert_eq!(seen.try_iter().count(), 1);
        // the model list takes the same way
        let (url, seen) = mock::serve(vec![drop(), mock::reply(200, r#"{"data":[]}"#)]);
        let mut list = cfg(url);
        list.model.clear();
        let listed = models::load(&list, None);
        assert!(listed.is_ok(), "{listed:?}");
        assert_eq!(seen.try_iter().count(), 1);
        // offline is still "No connection", at once
        let err = ask(&cfg("http://127.0.0.1:1/v1".into()), &mut vec![]).unwrap_err();
        assert_eq!(err.headline(""), "No connection", "{err:?}");
    }

    #[test]
    fn sse_reader_joins_data_lines_and_ignores_other_fields() {
        let sse = ": comment\nevent: a\ndata: one\n\nid: 7\ndata:two\ndata: three\n\ndata: tail";
        let mut got = Vec::new();
        read_sse(sse.as_bytes(), |d| {
            got.push(d.to_string());
            true
        })
        .unwrap();
        assert_eq!(got, ["one", "two\nthree", "tail"]);
        // CRLF line endings.
        let mut got = Vec::new();
        read_sse("data: x\r\n\r\ndata: y\r\n\r\n".as_bytes(), |d| {
            got.push(d.to_string());
            true
        })
        .unwrap();
        assert_eq!(got, ["x", "y"]);
    }

    #[test]
    fn message_debug_hides_image_bytes() {
        let m = Message::user("hi").with_image(vec![1, 2, 3]);
        let shown = format!("{m:?}");
        assert!(shown.contains("<3 bytes>"), "{shown}");
    }
}

/// fuzz064: whatever an AI provider (or a custom OpenAI-compatible server) streams back.
#[cfg(test)]
mod fuzz064 {
    use super::*;
    use crate::shared::fuzz_kit::fuzz;

    const ANTHROPIC: [&str; 6] = [
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t","name":"web_search","input":{}}}"#,
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"q\":"}}"#,
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"s"}}"#,
        r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hi"}}"#,
        r#"{"type":"content_block_stop","index":0}"#,
        r#"{"type":"error","error":{"type":"overloaded_error","message":"busy"}}"#,
    ];
    const OPENAI: [&str; 2] = [
        r#"{"choices":[{"index":0,"delta":{"content":"Hel","tool_calls":[{"index":0,"id":"c","function":{"name":"f","arguments":"{"},"extra_content":{"g":1}}]},"finish_reason":null}]}"#,
        r#"{"error":{"message":"bad key sk-123"}}"#,
    ];
    const DICT: [&[u8]; 12] = [
        b"\"index\":",
        b"7",
        b"\"type\":",
        b"\"content_block_start\"",
        b"\"content_block_delta\"",
        b"\"content_block_stop\"",
        b"\"tool_use\"",
        b"\"signature_delta\"",
        b"\"text_delta\"",
        b"\"x\"",
        b"[]",
        b"null",
    ];

    #[test]
    fn fuzz_ai_stream_events_never_panic() {
        let seeds: Vec<&[u8]> = ANTHROPIC
            .iter()
            .chain(&OPENAI)
            .map(|s| s.as_bytes())
            .collect();
        fuzz("ai stream", &seeds, &DICT, |b| {
            let s = String::from_utf8_lossy(b).to_string();
            // one stream: earlier events shape the blocks later ones write into
            let mut p = Pending::default();
            for e in ANTHROPIC.iter().take(1) {
                let _ = anthropic::parse_into(e, &mut p);
            }
            let _ = anthropic::parse_into(&s, &mut p);
            for e in &ANTHROPIC {
                let _ = anthropic::parse_into(e, &mut p);
            }
            let mut p = Pending::default();
            let _ = openai::parse_into(&s, &mut p);
            let _ = openai::parse_into(OPENAI[0], &mut p);
            let _ = parse_translation(&s, 2);
            let _ = reason(&s);
        });
    }

    /// fuzz064 F2: one stream event with a large `index` makes `Pending::at` push that many
    /// blocks: `"index": 4000000000` is ~128 GB and aborts the whole app (out of memory).
    /// Here a 2 million index already holds 2 million blocks. Fails today.
    #[test]
    fn fuzz064_a_huge_stream_index_does_not_grow_pending_without_bound() {
        let mut p = Pending::default();
        let _ = anthropic::parse_into(
            r#"{"type":"content_block_start","index":2000000,"content_block":{"type":"text","text":""}}"#,
            &mut p,
        );
        assert!(
            p.blocks.len() <= 1024,
            "anthropic: {} blocks",
            p.blocks.len()
        );
        let mut p = Pending::default();
        let _ = openai::parse_into(
            r#"{"choices":[{"delta":{"tool_calls":[{"index":2000000,"id":"x"}]}}]}"#,
            &mut p,
        );
        assert!(p.blocks.len() <= 1024, "openai: {} blocks", p.blocks.len());
    }

    /// fuzz064 F3: a `content_block_start` whose block is not an object (a string, a number,
    /// an array), then any delta or stop for it, panics the stream thread (serde_json's
    /// `IndexMut` on a non-object). Fails today.
    #[test]
    fn fuzz064_a_non_object_content_block_does_not_panic() {
        for block in ["\"x\"", "1", "[]", "true"] {
            let mut p = Pending::default();
            let start =
                format!(r#"{{"type":"content_block_start","index":0,"content_block":{block}}}"#);
            let _ = anthropic::parse_into(&start, &mut p);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                anthropic::parse_into(
                    ANTHROPIC[3].replace("\"index\":1", "\"index\":0").as_str(),
                    &mut p,
                )
            }));
            assert!(r.is_ok(), "content_block {block} then a text delta panics");
        }
    }

    /// fuzz064 F2: a server that grows the blocks 64 at a time stops at the total cap.
    #[test]
    fn fuzz064_blocks_stop_at_a_total_cap() {
        let mut p = Pending::default();
        for i in (0..100_000).step_by(60) {
            let e = format!(
                r#"{{"type":"content_block_start","index":{i},"content_block":{{"type":"text","text":""}}}}"#
            );
            let _ = anthropic::parse_into(&e, &mut p);
        }
        assert!(p.blocks.len() <= 1024, "{} blocks", p.blocks.len());
    }
}
