//! Translate in place (DESIGN.md "Full-screen translate"): the frozen frame, or
//! the selection in it, is translated on a thread (`translate::pipeline`) and
//! swapped in where it was, top first as the blocks are ready (#27).
//! The Original button shows the page as it was. Click a translated block = its word card, whose
//! Explain (an explicit click) asks the AI; `A` continues as an Ask AI chat.
use std::sync::Arc;

use iced::widget::{image, markdown};
use iced::{Point, Rectangle, Size, Task, task};

use crate::app::background::background;
use crate::features::ask_ai::AiError;
use crate::features::ask_ai::ask::{self, Chat, Status};

use crate::features::circle::actions;
use crate::features::text_reading::TextBlock;
use crate::features::text_reading::models;
use crate::features::text_reading::screens::model_download::{self, Fetching, Which};
use crate::features::translate::mt::Pair;
use crate::features::translate::pipeline::{self, Cache, Deps, Error, Translation};
use crate::features::translate::screens::language_picker::{self as picker, Picker};
use crate::shared::app_language::{S, fmt};
use crate::shared::kit::panel_frame as card;
use crate::shared::picture::{self, Crop};
use crate::t;

/// Context around a block in the image the word card sends (physical px).
const CONTEXT: u32 = 8;

#[derive(Debug, Clone)]
pub enum Msg {
    /// The error card's Show / Hide details.
    ErrorDetails,
    /// The user agreed to the OCR (or offline translation) download.
    Download,
    /// Translation will be offline and this pair's models are missing
    /// (bytes): ask.
    Offline(&'static Pair, u64),
    /// The language picker; a new source or target translates again.
    Picker(picker::Msg),
    /// The glossary button's list; another glossary translates again.
    Glossary(glossary::GlossaryMsg),
    /// The word card's Add to glossary (or its key, G), and its form.
    AddStart,
    /// A dotted name of the card's original clicked: the form for that name.
    AddFor(String),
    Add(glossary::AddMsg),
    /// Declined the download, or closed an error: the overlay closes.
    Close,
    /// The pill's Original button (F7): the original page while it is on, the translation again
    /// when pressed again. Esc still ends the translation; Alt never peeks.
    Original,
    /// The pill's Snip button: Snip takes the page as translated (the App
    /// does what Alt+A does).
    Snip,
    /// The pill's "Whole screen" next to words translated in place: translate
    /// the whole screen instead (the App does what the bar's Translate does).
    WholeScreen,
    /// Model download, 0..=1.
    Progress(f32),
    /// The download failed (why).
    DownloadFailed(String),
    /// The models are in place; translating now.
    Translating,
    /// What is translated so far (the rest still shows the original).
    Partial(Part),
    Done(Result<Shown, Problem>),
    /// The word card's Explain (or its key, E).
    Explain,
    Delta(String),
    Explained(Result<(), AiError>),
    /// The error card's Show / Hide details.
    Details,
    /// A click in the explanation: a link, or a code block's Copy.
    Answer(crate::shared::kit::markdown::Act),
    /// The word card's Ask AI (or `A`): continue as a chat.
    Ask,
    /// The AI is not set up: open Settings.
    OpenSettings,
    /// The failure card's Try again / Repair model (`Problem::redo`).
    Redo,
    /// Repair model's files are checked and the bad ones removed.
    Repaired,
    /// Get the pair of the lines kept in their own language (`Offer`).
    GetHeld,
    /// "N parts not translated · Retry": translate again (the parts that
    /// came back are cached; only the lost ones are sent).
    Retry,
    /// The page read as noise: offer the readers for other scripts (bytes).
    Readers(u64, String),
    /// The card's frame (`kit::panel_frame`): the App moves, resizes and
    /// closes it, as for the other result cards.
    Card(card::Event),
    /// The used pairs' model update (`mt::update`), 0..=1 ...
    ModelUpdate(f32),
    /// ... and whether it finished.
    ModelUpdated(bool),
}

/// What is translated so far: just the translated area, drawn over the frozen
/// frame at `area` (frame px: x0, y0, x1, y1). Never a copy of the whole frame
/// per partial (8 MB at 1080p, up to every 300 ms: audit 12).
#[derive(Debug, Clone)]
pub struct Part {
    image: image::Handle,
    area: [u32; 4],
}

/// The translated frame and its blocks (frame pixels).
#[derive(Debug, Clone)]
pub struct Shown {
    image: image::Handle,
    blocks: Vec<Translation>,
    /// Lines certainly in another language whose pair isn't here, kept as
    /// they were: offered quietly in the pill, never waited for.
    offer: Option<Box<Offer>>,
    /// The pairs it used whose decoder is still the older v1 one: updated
    /// now, in the background (`Session::update_models`).
    outdated: Box<[&'static Pair]>,
    /// "N parts not translated": parts an AI (or online) call lost, kept as
    /// they were; the pill offers Retry (#90).
    failed: u32,
    /// Online didn't answer and this PC translated: said quietly.
    local: bool,
}

#[derive(Debug, Clone)]
pub struct Offer {
    pair: &'static Pair,
    /// The kept lines as sent (`Real::held`).
    lines: Vec<String>,
    /// "Spanish text found", "Get Spanish → Arabic".
    found: String,
    get: String,
}

impl Offer {
    fn new((pair, lines): (&'static Pair, Vec<String>), source: &str, target: &str) -> Offer {
        // "Chinese (Simplified)" -> "Chinese", as in the pill's chips: one line beside it
        let name = |code| {
            let full = crate::shared::app_language::name_in_sentence(code).to_string();
            full.split(" (").next().unwrap_or_default().to_string()
        };
        Offer {
            pair,
            lines,
            found: fmt(S::tp_found, &[&name(source)]),
            get: fmt(S::tp_get, &[&name(source), &name(target)]),
        }
    }
}

/// Why nothing was translated. The original frame stays as it was.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub message: String,
    /// The AI is not set up (no key, provider, model): offer Settings.
    pub setup: bool,
    /// A local model failed (W116): the card's one fix.
    pub redo: Option<Redo>,
    /// Nothing went wrong (the text is in the target language already): one quiet
    /// line beside the pill, never the error card.
    pub note: bool,
}

/// The fix a failed local model's card offers.
#[derive(Debug, Clone, PartialEq)]
pub enum Redo {
    /// Try again: its files are fine.
    Again,
    /// Repair model: this pair's (source, target) files fail their sha256.
    Repair(&'static str, &'static str),
}

/// What stops a session that has no card (`Session::stuck`).
#[derive(Debug, Clone, PartialEq)]
pub enum Stuck {
    Models,
    Failed(String),
    /// Nothing to do (`Problem::note`): the text is in the target language already.
    Note(String),
}

#[derive(Debug)]
enum Phase {
    /// No OCR models for the source yet: ask first (the download
    /// card). `Some`: an offline pair's models (and OCR's, if missing)
    /// instead, with the bytes to download.
    Consent(Option<(&'static Pair, u64)>),
    Downloading(f32),
    /// The download stopped (why); the card offers it again.
    DownloadFailed(String),
    Translating,
    Shown(Shown),
    Failed(Problem),
}

pub struct Session {
    /// The error card's details are open (the failure card and the download card).
    details: bool,
    /// The original frame (shared bytes, never copied whole here).
    frame: image::Handle,
    /// What is translated, frame pixels: x0, y0, x1, y1 (ends exclusive).
    area: [u32; 4],
    /// The whole frame was asked for (no selection to outline).
    whole: bool,
    /// Selected words only (W112): their lines (frame pixels) are translated and drawn over
    /// the original, nothing else is read.
    only: Option<Vec<TextBlock>>,
    phase: Phase,
    /// The Original button is on: the page shows as it was (F7).
    original: bool,
    card: Option<Card>,
    cache: Arc<Cache>,
    /// The download / translation; dropping it stops the thread's messages.
    work: Option<task::Handle>,
    /// The offline pair the user was asked for (and agreed to download).
    offline: Option<&'static Pair>,
    /// Source → target (the config's at first).
    picker: Picker,
    /// The monitor's scale (`Real::scale`).
    scale: f32,
    /// While translating: what is translated so far.
    partial: Option<Part>,
    /// The OCR download asked for is the readers for other scripts (bytes).
    readers: Option<(u64, String)>,
    /// The glossary button and its list.
    glossary: glossary::Menu,
    /// What the last "Add to glossary" saved, a quiet tag beside the pill.
    tag: Option<String>,
    /// Snip's own shortcut, for its button's tooltip.
    snip_keys: String,
    /// The used pairs' model update: its bytes and share so far; `None` =
    /// none running. Its thread goes on when the overlay closes.
    updating: Option<(u64, f32)>,
    update_work: Option<task::Handle>,
    /// The update stopped (offline): said once per run of the app.
    update_paused: bool,
}

/// An update that stopped was said (`tp_update_paused`) in this run.
static PAUSE_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The card of one clicked block.
struct Card {
    block: Translation,
    /// The block (with a little context) from the original frame: what Explain sends.
    crop: Arc<Crop>,
    chat: Chat,
    /// The AI's explanation parsed as Markdown (it shares the chat's system
    /// prompt, which allows it).
    answer: markdown::Content,
    work: Option<task::Handle>,
    /// The target language is right-to-left: the answer is right-aligned.
    rtl: bool,
    /// Its heading: "translation · original".
    title: String,
    /// Its error card shows the whole detail.
    details: bool,
    /// The Add to glossary form is open.
    add: Option<glossary::AddForm>,
}

impl Session {
    /// Translates `area` of `frame` from the configured source into the
    /// configured target. Asks first for what is missing: the OCR models
    /// (`models` = present), or, when translation will be offline, its
    /// models with OCR's in one download. The whole frame is all of it
    /// (full screen means the full screen; only live reads the window),
    /// but the OS taskbar (`taskbar` frame px under the monitor's work area)
    /// is the desktop's chrome: its clock was translated ("PM" -> "مساءً").
    // ponytail: a bottom taskbar only (`screen::bottom_inset`); a side or top one,
    // or GNOME's top bar (Wayland tells no work area), is still read.
    pub fn start(
        frame: image::Handle,
        area: [u32; 4],
        scale: f32,
        cache: Arc<Cache>,
        models: bool,
        taskbar: u32,
    ) -> (Session, Task<Msg>) {
        Self::start_with(frame, area, scale, cache, models, taskbar, None)
    }

    /// The selected words' lines (frame pixels) translated in place: the area is their box, a
    /// little wider (the erase needs background around the text).
    pub fn start_text(
        frame: image::Handle,
        lines: Vec<TextBlock>,
        scale: f32,
        cache: Arc<Cache>,
    ) -> Option<(Session, Task<Msg>)> {
        let image::Handle::Rgba { width, height, .. } = &frame else {
            return None;
        };
        let first = lines.first()?.bounds;
        let [y0, y1] = lines.iter().fold([first[1], first[1] + first[3]], |a, l| {
            [a[0].min(l.bounds[1]), a[1].max(l.bounds[1] + l.bounds[3])]
        });
        let pad = TEXT_PAD as f32;
        // Keep the full frame width so `room()` sees the real page background around the
        // selected word(s) and `centred()` tests against the real screen width, not a tight crop.
        let area = [
            0,
            (y0 - pad).max(0.0) as u32,
            *width,
            ((y1 + pad).ceil() as u32).min(*height),
        ];
        Some(Self::start_with(
            frame,
            area,
            scale,
            cache,
            true,
            0,
            Some(lines),
        ))
    }

    fn start_with(
        frame: image::Handle,
        area: [u32; 4],
        scale: f32,
        cache: Arc<Cache>,
        models: bool,
        taskbar: u32,
        only: Option<Vec<TextBlock>>,
    ) -> (Session, Task<Msg>) {
        let cfg = crate::shared::config::current().translate;
        // a new capture: its screen is decided once its frame is read
        crate::features::translate::glossary::screen::begin();
        let offline = crate::features::translate::action::will_be_offline();
        let size = match &frame {
            image::Handle::Rgba { width, height, .. } => (*width, *height),
            _ => (0, 0),
        };
        let whole = only.is_none() && area == [0, 0, size.0, size.1];
        let area = match whole && taskbar < size.1 {
            true => [0, 0, size.0, size.1 - taskbar],
            false => area,
        };
        let mut session = Session {
            frame,
            area,
            whole,
            only,
            phase: Phase::Consent(None),
            original: false,
            card: None,
            cache,
            work: None,
            offline: None,
            picker: Picker::new(&cfg.source, &cfg.target, offline),
            scale,
            partial: None,
            readers: None,
            tag: None,
            glossary: glossary::Menu::load(&cfg.glossary),
            snip_keys: (crate::shared::config::current().quick_actions.into_iter())
                .find(|q| q.action == crate::features::snip::action::ACTION.id)
                .map(|q| q.shortcut)
                .unwrap_or_default(),
            updating: None,
            update_work: None,
            update_paused: false,
            details: false,
        };
        let task = session.begin(models);
        (session, task)
    }

    /// Asks for missing models, or translates. A few file sizes: cheap
    /// enough here. A missing API key is only found on the thread
    /// (keyring), which then asks (`Msg::Offline`).
    fn begin(&mut self, models: bool) -> Task<Msg> {
        let (source, target) = (&self.picker.source, &self.picker.target);
        let offline = (crate::features::translate::action::will_be_offline())
            .then(|| asked_first(source, target))
            .flatten()
            .map(|p| (p, p.missing_bytes()))
            .filter(|&(_, b)| b > 0);
        self.card = None;
        self.partial = None;
        self.readers = None;
        if models && offline.is_none() {
            self.phase = Phase::Translating;
            self.run(false)
        } else {
            self.work = None;
            self.phase = Phase::Consent(offline);
            Task::none()
        }
    }

    /// The whole frame is translated: no selection
    /// to show.
    pub fn full(&self) -> bool {
        self.whole
    }

    /// What to show instead of the original frame: the translation, once
    /// it is ready, unless the Original button is on. Alt changes nothing (owner, 2026-11-18:
    /// no peek; the owner's 2026-11-24 button is the way to see the original).
    pub fn image(&self) -> Option<&image::Handle> {
        match &self.phase {
            Phase::Shown(shown) if !self.original => Some(&shown.image),
            _ => None,
        }
    }

    /// A session with no card of its own (the Studio's) cannot go on: it needs
    /// the user's download (`Models`), or it failed (why).
    pub fn stuck(&self) -> Option<Stuck> {
        match &self.phase {
            Phase::Consent(_) | Phase::DownloadFailed(_) => Some(Stuck::Models),
            Phase::Failed(p) if p.note => Some(Stuck::Note(p.message.clone())),
            Phase::Failed(p) => Some(Stuck::Failed(p.message.clone())),
            _ => None,
        }
    }

    /// What the session asks or fetches now: the card the pill shows, for a
    /// host that draws it itself (the Studio).
    pub fn fetching(&self) -> Option<Fetching> {
        let (share, failed, asked) = match &self.phase {
            Phase::Consent(ask) => (None, None, *ask),
            Phase::Downloading(done) => (Some(*done), None, None),
            Phase::DownloadFailed(why) => (None, Some(why.clone()), None),
            _ => return None,
        };
        let (which, bytes) = match (asked, self.offline, &self.readers) {
            (Some((_, bytes)), _, _) => (Which::Pair, bytes),
            (None, Some(pair), _) => (Which::Pair, pair.full_size()),
            (None, None, Some((bytes, names))) => (Which::Scripts(names.clone()), *bytes),
            (None, None, None) => (
                Which::Reader,
                crate::features::text_reading::models::full_size(),
            ),
        };
        Some(Fetching {
            which,
            bytes,
            share,
            failed,
            provider: asked.is_some(),
            details: self.details,
        })
    }

    /// The whole page is translated and shown (not still translating).
    pub fn is_shown(&self) -> bool {
        matches!(self.phase, Phase::Shown(_))
    }

    /// The frame as the translation shows it (full frame px, never scaled):
    /// what Snip takes (owner, 2026-11-10). The translated page, or while
    /// translating the original with what is translated so far pasted in;
    /// `None` = nothing translated on screen yet.
    pub fn seen(&self) -> Option<image::Handle> {
        match &self.phase {
            // (the Original button is on: what is seen is the original page)
            Phase::Shown(_) if self.original => Some(self.frame.clone()),
            Phase::Shown(shown) => Some(shown.image.clone()),
            Phase::Translating => {
                let part = self.partial.as_ref()?;
                let (
                    image::Handle::Rgba {
                        width,
                        height,
                        pixels,
                        ..
                    },
                    image::Handle::Rgba { pixels: rgba, .. },
                ) = (&self.frame, &part.image)
                else {
                    return None;
                };
                let mut full = pixels.to_vec();
                paste(&mut full, *width, part.area, rgba);
                Some(image::Handle::from_rgba(*width, *height, full))
            }
            _ => None,
        }
    }

    /// Tests elsewhere: the translation `image` is shown.
    #[cfg(test)]
    pub(crate) fn show(&mut self, image: image::Handle) {
        let blocks = Vec::new();
        self.phase = Phase::Shown(Shown {
            image,
            blocks,
            offer: None,
            outdated: Box::default(),
            failed: 0,
            local: false,
        });
    }

    /// What is translated now and where it goes (frame px: x0, y0, x1, y1);
    /// `true`: the image is the whole frame (the finished translation), else
    /// only the area (what is ready so far). Snip's More pastes it into its
    /// picture.
    pub fn translated(&self) -> Option<(&image::Handle, [u32; 4], bool)> {
        match &self.phase {
            Phase::Shown(shown) => Some((&shown.image, self.area, true)),
            Phase::Translating => self.partial.as_ref().map(|p| (&p.image, p.area, false)),
            _ => None,
        }
    }

    /// While translating: the area translated so far and where it goes in the
    /// frame (px), to draw over the original frame.
    pub fn part(&self) -> Option<(&image::Handle, [u32; 4])> {
        match &self.phase {
            Phase::Translating => self.partial.as_ref().map(|p| (&p.image, p.area)),
            _ => None,
        }
    }

    /// The App handles `Close`, `OpenSettings` and `Ask` first.
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::ErrorDetails => self.details = !self.details,
            Msg::Download if matches!(self.phase, Phase::Consent(_) | Phase::DownloadFailed(_)) => {
                // Try again fetches what was asked for before
                self.offline = match self.phase {
                    Phase::Consent(Some((pair, _))) => Some(pair),
                    Phase::Consent(None) => None,
                    _ => self.offline,
                };
                self.phase = Phase::Downloading(0.0);
                return self.run(true);
            }
            Msg::Readers(bytes, names) if matches!(self.phase, Phase::Translating) && bytes > 0 => {
                self.work = None;
                self.readers = Some((bytes, names));
                self.offline = None;
                self.phase = Phase::Consent(None);
            }
            Msg::Offline(pair, bytes) if matches!(self.phase, Phase::Translating) => {
                self.work = None;
                // the readers (if they were asked for) are installed by now:
                // Download fetches the models, not the readers again (#163)
                self.readers = None;
                self.phase = Phase::Consent(Some((pair, bytes)));
            }
            Msg::GetHeld => {
                if let Phase::Shown(Shown { offer: Some(o), .. }) = &self.phase {
                    // the kept lines were cached as "as they were"
                    let target = &self.picker.target;
                    o.lines.iter().for_each(|l| self.cache.forget(l, target));
                    self.offline = Some(o.pair);
                    self.card = None;
                    self.phase = Phase::Downloading(0.0);
                    return self.run(true);
                }
            }
            Msg::Redo if matches!(&self.phase, Phase::Failed(p) if p.redo.is_some()) => {
                let repair = match &self.phase {
                    Phase::Failed(Problem {
                        redo: Some(Redo::Repair(source, target)),
                        ..
                    }) => crate::features::translate::mt::pair(source, target),
                    _ => None,
                };
                let Some(pair) = repair else {
                    let models = models::installed(models::recognizer_for(&self.picker.source));
                    return self.begin(models);
                };
                // its bad files are hashed and removed on a thread, then the next run asks
                // for them (the download card)
                self.phase = Phase::Translating;
                let (task, handle) = background(move |tx| {
                    pair.repair();
                    let _ = tx.unbounded_send(Msg::Repaired);
                })
                .abortable();
                self.work = Some(handle.abort_on_drop());
                return task;
            }
            Msg::Repaired if matches!(self.phase, Phase::Translating) => {
                let models = models::installed(models::recognizer_for(&self.picker.source));
                return self.begin(models);
            }
            Msg::Retry if matches!(self.phase, Phase::Shown(_)) => {
                let models = models::installed(models::recognizer_for(&self.picker.source));
                return self.begin(models);
            }
            Msg::AddStart => self.start_add(None),
            Msg::AddFor(word) => self.start_add(Some(word)),
            Msg::Add(msg) => return self.add(msg),
            Msg::Glossary(msg) => {
                self.picker.close();
                if let Some(task) = self.name_answer(&msg) {
                    return task;
                }
                let asks = matches!(msg, glossary::GlossaryMsg::Ask(_));
                // (New / Edit open Settings: the App takes `Glossary(Edit)` first)
                if let Some(true) = self.glossary.update(msg) {
                    let source = &self.picker.source;
                    let models = models::installed(models::recognizer_for(source));
                    return self.begin(models);
                }
                if asks {
                    return iced::widget::operation::focus(glossary::ASK);
                }
            }
            Msg::Picker(msg) => {
                let opens = matches!(
                    msg,
                    picker::Msg::Open(_) | picker::Msg::Key(picker::Nav::Tab)
                );
                self.glossary.close();
                if self.picker.update(msg) {
                    let source = &self.picker.source;
                    let models = models::installed(models::recognizer_for(source));
                    return self.begin(models);
                }
                // typing filters at once
                if opens && self.picker.is_open() {
                    return iced::widget::operation::focus(picker::SEARCH);
                }
            }
            Msg::Progress(done) if matches!(self.phase, Phase::Downloading(_)) => {
                self.phase = Phase::Downloading(done);
            }
            Msg::DownloadFailed(why) if matches!(self.phase, Phase::Downloading(_)) => {
                self.work = None;
                self.phase = Phase::DownloadFailed(why);
            }
            Msg::Translating => self.phase = Phase::Translating,
            Msg::Partial(shown) if matches!(self.phase, Phase::Translating) => {
                self.partial = Some(shown);
            }
            Msg::Done(result) if matches!(self.phase, Phase::Translating) => {
                self.work = None;
                self.partial = None;
                let update = (result.as_ref().ok()).map(|s| s.outdated.to_vec());
                // (the names counted on this screen may now be suggestions)
                self.glossary.refresh();
                self.phase = match result {
                    Ok(shown) => Phase::Shown(shown),
                    Err(problem) => Phase::Failed(problem),
                };
                if let Some(pairs) = update {
                    return self.update_models(pairs);
                }
            }
            Msg::Original => {
                self.original = matches!(self.phase, Phase::Shown(_)) && !self.original
            }
            Msg::ModelUpdate(share) => {
                if let Some((_, at)) = &mut self.updating {
                    *at = share;
                }
            }
            Msg::ModelUpdated(done) => {
                self.updating = None;
                self.update_work = None;
                // quietly: once per run, then a later Translate just tries again
                self.update_paused =
                    !done && !PAUSE_SAID.swap(true, std::sync::atomic::Ordering::Relaxed);
            }
            Msg::Explain => return self.explain(),
            Msg::Delta(piece) => {
                if let Some(card) = &mut self.card {
                    card.chat.delta(&piece);
                    card.answer.push_str(&piece);
                }
            }
            Msg::Answer(act) => {
                use crate::shared::kit::markdown::Act;
                // Only on a click, and only a web link (`open_link`).
                return match act {
                    Act::Link(url) => background(
                        move |_: &iced::futures::channel::mpsc::UnboundedSender<Msg>| {
                            if let Err(e) = crate::shared::platform::sys::open::open_link(&url) {
                                crate::log!("explanation link not opened: {e}");
                            }
                        },
                    )
                    .discard(),
                    Act::Copy(code) => background(
                        move |_: &iced::futures::channel::mpsc::UnboundedSender<Msg>| {
                            if let Err(e) = actions::copy::text(code) {
                                crate::log!("copy failed: {e}");
                            }
                        },
                    )
                    .discard(),
                    // (the word card draws no boxed tables)
                    Act::Table { .. } => Task::none(),
                };
            }
            Msg::Details => {
                if let Some(card) = &mut self.card {
                    card.details = !card.details;
                }
            }
            Msg::Explained(result) => {
                if let Some(card) = &mut self.card {
                    card.details = false;
                    card.chat.finish(result);
                    card.work = None;
                }
            }
            _ => {}
        }
        Task::none()
    }

