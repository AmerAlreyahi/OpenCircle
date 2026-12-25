//! Onboarding's state and logic (`State`, `update`, the `STEPS` list) and its
//! shell: the header, the step track (its thumb glides; the step itself switches at once: its rise redrew the whole window each frame on the CPU renderer, it returns with the GPU renderer),
//! the step and the footer (Back, Skip on the AI step, Next or Finish).
//!
//! ```ignore
//! let mut state = onboarding::State::open();           // loads the config, real keyring
//! // window size: onboarding::WINDOW_SIZE (fixed: every step fits, nothing scrolls)
//! // update: if let onboarding::Outcome::Finished(cfg) = onboarding::update(&mut state, msg) { ...close, start... }
//! // view: onboarding::view(&state)
//! ```
use crate::shared::app_language::{S, fmt, tr};
use crate::t;
use std::fmt;
use std::path::PathBuf;

use iced::widget::{Space, column, container};
use iced::{Center, Element, Fill, Padding, Size, Subscription};

use super::steps;
use super::steps::screenshots::{Access, ask};
use crate::features::settings::{self, KeyJob};
use crate::features::translate::screens::language_picker::{self as picker, Picker, Side};
use crate::shared::config::{AiConfig, Config, Engine};
use crate::shared::kit::button::{Kind, button, label};
use crate::shared::kit::divider::divider;
use crate::shared::kit::header::{Caption, regular};
use crate::shared::kit::segmented::spread;
use crate::shared::kit::surface::{Material, surface};
use crate::shared::kit::text::error;
use crate::shared::kit::tokens::{Role, space};
use crate::shared::secrets::{KeyStore, Keyring};

/// The design's fixed size, the same for every step.
pub const WINDOW_SIZE: Size = Size::new(680.0, 525.0);

/// The window's 1 px rim.
const RIM: f32 = 1.0;
/// Round the track, step and footer (`px-5 pt-2 pb-4`), and between them (`gap-3.5`).
const PAD: Padding = Padding {
    top: 8.0,
    right: 20.0,
    bottom: 16.0,
    left: 20.0,
};
const GAP: f32 = 14.0;
/// Over the footer's buttons, under its hairline (`pt-2.5`).
const FOOTER_TOP: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// What text is translated into (and, later, the app language).
    Language,
    Welcome,
    /// The user's own shortcuts, ticked when pressed.
    Try,
    /// Wayland only: the desktop's screenshot permission, asked while we have the focus.
    Screenshots,
    Ai,
    Look,
    Done,
}

/// One step: its track label, its view, and whether only Wayland shows it.
pub struct Page {
    pub id: Step,
    pub label: S,
    pub wayland: bool,
    pub view: for<'a> fn(&'a State) -> Element<'a, Message>,
}

const fn page(id: Step, label: S, view: for<'a> fn(&'a State) -> Element<'a, Message>) -> Page {
    Page {
        id,
        label,
        wayland: false,
        view,
    }
}

/// In the design's order. A new step = one entry here + one view file.
pub const STEPS: [Page; 7] = [
    page(Step::Language, S::o_s_language, steps::language::view),
    page(Step::Welcome, S::o_s_welcome, steps::welcome::view),
    page(Step::Try, S::o_s_try, steps::try_it::view),
    Page {
        wayland: true,
        ..page(Step::Screenshots, S::o_s_shots, steps::screenshots::view)
    },
    page(Step::Ai, S::o_s_ai, steps::ai::view),
    page(Step::Look, S::o_s_look, steps::look::view),
    page(Step::Done, S::o_s_done, steps::done::view),
];

/// One row of the Try it step: what it is called and says.
pub struct TryRow {
    pub title: S,
    pub desc: S,
}

/// Circle to Search, Snip, Translate (`State::try_key` finds each one's key).
pub const TRY_ROWS: [TryRow; 3] = [
    TryRow {
        title: S::k_open,
        desc: S::o_try_circle_d,
    },
    TryRow {
        title: S::nav_snip,
        desc: S::o_try_snip_d,
    },
    TryRow {
        title: S::nav_translate,
        desc: S::o_try_translate_d,
    },
];

