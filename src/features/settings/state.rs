//! The Settings window as a self-contained component (its own `State`,
//! `Message`, `update`, `view`, `subscription`); the UI shell opens it in a window.
//!
//! ```ignore
//! let mut state = settings::State::open();            // loads the real config + keyring
//! // window size: settings::WINDOW_SIZE
//! // update: if let settings::Outcome::Saved(cfg) = settings::update(&mut state, msg) { ...rebind shortcuts... }
//! // view: settings::view(&state);  subscription: settings::subscription(&state)
//! ```
//!
//! Rules kept here: the draft is validated by `Config`'s own reader (so Save can
//! never write what `load` would reject), shortcuts are recorded by key press and
//! checked with `config::parse_shortcut`, and the API key is write-only: it goes
//! to the OS keyring through `KeyStore`, is never shown, and is never part of any
//! `Debug` output (`Secret` is redacted).

use crate::shared::app_language::S;
use crate::t;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use iced::{Color, Element, Size, Subscription, event, keyboard};

use crate::features::ask_ai::sign_in::Ask;
use crate::features::settings::labs::Feature;
use crate::features::song::{self, SERVICE, Service};
use crate::features::translate::lang::{self, LANGUAGES, Language};
use crate::shared::config::{
    self, BarStyle, BracketColour, BracketStyle, ColourSet, Config, DefaultAction, EdgeMode,
    EdgeStyle, Engine, Look, LookConfig, LookTheme, Provider, Rgb, SnipConfig, SongSource,
    StaysOpen, Target, TextReader, Theme, TouchButton, parse_shortcut,
};
use crate::shared::history::{Counts, Kind};
use crate::shared::kit::header::Caption;
use crate::shared::kit::motion::{self, Shown};
use crate::shared::kit::nav_card;
use crate::shared::kit::page_turn;
use crate::shared::kit::themes::THEMES;
use crate::shared::kit::tokens::settings;
use crate::shared::platform::hotkey::{DesktopKey, managed};
use crate::shared::secrets::{KeyStore, Keyring, Secret, SecretsError};
use crate::shared::theme;

use super::pages;
use super::pages::capture::open_keyboard_settings;
use super::pages::text_reading::open_language_settings;
use super::previews;

/// The size the Settings window prefers (logical px), the round 2 design's 1280 x 800.
/// Screenshots and tests render at this size.
pub const WINDOW_SIZE: Size = Size::new(1280.0, 800.0);

/// The sidebar card's rows the least height shows (more scroll: only on a small screen).
const LISTED: usize = 9;
/// The sidebar's padding, its three groups' names, and its foot (Help).
const NAV_CHROME: f32 = 2.0 * nav_card::CARD_PAD_V
    + 3.0 * (nav_card::GROUP_NAME + nav_card::ROW_GAP)
    + nav_card::ITEM
    + nav_card::ROW_GAP;

/// The height that shows the title bar and every sidebar row (Labs on).
pub const FIT_HEIGHT: f32 = settings::HEADER
    + settings::GUTTER
    + LISTED as f32 * (nav_card::ITEM + nav_card::ROW_GAP)
    + NAV_CHROME;
/// The narrowest layout that keeps the label column readable beside a control (the sidebar card 246 px).
pub(super) const MIN_WIDTH: f32 = 980.0;

/// The opening size and the smallest size for a screen whose usable area is `work`
/// (logical px): the preferred size, kept clear of the screen's edges and the taskbar,
/// never below what fits the sidebar unless the screen itself is smaller (the sidebar
/// then scrolls).
pub fn window_limits(work: Size) -> (Size, Size) {
    let room = Size::new(work.width * 0.92, work.height * 0.96);
    let size = Size::new(
        WINDOW_SIZE.width.min(room.width),
        WINDOW_SIZE.height.max(FIT_HEIGHT).min(room.height),
    );
    let min = Size::new(MIN_WIDTH.min(size.width), FIT_HEIGHT.min(size.height));
    (size, min)
}

/// A key store bound to one owner (a provider or a service), so the field and
/// its worker-thread jobs need not know which kind it is.
pub trait Bound: Send + Sync {
    fn is_set(&self) -> Result<bool, SecretsError>;
    fn set(&self, key: &Secret) -> Result<(), SecretsError>;
    fn delete(&self) -> Result<(), SecretsError>;
}

pub(super) struct Of<K>(Arc<dyn KeyStore<K>>, K);

impl<K: Clone + Send + Sync> Bound for Of<K> {
    fn is_set(&self) -> Result<bool, SecretsError> {
        self.0.is_set(self.1.clone())
    }
    fn set(&self, key: &Secret) -> Result<(), SecretsError> {
        self.0.set(self.1.clone(), key)
    }
    fn delete(&self) -> Result<(), SecretsError> {
        self.0.delete(self.1.clone())
    }
}

pub fn bind<K: Clone + Send + Sync + 'static>(
    store: &Arc<dyn KeyStore<K>>,
    owner: K,
) -> Arc<dyn Bound> {
    Arc::new(Of(store.clone(), owner))
}

/// Song search's key store: tests get an in-memory one (never the real keyring).
pub(super) fn song_keyring() -> Arc<dyn KeyStore<Service>> {
    #[cfg(test)]
    return Arc::<crate::shared::secrets::MemoryStore>::default();
    #[cfg(not(test))]
    Arc::new(Keyring)
}

// ---- the write-only API key control (also used by onboarding) ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyStatus {
    Saved,
    NotSet,
    /// No usable keyring: the message says what to install or unlock.
    Unavailable(String),
}

#[derive(Debug, Clone)]
pub enum KeyMessage {
    /// What the user typed (a `Secret`, so no `Debug` can print it).
    Input(Secret),
    Save,
    Replace,
    Cancel,
    Remove,
    /// A `KeyJob`'s answer (tagged with the job's number; an old one is ignored).
    Done(u32, KeyDone),
}

/// A chat text size (`config::CHAT_ZOOM`, percent), shown as "N %".
pub use crate::shared::config::ZoomStep as ChatZoom;

/// What a keyring call answered: the status now, or why it failed. Never the key.
#[derive(Debug, Clone)]
pub enum KeyDone {
    Status(KeyStatus),
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Busy {
    Checking,
    Saving,
    Removing,
}

impl Busy {
    pub(super) fn label(self) -> &'static str {
        match self {
            Busy::Checking => t!(key_checking),
            Busy::Saving => t!(key_saving),
            Busy::Removing => t!(key_removing),
        }
    }
}

#[derive(Clone, PartialEq)]
pub(super) enum Work {
    Check,
    Save(Secret),
    Remove,
}

/// A keyring call for a worker thread: `run` it there and send the answer back
/// as `KeyMessage::Done`, so the UI never waits on the keyring.
#[derive(Clone)]
pub struct KeyJob {
    slot: Arc<dyn Bound>,
    work: Work,
    id: u32,
}

impl KeyJob {
    pub fn run(self) -> KeyMessage {
        let done = match self.work {
            Work::Check => KeyDone::Status(match self.slot.is_set() {
                Ok(true) => KeyStatus::Saved,
                Ok(false) => KeyStatus::NotSet,
                Err(e) => KeyStatus::Unavailable(e.to_string()),
            }),
            Work::Save(key) => match self.slot.set(&key) {
                Ok(()) => KeyDone::Status(KeyStatus::Saved),
                Err(e) => KeyDone::Failed(e.to_string()),
            },
            Work::Remove => match self.slot.delete() {
                Ok(()) => KeyDone::Status(KeyStatus::NotSet),
                Err(e) => KeyDone::Failed(e.to_string()),
            },
        };
        KeyMessage::Done(self.id, done)
    }
}

impl fmt::Debug for KeyJob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KeyJob({})", self.id)
    }
}

#[derive(Debug)]
pub struct KeyField {
    pub(super) status: KeyStatus,
    pub(super) input: Secret,
    pub(super) replacing: bool,
    pub(super) error: Option<String>,
    pub(super) labels: KeyLabels,
    /// The keyring call in flight, and the number of the latest one.
    pub(super) busy: Option<Busy>,
    pub(super) job: u32,
}

/// A saved key as the field shows it (owner, 2026-10-28): dots only, the
/// same for every key. Nothing of the key is read to draw it (only that one
/// exists: `Bound::is_set`), and there is no way to reveal it.
pub const KEY_MASK: &str = "••••••••••••";

/// What a key field calls its key (tooltips are the controls' names).
#[derive(Debug, Clone, Copy)]
pub struct KeyLabels {
    pub placeholder: S,
    pub field: S,
    pub save: S,
    pub replace: S,
    pub remove: S,
    pub keep: S,
}

pub(super) const API_KEY: KeyLabels = KeyLabels {
    placeholder: S::ai_key_ph,
    field: S::ai_key,
    save: S::ai_key_save_tip,
    replace: S::ai_key_replace_tip,
    remove: S::ai_key_remove_tip,
    keep: S::ai_key_keep_tip,
};

pub(super) const SONG_KEY: KeyLabels = KeyLabels {
    placeholder: S::song_key_ph,
    field: S::song_key,
    save: S::song_key_save_tip,
    replace: S::song_key_replace_tip,
    remove: S::song_key_remove_tip,
    keep: S::song_key_keep_tip,
};

impl KeyField {
    /// A field whose status is still being asked: run the job.
    pub fn pending(slot: Arc<dyn Bound>) -> (Self, KeyJob) {
        let mut f = KeyField {
            status: KeyStatus::NotSet,
            input: Secret::new(""),
            replacing: false,
            error: None,
            labels: API_KEY,
            busy: None,
            job: 0,
        };
        let job = f.refresh(slot);
        (f, job)
    }

    /// No provider with a key (the browser): nothing to ask.
    pub fn idle() -> Self {
        KeyField {
            status: KeyStatus::NotSet,
            input: Secret::new(""),
            replacing: false,
            error: None,
            labels: API_KEY,
            busy: None,
            job: 0,
        }
    }

    /// Asks the keyring on this thread (a window opening); `update` never does.
    pub fn new(slot: Arc<dyn Bound>) -> Self {
        let (mut f, job) = Self::pending(slot.clone());
        f.update(slot, job.run());
        f
    }

    pub fn labelled(mut self, labels: KeyLabels) -> Self {
        self.labels = labels;
        self
    }

    /// Ask the keyring again (after the provider changed).
    pub fn refresh(&mut self, slot: Arc<dyn Bound>) -> KeyJob {
        self.input = Secret::new("");
        self.replacing = false;
        self.error = None;
        self.status = KeyStatus::NotSet; // (the one before was another provider's)
        self.start(slot, Busy::Checking, Work::Check)
    }

    pub(super) fn start(&mut self, slot: Arc<dyn Bound>, busy: Busy, work: Work) -> KeyJob {
        self.job += 1;
        self.busy = Some(busy);
        KeyJob {
            slot,
            work,
            id: self.job,
        }
    }

    #[cfg(test)]
    pub fn status(&self) -> &KeyStatus {
        &self.status
    }

    /// True while the keyring is being asked (the status is not known yet).
    pub fn busy(&self) -> bool {
        self.busy.is_some()
    }

    /// Whether a key is saved is still being asked: nothing says "not connected" yet.
    pub(super) fn checking(&self) -> bool {
        self.busy == Some(Busy::Checking)
    }

    /// Save / Remove start a job for the caller to run off the UI thread.
    pub fn update(&mut self, slot: Arc<dyn Bound>, message: KeyMessage) -> Option<KeyJob> {
        self.error = None;
        match message {
            KeyMessage::Input(key) => self.input = key,
            KeyMessage::Replace => self.replacing = true,
            KeyMessage::Cancel => {
                self.replacing = false;
                self.input = Secret::new("");
            }
            KeyMessage::Save | KeyMessage::Remove if self.busy.is_some() => {}
            KeyMessage::Save if self.input.is_empty() => {
                self.error = Some(t!(key_paste_first).into())
            }
            KeyMessage::Save => {
                let work = Work::Save(self.input.clone());
                return Some(self.start(slot, Busy::Saving, work));
            }
            KeyMessage::Remove => return Some(self.start(slot, Busy::Removing, Work::Remove)),
            KeyMessage::Done(id, done) if id == self.job => {
                let was = self.busy.take();
                match done {
                    KeyDone::Status(status) => {
                        if was == Some(Busy::Saving) {
                            self.replacing = false;
                            self.input = Secret::new("");
                        }
                        self.status = status;
                    }
                    KeyDone::Failed(e) => self.error = Some(e),
                }
            }
            KeyMessage::Done(..) => {} // the provider changed meanwhile
        }
        None
    }
}

// ---- data: presets, languages, action names ----

pub use crate::features::ask_ai::providers::{CUSTOM, PRESETS, Preset};

/// A language in a Settings list, named in the app's language at each draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Named(pub Language);

impl std::fmt::Display for Named {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0.code {
            lang::AUTO => t!(tr_detect),
            code => crate::shared::app_language::language_name(code),
        })
    }
}

/// The Source dropdown: "Detect automatically", then what OCR can read.
pub(super) static SOURCES: LazyLock<Vec<Named>> = LazyLock::new(|| {
    let auto = Language {
        code: lang::AUTO,
        ..LANGUAGES[1]
    };
    let readable = LANGUAGES.iter().filter(|l| l.ocr.is_some()).copied();
    std::iter::once(auto).chain(readable).map(Named).collect()
});

/// The Target dropdown: every language.
pub(super) static TARGETS: LazyLock<Vec<Named>> =
    LazyLock::new(|| LANGUAGES.iter().copied().map(Named).collect());

pub(super) fn action_name(id: &str, live: bool) -> String {
    match (id, live) {
        ("snip", _) => t!(nav_snip).into(),
        ("translate", false) => t!(nav_translate).into(),
        ("translate", true) => t!(k_translate_live).into(),
        ("ai_explain", _) => t!(k_explain).into(),
        ("copy_text", _) => t!(k_copytext).into(),
        ("edit", _) => t!(nav_snip).into(),
        ("lens", _) => t!(k_lens).into(),
        ("colour_picker", _) => t!(k_colour).into(),
        ("ruler", _) => t!(k_ruler).into(),
        ("song_search", _) => t!(lb_song).into(),
        ("live_pin", _) => t!(k_live_pin).into(),
        ("record-video", _) => t!(k_record_video).into(),
        ("record-audio", _) => t!(k_record_audio).into(),
        ("quick-button", _) => t!(l_touch).into(),
        (other, _) => {
            let spaced = other.replace('_', " ");
            let mut chars = spaced.chars();
            chars
                .next()
                .map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
        }
    }
}

pub(super) fn target_name(t: Target) -> &'static str {
    match t {
        Target::FullScreen => t!(k_whole),
        Target::Circle => t!(k_circle),
        Target::LastRegion => t!(k_last_region),
        Target::Window => t!(k_window),
    }
}