    /// A tap at `p` (frame pixels): the translated block there gets its card;
    /// anywhere else closes the card.
    pub fn click(&mut self, p: Point) {
        self.card = None;
        self.tag = None;
        if self.picker.is_open() || self.glossary.is_open() {
            self.picker.close();
            self.glossary.close();
            return;
        }
        // (the original page shows: no translated block to tap)
        if self.original {
            return;
        }
        let (
            Phase::Shown(shown),
            image::Handle::Rgba {
                width,
                height,
                pixels,
                ..
            },
        ) = (&self.phase, &self.frame)
        else {
            return;
        };
        let Some(i) = hit(&shown.blocks, p) else {
            return;
        };
        let block = shown.blocks[i].clone();
        let [x, y, w, h] = block.bounds;
        let pad = CONTEXT as f32;
        let area = Rectangle::new(
            Point::new(x - pad, y - pad),
            Size::new(w + 2.0 * pad, h + 2.0 * pad),
        );
        if let Some(crop) = picture::crop(pixels, *width, *height, 1.0, area) {
            self.card = Some(Card {
                title: format!("{} · {}", block.translation, block.original),
                block,
                crop: Arc::new(crop),
                chat: Chat::default(),
                answer: markdown::Content::new(),
                work: None,
                rtl: pipeline::is_rtl(&self.picker.target),
                details: false,
                add: None,
            });
        }
    }