/// The same keys, whatever their case or order ("alt+a" = "Alt+A").
fn same_keys(a: &str, b: &str) -> bool {
    let parts = |s: &str| {
        let mut v: Vec<String> = s.split('+').map(str::to_lowercase).collect();
        v.sort();
        v
    };
    !a.is_empty() && parts(a) == parts(b)
}

pub struct State {
    /// The Settings state whose rows the steps show: its draft is what Finish writes.
    pub(super) settings: settings::State,
    pub(super) step: Step,
    /// The AI settings as loaded (Skip puts them back).
    base_ai: AiConfig,
    /// The config as loaded, before onboarding's own presets: Finish writes what differs.
    opened: Box<Config>,
    /// `None` = the real config path.
    path: Option<PathBuf>,
    /// Wayland: the Screenshots step is shown.
    pub(super) wayland: bool,
    pub(super) access: Access,
    /// The Language step's list (always open on the target side), for the card chosen.
    pub(super) picker: Picker,
    /// The Language step's cards: `true` = "Translate into" is chosen, else "Your language".
    pub(super) into: bool,
    /// "Translate into" has a pick of its own: "Your language" no longer moves it.
    own_target: bool,
    pub(super) error: Option<String>,
    /// The Try it rows whose key was pressed.
    tried: [bool; 3],
    /// The track's labels, numbered ("1. Welcome"), in the app's language.
    labels: Vec<(Step, String)>,
}

impl fmt::Debug for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("onboarding::State")
            .field("step", &self.step)
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    /// A pill of the step track.
    Go(Step),
    Next,
    Back,
    /// "Skip" on the AI step: the AI settings stay as they were.
    Skip,
    Finish,
    /// The Allow button.
    Allow,
    /// The desktop's answer to the screenshot request.
    Allowed(Result<(), crate::shared::platform::capture::CaptureError>),
    /// The Language step's list.
    Language(picker::Msg),
    /// The Language step's card ("Translate into", else "Your language"): the list is its.
    Into(bool),
    /// A key pressed on the Try it step.
    Pressed(settings::Chord),
    /// A Settings row (the same messages as in Settings).
    Settings(settings::Message),
    /// The header: drag, minimise, close (the shell does them).
    Caption(Caption),
}

// One short-lived value per message: a boxed Config would buy nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    None,
    /// The config was written (from, to); close the window and carry on.
    Finished(Config, Config),
    /// Send one screenshot request now (this window has the focus); answer with
    /// `Message::Allowed`.
    AskScreenshot,
}

impl State {
    /// The real config file and the real keyring. Google AI Mode is preselected.
    pub fn open() -> Self {
        let (config, _warnings) = Config::load();
        #[cfg(target_os = "linux")]
        let wayland = crate::shared::platform::sys::session::wayland_session();
        #[cfg(not(target_os = "linux"))]
        let wayland = false;
        Self::new(config, None, Box::new(Keyring)).on_wayland(wayland)
    }

    /// Updates and starting with the OS are pre-set on (owner: opt-in asked
    /// on first run, pre-set on).
    pub fn new(mut base: Config, path: Option<PathBuf>, store: Box<dyn KeyStore>) -> Self {
        let opened = Box::new(base.clone());
        base.update.auto.get_or_insert(true);
        base.general.autostart = true;
        // the app language is the one shown preselected, unless picked before
        if base.general.language.is_empty() {
            base.general.language = base.translate.target.clone();
        }
        let base_ai = base.ai.clone();
        let offline = base.translate.engine == Engine::Offline;
        let own_target = base.general.language != base.translate.target;
        let mut picker = Picker::new(&base.translate.source, &base.general.language, offline);
        picker.saves_recent = false;
        picker.endonyms = true;
        picker.update(picker::Msg::Open(Side::Target));
        let mut s = State {
            settings: settings::State::new(base, Vec::new(), path.clone(), store),
            step: Step::Language,
            base_ai,
            opened,
            path,
            wayland: false,
            access: Access::Unasked,
            picker,
            into: false,
            own_target,
            error: None,
            tried: [false; 3],
            labels: Vec::new(),
        };
        s.number();
        s
    }

    pub(super) fn on_wayland(mut self, wayland: bool) -> Self {
        self.wayland = wayland;
        self.number();
        self
    }