/// The hint under a quick action's name: snip shows what the mode does.
pub(super) fn quick_hint(q: &crate::shared::config::QuickAction) -> &'static str {
    match (q.action.as_str(), q.target) {
        ("snip", _) => t!(s_row_desc),
        ("song_search", _) => t!(k_song_desc),
        ("live_pin", _) => t!(k_pin_desc),
        ("colour_picker", _) => t!(k_colour_desc),
        ("ruler", _) => t!(k_ruler_desc),
        ("quick-button", _) => t!(k_quick_desc),
        (_, t) => target_name(t),
    }
}

// ---- shortcut capture ----

/// What a key press looked like (built from the iced event; plain data for tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub logo: bool,
    /// Physical key name, e.g. "KeyT", "Space", "F9", "ControlLeft".
    pub key: String,
}

impl Chord {
    pub(super) fn from_iced(
        physical: keyboard::key::Physical,
        modifiers: keyboard::Modifiers,
    ) -> Option<Self> {
        let keyboard::key::Physical::Code(code) = physical else {
            return None;
        };
        Some(Chord {
            ctrl: modifiers.control(),
            alt: modifiers.alt(),
            shift: modifiers.shift(),
            logo: modifiers.logo(),
            key: format!("{code:?}"),
        })
    }

    pub(super) fn bare(&self) -> bool {
        !(self.ctrl || self.alt || self.shift || self.logo)
    }

    /// "Ctrl+Shift+T" for `parse_shortcut`; `None` for a lone modifier key.
    pub(crate) fn shortcut(&self) -> Option<String> {
        let key = self.key.as_str();
        let modifier = ["Control", "Shift", "Alt", "Meta", "Super", "Fn", "CapsLock"]
            .iter()
            .any(|m| key.starts_with(m));
        if modifier {
            return None;
        }
        let single = |prefix: &str| key.strip_prefix(prefix).filter(|r| r.len() == 1);
        let key = single("Key").or(single("Digit")).unwrap_or(key);
        let mut parts = Vec::new();
        for (on, name) in [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.logo, "Super"),
        ] {
            if on {
                parts.push(name);
            }
        }
        parts.push(key);
        Some(parts.join("+"))
    }
}

pub use crate::shared::config::key_labels;

// ---- state ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    General,
    Appearance,
    Look,
    Shortcuts,
    Capture,
    Extensions,
    Ai,
    TextReading,
    Translate,
    Song,
    History,
    Privacy,
    Labs,
    About,
    Help,
}

/// What the title bar's icons open, in one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Panel {
    Notices,
    Report,
}

/// The Appearance page's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LookTab {
    #[default]
    Theme,
    Border,
    Widgets,
}

impl LookTab {
    pub const ALL: [LookTab; 3] = [LookTab::Theme, LookTab::Border, LookTab::Widgets];
}

/// The Capture page's tool tabs (a view switch: each tab its own rows; Saving always below).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaptureTab {
    #[default]
    Snip,
    Video,
    Audio,
    Studio,
}

impl CaptureTab {
    pub const ALL: [CaptureTab; 4] = [Self::Snip, Self::Video, Self::Audio, Self::Studio];
}

/// One entry of the Capture page's microphone list (`id` empty: the system default).
#[derive(Debug, Clone, PartialEq)]
pub struct MicChoice {
    pub id: String,
    pub name: String,
}

impl std::fmt::Display for MicChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

/// The microphone list's first entry: whatever the system's default is.
fn system_mic() -> MicChoice {
    MicChoice {
        id: String::new(),
        name: crate::shared::app_language::tr(crate::shared::app_language::S::cap_default_mic)
            .to_string(),
    }
}

/// The recording folders the Capture page browses for (Pictures is General's `save_folder`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecFolder {
    Videos,
    Audio,
}

impl RecFolder {
    pub fn get(self, rc: &config::RecordingConfig) -> &str {
        match self {
            Self::Videos => &rc.video_folder,
            Self::Audio => &rc.audio_folder,
        }
    }
    fn set(self, rc: &mut config::RecordingConfig, dir: String) {
        match self {
            Self::Videos => rc.video_folder = dir,
            Self::Audio => rc.audio_folder = dir,
        }
    }
}

/// A shortcut field: the capture shortcut or quick action `n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Capture,
    Quick(usize),
}

pub(super) struct SlotText {
    pub(super) label: String,
    pub(super) hint: String,
    pub(super) tip: String,
}

/// The quick actions' words, in the app's language (made again when it changes).
fn quick_text(config: &Config) -> Vec<SlotText> {
    (config.quick_actions.iter())
        .map(|q| {
            // (a user's own `save` on another area keeps its plain name)
            let label = match q.target {
                Target::FullScreen if q.action == "save" => t!(k_save_full).into(),
                _ => action_name(&q.action, q.live),
            };
            SlotText {
                hint: quick_hint(q).to_string(),
                tip: crate::shared::app_language::fmt(S::k_tip, &[&label]),
                label,
            }
        })
        .collect()
}