    /// A list (the languages', the glossary's) or the Add to glossary form is
    /// open: Esc closes it first.
    pub fn picker_open(&self) -> bool {
        self.picker.is_open() || self.glossary.is_open() || self.adding()
    }

    pub fn close_picker(&mut self) {
        match self.adding() {
            true => self.card.iter_mut().for_each(|c| c.add = None),
            false => {
                self.picker.close();
                self.glossary.close();
            }
        }
    }

    /// The Add to glossary form is open (the card's keys are typing).
    pub fn adding(&self) -> bool {
        self.card.as_ref().is_some_and(|c| c.add.is_some())
    }

    pub fn has_card(&self) -> bool {
        self.card.is_some()
    }

    /// Hands the card's crop and conversation to an Ask AI panel.
    pub fn take_chat(&mut self) -> Option<(Crop, Chat)> {
        let card = self.card.take()?;
        Some((Arc::unwrap_or_clone(card.crop), card.chat))
    }

    /// The Add to glossary form: a field changes, Cancel closes it, Save
    /// writes the term and translates again (the cache stamp makes only the
    /// lines holding it new).
    fn add(&mut self, msg: glossary::AddMsg) -> Task<Msg> {
        use glossary::AddMsg;
        let Some(form) = self.card.as_mut().and_then(|c| c.add.as_mut()) else {
            return Task::none();
        };
        match msg {
            AddMsg::Term(s) => form.term = s,
            AddMsg::Keep(keep) => form.keep = keep,
            AddMsg::Always(s) => {
                form.always = s;
                form.keep = false;
            }
            AddMsg::Into(p) => form.into = p.0,
            AddMsg::Name(s) => form.name = s,
            AddMsg::Cancel => self.card.iter_mut().for_each(|c| c.add = None),
            AddMsg::Save => {
                let form = form.clone();
                let dir = crate::features::translate::glossary_store::dir();
                match form.save(&dir, &self.picker.target) {
                    Ok((slug, name)) => {
                        self.glossary.activate(&slug);
                        let models = models::installed(models::recognizer_for(&self.picker.source));
                        let task = self.begin(models);
                        self.tag = Some(fmt(S::gl_save_tag, &[&form.term.trim(), &name]));
                        return task;
                    }
                    Err(e) => crate::log!("[opencircle] glossary term not saved: {e}"),
                }
            }
        }
        Task::none()
    }