    fn number(&mut self) {
        self.labels = (self.steps().enumerate())
            .map(|(i, p)| (p.id, fmt(S::o_step, &[&(i + 1), &tr(p.label)])))
            .collect();
    }

    /// The keyring calls the last message started: the shell runs them off the UI
    /// thread and sends each answer back as `Message::Settings(ApiKey(Done))`.
    pub fn take_key_jobs(&mut self) -> Vec<KeyJob> {
        let jobs = self.settings.take_key_jobs();
        jobs.into_iter().map(|(_, job)| job).collect()
    }

    pub(super) fn steps(&self) -> impl Iterator<Item = &'static Page> {
        let wayland = self.wayland;
        STEPS.iter().filter(move |p| wayland || !p.wayland)
    }

    /// The key of Try it's row `i`, as the draft config has it ("" = not bound).
    pub(super) fn try_key(&self, i: usize) -> String {
        use crate::shared::platform::hotkey::QuickId;
        let c = self.settings.draft();
        let quick = |id: QuickId| {
            (c.quick_actions.iter())
                .find(|q| q.action == id && !q.live)
                .map(|q| q.shortcut.clone())
                .unwrap_or_default()
        };
        match i {
            0 => c.shortcut.clone(),
            1 => quick(QuickId::Snip),
            _ => quick(QuickId::Translate),
        }
    }

    pub(super) fn tried(&self, i: usize) -> bool {
        self.tried[i]
    }

    /// The Try it step is showing: the global shortcuts are held off so the
    /// keys reach this window and nothing opens.
    pub fn trying(&self) -> bool {
        self.step == Step::Try
    }

    #[cfg(test)]
    pub fn step(&self) -> Step {
        self.step
    }

    /// The config Finish writes.
    pub fn config(&self) -> &Config {
        self.settings.draft()
    }

    fn at(&self) -> usize {
        self.steps().position(|p| p.id == self.step).unwrap_or(0)
    }

    fn go(&mut self, by: isize) {
        let shown: Vec<Step> = self.steps().map(|p| p.id).collect();
        let i = (self.at() as isize + by).clamp(0, shown.len() as isize - 1);
        self.go_to(shown[i as usize]);
    }

    fn go_to(&mut self, step: Step) {
        if step != self.step {
            self.step = step;
        }
    }
}

pub fn update(state: &mut State, message: Message) -> Outcome {
    if !matches!(message, Message::Settings(settings::Message::Tick)) {
        state.error = None;
    }
    match message {
        Message::Go(step) => state.go_to(step),
        Message::Next => state.go(1),
        Message::Back => state.go(-1),
        Message::Skip => {
            state.settings.set_ai(state.base_ai.clone());
            state.go(1);
        }
        // Settings with auto-save off: its rows edit the draft only.
        Message::Settings(m) => {
            let _ = settings::update(&mut state.settings, m);
        }
        // Tab would open the source list: there is none here
        Message::Language(picker::Msg::Key(picker::Nav::Tab)) => {}
        Message::Language(m) => {
            if state.picker.update(m) {
                let code = state.picker.target.clone();
                if state.into {
                    state.own_target = true;
                    state.settings.set_target(&code);
                } else {
                    state.settings.set_language(&code);
                    if !state.own_target {
                        state.settings.set_target(&code);
                    }
                    // the pick may be the app's language: the track speaks it
                    state.number();
                }
            }
            // a pick closes the list: this step always shows it
            if !state.picker.is_open() {
                state.picker.update(picker::Msg::Open(Side::Target));
            }
        }
        Message::Into(into) => {
            let d = state.settings.draft();
            let now = match into {
                true => d.translate.target.clone(),
                false => d.general.language.clone(),
            };
            state.into = into;
            state.picker.target = now;
            state.picker.close();
            state.picker.update(picker::Msg::Open(Side::Target));
        }
        Message::Pressed(chord) => {
            if let Some(key) = chord.shortcut().filter(|_| state.trying()) {
                for i in 0..state.tried.len() {
                    if same_keys(&key, &state.try_key(i)) {
                        state.tried[i] = true;
                    }
                }
            }
        }
        Message::Caption(_) => {}
        Message::Finish => return finish(state),
        Message::Allow | Message::Allowed(_) => return ask(&mut state.access, message),
    }
    Outcome::None
}