pub struct State {
    pub(super) section: Section,
    /// What this version changed here: its card shows (`news`).
    pub(super) news: Option<crate::shared::whats_new::Page>,
    /// The Capture page's tab, and the folder the picker answers for (`None`: Pictures).
    pub(super) capture_tab: CaptureTab,
    pub(super) browsing: Option<RecFolder>,
    /// The microphones the Capture page lists (read when a recording tab opens): id, name.
    pub(super) mics: Vec<MicChoice>,
    pub(super) mics_asked: bool,
    /// Work the shell batches with whatever an update returned (`take_mics_wanted`, `take_scroll`).
    mics_wanted: bool,
    scroll_to: Option<f32>,
    /// A Studio-rows write is on a worker thread / rows changed meanwhile (`studio_write`).
    pub(super) studio_writing: bool,
    pub(super) studio_dirty: bool,
    studio_seq: u64,
    studio_order: Arc<StudioOrder>,
    /// The Studio page's rows: the Studio's own preferences model, over the config; Settings
    /// keeps no copy of those values in its draft.
    pub(super) studio: crate::features::snip::screens::studio::preferences::Dialog,
    /// Settings search (F13): the open search, and the row a hit marked.
    pub(super) search: Option<super::search::Search>,
    pub(super) marked: Option<String>,
    /// When the row was marked (the mark fades after `search::MARK`).
    pub(super) marked_at: Option<Instant>,
    pub(super) draft: Config,
    pub(super) saved: Config,
    /// `None` = the real config path.
    pub(super) path: Option<PathBuf>,
    pub(super) store: Arc<dyn KeyStore>,
    /// Whose key the field shows (`ai::providers::key_of` of the draft).
    pub(super) key_owner: Option<crate::shared::secrets::AiKey>,
    pub(super) recording: Option<Slot>,
    pub(super) shortcut_error: Option<(Slot, String)>,
    pub(super) key: KeyField,
    /// Song search's key: the store, and its field once the section was opened
    /// (the keyring is asked only then).
    pub(super) song_store: Arc<dyn KeyStore<Service>>,
    pub(super) song_key: Option<KeyField>,
    /// Connect OpenRouter: the sign-in waiting in the browser (its Cancel flag),
    /// the number of the latest one, and why the last one failed.
    pub(super) sign_in: Option<crate::features::ask_ai::sign_in::Job>,
    pub(super) sign_in_started: Option<Instant>,
    pub(super) sign_in_job: u32,
    pub(super) sign_in_error: Option<String>,
    /// "Paste a code instead" was chosen: what its field holds.
    pub(super) sign_in_code: Option<Secret>,
    /// Keyring calls started by the last message; the shell runs them off the UI
    /// thread (`take_key_jobs`) and sends each answer back as a `KeyMessage::Done`.
    pub(super) key_jobs: Vec<(bool, KeyJob)>,
    pub(super) quick_text: Vec<SlotText>,
    /// The language `quick_text` was written in: when the app speaks another one (changed
    /// from elsewhere), the next message writes it again.
    quick_lang: crate::shared::app_language::Lang,
    /// What the live-interval field shows (kept as typed).
    pub(super) interval: String,
    /// "key: reason" lines from `Config`'s own validation of the draft.
    pub(super) problems: Vec<Problem>,
    pub(super) notice: Option<String>,
    /// The desktop's own say on a running key (`hotkey::desktop_key`; tests swap it).
    pub(super) desktop: fn(&str) -> Option<DesktopKey>,
    /// Wayland: the desktop eats a key it already uses, so the recorder never
    /// sees it; modifiers held and let go with no key is the only sign.
    pub(super) wayland: bool,
    /// Wayland (windows can't be cut there): no recording border (R-19).
    pub(super) no_border: bool,
    pub(super) mods_held: bool,
    /// The modifiers last held while recording (what a key the desktop ate had).
    pub(super) last_mods: iced::keyboard::Modifiers,
    /// Look & behaviour: whose screen edge the custom look edits, which of its
    /// two colours has the picker open (and the hex typed there).
    pub(super) edge_mode: EdgeMode,
    pub(super) picker: Option<usize>,
    pub(super) hex: String,
    /// The picker's square and slider (a grey has no hue in RGB), and the colour before its last change.
    pub(super) hsv: Option<crate::shared::kit::colour_picker::Hsv>,
    pub(super) picked_from: [u8; 3],
    /// The last Check now's result (`None` = not checked in this window).
    pub(super) update_status: Option<UpdateLine>,
    /// The update waiting (its version, how it installs) and when GitHub last
    /// answered (`set_update`, from `update::offer` / `update::checked`).
    pub(super) update_waiting: Option<(String, crate::shared::update::How)>,
    pub(super) update_checked: Option<std::time::SystemTime>,
    /// Windows OCR's recognizers and the Windows display language, asked when
    /// the window opens (#63; empty off Windows).
    pub(super) recognizers: Vec<String>,
    pub(super) profile: Option<String>,
    /// The window was asked to close with unsaved changes: the footer asks
    /// Save / Discard / Keep editing (#136).
    pub(super) asking_close: bool,
    /// Appearance's tab.
    pub(super) look_tab: LookTab,
    /// Help: the task whose steps show, and which of its questions is open.
    pub(super) help_task: usize,
    pub(super) help_open: Option<usize>,
    /// The title bar's notifications are open.
    pub(super) notices_open: bool,
    /// The page's demo opening, or closing (still there meanwhile), while it moves.
    pub(super) demo: Option<(&'static str, Shown)>,
    /// Save or Discard answered: the shell closes the window now.
    pub(super) leaving: bool,
    /// Every valid change is written at once (the real window; `State::new`
    /// keeps it off so tests drive `Message::Save` themselves).
    pub(super) auto: bool,
    /// A write is on its way (one at a time): later saves wait for its answer.
    pub(super) writing: bool,
    /// Labs switches flipped while a write was on its way, written in turn.
    pub(super) queued_labs: Vec<(Feature, bool)>,
    /// Close was answered with Save: the shell closes once the write lands.
    pub(super) closing: bool,
    /// The page that opened is coming in (S-18).
    pub(super) turn: Option<page_turn::Turn>,
    /// It is what stands under the page's tabs that turns, not the page.
    pub(super) turn_tab: bool,
    /// The window's picture just before the message being handled (the shell takes it when
    /// `turns` says so): what was there goes out of view with it.
    was: Option<iced::window::Screenshot>,
    /// When the page's preview clips began playing (`previews`); `None` =
    /// at rest (each on its last frame, or its first with reduced motion).
    pub(super) played: Option<Instant>,
    /// The page's preview clips, by `hidden_previews` name: made at each
    /// visit, dropped with the page (and with Settings).
    pub(super) players: Vec<(&'static str, previews::player::Player)>,
    /// The preview stage's width in px (`kit::hero`; the clips are decoded at
    /// it) and the window's scale factor.
    pub(super) stage: previews::player::Width,
    pub(super) scale: f32,
    /// The window's height in logical px (the stage's smart size).
    pub(super) win_h: f32,
    pub(super) win_w: f32,
    /// Previews whose clips are downloading, and those whose download failed
    /// (by `hidden_previews` name).
    pub(super) fetching: Vec<&'static str>,
    /// Previews opened with "Play preview" this session (C7: every preview is folded into
    /// one row until then, whatever is on disk); never saved.
    pub(super) opened: Vec<&'static str>,
    pub(super) failed: Vec<&'static str>,
    /// Maximised preview popup (Variant A): the hero key currently open over the content card.
    pub(super) preview_max: Option<&'static str>,
    /// Whether playback is paused inside the maximised preview panel.
    pub(super) preview_paused: bool,
    /// Where the bar's pointer is while it is held (thousandths): the bar and time show it.
    pub(super) preview_scrub: Option<u16>,
    /// When the paused preview stopped (its clock moves on by that much on resume).
    pause_since: Option<Instant>,
    /// Windows opens its own screen capture with Print Screen
    /// (`hotkey::windows_snips_print_screen`), read when the window opens and
    /// at each visit of the Snip page.
    pub(super) print_screen_taken: bool,
    /// History: what is kept (`None` = being counted), and whether Clear all
    /// is asking to be sure.
    pub(super) kept: Option<Counts>,
    pub(super) clearing_all: bool,
    /// Shortcuts: "Reset shortcuts" is asking to be sure, and the keys it replaced
    /// (capture, then each quick action) while Undo is offered.
    pub(super) resetting: bool,
    /// The Report a problem dialog is open (F9).
    pub(super) reporting: bool,
    /// The panel under the title bar's icons opening, or closing (and which).
    panel: Option<(Panel, Shown)>,
    pub(super) reset_undo: Option<(String, Vec<String>)>,
    /// Ask AI's Model list.
    pub(super) model_list: super::model_list::ModelList,
    /// Translate's model row: the installed pairs still on the v1 decoder
    /// (counted at open and at each visit), and the update of them.
    pub(super) models: super::pages::translate::Models,
    /// Translate's Glossary row and the editor behind its Edit button.
    pub(super) glossaries: super::pages::glossaries::Page,
}

impl fmt::Debug for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("settings::State")
            .field("section", &self.section)
            .field("draft", &self.draft)
            .field("recording", &self.recording)
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

static EDITOR_ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Debug, Clone)]
pub enum Message {
    Section(Section),
    /// Help's search: Ctrl+K / Ctrl+F (from any page), typing, up / down, Enter, a click, Esc.
    SearchOpen,
    SearchInput(String),
    SearchMove(i32),
    SearchGo,
    SearchPick(usize),
    SearchClose,
    /// Help: this task's steps; its question opens or closes; Try it now.
    HelpTask(usize),
    HelpOpen(usize),
    Try(crate::shared::platform::tray::Entry),
    /// The bell: its panel opens or closes; Clear all; a saved file's Show in folder.
    Notices,
    NoticesClear,
    /// "Got it" on what this version changed here.
    NewsSeen,
    ShowSaved(PathBuf),
    /// Appearance > Widgets and motion > Sidebar: a name over each group.
    SidebarNames(bool),
    /// The header: drag, minimise, maximise, close (the shell does them).
    Caption(Caption),
    DefaultAction(DefaultAction),
    /// General's App language: "" = your language (the onboarding pick), else en | ar.
    AppLanguage(crate::shared::app_language::Choice),
    /// General's Widget size: S / M / L / XL (the open widgets take it at once, `Windows`).
    WidgetSize(crate::shared::config::WidgetSize),
    Autostart(bool),
    /// Settings > Studio: open the Studio's preferences dialog.
    OpenStudioPreferences,
    /// A row of the Studio page (the Studio's own preferences model: one source).
    Studio(crate::features::snip::screens::studio::preferences::Msg),
    /// The Studio changed its preferences: read them again.
    StudioRefresh,
    /// The Studio rows' write landed (`StudioWrite::run`).
    StudioWritten,
    /// Snip's After a capture (`studio.open_in`).
    StudioOpenIn(crate::shared::config::StudioOpenIn),
    /// Settings > General: open the welcome tour again.
    ShowWelcome,
    /// Settings > General > Tips: "Show tips" (off hides every one-time hint).
    ShowTips(bool),
    /// General's "Saving now uses one folder" line: dismissed.
    DismissFolderNote,
    /// The Browse button: the shell opens the folder picker.
    BrowseFolder,
    /// Appearance's tab, the Capture page's tab.
    LookTab(LookTab),
    CaptureTab(CaptureTab),
    /// Capture with Saving in view (the Studio's preferences point here: its folder is set there).
    OpenCaptureSaving,
    /// The microphones found (id, name), answering `Outcome::ListMics`.
    Mics(Vec<(String, String)>),
    /// Browse / Reset of the Videos or Audio folder.
    BrowseRec(RecFolder),
    ClearRec(RecFolder),
    RecSaveOnStop(bool),
    /// The picker's answer (`None` = cancelled).
    Folder(Option<PathBuf>),
    ClearFolder,
    /// The Project button.
    OpenLink(String),
    /// About: put the diagnostics on the clipboard / open the pre-filled issue.
    CopyDiagnostics,
    ReportProblem,
    /// The sidebar's Report a problem item: open its dialog.
    ReportOpen,
    /// The OS mode: System / Light / Dark.
    Theme(Theme),
    /// A theme card (a `kit::themes` id): its mode's pick, shown at once.
    ThemeCard(&'static str),
    /// A colour-theme card on Appearance: only its mode's pick (the Mode cards own the mode).
    ThemePick(&'static str),
    Record(Slot),
    Key(Chord),
    /// A modifier went down (`true`) or the last one was released.
    Mods(iced::keyboard::Modifiers),
    Provider(Provider),
    Preset(Preset),
    BaseUrl(String),
    /// The Model list: it opened (its search takes the focus), the search
    /// typed, a row picked (the typed id too), Enter in the search, "Load
    /// models", and that call's answer (the provider it asked).
    ModelsOpened,
    ModelQuery(String),
    ModelPick(String),
    ModelFirst,
    LoadModels,
    ModelsLoaded(config::AiConfig, Result<usize, String>),
    ApiKey(KeyMessage),
    SongKey(KeyMessage),
    /// Connect OpenRouter: start, Cancel, and the sign-in's answer (by number).
    SignIn,
    SignInCancel,
    /// "Paste a code instead": OpenRouter's page that shows a code, and a field for it.
    SignInByCode,
    SignInCode(Secret),
    SignInSendCode,
    SignedIn(
        u32,
        Result<Secret, crate::features::ask_ai::sign_in::SignInError>,
    ),
    SongSource(SongSource),
    SongHistory(bool),
    /// AI: "AI chat stays open" and "Keep chat history".
    ChatStays(StaysOpen),
    KeepChats(bool),
    /// AI: "Web search" (`ai.web_search`).
    WebSearch(bool),
    /// AI: "Chat text size" (`ai.chat_zoom`, also Ctrl+= / Ctrl+- / Ctrl+0 in the chat).
    ChatZoom(ChatZoom),
    /// A Labs switch: saved and applied at once.
    Labs(Feature, bool),
    Source(Language),
    Target(Language),
    Engine(Engine),
    /// What was typed in the live-interval field.
    LiveInterval(String),
    /// Appearance: the widgets over the frozen screen are glass, and its button groups (G-02).
    Glass(bool),
    ButtonGroups(crate::shared::config::ButtonGroups),
    GlassSolid(u8),
    TouchButton(bool),
    /// ... and its size (A-02), `None` = Auto.
    TouchButtonSize(Option<crate::shared::config::WidgetSize>),
    TextReader(TextReader),
    /// The text reader row's button: Windows' language settings.
    OpenLanguageSettings,
    /// The Snip page's Print Screen note: Windows' keyboard settings.
    OpenKeyboardSettings,
    /// History: clear one kind; Clear all asks first (`ClearAll(false)`),
    /// then clears (`true`) or is cancelled (`KeepHistory`); what is kept now.
    ClearHistory(Kind),
    ClearAll(bool),
    KeepHistory,
    /// Shortcuts: Reset asks first (`false`), then resets (`true`) or is
    /// cancelled (`KeepShortcuts`); Undo puts the replaced keys back.
    ResetShortcuts(bool),
    KeepShortcuts,
    UndoShortcuts,
    Kept(Counts),
    /// Translate's Update now (every installed pair still on the v1
    /// decoder), its progress (0..=1), its Cancel, and how it ended (why not).
    UpdateModels,
    ModelsProgress(f32),
    StopModels,
    ModelsUpdated(Result<(), String>),
    /// Add a language pair: open (`true`) or close the list of the pairs not installed, download
    /// one (its `mt::PAIRS` index), its progress, and how it ended.
    AddPairs(bool),
    AddPair(usize),
    PairProgress(f32),
    PairAdded(Result<(), String>),
    /// The Glossary row and its editor (`pages::glossaries`).
    Glossaries(super::pages::glossaries::Msg),
    /// Open Translate's glossary editor (the pill's New / Edit glossaries).
    GlossaryEditor,
    Look(LookTheme),
    /// The custom look's controls.
    Palette(PaletteChoice),
    Glow(u8),
    Dim(u8),
    Brackets(BracketColour),
    BracketStyle(BracketStyle),
    Bar(BarChoice),
    EdgeMode(EdgeMode),
    EdgeStyle(EdgeStyle),
    /// Open / close the picker for custom colour 0 (from) or 1 (to).
    Picker(usize),
    PickColour(Color),
    Hex(String),
    /// The colour picker's square or slider is dragged (not saved until it ends), it ended, a key moved it.
    Hsv(crate::shared::kit::colour_picker::Hsv),
    HsvDone,
    HsvSet(crate::shared::kit::colour_picker::Hsv),
    /// The Snip section's choices.
    Snip(SnipConfig),
    /// About: keep OpenCircle up to date, Check now, and that check's result.
    AutoUpdate(bool),
    CheckUpdate,
    UpdateStatus(crate::shared::update::Answer),
    /// The waiting update's Restart now, and its What's new.
    RestartToUpdate,
    WhatsNew,
    Save,
    /// A write (`Outcome::Write`) finished, on its thread.
    Written(Box<Done>),
    /// The frame clock (glides, previews).
    Tick,
    /// A feature preview's Hide (`false`) / Show (`true`), by its
    /// `hidden_previews` name.
    Preview(&'static str, bool),
    /// Open (`Some(key)`) or close (`None`) the Variant A maximised preview panel.
    PreviewMax(Option<&'static str>),
    /// Toggle pause/resume inside the maximised preview panel without restarting.
    PreviewPause,
    /// A press or drag on the maximised preview's bar: that many thousandths into the clip; `true`:
    /// the button is let go and the clip seeks (before it, only the bar and the time follow).
    PreviewSeek(u16, bool),
    /// The arrows under a preview with several clips: that many clips on
    /// (-1: back), the loop going on from there.
    Step(&'static str, isize),
    /// "Play preview": download that preview's clips (`Outcome::Fetch`)...
    Fetch(&'static str),
    /// ... and whether they came (on the worker thread).
    Fetched(&'static str, bool),
    /// The window's scale factor (the preview stage's px).
    Scale(f32),
    /// The window's height in logical px.
    Height(f32),
    /// Page Down (1) / Page Up (-1), End (+inf) / Home (-inf), in views of the page, and the
    /// window that took the key.
    PageKey(iced::window::Id, f32),
    /// The wheel over the page's area but not over its scroll area (margins, preview column).
    Wheel(iced::mouse::ScrollDelta),
    /// ... and its width (a wide window shows a page's clip in a column).
    Width(f32),
    /// The footer's question when the window is closed with unsaved changes (#136).
    CloseSave,
    CloseDiscard,
    CloseKeep,
    /// Esc while a question is open (Reset shortcuts, Clear all, the close
    /// question; an open dropdown takes it first): its Cancel.
    Dismiss,
}

/// A colour set in the custom look's dropdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaletteChoice(pub(super) ColourSet);

impl fmt::Display for PaletteChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            ColourSet::Spectrum => t!(lk_spectrum),
            ColourSet::Aurora => t!(cu_aurora),
            ColourSet::Sunset => t!(cu_sunset),
            ColourSet::Ocean => t!(cu_ocean),
            ColourSet::Neon => t!(cu_neon),
            ColourSet::Mono => t!(cu_mono),
            ColourSet::TwoColour => t!(cu_colours_two),
        })
    }
}

pub(super) const PALETTES: [PaletteChoice; 7] = [
    PaletteChoice(ColourSet::Spectrum),
    PaletteChoice(ColourSet::Aurora),
    PaletteChoice(ColourSet::Sunset),
    PaletteChoice(ColourSet::Ocean),
    PaletteChoice(ColourSet::Neon),
    PaletteChoice(ColourSet::Mono),
    PaletteChoice(ColourSet::TwoColour),
];

/// A bar style in the custom look's dropdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarChoice(pub(super) BarStyle);

impl fmt::Display for BarChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            BarStyle::Glass => t!(cu_glass),
            BarStyle::GlassDark => t!(cu_glass_dark),
            BarStyle::GlassLight => t!(cu_glass_light),
            BarStyle::Solid => t!(cu_solid),
            BarStyle::Outline => t!(cu_outline),
        })
    }
}

pub(super) const BARS: [BarChoice; 5] = [
    BarChoice(BarStyle::Glass),
    BarChoice(BarStyle::GlassDark),
    BarChoice(BarStyle::GlassLight),
    BarChoice(BarStyle::Solid),
    BarChoice(BarStyle::Outline),
];

// One short-lived value per message: a boxed Config would buy nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    None,
    /// Written to disk: re-bind the shortcuts, re-read the theme.
    Saved(Config),
    /// Write this on a worker thread (`Write::run`) and send the answer back as
    /// `Message::Written`: the UI never waits on the disk.
    Write(Write),
    /// Show the folder picker; the answer comes back as `Message::Folder`.
    Browse,
    /// Open OpenCircle Studio with its preferences dialog.
    OpenStudioPreferences,
    /// A Studio row changed: write it (`State::apply_studio` inside `config::update`).
    StudioChanged,
    /// Open the welcome tour (onboarding) again.
    ShowWelcome,
    /// Show this saved file in its folder.
    ShowSaved(PathBuf),
    /// Help's Try it now: this, as the tray's row starts it, this window out of the way.
    Try(crate::shared::platform::tray::Entry),
    /// Open this link in the browser (the user clicked it on the About page).
    OpenLink(String),
    /// Copy the diagnostics report (the shell does it and shows the pill).
    CopyDiagnostics,
    /// Check for an update now; the answer comes back as `Message::UpdateStatus`.
    CheckUpdate,
    /// Restart into the waiting update (`Trigger::RestartToUpdate`).
    RestartToUpdate,
    /// Show the waiting update's What's new.
    WhatsNew,
    /// History: delete these kinds (none: only count) on a worker thread
    /// (`history::tidy`) and send what is kept back as `Message::Kept`.
    History(Vec<Kind>),
    /// Download these preview clips on a worker thread (`previews::online::fetch`)
    /// and answer `Message::Fetched` with this preview's name.
    Fetch(&'static str, Vec<&'static str>),
    /// Give this field the keyboard focus.
    Focus(&'static str),
    /// Scroll the page to this share of its length (a search hit).
    ScrollTo(f32),
    /// Scroll the page this far down (logical px; past an end stops there).
    ScrollBy(f32),
    /// Scroll the page by this many of its own heights (a page key).
    Page(f32),
    /// Ask the provider for its models on a worker thread (`ModelsJob::run`)
    /// and answer `Message::ModelsLoaded`.
    LoadModels(super::model_list::ModelsJob),
    /// Update the decoders of the installed pairs still on v1 on a worker
    /// thread (`mt::update`), answering `Message::ModelsProgress`, then
    /// `Message::ModelsUpdated`.
    UpdateModels,
    /// Download this pair on a worker thread (`mt::add` of `mt::PAIRS[i]`), answering `Message::PairProgress`, then
    /// `Message::PairAdded`.
    AddPair(usize),
    /// Run this file dialog on a worker thread (`Job::run`) and answer
    /// `Message::Glossaries` with its message.
    Glossaries(super::pages::glossaries::Job),
    /// Run this sign-in on a worker thread (`sign_in::Job::run`) and answer
    /// `Message::SignedIn`.
    SignIn(crate::features::ask_ai::sign_in::Job),
}

/// The Studio rows' write for a worker thread.
pub struct StudioWrite {
    path: Option<PathBuf>,
    dialog: Box<crate::features::snip::screens::studio::preferences::Dialog>,
    /// This write's place in its window's order, and the count of writes finished.
    seq: u64,
    order: Arc<StudioOrder>,
}

/// How many of a window's Studio writes have finished (ticket order: a write waits for every
/// older one, so an older value can never land after a newer one, whichever thread runs first).
#[derive(Default)]
pub(super) struct StudioOrder {
    done: std::sync::Mutex<u64>,
    turn: std::sync::Condvar,
}

impl StudioWrite {
    /// Blocks on the disk (fsync): call it off the UI thread. Waits for the older writes of
    /// its window first (at most `WAIT`: a lost thread never stalls the newer writes for good).
    pub fn run(mut self) -> Message {
        const WAIT: std::time::Duration = std::time::Duration::from_secs(10);
        let seq = self.seq;
        let guard = self.order.done.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, _) = (self.order.turn)
            .wait_timeout_while(guard, WAIT, |done| *done + 1 < seq)
            .unwrap_or_else(|e| e.into_inner());
        drop(guard);
        if let Err(e) = config::update_at(self.path.as_deref(), |c| self.dialog.apply(c)) {
            crate::log!("[opencircle] config: {e}");
        }
        let mut done = self.order.done.lock().unwrap_or_else(|e| e.into_inner());
        *done = (*done).max(seq);
        self.order.turn.notify_all();
        Message::StudioWritten
    }
}