    /// A suggested name kept or given its translation: the term is saved
    /// into the active glossary and the screen is translated again (like the
    /// word card's Add). `None` = not such an answer.
    fn name_answer(&mut self, msg: &glossary::GlossaryMsg) -> Option<Task<Msg>> {
        use glossary::GlossaryMsg::{Keep, SaveAs};
        let (word, fixed) = match msg {
            Keep(w) => (w.clone(), None),
            SaveAs => {
                let (w, t) = self.glossary.asked()?;
                (w.clone(), Some(t.trim().to_string()))
            }
            _ => return None,
        };
        let form = glossary::AddForm {
            term: word.clone(),
            keep: fixed.as_deref().is_none_or(str::is_empty),
            always: fixed.unwrap_or_default(),
            into: self.glossary.active.clone(),
            // (no glossary yet: the first accepted name creates the game's,
            // named after its window; none known on Wayland: the default name)
            name: self.glossary.title.clone().unwrap_or_default(),
            window: self.glossary.title.clone(),
            picks: Vec::new(),
        };
        let key = crate::features::translate::glossary::suggest::game_key(
            &self.glossary.active,
            self.glossary.title.as_deref(),
        );
        let dir = crate::features::translate::glossary_store::dir();
        match form.save(&dir, &self.picker.target) {
            Ok((slug, _)) => {
                if self.glossary.active.is_empty() {
                    crate::features::translate::glossary::suggest::adopt(&dir, &key, &slug);
                    self.glossary.activate(&slug);
                }
                self.glossary.answered(&word);
                let models = models::installed(models::recognizer_for(&self.picker.source));
                Some(self.begin(models))
            }
            Err(e) => {
                crate::log!("[opencircle] glossary name not saved: {e}");
                Some(Task::none())
            }
        }
    }