fn finish(state: &mut State) -> Outcome {
    if let Some(p) = state.settings.problems().first() {
        state.error = Some(fmt(S::o_fix_first, &[&p.words()]));
        return Outcome::None;
    }
    // only what onboarding changed, laid on the file as it is now: anything written since it
    // opened (a hint seen, the bar's place) stays; first run is over
    let (opened, config) = (&state.opened, state.config());
    let mut before = Config::default();
    let written = crate::shared::config::update_at(state.path.as_deref(), |c| {
        before = c.clone();
        *c = crate::shared::config::rebase(c, opened, config);
        c.general.onboarding_pending = false;
    });
    match written {
        Ok(written) => Outcome::Finished(before, written),
        Err(e) => {
            state.error = Some(fmt(S::o_save_failed, &[&e]));

            Outcome::None
        }
    }
}

/// The page's keys and Settings' own clock (the track's thumb glides by itself).
pub fn subscription(state: &State) -> Subscription<Message> {
    // Try it: the keys pressed in this window
    let keys = match state.trying() {
        true => {
            iced::event::listen_with(|event, _, _| settings::chord_of(event).map(Message::Pressed))
        }
        false => Subscription::none(),
    };
    Subscription::batch([
        keys,
        settings::subscription(&state.settings).map(Message::Settings),
    ])
}

/// The step tabs' track: the window across, less its rim and padding.
pub(super) fn tabs_width() -> f32 {
    WINDOW_SIZE.width - 2.0 * RIM - PAD.left - PAD.right
}

#[cfg(test)]
impl State {
    /// The tabs' labels as drawn ("1. Welcome").
    pub(super) fn tab_labels(&self) -> Vec<&str> {
        self.labels.iter().map(|(_, l)| l.as_str()).collect()
    }
}

pub fn view(state: &State) -> Element<'_, Message> {
    // the whole window in the app's language and direction
    let _dir = crate::shared::kit::dir::scope(crate::shared::app_language::rtl());
    let logo = crate::shared::kit::logo::logo(16);
    let header = regular(logo, t!(o_title), Space::new(), None, Message::Caption);
    let options: Vec<(Step, &str)> = (state.labels.iter())
        .map(|(s, l)| (*s, l.as_str()))
        .collect();
    let across = tabs_width();
    let track = spread(across, &options, state.step, Message::Go);
    let page = STEPS
        .iter()
        .find(|p| p.id == state.step)
        .expect("every step has a page");
    // fixed size, nothing scrolls: the design's `overflow-hidden`
    let body = container(column![(page.view)(state)])
        .height(Fill)
        .clip(true);
    let content = column![track, body, footer(state)]
        .spacing(GAP)
        .padding(PAD)
        .height(Fill);
    surface(Material::Window, 0.0, column![header, content])
        .padding(RIM)
        .width(Fill)
        .height(Fill)
        .into()
}

/// Back (off on the first step), what went wrong, then Skip (the AI step)
/// and Next, or Finish on the last step.
fn footer(state: &State) -> Element<'_, Message> {
    let first = state.at() == 0;
    let last = state.at() + 1 == state.steps().count();
    let back = button(
        label(t!(o_back_arrow)),
        Kind::Elevated,
        (!first).then_some(Message::Back),
    );
    // in reading order (Back at the right in Arabic, Next at the left)
    let mut line = vec![back];
    if let Some(e) = &state.error {
        line.push(error(Role::ROW_DESC, e.as_str()).into());
    }
    line.push(Space::new().width(Fill).into());
    if state.step == Step::Ai {
        line.push(button(label(t!(o_skip)), Kind::Quiet, Some(Message::Skip)));
    }
    line.push(match last {
        true => button(label(t!(o_finish)), Kind::Elevated, Some(Message::Finish)),
        false => button(label(t!(o_next_arrow)), Kind::Elevated, Some(Message::Next)),
    });
    let line = crate::shared::kit::dir::row(line)
        .spacing(space::GAP)
        .align_y(Center);

    column![divider(), Space::new().height(FOOTER_TOP), line].into()
}