/// A config write for a worker thread.
#[derive(Debug, Clone, PartialEq)]
pub struct Write {
    path: Option<PathBuf>,
    edit: Edit,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Edit {
    /// The draft's edits (`saved` -> `draft`), over the config as it is now.
    Save {
        saved: Box<Config>,
        draft: Box<Config>,
    },
    /// One Labs switch.
    Lab(Feature, bool),
}

/// What a write answered.
#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    edit: Edit,
    /// The config the app was running before the write.
    before: Config,
    result: Result<Config, String>,
}

impl Done {
    /// A write that landed: (the config before, the config now), for the app-level
    /// effects (shortcuts, theme, tray). They run even when the window is gone.
    pub fn landed(&self) -> Option<(&Config, &Config)> {
        self.result.as_ref().ok().map(|now| (&self.before, now))
    }
}

impl Write {
    /// Blocks on the disk (fsync): call it off the UI thread.
    pub fn run(self) -> Box<Done> {
        let path = self.path.as_deref();
        let before = match path {
            Some(p) => Config::load_from(p).0,
            None => config::current(),
        };
        let result = match &self.edit {
            Edit::Save { saved, draft } => config::update_at(path, |c| {
                *c = config::rebase(c, saved, draft);
            }),
            Edit::Lab(feature, on) => config::update_at(path, |c| c.labs.set(*feature, *on)),
        };
        Box::new(Done {
            edit: self.edit,
            before,
            result: result.map_err(|e| e.to_string()),
        })
    }
}

impl State {
    /// A Settings window as `open` makes it (auto-save on), over the config file at `path` and
    /// a keyring in memory (tests).
    #[cfg(test)]
    pub fn open_at(path: PathBuf) -> Self {
        let (config, warnings) = Config::load_from(&path);
        let store = Box::new(crate::shared::secrets::MemoryStore::default());
        let mut s = Self::new(config, warnings, Some(path), store);
        s.auto = true;
        s
    }

    /// The real config file and the real keyring.
    pub fn open() -> Self {
        let (config, warnings) = Config::load();
        let mut s = Self::new(config, warnings, None, Box::new(Keyring));
        s.auto = true;
        // the Store copy: the startup task may have been changed in Windows' own list
        crate::shared::platform::package::refresh_startup();
        // asked for before the window existed (the pill's Edit glossaries)
        if EDITOR_ASKED.swap(false, std::sync::atomic::Ordering::Relaxed) {
            update(&mut s, Message::GlossaryEditor);
        }
        s
    }

    /// The window about to open starts on the glossary editor.
    pub fn ask_for_editor() {
        EDITOR_ASKED.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// General's Updates row: the update waiting (version, how it installs) and
    /// when GitHub last answered.
    pub fn set_update(
        &mut self,
        waiting: Option<(String, crate::shared::update::How)>,
        checked: Option<std::time::SystemTime>,
    ) {
        self.update_waiting = waiting;
        self.update_checked = checked;
    }

    /// Another part of the app wrote the config (the chat's "Search the web"
    /// answer, its model pick): an open window shows it, and keeps the edits
    /// made here that are not written yet.
    pub fn adopt(&mut self, now: &Config) {
        self.draft = config::rebase(now, &self.saved, &self.draft);
        self.saved = now.clone();
    }

    /// The keyring calls the last message started (`true` = song search's key).
    pub fn take_key_jobs(&mut self) -> Vec<(bool, KeyJob)> {
        std::mem::take(&mut self.key_jobs)
    }

    /// Connect OpenRouter: a new sign-in, or (one is waiting) its page once more: the tab
    /// opened first stays good.
    fn sign_in(&mut self) -> Outcome {
        if self.sign_in_ask(Ask::Reopen) {
            self.sign_in_code = None;
            return Outcome::None;
        }
        self.sign_in_cancel();
        self.sign_in_job += 1;
        let job = crate::features::ask_ai::sign_in::Job {
            id: self.sign_in_job,
            ..Default::default()
        };
        self.sign_in = Some(job.clone());
        self.sign_in_started = Some(Instant::now());
        Outcome::SignIn(job)
    }

    /// Asks it of the waiting sign-in, whose time starts again; false: none waits.
    fn sign_in_ask(&mut self, ask: Ask) -> bool {
        let Some(job) = &self.sign_in else {
            return false;
        };
        job.tell(ask);
        self.sign_in_started = Some(Instant::now());
        true
    }

    fn sign_in_cancel(&mut self) {
        self.sign_in_code = None;
        if let Some(job) = self.sign_in.take() {
            job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.sign_in_started = None;
        self.sign_in_error = None;
    }

    /// The sign-in's key goes to OpenRouter's keyring entry through the key
    /// field's own Save (the same job, status and errors as a pasted key).
    fn signed_in(
        &mut self,
        id: u32,
        got: Result<Secret, crate::features::ask_ai::sign_in::SignInError>,
    ) {
        use crate::features::ask_ai::sign_in::SignInError;
        if id != self.sign_in_job || self.sign_in.take().is_none() {
            return; // cancelled, or an older one
        }
        self.sign_in_started = None;
        self.sign_in_code = None;
        let owner = self.key_owner.filter(|o| o.0 == "openrouter");
        match (got, owner) {
            (Ok(key), Some(owner)) => {
                let slot = bind(&self.store, owner);
                self.key.update(slot.clone(), KeyMessage::Input(key));
                let job = self.key.update(slot, KeyMessage::Save);
                self.key_jobs.extend(job.map(|j| (false, j)));
            }
            (Ok(_), None) | (Err(SignInError::Cancelled), _) => {} // the provider changed meanwhile
            (Err(SignInError::Failed(why)), _) => self.sign_in_error = Some(why),
        }
    }

    /// `path: None` = `Config::path()`. `warnings` come from `Config::load`.
    pub fn new(
        config: Config,
        warnings: Vec<String>,
        path: Option<PathBuf>,
        store: Box<dyn KeyStore>,
    ) -> Self {
        theme::apply(config.theme);
        crate::shared::app_language::apply(&config.general);
        let mut config = config;
        config.add_new_quick_actions(); // their rows show; the file gets them at the next save
        let store: Arc<dyn KeyStore> = store.into();
        let key_owner = crate::features::ask_ai::providers::key_of(&config.ai);
        let key = match key_owner {
            Some(owner) => KeyField::new(bind(&store, owner)),
            None => KeyField::idle(),
        };
        let quick_text = quick_text(&config);
        let interval = config.translate.live_interval_ms.to_string();
        let (recognizers, profile) = crate::features::text_reading::system::windows_languages();
        let mut s = State {
            studio: crate::features::snip::screens::studio::preferences::Dialog::from(&config),
            section: Section::General,
            news: None,
            capture_tab: CaptureTab::default(),
            browsing: None,
            mics: vec![system_mic()],
            mics_asked: false,
            mics_wanted: false,
            scroll_to: None,
            studio_writing: false,
            studio_dirty: false,
            studio_seq: 0,
            studio_order: Arc::default(),
            search: None,
            marked: None,
            marked_at: None,
            saved: config.clone(),
            draft: config,
            path,
            store,
            recording: None,
            wayland: cfg!(target_os = "linux") && linux_wayland(),
            no_border: cfg!(target_os = "linux")
                && !crate::shared::platform::sys::session::can_hide_windows(),
            mods_held: false,
            last_mods: iced::keyboard::Modifiers::empty(),
            shortcut_error: None,
            key,
            key_owner,
            song_store: song_keyring(),
            song_key: None,
            sign_in: None,
            sign_in_started: None,
            sign_in_job: 0,
            sign_in_error: None,
            sign_in_code: None,
            key_jobs: Vec::new(),
            quick_text,
            quick_lang: crate::shared::app_language::current(),
            interval,
            problems: Vec::new(),
            notice: warnings
                .first()
                // Not "reset": an unknown or unread provider is kept off, not defaulted.
                .map(|w| crate::shared::app_language::fmt(S::win_invalid, &[&w])),
            desktop: crate::shared::platform::hotkey::desktop_key,
            edge_mode: EdgeMode::Overlay,
            picker: None,
            hex: String::new(),
            hsv: None,
            picked_from: [0; 3],
            update_status: None,
            update_waiting: None,
            update_checked: None,
            recognizers,
            profile,
            asking_close: false,
            look_tab: LookTab::default(),
            help_task: 0,
            help_open: None,
            notices_open: false,
            demo: None,
            leaving: false,
            auto: false,
            writing: false,
            queued_labs: Vec::new(),
            closing: false,
            turn: None,
            turn_tab: false,
            was: None,
            played: None,
            players: Vec::new(),
            stage: Default::default(),
            scale: 1.0,
            win_h: 720.0,
            win_w: 1280.0,
            fetching: Vec::new(),
            opened: previews::HEROES.iter().map(|h| h.key).collect(),
            failed: Vec::new(),
            preview_max: None,
            preview_paused: false,
            preview_scrub: None,
            pause_since: None,
            print_screen_taken: crate::shared::platform::hotkey::windows_snips_print_screen(),
            kept: None,
            clearing_all: false,
            resetting: false,
            reporting: false,
            panel: None,
            reset_undo: None,
            model_list: Default::default(),
            models: super::pages::translate::Models::count(),
            glossaries: super::pages::glossaries::Page::load(""),
        };
        s.refresh_models();
        s.revalidate();
        s
    }

    /// What look `theme` is (Custom: the draft's own).
    pub(super) fn look(&self, theme: LookTheme) -> Look {
        theme.look(&self.draft.look.custom)
    }

    /// Shows `tab`. A recording tab needs the microphones: `true` = they are asked for (once, whatever
    /// else the update returns: the shell reads `take_mics_wanted`, lists them off the UI thread and
    /// answers `Message::Mics`).
    pub(super) fn set_capture_tab(&mut self, tab: CaptureTab) -> bool {
        self.capture_tab = tab;
        let wants = matches!(tab, CaptureTab::Video | CaptureTab::Audio) && !self.mics_asked;
        self.mics_asked |= wants;
        self.mics_wanted |= wants;
        wants
    }

    /// The microphones were asked for since the last call (the shell lists them on a worker).
    pub fn take_mics_wanted(&mut self) -> bool {
        std::mem::take(&mut self.mics_wanted)
    }

    /// A scroll the update could not return (it returned other work): where, 0..1.
    pub fn take_scroll(&mut self) -> Option<f32> {
        self.scroll_to.take()
    }

    /// The Capture page's microphone list: the system default first, then these (id, name).
    pub(super) fn set_mics(&mut self, found: Vec<(String, String)>) {
        self.mics = std::iter::once(system_mic())
            .chain(found.into_iter().map(|(id, name)| MicChoice { id, name }))
            .collect();
    }

    /// The Studio page's rows (by title, in this order): the Studio's own preferences rows.
    pub(super) fn studio_rows(&self, titles: &[&str]) -> Vec<Element<'_, Message>> {
        (self.studio.rows_named(titles).into_iter())
            .map(|e| e.map(Message::Studio))
            .collect()
    }

    /// The Studio dialog's pending changes as the next write in order. The dialog then counts
    /// them as written: `apply` also moves its "last written" baseline, which is what the
    /// throwaway config is for (a no-op for the file, not for the dialog).
    fn studio_job(&mut self) -> StudioWrite {
        let dialog = Box::new(self.studio.clone());
        self.studio.apply(&mut Config::default());
        self.studio_seq += 1;
        StudioWrite {
            path: self.path.clone(),
            dialog,
            seq: self.studio_seq,
            order: self.studio_order.clone(),
        }
    }

    /// The window is closing: the changes a write in flight left pending, as one last write
    /// for a worker thread (`None`: nothing is pending). Closing never drops the last keys typed.
    pub fn studio_flush(&mut self) -> Option<StudioWrite> {
        std::mem::take(&mut self.studio_dirty).then(|| self.studio_job())
    }

    /// The Studio rows' write for a worker thread, or `None`: one is already on its way (the
    /// next one starts when it lands, with everything typed meanwhile in one write, so a
    /// file name typed key by key never queues a write per key). Writes run in ticket order.
    pub fn studio_write(&mut self) -> Option<StudioWrite> {
        if self.studio_writing {
            self.studio_dirty = true;
            return None;
        }
        self.studio_writing = true;
        Some(self.studio_job())
    }

    pub(super) fn dirty(&self) -> bool {
        self.draft != self.saved
    }

    /// The window is being closed: `true` = nothing is lost, close it. With
    /// unsaved changes it asks in the footer instead and returns `false`.
    pub fn close_requested(&mut self) -> bool {
        self.asking_close = self.dirty();
        !self.asking_close
    }

    /// The footer's question was answered with Save (done) or Discard.
    pub fn leaving(&self) -> bool {
        self.leaving
    }

    /// The edited config (onboarding writes it on Finish).
    pub fn draft(&self) -> &Config {
        &self.draft
    }

    /// What is wrong with the draft, as "key: reason" lines.
    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    /// Onboarding's "Translate into".
    pub fn set_target(&mut self, code: &str) {
        self.draft.translate.target = code.into();
        self.revalidate();
    }

    /// Onboarding's "Your language": the app language (if the app speaks it).
    pub fn set_language(&mut self, code: &str) {
        self.draft.general.language = code.into();
        // picking Arabic turns the app (onboarding first) Arabic at once
        crate::shared::app_language::apply(&self.draft.general);
        self.revalidate();
    }

    /// The quick actions' words again, in the language spoken now.
    pub(super) fn refresh_quick_text(&mut self) {
        self.quick_text = quick_text(&self.draft);
        self.quick_lang = crate::shared::app_language::current();
    }

    /// Puts `ai` back (onboarding's Skip), its key looked up again.
    pub fn set_ai(&mut self, ai: config::AiConfig) {
        self.draft.ai = ai;
        self.sync_key();
        self.new_model_list();
        self.revalidate();
    }

    /// The key field follows the provider the draft sends to: that
    /// provider's own keyring entry, asked again when it changes (another
    /// provider's key is never shown as saved, nor used).
    fn sync_key(&mut self) {
        let owner = crate::features::ask_ai::providers::key_of(&self.draft.ai);
        if owner == self.key_owner {
            return;
        }
        self.key_owner = owner;
        match owner {
            Some(owner) => {
                let job = self.key.refresh(bind(&self.store, owner));
                self.key_jobs.push((false, job));
            }
            None => self.key = KeyField::idle(),
        }
    }

    /// A shortcut field is recording (the global shortcuts are held off meanwhile).
    pub fn recording(&self) -> bool {
        self.recording.is_some()
    }

    pub(super) fn revalidate(&mut self) {
        self.problems = problems(&self.draft, self.key.status == KeyStatus::Saved);
    }

    pub(super) fn label(&self, slot: Slot) -> &str {
        match slot {
            Slot::Capture => t!(k_open),
            Slot::Quick(i) => &self.quick_text[i].label,
        }
    }

    pub(super) fn shortcut(&self, slot: Slot) -> &str {
        match slot {
            Slot::Capture => &self.draft.shortcut,
            Slot::Quick(i) => &self.draft.quick_actions[i].shortcut,
        }
    }

    /// Wayland: what the desktop says about `slot`'s key when it isn't that key
    /// (`None` also while the slot has unsaved changes: the desktop has the saved one).
    pub(super) fn desktop_note(&self, slot: Slot) -> Option<String> {
        let saved = match slot {
            Slot::Capture => Some(&self.saved.shortcut),
            Slot::Quick(i) => self.saved.quick_actions.get(i).map(|q| &q.shortcut),
        };
        let shortcut = self.shortcut(slot);
        if saved.map(String::as_str) != Some(shortcut) {
            return None;
        }
        if self.print_screen_taken && parse_shortcut(shortcut).ok() == print_screen() {
            return Some(t!(k_prtsc_windows).into());
        }
        Some(match (self.desktop)(shortcut)? {
            DesktopKey::Other(keys) => {
                crate::shared::app_language::fmt(S::k_in_use, &[&keys, &managed()])
            }
            DesktopKey::UsedBy(name) => crate::shared::app_language::fmt(S::k_used_by, &[&name]),
            // the desktop bound nothing: another app (or the desktop) holds the key
            DesktopKey::Unassigned | DesktopKey::Taken => t!(k_taken).into(),
            DesktopKey::Failed => {
                let command = match slot {
                    Slot::Capture => "opencircle capture".to_string(),
                    Slot::Quick(i) => {
                        format!("opencircle run {}", self.draft.quick_actions[i].action)
                    }
                };
                crate::shared::app_language::fmt(S::k_no_service, &[&command])
            }
        })
    }

    pub(super) fn set_shortcut(&mut self, slot: Slot, value: String) {
        self.reset_undo = None; // another change: Undo is over
        match slot {
            Slot::Capture => self.draft.shortcut = value,
            Slot::Quick(i) => self.draft.quick_actions[i].shortcut = value,
        }
    }

    /// What `slot` starts with: the config's own defaults ("" = none).
    pub(super) fn default_shortcut(&self, slot: Slot) -> String {
        match slot {
            Slot::Capture => Config::default().shortcut,
            Slot::Quick(i) => {
                let q = &self.draft.quick_actions[i];
                config::default_quick_shortcut(&q.action, q.live)
            }
        }
    }

    /// Does any shown shortcut differ from its default (same key = same, however spelled)?
    pub(super) fn shortcuts_differ(&self) -> bool {
        self.slots().any(|slot| {
            let (now, default) = (self.shortcut(slot), self.default_shortcut(slot));
            match (parse_shortcut(now), parse_shortcut(&default)) {
                (Ok(a), Ok(b)) => a != b,
                _ => now != default,
            }
        })
    }

    /// Every shown shortcut back to its default, set in the draft like a recorded key
    /// (the shell saves and re-binds as it does for one). An entry the page doesn't show
    /// (its Labs switch is off) keeps its key, unless a default takes it: then it is
    /// unbound, so the file never binds a key twice.
    pub(super) fn reset_shortcuts(&mut self) {
        let before = (
            self.draft.shortcut.clone(),
            (self.draft.quick_actions.iter())
                .map(|q| q.shortcut.clone())
                .collect(),
        );
        let shown: Vec<Slot> = self.slots().collect();
        for &slot in &shown {
            self.set_shortcut(slot, self.default_shortcut(slot));
        }
        let keys: Vec<_> = (shown.iter())
            .filter_map(|&s| parse_shortcut(self.shortcut(s)).ok())
            .collect();
        for (i, q) in self.draft.quick_actions.iter_mut().enumerate() {
            let hidden = !shown.contains(&Slot::Quick(i));
            if hidden && parse_shortcut(&q.shortcut).is_ok_and(|h| keys.contains(&h)) {
                q.shortcut.clear();
            }
        }
        self.reset_undo = Some(before);
        self.resetting = false;
        self.recording = None;
        self.shortcut_error = None;
    }

    /// Undo of the last reset: the replaced keys, through the same draft.
    pub(super) fn undo_reset(&mut self) {
        let Some((capture, quick)) = self.reset_undo.take() else {
            return;
        };
        self.draft.shortcut = capture;
        for (q, key) in self.draft.quick_actions.iter_mut().zip(quick) {
            q.shortcut = key;
        }
    }

    /// The shortcut fields: Open OpenCircle, then every quick action whose Labs
    /// feature is on (the others keep their entry in the file, unseen).
    pub(super) fn slots(&self) -> std::vec::IntoIter<Slot> {
        let labs = &self.draft.labs;
        let quick = self.draft.quick_actions.iter().enumerate();
        // (Wayland: no Quick button)
        let shown = quick
            .filter(|(_, q)| crate::features::settings::labs::quick_on(labs, q))
            .filter(|(_, q)| {
                !(self.wayland && q.action == crate::shared::platform::hotkey::QuickId::QuickButton)
            });
        let mut all = vec![Slot::Capture];
        all.extend(shown.map(|(i, _)| Slot::Quick(i)));
        all.into_iter()
    }

    /// Why `chord` cannot be `slot`'s shortcut, or the shortcut string to store.
    pub(super) fn check_chord(&self, slot: Slot, chord: &Chord) -> Result<String, String> {
        let Some(shortcut) = chord.shortcut() else {
            return Err(String::new()); // lone modifier: keep waiting
        };
        let hotkey = crate::shared::config::parse_shortcut_typed(&shortcut).map_err(|e| {
            use crate::shared::config::ShortcutFault;
            match e {
                ShortcutFault::UnknownKey(k) => {
                    crate::shared::app_language::fmt(S::sc_unknown, &[&k])
                }
                ShortcutFault::Shape => t!(sc_shape).to_string(),
                ShortcutFault::NeedsModifier => t!(sc_modifier).to_string(),
            }
        })?;
        if let Some(why) = crate::shared::platform::hotkey::unusable_reason(&shortcut) {
            return Err(reserved_words(&why));
        }
        for other in self.slots().filter(|&o| o != slot) {
            if parse_shortcut(self.shortcut(other)).is_ok_and(|h| h == hotkey) {
                return Err(crate::shared::app_language::fmt(
                    S::k_already,
                    &[&self.label(other)],
                ));
            }
        }
        Ok(shortcut)
    }

    pub(super) fn on_chord(&mut self, slot: Slot, chord: Chord) {
        if chord.bare() && chord.key == "Escape" {
            self.recording = None;
            self.shortcut_error = None;
            return;
        }
        if chord.bare() && matches!(chord.key.as_str(), "Delete" | "Backspace") {
            if matches!(slot, Slot::Quick(_)) {
                self.set_shortcut(slot, String::new());
                self.recording = None;
                self.shortcut_error = None;
            }
            return;
        }
        match self.check_chord(slot, &chord) {
            Ok(shortcut) => {
                // The unseen window / full-screen snip entries give up the key
                // the one Snip row takes (else the file would bind it twice).
                let hotkey = parse_shortcut(&shortcut).ok();
                let shown: Vec<Slot> = self.slots().collect();
                for (i, q) in self.draft.quick_actions.iter_mut().enumerate() {
                    if q.action == "snip"
                        && !shown.contains(&Slot::Quick(i))
                        && parse_shortcut(&q.shortcut).ok() == hotkey
                    {
                        q.shortcut.clear();
                    }
                }
                self.set_shortcut(slot, shortcut);
                self.recording = None;
                self.shortcut_error = None;
            }
            Err(why) if why.is_empty() => {}
            Err(why) => self.shortcut_error = Some((slot, why)),
        }
    }
}

/// Why a key is not ours, in the app's language.
fn reserved_words(r: &crate::shared::platform::hotkey::Reserved) -> String {
    use crate::shared::platform::hotkey::Reserved;
    match r {
        Reserved::Unicode => t!(rv_unicode).into(),
        Reserved::UnicodeKeys => t!(rv_unicode_keys).into(),
        Reserved::Screenshots => t!(rv_screens).into(),
        Reserved::Super => t!(rv_super).into(),
        Reserved::UsedBy(n) => crate::shared::app_language::fmt(S::k_used_by, &[n]),
    }
}

/// What the Updates row's line says after Check now was pressed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateLine {
    Checking,
    Answer(crate::shared::update::Answer),
}