    /// Explain: ONE streamed AI call with the block's text and image.
    fn explain(&mut self) -> Task<Msg> {
        let Some(card) = &mut self.card else {
            return Task::none();
        };
        if !matches!(card.chat.status, Status::Idle | Status::Failed(_)) {
            return Task::none(); // streaming, or explained already
        }
        let question = explain_question(&card.block, &self.picker.target);
        // The card keeps the turn; the thread sends it with the image.
        card.chat.ask(&question, &[]);
        card.answer = markdown::Content::new();
        let crop = card.crop.clone();
        let (task, handle) = background(move |tx| {
            let result = ask::setup(&crop)
                .map_err(AiError::NotConfigured)
                .and_then(|setup| {
                    let messages = Chat::default()
                        .ask(&question, &setup.png)
                        .unwrap_or_default();
                    ask::stream(&setup, &messages, |piece| {
                        tx.unbounded_send(Msg::Delta(piece.into())).is_ok()
                    })
                });
            let _ = tx.unbounded_send(Msg::Explained(result));
        })
        .abortable();
        card.work = Some(handle.abort_on_drop());
        task
    }

    /// The translation just shown used `pairs` with the older v1 decoder:
    /// their v2 decoders download now, after it (never slowing it), shown
    /// as a quiet tag beside the pill. One that is already here only waits
    /// to be swapped in (no tag). The helper keeps the v1 file loaded; the
    /// swap comes when it ends (`mt::update`).
    fn update_models(&mut self, pairs: Vec<&'static Pair>) -> Task<Msg> {
        let bytes: u64 = pairs.iter().map(|p| p.update_bytes()).sum();
        if bytes == 0 || self.updating.is_some() {
            return Task::none();
        }
        self.updating = Some((bytes, 0.0));
        self.update_paused = false;
        let (task, handle) = background(move |tx| {
            let progress = |done: u64, total: u64| {
                let _ = tx.unbounded_send(Msg::ModelUpdate(done as f32 / total.max(1) as f32));
            };
            let got = crate::features::translate::mt::update(&pairs, progress);
            if let Err(e) = &got {
                crate::log!("[opencircle] translation model update stopped: {e}");
            }
            let _ = tx.unbounded_send(Msg::ModelUpdated(got.is_ok()));
        })
        .abortable();
        self.update_work = Some(handle.abort_on_drop());
        task
    }