/// Print Screen alone: the key Windows' own screen capture can keep.
pub(super) fn print_screen() -> Option<global_hotkey::hotkey::HotKey> {
    parse_shortcut("PrintScreen").ok()
}

/// What is wrong with a setting: typed, the UI words it in its language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    ProviderUnreadable,
    ModelMissing,
    UrlMissing,
    /// The URL the provider check refused (its English reason goes to the log).
    UrlBad,
    /// The config check's own reason (English: shown as it is in English,
    /// as "This value isn't valid" in another language).
    Config(String),
}

/// One thing wrong with the draft: the setting's key and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub key: String,
    pub why: Why,
}

impl Problem {
    fn new(key: &str, why: Why) -> Problem {
        Problem {
            key: key.into(),
            why,
        }
    }

    /// The reason in the app's language, first letter upper case.
    pub fn words(&self) -> String {
        let said = match &self.why {
            Why::ProviderUnreadable => t!(pr_provider).to_string(),
            Why::ModelMissing => t!(pr_model).to_string(),
            Why::UrlMissing => t!(pr_url).to_string(),
            Why::UrlBad => t!(pr_url_bad).to_string(),
            Why::Config(e)
                if crate::shared::app_language::current()
                    == crate::shared::app_language::Lang::En =>
            {
                e.clone()
            }
            Why::Config(_) => t!(pr_invalid).to_string(),
        };
        let mut c = said.chars();
        c.next()
            .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
    }
}

/// Everything wrong with `cfg`. The shared validator is `Config::parse`,
/// run over exactly what `save` would write.
pub(super) fn problems(cfg: &Config, key_saved: bool) -> Vec<Problem> {
    if cfg.ai.provider == Provider::Unreadable {
        // It cannot be written: report it, and check the rest as if one were picked.
        let mut rest = cfg.clone();
        rest.ai.provider = Provider::Browser;
        let mut out = problems(&rest, key_saved);
        out.insert(0, Problem::new("ai.provider", Why::ProviderUnreadable));
        return out;
    }
    let mut out: Vec<Problem> = match toml::to_string_pretty(cfg) {
        Ok(text) => Config::parse(&text)
            .1
            .into_iter()
            .map(|w| {
                let line = w.split("; ").next().unwrap_or_default();
                let (key, why) = line.split_once(": ").unwrap_or(("config", line));
                Problem::new(key, Why::Config(why.to_string()))
            })
            .collect(),
        Err(e) => vec![Problem::new("config", Why::Config(e.to_string()))],
    };
    if cfg.ai.model.is_empty() {
        out.push(Problem::new("ai.model", Why::ModelMissing));
    }
    if cfg.ai.provider == Provider::OpenaiCompatible {
        if cfg.ai.base_url.is_empty() {
            out.push(Problem::new("ai.base_url", Why::UrlMissing));
        } else if let Err(crate::features::ask_ai::AiError::NotConfigured(why)) =
            crate::features::ask_ai::check_endpoint(&cfg.ai.base_url, key_saved)
            && !out.iter().any(|p| p.key == "ai.base_url")
        {
            crate::log!("[opencircle] ai.base_url refused: {why}");
            out.push(Problem::new("ai.base_url", Why::UrlBad));
        }
    }
    out
}

/// The reason for `key` from the problems, in the app's language.
pub(super) fn issue(problems: &[Problem], key: &str) -> Option<String> {
    problems.iter().find(|p| p.key == key).map(Problem::words)
}

/// The search over what the pages say now (its index is read once, at the first letter).
fn open_search(state: &mut State) {
    if state.search.is_none() {
        state.search = Some(super::search::Search::open(state));
    }
}

/// Opens the `at`th hit's page and marks its row (or the choice that reveals it), scrolling to it.
fn open_hit(state: &mut State, at: Option<usize>) -> Outcome {
    let hit = (state.search.as_ref())
        .zip(at)
        .and_then(|(s, i)| s.hit(i))
        .cloned();
    match hit {
        Some(hit) => open_entry(state, hit),
        None => Outcome::None,
    }
}

/// Opens the page (and tab) of `hit`, marks its row and scrolls to it.
pub(super) fn open_entry(state: &mut State, hit: super::search::Entry) -> Outcome {
    let out = update(state, Message::Section(hit.section));
    match hit.tab {
        Some(super::search::Tab::Capture(tab)) => drop(state.set_capture_tab(tab)),
        Some(super::search::Tab::Look(tab)) => state.look_tab = tab,
        None => {}
    }
    state.marked = hit.mark;
    state.marked_at = state.marked.as_ref().map(|_| Instant::now());
    match (out, state.marked.is_some()) {
        // the page scrolls to the row (a row down the page: where it is in the list)
        (Outcome::None, true) => Outcome::ScrollTo(hit.at),
        // other work came first (the page's clip is fetched): the shell batches the scroll with it
        (out, true) => {
            state.scroll_to = Some(hit.at);
            out
        }
        (out, false) => out,
    }
}

/// The colour the picker has now goes first in the recent colours (shared with Snip's picker).
fn remember_colour(state: &mut State) {
    let Some(i) = state.picker else { return };
    let hex = state.draft.look.custom.colours[i].hex(true);
    let recent = state.draft.editor.recent.get_or_insert_with(Vec::new);
    config::remember_recent(recent, hex);
}