    /// The download (if `download`) and the translation, on a thread.
    /// Offline translation's models are fetched only if the user was asked
    /// for them (`self.offline`); otherwise the thread asks (`Msg::Offline`),
    /// also when the text turned out to need another pair ("auto").
    fn run(&mut self, download: bool) -> Task<Msg> {
        self.original = false; // a new translation shows itself
        let (frame, area, cache) = (self.frame.clone(), self.area, self.cache.clone());
        let (source, target) = (self.picker.source.clone(), self.picker.target.clone());
        let (agreed, scale, readers) = (self.offline, self.scale, self.readers.is_some());
        let only = self.only.clone();
        let (task, handle) = background(move |tx| {
            let deps = crate::features::translate::action::deps_for(&source, &target, true).map(
                |(mut real, target)| {
                    real.scale = scale;
                    (real, target)
                },
            );
            let offline = deps.as_ref().is_ok_and(|(real, _)| real.offline());
            if download {
                let progress = |done: u64, total: u64| {
                    let _ = tx.unbounded_send(Msg::Progress(done as f32 / total.max(1) as f32));
                };
                let got = match readers {
                    true => crate::features::translate::action::download_readers(progress),
                    false => {
                        crate::features::translate::action::download(&source, agreed, progress)
                    }
                };
                if let Err(e) = got {
                    let _ = tx.unbounded_send(Msg::DownloadFailed(model_download::why(&e)));
                    return;
                }
                let _ = tx.unbounded_send(Msg::Translating);
            }
            let ask = |pair: &'static Pair| {
                let missing = pair.missing_bytes();
                (missing > 0).then(|| {
                    crate::log!(
                        "[opencircle] translate asks for {} ({missing} bytes)",
                        pair.label()
                    );
                    tx.unbounded_send(Msg::Offline(pair, missing))
                })
            };
            let expected = offline.then(|| asked_first(&source, &target)).flatten();
            if expected.and_then(ask).is_some() {
                return;
            }
            let partial = |shown| {
                let _ = tx.unbounded_send(Msg::Partial(shown));
            };
            let result = translate_with(&frame, area, &cache, &deps, only, partial, || {
                tx.is_closed()
            })
            .map(|mut shown| {
                if let Ok((real, target)) = &deps {
                    shown.offer = real.held().map(|h| {
                        let source = h.0.source;
                        Box::new(Offer::new(h, source, target))
                    });
                    shown.outdated = real.outdated().into();
                    shown.local = real.fell_back();
                }
                shown
            });
            // "auto" read another language than expected: ask for its pair;
            // a page read as noise: the readers for other scripts
            if result.is_err()
                && let Ok((real, _)) = &deps
            {
                if real.missing().and_then(ask).is_some() {
                    return;
                }
                if real.wants_readers() {
                    let (bytes, names) = (
                        crate::features::translate::action::readers_bytes(),
                        crate::features::text_reading::models::missing_other_scripts(),
                    );
                    let _ = tx.unbounded_send(Msg::Readers(bytes, names));
                    return;
                }
            }
            let _ = tx.unbounded_send(Msg::Done(result));
        })
        .abortable();
        self.work = Some(handle.abort_on_drop());
        task
    }
}

/// Background kept around selected words (frame px).
const TEXT_PAD: u32 = 8;

impl Session {
    /// Selected-words mode (W112).
    pub fn text_only(&self) -> bool {
        self.only.is_some()
    }