/// Applies `message`; in the real window (`auto`) a change that leaves the draft
/// valid is written at once, so nothing is lost on close (#136). A draft with
/// problems is held back (the footer says why) and closing asks about it.
/// The write itself runs off the UI thread (`Outcome::Write`).
pub fn update(state: &mut State, message: Message) -> Outcome {
    // (the app's language may have changed from elsewhere: the action names follow it)
    if state.quick_lang != crate::shared::app_language::current() {
        state.refresh_quick_text();
    }
    let change = !matches!(
        message,
        Message::Save
            | Message::Written(_)
            | Message::StudioWritten
            | Message::Tick
            | Message::Fetch(_)
            | Message::Fetched(..)
            | Message::AddPairs(_)
            | Message::AddPair(_)
            | Message::PairProgress(_)
            | Message::PairAdded(_)
            | Message::ModelsOpened
            | Message::ModelQuery(_)
            | Message::LoadModels
            | Message::ModelsLoaded(..)
            | Message::Hsv(_)
            | Message::Scale(_)
            | Message::Height(_)
            | Message::Width(_)
            | Message::Step(..)
            | Message::PreviewMax(_)
            | Message::PreviewPause
            | Message::PreviewSeek(..)
            | Message::Caption(_)
            | Message::SearchOpen
            | Message::LookTab(_)
            | Message::CaptureTab(_)
            | Message::OpenCaptureSaving
            | Message::Mics(_)
            | Message::SearchInput(_)
            | Message::SearchMove(_)
            | Message::SearchGo
            | Message::SearchPick(_)
            | Message::SearchClose
            | Message::HelpTask(_)
            | Message::HelpOpen(_)
            | Message::Notices
            | Message::NoticesClear
            | Message::ShowSaved(_)
            | Message::Try(_)
            | Message::CloseSave
            | Message::CloseDiscard
            | Message::CloseKeep
            | Message::SignIn
            | Message::SignInCancel
            | Message::SignInByCode
            | Message::SignInCode(_)
            | Message::SignInSendCode
            | Message::SignedIn(..)
            | Message::PageKey(..)
            | Message::Wheel(_)
    );
    let before = super::pages::tab_at(state);
    let panel = state.panel_open();
    let out = apply(state, message);
    // another option of the page's tabs, however it was picked: what stands under them turns
    if let (Some((page, was)), Some((now_page, now))) = (before, super::pages::tab_at(state))
        && page == now_page
        && was != now
    {
        state.turn_to(now > was, true);
    }
    state.was = None;
    state.move_panel(panel);
    if change {
        state.refresh_clips();
    }
    if state.auto && change && out == Outcome::None && state.dirty() && state.problems.is_empty() {
        return save(state);
    }
    out
}

pub(super) fn apply(state: &mut State, message: Message) -> Outcome {
    // (a scroll changes nothing: the notice and the close question stay)
    if !matches!(message, Message::PageKey(..) | Message::Wheel(_)) {
        state.notice = None;
        if !matches!(message, Message::CloseSave | Message::CloseDiscard) {
            state.asking_close = false; // any other action is "keep editing"
        }
    }
    match message {
        Message::Caption(_) => {}
        Message::SearchOpen => {
            if state.section != Section::Help {
                let _ = apply(state, Message::Section(Section::Help));
            }
            return Outcome::Focus(super::search::FIELD);
        }
        Message::SearchInput(q) => {
            open_search(state);
            if let Some(s) = &mut state.search {
                s.typed(q);
            }
        }
        Message::SearchMove(by) => {
            if let Some(s) = &mut state.search {
                s.step(by);
            }
        }
        Message::SearchClose => state.search = None,
        Message::LookTab(tab) => state.look_tab = tab,
        Message::HelpTask(i) => {
            (state.help_task, state.help_open) = (i, None);
            state.preview_max = None;
            state.pause(false);
            state.play();
        }
        Message::HelpOpen(i) => state.help_open = (state.help_open != Some(i)).then_some(i),
        Message::Try(entry) => return Outcome::Try(entry),
        Message::Notices => {
            state.notices_open = !state.notices_open;
            state.reporting = false;
            if state.notices_open {
                super::notices::seen(state);
            }
        }
        Message::NewsSeen => state.news = None,
        Message::NoticesClear => crate::shared::notices::clear(),
        Message::ShowSaved(path) => return Outcome::ShowSaved(path),
        Message::SidebarNames(on) => state.draft.appearance.sidebar_names = on,
        Message::SearchGo => {
            let at = state.search.as_ref().map(|s| s.at);
            return open_hit(state, at);
        }
        Message::SearchPick(i) => return open_hit(state, Some(i)),
        Message::Section(s) => {
            state.marked = None;
            (state.search, state.notices_open, state.reporting) = (None, false, false);
            if s != state.section {
                // (from the side it lies on in the sidebar; Help is its last row)
                let at = |s: Section| super::pages::PAGES.iter().position(|p| p.id == s);
                state.turn_to(at(s) > at(state.section), false);
            }
            state.section = s;
            super::news::look(state);
            if s == Section::General {
                crate::shared::platform::package::refresh_startup();
            }
            state.settle_demo();
            state.preview_max = None;
            state.pause(false);
            state.play();
            state.recording = None;
            state.shortcut_error = None;
            if s == Section::Song && state.song_key.is_none() {
                let (field, job) = KeyField::pending(bind(&state.song_store, SERVICE));
                state.song_key = Some(field.labelled(SONG_KEY));
                state.key_jobs.push((true, job));
            }
            state.clearing_all = false;
            state.resetting = false;
            state.reset_undo = None;
            match s {
                // the user may have changed it in Windows meanwhile
                Section::Capture => {
                    state.set_capture_tab(state.capture_tab);
                    state.print_screen_taken =
                        crate::shared::platform::hotkey::windows_snips_print_screen()
                }
                Section::History | Section::Privacy => return Outcome::History(Vec::new()),
                Section::Translate => {
                    state.models.recount();
                    state.glossaries =
                        super::pages::glossaries::Page::load(&state.draft.translate.target);
                }
                _ => {}
            }
            // Owner, 2026-11-27: previews open by default and download + play on page open
            // (reduced motion stays on the bundled still with no autoplay).
            if !crate::shared::kit::motion::reduced()
                && let Some(key) = state
                    .players
                    .iter()
                    .find(|(k, p)| !p.on_disk() && !state.failed.contains(k))
                    .map(|(k, _)| *k)
            {
                return start_fetch(state, key);
            }
        }
        Message::SongKey(k) => {
            if let Some(field) = &mut state.song_key {
                let answer = matches!(k, KeyMessage::Done(..));
                let slot = bind(&state.song_store, SERVICE);
                state
                    .key_jobs
                    .extend(field.update(slot, k).map(|j| (true, j)));
                // The overlay's music button shows from now on (or hides).
                if answer || !field.busy() {
                    song::remember_key(field.status == KeyStatus::Saved);
                }
            }
        }
        Message::SongSource(source) => state.draft.song.source = source,
        Message::SongHistory(on) => state.draft.song.history = on,
        Message::ChatStays(how) => state.draft.chat.stays_open = how,
        Message::WebSearch(on) => state.draft.ai.web_search = Some(on),
        Message::ChatZoom(z) => state.draft.ai.chat_zoom = z.0,
        Message::KeepChats(on) => {
            state.draft.chat.keep_history = on;
            // off deletes them (`windows::apply` once saved)
            if let (false, Some(kept)) = (on, &mut state.kept) {
                kept.chats = 0;
            }
        }
        Message::Labs(feature, on) => return set_lab(state, feature, on),
        Message::Theme(t) => {
            state.draft.theme = t;
            theme::preview(t, &state.draft.appearance);
        }
        Message::ThemeCard(id) => pick_theme(state, id),
        Message::ThemePick(id) => pick_for_mode(state, id),
        Message::Record(slot) => {
            state.recording = (state.recording != Some(slot)).then_some(slot);
            state.resetting = false;
            state.reset_undo = None;
            state.shortcut_error = None;
            state.mods_held = false;
        }
        Message::Mods(mods) => {
            let Some(slot) = state.recording else {
                return Outcome::None;
            };
            if !mods.is_empty() {
                // modifiers come and go one at a time: keep everything held since the first
                state.last_mods = if state.mods_held {
                    state.last_mods | mods
                } else {
                    mods
                };
                state.mods_held = true;
            } else if std::mem::take(&mut state.mods_held) && state.wayland {
                // the desktop ate the key: say which of its own keys that was, when known
                let m = state.last_mods;
                let why = crate::shared::platform::hotkey::eaten_key_reason(
                    m.control(),
                    m.alt(),
                    m.shift(),
                    m.logo(),
                );
                // a later, partial release (one modifier let go at a time) must not
                // replace the reason the first one gave with the generic note
                let noted = state
                    .shortcut_error
                    .as_ref()
                    .is_some_and(|(s, _)| *s == slot);
                if why.is_some() || !noted {
                    let said = why.map_or_else(|| t!(k_taken).to_string(), |r| reserved_words(&r));
                    state.shortcut_error = Some((slot, said));
                }
            }
        }
        Message::Key(chord) => {
            if let Some(slot) = state.recording {
                state.mods_held = false;
                state.on_chord(slot, chord);
            }
        }
        Message::Provider(p) => {
            set_provider(state, p);
            state.sync_key();
            state.new_model_list();
        }
        Message::Preset(p) => {
            pick_preset(state, p);
            state.sync_key();
            state.new_model_list();
        }
        Message::BaseUrl(s) => {
            state.draft.ai.base_url = s.trim().to_string();
            state.sync_key();
            state.new_model_list();
        }
        Message::ModelsOpened => return Outcome::Focus(super::model_list::SEARCH),
        Message::ModelQuery(q) => state.model_list.query = q,
        Message::ModelPick(id) => state.pick_model(&id),
        Message::ModelFirst => state.pick_first_model(),
        Message::LoadModels => return state.load_models(),
        Message::ModelsLoaded(ai, n) => state.models_loaded(&ai, n),
        Message::ApiKey(k) => {
            if matches!(k, KeyMessage::Remove) {
                state.sign_in_error = None;
            }
            if let Some(owner) = state.key_owner {
                let slot = bind(&state.store, owner);
                state
                    .key_jobs
                    .extend(state.key.update(slot, k).map(|j| (false, j)));
            }
        }
        Message::SignIn => return state.sign_in(),
        Message::SignInCancel => state.sign_in_cancel(),
        Message::SignInByCode => {
            if state.sign_in_ask(Ask::ByCode) {
                state.sign_in_code = Some(Secret::new(""));
            }
        }
        Message::SignInCode(code) if state.sign_in_code.is_some() => {
            state.sign_in_code = Some(code)
        }
        Message::SignInCode(_) => {}
        Message::SignInSendCode => {
            if let Some(code) = state.sign_in_code.clone().filter(|c| !c.is_empty()) {
                state.sign_in_ask(Ask::Code(code));
            }
        }
        Message::SignedIn(id, got) => state.signed_in(id, got),
        Message::Source(l) => state.draft.translate.source = l.code.to_string(),
        Message::Target(l) => state.draft.translate.target = l.code.to_string(),
        Message::Engine(e) => state.draft.translate.engine = e,
        Message::LiveInterval(s) => {
            // Not a number = 0, which the range check reports under the field.
            state.draft.translate.live_interval_ms = s.trim().parse().unwrap_or(0);
            state.interval = s;
        }
        Message::DefaultAction(a) => state.draft.general.default_action = a,
        Message::Autostart(on) => state.draft.general.autostart = on,
        Message::AppLanguage(code) => {
            state.draft.general.app_language = code.0.into();
            // every window speaks it at its next redraw (no restart)
            crate::shared::app_language::apply(&state.draft.general);
            state.refresh_quick_text();
        }
        Message::WidgetSize(size) => state.draft.general.widget_size = size,
        Message::Glass(on) => state.draft.glass_effect = on,
        Message::ButtonGroups(groups) => state.draft.appearance.button_groups = groups,
        Message::GlassSolid(solid) => state.draft.appearance.glass_solid = solid,
        Message::TouchButtonSize(size) => state.draft.general.touch_button_size = size,
        Message::TouchButton(on) => {
            state.draft.general.touch_button = match on {
                true => TouchButton::On,
                false => TouchButton::Off,
            };
        }
        Message::TextReader(v) => state.draft.selection.text_reader = v,
        Message::OpenLanguageSettings => open_language_settings(),
        Message::OpenKeyboardSettings => open_keyboard_settings(),
        Message::ClearHistory(kind) => return Outcome::History(vec![kind]),
        Message::ClearAll(false) => {
            state.clearing_all = true;
            return Outcome::Focus(crate::shared::kit::focus::CANCEL);
        }
        Message::ClearAll(true) => {
            state.clearing_all = false;
            return Outcome::History(Kind::ALL.to_vec());
        }
        Message::KeepHistory => state.clearing_all = false,
        Message::ResetShortcuts(false) => {
            state.resetting = true;
            state.recording = None;
            state.shortcut_error = None;
            return Outcome::Focus(crate::shared::kit::focus::CANCEL);
        }
        Message::ResetShortcuts(true) => state.reset_shortcuts(),
        Message::KeepShortcuts => state.resetting = false,
        Message::UndoShortcuts => state.undo_reset(),
        Message::Kept(counts) => state.kept = Some(counts),
        Message::GlossaryEditor => {
            update(state, Message::Section(Section::Translate));
            return update(
                state,
                Message::Glossaries(super::pages::glossaries::Msg::Edit),
            );
        }
        Message::Glossaries(msg) => {
            let reply = state.glossaries.update(msg, &state.draft.translate.target);
            if let Some(slug) = reply.active {
                state.draft.translate.glossary = slug;
            }
            if let Some(job) = reply.job {
                return Outcome::Glossaries(job);
            }
        }
        Message::UpdateModels => {
            if state.models.start() {
                return Outcome::UpdateModels;
            }
        }
        Message::ModelsProgress(share) => state.models.progress(share),
        // the row stays "updating" until the thread has stopped (`ModelsUpdated`)
        Message::StopModels => crate::features::translate::mt::stop_update(),
        Message::ModelsUpdated(done) => state.models.finished(done),
        Message::AddPairs(open) => state.models.open_list(open),
        Message::AddPair(at) => {
            if state.models.add(at) {
                return Outcome::AddPair(at);
            }
        }
        Message::PairProgress(share) => state.models.add_progress(share),
        Message::PairAdded(done) => state.models.added(done),
        Message::Look(t) => {
            // The first time Custom is picked it starts as the look in use.
            let look = &mut state.draft.look;
            if t == LookTheme::Custom
                && look.theme != t
                && look.custom == LookConfig::default().custom
            {
                look.custom = look.active();
            }
            look.theme = t;
            state.picker = None;
        }
        Message::EdgeMode(m) => state.edge_mode = m,
        Message::Picker(i) => {
            state.picker = (state.picker != Some(i)).then_some(i);
            let now = state.draft.look.custom.colours[i.min(1)];
            (state.hex, state.hsv, state.picked_from) = (now.hex(false), None, now.0);
        }
        Message::Hex(hex) => {
            if let (Some(i), Some(c)) = (state.picker, Rgb::parse(&hex)) {
                state.picked_from = state.draft.look.custom.colours[i].0;
                state.draft.look.custom.colours[i] = c;
                state.hsv = None;
            }
            state.hex = hex;
        }
        Message::PickColour(c) => {
            if let Some(i) = state.picker {
                let [r, g, b, _] = c.into_rgba8();
                state.picked_from = state.draft.look.custom.colours[i].0;
                state.draft.look.custom.colours[i] = Rgb([r, g, b]);
                state.hex = Rgb([r, g, b]).hex(false);
                state.hsv = None;
            }
        }
        Message::Hsv(hsv) | Message::HsvSet(hsv) => {
            if let Some(i) = state.picker {
                let rgb = hsv.rgb();
                state.draft.look.custom.colours[i] = Rgb(rgb);
                state.hex = Rgb(rgb).hex(false);
                state.hsv = Some(hsv);
            }
            if matches!(message, Message::HsvSet(_)) {
                remember_colour(state);
            }
        }
        Message::HsvDone => remember_colour(state),
        Message::Palette(_)
        | Message::Glow(_)
        | Message::Dim(_)
        | Message::Brackets(_)
        | Message::BracketStyle(_)
        | Message::Bar(_)
        | Message::EdgeStyle(_) => {
            let mode = state.edge_mode;
            let custom = &mut state.draft.look.custom;
            match message {
                Message::Palette(p) => custom.palette = p.0,
                Message::Glow(v) => custom.glow = v,
                Message::Dim(v) => custom.dim = v,
                Message::Brackets(v) => custom.brackets = v,
                Message::BracketStyle(v) => custom.bracket_style = v,
                Message::Bar(v) => custom.bar = v.0,
                Message::EdgeStyle(v) => state.draft.look.edge_mut(mode).style = v,
                _ => {}
            }
        }
        Message::Snip(snip) => {
            if let (false, Some(kept)) = (snip.history, &mut state.kept) {
                kept.captures = 0; // off deletes them, as with chats
                kept.recordings = 0;
            }
            state.draft.snip = snip;
        }
        Message::OpenStudioPreferences => return Outcome::OpenStudioPreferences,
        Message::StudioOpenIn(v) => state.draft.studio.open_in = v,
        Message::Studio(m) => {
            use crate::features::snip::screens::studio::preferences::Out;
            return match state.studio.update(m) {
                Out::Changed => Outcome::StudioChanged,
                Out::OpenCapture => return update(state, Message::OpenCaptureSaving),
                Out::None | Out::Close => Outcome::None,
            };
        }
        Message::StudioWritten => {
            state.studio_writing = false;
            if std::mem::take(&mut state.studio_dirty) {
                return Outcome::StudioChanged;
            }
        }
        Message::StudioRefresh => {
            let now = config::current();
            state.studio = crate::features::snip::screens::studio::preferences::Dialog::from(&now);
            // Snip's After a capture reads the same key
            // (an unsaved pick made here is kept)
            if state.draft.studio.open_in == state.saved.studio.open_in {
                state.draft.studio.open_in = now.studio.open_in;
            }
            state.saved.studio.open_in = now.studio.open_in;
        }
        Message::ShowWelcome => return Outcome::ShowWelcome,
        Message::ShowTips(on) => state.draft.tips.show = on,
        Message::DismissFolderNote => state.draft.general.folder_note.clear(),
        Message::BrowseFolder => return Outcome::Browse,
        Message::BrowseRec(kind) => {
            state.browsing = Some(kind);
            return Outcome::Browse;
        }
        Message::ClearRec(kind) => kind.set(&mut state.draft.snip.recording, String::new()),
        Message::CaptureTab(tab) => {
            state.set_capture_tab(tab);
        }
        Message::Mics(found) => state.set_mics(found),
        Message::OpenCaptureSaving => {
            let out = update(state, Message::Section(Section::Capture));
            state.marked = None;
            return match out {
                Outcome::None => Outcome::ScrollTo(1.0),
                out => {
                    state.scroll_to = Some(1.0);
                    out
                }
            };
        }
        Message::Folder(dir) => {
            let kind = state.browsing.take();
            if let Some(dir) = dir {
                let dir = dir.to_string_lossy().into_owned();
                match kind {
                    Some(kind) => kind.set(&mut state.draft.snip.recording, dir),
                    None => state.draft.general.save_folder = dir,
                }
            }
        }
        Message::ClearFolder => state.draft.general.save_folder.clear(),
        Message::RecSaveOnStop(on) => state.draft.snip.recording.save_on_stop = on,
        Message::OpenLink(url) => return Outcome::OpenLink(url),
        Message::CopyDiagnostics => return Outcome::CopyDiagnostics,
        // (in the notifications' place: one of the two at a time)
        Message::ReportOpen => {
            state.reporting = !state.reporting;
            state.notices_open = false;
        }
        Message::ReportProblem => {
            state.reporting = false;
            return Outcome::OpenLink(crate::shared::diagnostics::issue_url());
        }
        Message::AutoUpdate(on) => state.draft.update.auto = Some(on),
        Message::CheckUpdate => {
            state.update_status = Some(UpdateLine::Checking);
            return Outcome::CheckUpdate;
        }
        Message::UpdateStatus(status) => state.update_status = Some(UpdateLine::Answer(status)),
        Message::RestartToUpdate => return Outcome::RestartToUpdate,
        Message::WhatsNew => return Outcome::WhatsNew,
        Message::Save => return save(state),
        Message::Written(done) => return written(state, done),
        Message::Preview(key, show) => {
            let was = state.opened.contains(&key);
            state.opened.retain(|k| *k != key);
            state.turn_demo(key, was, show);
            // a folded preview stops; opened, it plays from the start (and downloads its
            // clips first when they are not on this PC: the click is the only trigger)
            match show {
                true => {
                    state.opened.push(key);
                    state.play();
                }
                // (its last picture folds away with it)
                false if state.demo.is_some() => {}
                false => state.players.retain(|(k, _)| *k != key),
            }
            if !state.players.iter().any(|(_, p)| p.playing()) {
                state.played = None;
            }
            let missing =
                state.players.iter().any(|(k, p)| *k == key && !p.on_disk()) && !motion::reduced();
            if show && missing {
                return start_fetch(state, key);
            }
        }
        Message::Step(key, by) => {
            let at = state.played.map_or(Duration::ZERO, |t| t.elapsed());
            let next = (state.players.iter())
                .find(|(k, _)| *k == key)
                .and_then(|(_, p)| {
                    let (now, n) = p.position();
                    let to = (now as isize + by).rem_euclid(n as isize) as usize;
                    p.jump(to, at)
                });
            if let Some(next) = next {
                if let Some(slot) = state.players.iter_mut().find(|(k, _)| *k == key) {
                    slot.1 = next;
                }
                // a still preview (reduced motion, clips not on disk) has no clock
                state.played.get_or_insert_with(Instant::now);
                #[cfg(test)]
                if let Some(slot) = state.players.iter_mut().find(|(k, _)| *k == key) {
                    slot.1.catch_up(Duration::ZERO);
                }
            }
        }
        Message::PreviewMax(key) => {
            state.preview_max = key;
            state.preview_scrub = None;
            if key.is_none() {
                state.pause(false);
            }
        }
        Message::PreviewPause => state.pause(!state.preview_paused),
        Message::PreviewSeek(per_mille, false) => state.preview_scrub = Some(per_mille),
        Message::PreviewSeek(per_mille, true) => {
            state.preview_scrub = None;
            let at = state.played_for();
            let key = state.preview_max;
            let next = (state.players.iter())
                .find(|(k, _)| Some(*k) == key)
                .and_then(|(_, p)| p.seek(per_mille, at));
            if let Some(next) = next
                && let Some(slot) = state.players.iter_mut().find(|(k, _)| Some(*k) == key)
            {
                slot.1 = next;
            }
        }
        Message::Fetch(key) => return start_fetch(state, key),
        Message::Fetched(key, ok) => {
            state.fetching.retain(|k| *k != key);
            match ok {
                true => state.play(),
                false => state.failed.push(key),
            }
        }
        Message::Scale(scale) => state.scale = scale,
        Message::Height(h) => state.win_h = h,
        Message::PageKey(_, views) => return Outcome::Page(views),
        // (the pixels a scroll area of iced's moves for the same turn)
        Message::Wheel(delta) => {
            return Outcome::ScrollBy(match delta {
                iced::mouse::ScrollDelta::Lines { y, .. } => -60.0 * y,
                iced::mouse::ScrollDelta::Pixels { y, .. } => -y,
            });
        }
        Message::Width(w) => state.win_w = w,
        Message::Tick => {
            // (paused: only to show a seek's first picture, at the stopped clock)
            if (!state.preview_paused || state.seek_waiting()) && state.played.is_some() {
                let at = state.played_for();
                let mut playing = false;
                for (_, p) in &mut state.players {
                    playing |= p.advance(at);
                }
                if !playing {
                    state.played = None;
                }
            }
            if state
                .marked_at
                .is_some_and(|t| t.elapsed() >= super::search::MARK)
            {
                (state.marked, state.marked_at) = (None, None);
            }
            if state.turn.as_ref().is_some_and(|t| t.done()) {
                state.turn = None;
            }
            let now = Instant::now();
            if state.panel.is_some_and(|(_, s)| !s.moving(now)) {
                state.panel = None;
            }
            if state.demo.is_some_and(|(_, s)| !s.moving(now)) {
                state.settle_demo();
            }
        }
        Message::CloseSave => {
            let saved = save(state);
            if state.writing {
                state.closing = true; // closes when the write lands
            } else {
                state.leaving = !state.dirty(); // a refused save (problems) stays open
            }
            return saved;
        }
        Message::CloseDiscard => state.leaving = true,
        Message::CloseKeep => {}
        // (the close question went with every message but Save / Discard)
        Message::Dismiss => {
            (state.resetting, state.clearing_all, state.reporting) = (false, false, false);
            state.notices_open = false;
            state.preview_max = None;
            state.pause(false);
        }
    }
    state.revalidate();
    Outcome::None
}

/// The provider (the browser's segment, or a Provider pick's API): hidden
/// fields stay valid, and the key field asks the keyring again.
fn set_provider(state: &mut State, p: Provider) {
    if p == state.draft.ai.provider {
        return;
    }
    let ai = &mut state.draft.ai;
    let default_model = crate::features::ask_ai::DEFAULT_ANTHROPIC_MODEL;
    ai.provider = p.clone();
    match p {
        // Hidden fields must stay valid: nothing half-typed blocks Save.
        Provider::Browser => {
            ai.base_url.clear();
            if ai.model.is_empty() {
                ai.model = default_model.to_string();
            }
        }
        Provider::Anthropic => {
            ai.base_url.clear();
            if ai.model.is_empty() || PRESETS.iter().any(|x| x.model == ai.model) {
                ai.model = default_model.to_string();
            }
        }
        Provider::OpenaiCompatible if ai.model == default_model => ai.model.clear(),
        Provider::OpenaiCompatible => {}
        Provider::Invalid(_) | Provider::Unreadable => {} // never offered: only a bad file has it
    }
}

/// A Provider dropdown pick: its API's provider, its server (Custom server
/// keeps a URL of your own) and its model while the field is empty or holds
/// a suggestion.
fn pick_preset(state: &mut State, p: Preset) {
    set_provider(state, p.provider());
    let ai = &mut state.draft.ai;
    if !p.custom() {
        ai.base_url = p.base_url.to_string();
    } else if Preset::of(ai) != Some(CUSTOM) {
        ai.base_url.clear();
    }
    if ai.model.is_empty() || PRESETS.iter().any(|x| x.model == ai.model) {
        ai.model = p.model.to_string();
    }
}

/// A theme card: that theme, and its mode (owner, 2026-10-28: the cards
/// decide; a config that never picked one keeps "system", following the OS).
fn pick_theme(state: &mut State, id: &str) {
    let Some(t) = THEMES.into_iter().find(|t| t.id == id) else {
        return;
    };
    let d = &mut state.draft;
    match t.light {
        true => d.appearance.light = t.id.into(),
        false => d.appearance.dark = t.id.into(),
    }
    d.theme = if t.light { Theme::Light } else { Theme::Dark };
    theme::preview(d.theme, &d.appearance);
}

/// A colour-theme card of Appearance: the pick of its own mode only; the `theme` mode stays as
/// it is (Light / Dark / System are the Mode cards' own choice).
fn pick_for_mode(state: &mut State, id: &str) {
    let Some(t) = THEMES.into_iter().find(|t| t.id == id) else {
        return;
    };
    let d = &mut state.draft;
    match t.light {
        true => d.appearance.light = t.id.into(),
        false => d.appearance.dark = t.id.into(),
    }
    theme::preview(d.theme, &d.appearance);
}

/// A Labs switch writes at once, and only itself: the saved config with this one
/// switch changed (other edits in the draft stay unsaved). A failed write changes nothing.
pub(super) fn set_lab(state: &mut State, feature: Feature, on: bool) -> Outcome {
    if state.writing {
        state.queued_labs.push((feature, on));
        return Outcome::None;
    }
    state.writing = true;
    Outcome::Write(Write {
        path: state.path.clone(),
        edit: Edit::Lab(feature, on),
    })
}

pub(super) fn save(state: &mut State) -> Outcome {
    if !state.problems.is_empty() {
        state.notice = Some(t!(win_fix_first).into());
        return Outcome::None;
    }
    // Never a dead button: with nothing to save it says so.
    if !state.dirty() {
        state.notice = Some(t!(win_nothing).into());
        return Outcome::None;
    }
    // A write is on its way: `written` saves again if the draft still differs.
    if state.writing {
        return Outcome::None;
    }
    // Only what was edited here is written, over the config as it is now.
    state.writing = true;
    Outcome::Write(Write {
        path: state.path.clone(),
        edit: Edit::Save {
            saved: Box::new(state.saved.clone()),
            draft: Box::new(state.draft.clone()),
        },
    })
}

/// A write landed: the saved config is what it returned, the draft keeps edits
/// made since; then the next waiting write, or the answer for the shell.
pub(super) fn written(state: &mut State, done: Box<Done>) -> Outcome {
    state.writing = false;
    let Done { edit, result, .. } = *done;
    let cfg = match result {
        Ok(cfg) => cfg,
        Err(e) => {
            // The failed edit stays in the draft (auto-save retries it); the switches
            // flipped meanwhile are still written.
            state.closing = false;
            state.notice = Some(crate::shared::app_language::fmt(S::win_save_failed, &[&e]));
            if state.queued_labs.is_empty() {
                return Outcome::None;
            }
            let (feature, on) = state.queued_labs.remove(0);
            return set_lab(state, feature, on);
        }
    };
    match edit {
        Edit::Save { draft, .. } => {
            state.draft = config::rebase(&cfg, &draft, &state.draft);
        }
        Edit::Lab(..) => {
            // The draft keeps its unsaved edits, on top of what is saved now.
            state.draft = config::rebase(&cfg, &state.saved, &state.draft);
            // its page goes with a Labs feature: back to Labs
            if pages::of(state.section)
                .lab
                .is_some_and(|f| !cfg.labs.has(f))
            {
                state.section = Section::General;
            }
        }
    }
    state.saved = cfg.clone();
    if !state.queued_labs.is_empty() {
        let (feature, on) = state.queued_labs.remove(0);
        return set_lab(state, feature, on);
    }
    if state.auto && state.dirty() && state.problems.is_empty() {
        return save(state); // edited while writing
    }
    state.revalidate();
    if state.closing && !state.dirty() {
        state.leaving = true;
    }
    Outcome::Saved(cfg)
}