    /// The Original button is on: the page shows as it was.
    pub fn original_shown(&self) -> bool {
        self.original && matches!(self.phase, Phase::Shown(_))
    }

    /// `p` (frame px) is inside a translated block that shows.
    pub fn translated_at(&self, p: Point) -> bool {
        match &self.phase {
            Phase::Shown(shown) if !self.original => hit(&shown.blocks, p).is_some(),
            _ => false,
        }
    }

    /// The translation of the blocks that `rects` (frame px) touch, one per
    /// line; `None` when they touch none.
    pub fn translated_over(&self, rects: &[Rectangle]) -> Option<String> {
        let Phase::Shown(shown) = &self.phase else {
            return None;
        };
        let text = (shown.blocks.iter())
            .filter(|b| !b.translation.is_empty())
            .filter(|b| {
                let r = Rectangle::new(
                    Point::new(b.bounds[0], b.bounds[1]),
                    Size::new(b.bounds[2], b.bounds[3]),
                );
                rects.iter().any(|q| q.intersects(&r))
            })
            .map(|b| b.translation.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        (!text.is_empty()).then_some(text)
    }

    /// The lines (their text) a selected-words session translates (tests).
    #[cfg(test)]
    pub fn only_text(&self) -> Vec<String> {
        (self.only.iter().flatten())
            .map(|l| l.text.clone())
            .collect()
    }

    /// A finished translation of `blocks` (tests).
    #[cfg(test)]
    pub fn done_for_test(blocks: Vec<Translation>) -> Msg {
        Msg::Done(Ok(Shown {
            image: image::Handle::from_rgba(4, 4, vec![7u8; 64]),
            blocks,
            offer: None,
            outdated: Box::default(),
            failed: 0,
            local: false,
        }))
    }

    /// The translated text (a block left as it was gives its original), one paragraph per line:
    /// what Ctrl+C copies. `None` until it is shown.
    pub fn translated_text(&self) -> Option<String> {
        let Phase::Shown(shown) = &self.phase else {
            return None;
        };
        let text = (shown.blocks.iter())
            .map(|b| match b.translation.is_empty() {
                true => b.original.as_str(),
                false => b.translation.as_str(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        (!text.trim().is_empty()).then_some(text)
    }
}

/// What the user reads for a failed translation: an AI provider's error as its short plain
/// headline (the error card's wording), the offline engine's sentences otherwise. Every
/// translate (the page, the selected words) says it the same way.
pub fn failure_text(e: &crate::features::ask_ai::AiError) -> String {
    use crate::features::ask_ai::AiError;
    match e {
        AiError::Offline(why) => format!("{}: {why}", t!(err_local)),
        // (the card's plain first sentence, then the engine's own words behind Show details)
        AiError::LocalFailed { why, .. } => format!("{}. {why}", t!(tp_model_broke)),
        AiError::NoModel { .. } | AiError::NotDownloaded { .. } => e.detail(),
        ai => ai.headline(&crate::features::ask_ai::screens::ai_chat::provider_name(
            &crate::shared::config::current().ai,
        )),
    }
}

/// The offline pair asked for before the screen is read: a set source's.
/// "auto" asks only for what the page turns out to need (a guessed English
/// pair asked a French page into German for en-de first, then for fr-de).
fn asked_first(source: &str, target: &str) -> Option<&'static Pair> {
    (source != crate::features::translate::lang::AUTO)
        .then(|| crate::features::translate::mt::next(source, target))
        .flatten()
}

/// Runs the pipeline on `area` of `frame` and pastes the result back into a
/// copy of the frame; `partial` gets just the translated area so far.
/// `deps` = `actions::translate::deps()`. Blocking (OCR helper, HTTP).
#[cfg(test)]
fn translate(
    frame: &image::Handle,
    area: [u32; 4],
    cache: &Cache,
    deps: &Result<(impl Deps + Sync, String), String>,
    partial: impl FnMut(Part) + Send,
    stop: impl Fn() -> bool + Sync,
) -> Result<Shown, Problem> {
    translate_with(frame, area, cache, deps, None, partial, stop)
}

/// `translate`; `only`: the selected words' lines (frame pixels) instead of reading the area.
fn translate_with(
    frame: &image::Handle,
    area: [u32; 4],
    cache: &Cache,
    deps: &Result<(impl Deps + Sync, String), String>,
    only: Option<Vec<TextBlock>>,
    mut partial: impl FnMut(Part) + Send,
    stop: impl Fn() -> bool + Sync,
) -> Result<Shown, Problem> {
    let image::Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = frame
    else {
        return Err(problem(t!(tx_not_rgba).into(), false));
    };
    let (deps, target) = deps.as_ref().map_err(|e| {
        let first = e.lines().next().unwrap_or_default().to_string();
        problem(first, true)
    })?;
    let [x0, y0, x1, y1] = area;
    let rect = Rectangle::new(
        Point::new(x0 as f32, y0 as f32),
        Size::new((x1 - x0) as f32, (y1 - y0) as f32),
    );
    let crop = picture::crop(pixels, *width, *height, 1.0, rect)
        .ok_or_else(|| problem(t!(tx_nothing_there).into(), false))?;
    let mut swap = std::time::Duration::ZERO;
    let mut out = pipeline::translate_until(
        &crop.rgba,
        crop.width,
        crop.height,
        target,
        cache,
        deps,
        // (the lines in the crop's own pixels)
        only.map(|lines| {
            (lines.into_iter())
                .map(|mut l| {
                    l.bounds[0] -= x0 as f32;
                    l.bounds[1] -= y0 as f32;
                    l
                })
                .collect()
        }),
        |out| {
            partial(Part {
                image: image::Handle::from_rgba(crop.width, crop.height, out.rgba.clone()),
                area,
            })
        },
        stop,
    )
    .map_err(|e| problem_of(&e))?;
    let t = std::time::Instant::now();
    let blocks = (out.blocks.iter().cloned())
        .map(|mut b| {
            b.bounds[0] += x0 as f32;
            b.bounds[1] += y0 as f32;
            b
        })
        .collect();
    // the area's result pasted into the whole frame (the whole frame: that result itself)
    let full = whole(pixels, *width, area, std::mem::take(&mut out.rgba));
    swap += t.elapsed();
    let mut result = Shown {
        image: image::Handle::from_rgba(*width, *height, full),
        blocks,
        offer: None,
        outdated: Box::default(),
        failed: 0,
        local: false,
    };
    if out.failed > 0 {
        crate::log!("[opencircle] {} part(s) stay untranslated", out.failed);
        result.failed = out.failed as u32;
    }
    let t = out.timings;
    crate::log!(
        "[opencircle] translate {}x{} at {x0},{y0}: ocr {} ms, translate {} ms, render {} ms, \
         swap {} ms, first shown {} ms, total {} ms; {} blocks, {} drawn, {} left \
         (busy background {}, no room {}), {} kept (no words, or the model gave them back \
         unchanged)",
        crop.width,
        crop.height,
        t.ocr.as_millis(),
        t.translate.as_millis(),
        t.render.as_millis(),
        swap.as_millis(),
        t.first.as_millis(),
        t.total.as_millis(),
        out.blocks.len(),
        out.drawn.drawn,
        out.drawn.busy + out.drawn.no_room,
        out.drawn.busy,
        out.drawn.no_room,
        out.blocks
            .iter()
            .filter(|b| b.translation.is_empty())
            .count(),
    );
    Ok(result)
}

fn problem(message: String, setup: bool) -> Problem {
    Problem {
        message,
        setup,
        redo: None,
        note: false,
    }
}

/// What the failure card says and offers for `e` (the pipeline's error).
/// Runs on the translate thread: a failed local model's files are hashed here
/// (never on the UI thread, never for Live).
pub(super) fn problem_of(e: &Error) -> Problem {
    problem_with(e, |pair| pair.damaged())
}

/// `problem_of` with `damaged` = whether a pair's files fail their pins.
pub(super) fn problem_with(e: &Error, damaged: impl Fn(&'static Pair) -> bool) -> Problem {
    // Offline can't do it (no model, not downloaded): AI is the other way.
    let setup = matches!(
        e,
        Error::Ai(
            AiError::NotConfigured(_)
                | AiError::Auth(..)
                | AiError::Offline(_)
                | AiError::NoModel { .. }
                | AiError::NotDownloaded { .. }
        )
    );
    // an AI provider's error: the error card's short headline (owner, 2026-11-10)
    let message = match e {
        Error::Ai(ai) => failure_text(ai),
        // (a plain first sentence; the engine's words go behind Show details)
        _ => format!("{}. {e}", t!(tp_read_failed)),
    };
    // a local model that is there but failed: Repair model when its files
    // fail their pins, else Try again (never Set up AI)
    let redo = match e {
        Error::Ai(AiError::LocalFailed { pair: (s, t), .. }) => {
            let bad = crate::features::translate::mt::pair(s, t).is_some_and(damaged);
            Some(match bad {
                true => Redo::Repair(s, t),
                false => Redo::Again,
            })
        }
        _ => None,
    };
    Problem {
        message,
        setup,
        redo,
        note: matches!(e, Error::Ai(AiError::AlreadyIn(_))),
    }
}

/// `pixels` (`width` wide) with `rgba` (the area's size) pasted in at `area`; when the area is
/// the whole frame the result is `rgba` itself (no copy of the screen).
fn whole(pixels: &[u8], width: u32, area: [u32; 4], rgba: Vec<u8>) -> Vec<u8> {
    if rgba.len() == pixels.len() && area[0] == 0 && area[1] == 0 && area[2] == width {
        return rgba;
    }
    let mut full = pixels.to_vec();
    paste(&mut full, width, area, &rgba);
    full
}

/// Copies `rgba` (the area's size) into `frame` (`width` wide) at `area`.
fn paste(frame: &mut [u8], width: u32, area: [u32; 4], rgba: &[u8]) {
    let [x0, y0, x1, _] = area.map(|v| v as usize);
    let row = (x1 - x0) * 4;
    for (i, src) in rgba.chunks_exact(row).enumerate() {
        let at = ((y0 + i) * width as usize + x0) * 4;
        frame[at..at + row].copy_from_slice(src);
    }
}

/// The translated block under `p` (frame pixels); the smallest one if boxes
/// overlap. Blocks left as they were (no translation) are not clickable.
fn hit(blocks: &[Translation], p: Point) -> Option<usize> {
    let area = |b: &Translation| b.bounds[2] * b.bounds[3];
    (blocks.iter().enumerate())
        .filter(|(_, b)| !b.translation.is_empty())
        .filter(|(_, b)| {
            let [x, y, w, h] = b.bounds;
            (x..x + w).contains(&p.x) && (y..y + h).contains(&p.y)
        })
        .min_by(|(_, a), (_, b)| area(a).total_cmp(&area(b)))
        .map(|(i, _)| i)
}

fn explain_question(block: &Translation, target: &str) -> String {
    format!(
        "In this game scene, \"{}\" was translated as \"{}\". Answer in the language \
         with code \"{target}\": the meaning of the words, then ONE line on what they \
         mean here, in the context of the scene.",
        block.original, block.translation
    )
}

pub(crate) mod glossary;
pub(crate) mod view;

#[cfg(test)]
pub(crate) mod tests;

impl Session {
    /// Opens the word card's Add to glossary form; `word` (a clicked name)
    /// is the term, else the first name of the original.
    fn start_add(&mut self, word: Option<String>) {
        if !crate::features::translate::glossary::screen::is_game() {
            return;
        }
        let title = crate::shared::platform::capture::window_rect::captured().map(|f| f.title);
        let picks = self.glossary.picks();
        let active = self.glossary.active.clone();
        if let Some(card) = self.card.as_mut().filter(|c| c.add.is_none()) {
            let first = (picks.first().map(|p| p.0.clone())).unwrap_or_default();
            let into = if active.is_empty() { first } else { active };
            let mut form =
                glossary::AddForm::new(&card.block.original, &into, title.as_deref(), picks);
            if let Some(w) = word {
                form.term = w;
            }
            card.add = Some(form);
        }
    }
}