/// The frame clock while something moves; key
/// presses only while a shortcut field is recording.
pub fn subscription(state: &State) -> Subscription<Message> {
    let clock = match state.clock() {
        Clock::Frames => motion::frames().map(|_| Message::Tick),
        Clock::Beats => motion::beats().map(|_| Message::Tick),
        Clock::None => Subscription::none(),
    };
    if state.resetting
        || state.clearing_all
        || state.asking_close
        || state.reporting
        || state.preview_max.is_some()
        || state.notices_open
    {
        let esc = event::listen_with(|event, status, _window| {
            (status == event::Status::Ignored).then(|| cancel_question(event))?
        });
        return Subscription::batch([esc, clock]);
    }
    let find = match state.search.is_some() {
        true => event::listen_with(|event, _status, _window| find_key(event, true)),
        false => event::listen_with(|event, _status, _window| find_key(event, false)),
    };
    if state.recording.is_none() {
        // (only keys nothing took: a text field keeps its Home and End)
        let page = event::listen_with(|event, status, window| {
            (status == event::Status::Ignored).then(|| page_key(event, window))?
        });
        return Subscription::batch([clock, find, page]);
    }
    let keys = event::listen_with(|event, _status, _window| {
        if let iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) = event {
            return Some(Message::Mods(m));
        }
        chord_of(event).map(Message::Key)
    });
    Subscription::batch([keys, clock])
}

/// Ctrl+K (and Ctrl+F) opens Help at its search; with something typed (`open`), the arrows move and Esc clears it.
pub(super) fn find_key(event: iced::Event, open: bool) -> Option<Message> {
    use keyboard::key::{Code, Physical};
    let iced::Event::Keyboard(keyboard::Event::KeyPressed {
        physical_key: Physical::Code(code),
        modifiers,
        ..
    }) = event
    else {
        return None;
    };
    let bare = modifiers.is_empty();
    match code {
        Code::KeyK | Code::KeyF
            if modifiers.control() && !modifiers.alt() && !modifiers.shift() =>
        {
            Some(Message::SearchOpen)
        }
        Code::ArrowDown if open && bare => Some(Message::SearchMove(1)),
        Code::ArrowUp if open && bare => Some(Message::SearchMove(-1)),
        Code::Escape if open && bare => Some(Message::SearchClose),
        _ => None,
    }
}

/// Page Up / Down, Home and End scroll the page (iced's scroll areas take no keys).
pub(super) fn page_key(event: iced::Event, window: iced::window::Id) -> Option<Message> {
    use keyboard::key::Named;
    let iced::Event::Keyboard(keyboard::Event::KeyPressed {
        key: keyboard::Key::Named(key),
        modifiers,
        ..
    }) = event
    else {
        return None;
    };
    let views = match key {
        Named::PageDown => 1.0,
        Named::PageUp => -1.0,
        Named::End => f32::INFINITY,
        Named::Home => f32::NEG_INFINITY,
        _ => return None,
    };
    modifiers
        .is_empty()
        .then_some(Message::PageKey(window, views))
}

/// Esc while a question asks (Reset shortcuts, Clear all, closing): cancel it.
pub(super) fn cancel_question(event: iced::Event) -> Option<Message> {
    let chord = chord_of(event)?;
    (chord.bare() && chord.key == "Escape").then_some(Message::Dismiss)
}

/// Ctrl+C with the Report a problem dialog open (nothing in it took the key):
/// its Copy diagnostics button. Copy is the button or Ctrl+C (owner, 2026-11-03).
pub fn copy_key(state: &State) -> Option<Message> {
    (state.reporting && state.recording.is_none()).then_some(Message::CopyDiagnostics)
}

/// The chord a key event records: a key going down, and Print Screen going
/// up: Windows sends no key-down for it (alone or with Alt / Ctrl), only its
/// key-up, so Print Screen and Alt+Print Screen could never be recorded.
pub(crate) fn chord_of(event: iced::Event) -> Option<Chord> {
    use keyboard::key::{Code, Physical};
    match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            physical_key,
            modifiers,
            ..
        }) => Chord::from_iced(physical_key, modifiers),
        iced::Event::Keyboard(keyboard::Event::KeyReleased {
            physical_key: physical @ Physical::Code(Code::PrintScreen),
            modifiers,
            ..
        }) => Chord::from_iced(physical, modifiers),
        _ => None,
    }
}

/// Timer cadence requested by Settings in subscription().
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Clock {
    Frames,
    Beats,
    None,
}

impl State {
    /// Which timer subscription Settings needs right now: full frame rate while animating,
    /// slow beats for the sign-in countdown under reduced motion, or none when still.
    pub(super) fn clock(&self) -> Clock {
        if self.animating() {
            Clock::Frames
        } else if self.sign_in.is_some() {
            Clock::Beats
        } else {
            Clock::None
        }
    }

    /// This page shows (tests).
    #[cfg(test)]
    pub fn shows(&self, page: Section) -> bool {
        self.section == page
    }

    /// `was`: how the window looked just before the next message.
    pub fn looked(&mut self, was: iced::window::Screenshot) {
        // (another scale meanwhile: a picture of a window that is gone)
        self.was = (was.scale_factor == self.scale).then_some(was);
    }

    /// `msg` turns to another page, or to another option of the page's tabs.
    pub fn turns(&self, msg: &Message) -> bool {
        match msg {
            Message::Section(s) => *s != self.section,
            Message::LookTab(t) => *t != self.look_tab,
            Message::CaptureTab(t) => *t != self.capture_tab,
            Message::HelpTask(i) => *i != self.help_task,
            // (only what the AI page's tabs send)
            Message::Provider(p) => *p != self.draft.ai.provider,
            Message::Preset(p) => Some(*p) != Preset::of(&self.draft.ai),
            _ => false,
        }
    }

    /// The panel under the title bar's icons, one at a time.
    fn panel_open(&self) -> Option<Panel> {
        match (self.notices_open, self.reporting) {
            (true, _) => Some(Panel::Notices),
            (_, true) => Some(Panel::Report),
            _ => None,
        }
    }

    /// The panel `was` open before the last message: another one opens, or it closes.
    fn move_panel(&mut self, was: Option<Panel>) {
        let (is, now) = (self.panel_open(), Instant::now());
        if is == was || motion::reduced() {
            return;
        }
        self.panel = match (is, was, self.panel) {
            // (turned while it moved: on from where it is)
            (Some(p), None, Some((q, mut shown))) if p == q => {
                shown.open(now);
                Some((p, shown))
            }
            (None, Some(p), Some((q, mut shown))) if p == q => {
                shown.close(now);
                Some((p, shown))
            }
            (Some(p), ..) => Some((p, Shown::opening(motion::DROP, now))),
            (None, Some(p), _) => Some((p, Shown::closing(motion::DROP, now))),
            (None, None, _) => None,
        };
    }

    /// The panel to draw, and how open it is (1: at rest, open).
    pub(super) fn panel(&self) -> Option<(Panel, f32)> {
        match (self.panel, self.panel_open()) {
            (Some((p, shown)), open) if open.is_none_or(|o| o == p) => {
                Some((p, shown.at(Instant::now())))
            }
            (_, open) => open.map(|p| (p, 1.0)),
        }
    }

    /// Any motion of the panel over (the tests' windows at rest).
    #[cfg(test)]
    pub(super) fn settle_panel(&mut self) {
        self.panel = None;
    }

    fn turn_to(&mut self, after: bool, tab: bool) {
        self.turn = Some(page_turn::Turn::new(after, self.was.take()));
        self.turn_tab = tab;
    }

    /// The turn under way of the page, or of what stands under its tabs.
    pub(super) fn turning(&self, tab: bool) -> Option<page_turn::Turn> {
        self.turn.clone().filter(|_| self.turn_tab == tab)
    }

    /// Something moves by the clock: a glide, a preview.
    pub fn animating(&self) -> bool {
        self.turn.is_some()
            || self.panel.is_some()
            || self.demo.is_some()
            || (self.played.is_some() && !self.preview_paused)
            || self.seek_waiting()
            || self.marked_at.is_some()
            || (self.sign_in.is_some() && !motion::reduced())
    }

    /// The demo `key` opens or closes from where it is (`was` open): a Replay moves nothing.
    fn turn_demo(&mut self, key: &'static str, was: bool, show: bool) {
        if was == show {
            return;
        }
        motion::refresh();
        if motion::reduced() {
            self.demo = None;
            return;
        }
        let now = Instant::now();
        match &mut self.demo {
            Some((k, s)) if *k == key && show => s.open(now),
            Some((k, s)) if *k == key => s.close(now),
            _ => {
                let shown = match show {
                    true => Shown::opening(motion::FOLD, now),
                    false => Shown::closing(motion::FOLD, now),
                };
                self.demo = Some((key, shown));
            }
        }
    }

    /// The demo is where it was going: a closed one's pictures are freed.
    pub(super) fn settle_demo(&mut self) {
        if let Some((key, _)) = self.demo.take()
            && !self.opened.contains(&key)
        {
            self.players.retain(|(k, _)| *k != key);
            if !self.players.iter().any(|(_, p)| p.playing()) {
                self.played = None; // (its clock stops with it)
            }
        }
    }

    /// How open the demo is that moves now (1: none does).
    pub(super) fn demo_open(&self) -> f32 {
        (self.demo).map_or(1.0, |(_, s)| s.at(Instant::now()))
    }

    /// Tests and timing: the motions under way began `ms` ago.
    #[cfg(test)]
    pub fn age(&mut self, ms: u64) {
        let then = Instant::now() - Duration::from_millis(ms);
        if let Some(t) = &self.turn {
            t.age(ms);
        }
        if let Some((panel, shown)) = self.panel {
            let shown = match shown.is_open() {
                true => Shown::opening(motion::DROP, then),
                false => Shown::closing(motion::DROP, then),
            };
            self.panel = Some((panel, shown));
        }
        if let Some((key, _)) = self.demo {
            let shown = match self.opened.contains(&key) {
                true => Shown::opening(motion::FOLD, then),
                false => Shown::closing(motion::FOLD, then),
            };
            self.demo = Some((key, shown));
        }
    }

    /// The page's previews playing `clips` (as if downloaded), as if they
    /// began `ago` (each showing the frame due by then).
    #[cfg(test)]
    pub fn play_clip(&mut self, clips: &[&'static [u8]], ago: std::time::Duration) {
        use previews::player::{Clip, Player};
        let still = motion::reduced();
        let keys: Vec<_> = previews::on(self, self.section).map(|h| h.key).collect();
        self.opened.clone_from(&keys);
        let files: Vec<_> = clips.iter().map(|b| Clip::Bytes(b)).collect();
        self.players = (keys.into_iter())
            .filter_map(|k| {
                let p = Player::new(vec!["ai-chat"], files.clone(), !still, self.stage.clone());
                Some((k, p?))
            })
            .collect();
        for (_, p) in &mut self.players {
            p.catch_up(ago);
        }
        let plays = self.players.iter().any(|(_, p)| p.playing());
        self.played = plays.then(|| Instant::now() - ago);
    }

    /// The page's clock now: a paused one stands where the pause began.
    fn played_for(&self) -> Duration {
        match (self.played, self.pause_since) {
            (Some(t), Some(since)) => since.saturating_duration_since(t),
            (Some(t), None) => t.elapsed(),
            (None, _) => Duration::ZERO,
        }
    }

    /// Paused, with a seek whose picture has not come yet.
    fn seek_waiting(&self) -> bool {
        self.preview_paused
            && self.played.is_some()
            && self.players.iter().any(|(_, p)| p.awaiting())
    }

    /// Pauses the previews' clock (no frame ticks, no decoding ahead) or lets it go on from the
    /// same frame: the time paused is taken off the clock.
    pub(super) fn pause(&mut self, on: bool) {
        if on == self.preview_paused {
            return;
        }
        self.preview_paused = on;
        match (on, self.pause_since.take()) {
            (true, _) => self.pause_since = Some(Instant::now()),
            (false, Some(since)) => {
                if let Some(t) = &mut self.played {
                    *t += since.elapsed();
                }
            }
            (false, None) => {}
        }
    }

    /// A setting changed which clip a preview plays (the AI provider): play
    /// the page's clips again from the start.
    fn refresh_clips(&mut self) {
        let stale = previews::clips(self, self.section)
            .any(|(k, list)| (self.players.iter()).any(|(pk, p)| *pk == k && !p.plays(&list)));
        if stale {
            self.play();
        }
    }

    /// The page's previews from the start: each its still, then, when its
    /// clips are on disk, the clips (reduced motion: the still only). Nothing
    /// is downloaded here: only "Play preview" does (`Message::Fetch`).
    fn play(&mut self) {
        use previews::player::{Clip, Player};
        // The OS setting is read on the first overlay / window fade; Settings can open first.
        motion::refresh();
        let moving = !motion::reduced();
        self.players = previews::clips(self, self.section)
            .filter_map(|(key, names)| {
                let files = previews::online::files(&names)?;
                let files = (files.into_iter()).map(|(p, f)| Clip::Disk(p, f)).collect();
                Some((key, Player::new(names, files, moving, self.stage.clone())?))
            })
            .collect();
        // tests: each still is there at once (golden images)
        #[cfg(test)]
        for (_, p) in &mut self.players {
            p.catch_up(std::time::Duration::ZERO);
        }
        let plays = self.players.iter().any(|(_, p)| p.playing());
        self.played = plays.then(Instant::now);
    }
}

#[cfg(target_os = "linux")]
fn linux_wayland() -> bool {
    crate::shared::platform::sys::session::wayland_session()
}

#[cfg(not(target_os = "linux"))]
fn linux_wayland() -> bool {
    false
}

/// Download preview `key`'s clips (only pinned ones, one download at a time per preview).
fn start_fetch(state: &mut State, key: &'static str) -> Outcome {
    let names = (previews::clips(state, state.section))
        .find(|(k, _)| *k == key)
        .map(|(_, names)| names);
    let pinned = |n: &Vec<_>| previews::online::files(n).is_some();
    match names.filter(|n| pinned(n) && !state.fetching.contains(&key)) {
        Some(names) => {
            state.fetching.push(key);
            state.failed.retain(|k| *k != key);
            Outcome::Fetch(key, names)
        }
        None => Outcome::None,
    }
}
