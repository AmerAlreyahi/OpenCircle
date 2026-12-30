//! The normal windows beside the overlay: Settings (from the tray) and the
//! first-run Onboarding. At most one of each; asking again focuses the open one.
//! Also the pinned images (any number): small borderless always-on-top windows;
//! a live pin's picture keeps following a part of one window (`capture::live`).
//! Closing a window drops its state. Also owns the OS-theme feed.
use std::collections::HashMap;
use std::time::{Duration, Instant};

use iced::widget::{container, image, mouse_area, row, stack};
use iced::window::{self, Position};
use iced::{
    ContentFit, Element, Fill, Point, Rectangle, Size, Subscription, Task, keyboard, mouse,
};

use self::host::WidgetKind;
use self::hush::Held;
use super::screens::toast::{self, Tone};
use super::screens::tray_menu;
use crate::features::onboarding;
use crate::features::snip::screens::steps::{self, Strip};
use crate::shared::kit::chip;
use crate::shared::kit::crossfade;
use crate::shared::kit::header::{self as chrome, Caption};
use crate::shared::kit::icon_button::{self, State};
use crate::shared::kit::scale::{half, len};
use crate::shared::kit::surface::{Material, surface};
use crate::shared::kit::tokens::{radius, size, widget_e};
use crate::shared::kit::tooltip::{Why, hint};
use crate::shared::platform;
use crate::shared::platform::sys::pointer;
use crate::shared::theme;
use crate::shared::widget::dismiss::{Countdown, Hold};
use crate::shared::widget::spot::{Corner, Spot};
use crate::shared::widget::{Dismiss, Esc, click_through, spawn};
use crate::shared::widget::{drag, esc, focus, memory, screen, stacking};
use crate::{
    app::screens::{update_card, update_pill, whats_new},
    features::settings,
    shared::platform::shape,
};
// The helper is `platform::windows`; these names stay reachable as `windows::..` for the callers.
use crate::features::circle::actions::{Action, Run, copy, save};
use crate::features::snip::annotate::dragout::{self, DragFile, DragReady};
use crate::features::snip::capture::live;
use crate::shared::app_language::S;
use crate::shared::config::{self, Config, Theme};
use crate::shared::picture::Crop;
#[cfg(test)]
pub use crate::shared::platform::windows::{ALPHA_NOW, CLEARED};
pub use crate::shared::platform::windows::{
    POPUP, TOAST, activate_next, appear, clear_now, clear_theme, close, cut, fade, foreground,
    forget, hide_from_capture, hole, is_floating, keep_above, no_backdrop, opacity, opacity_now,
    panel_cut, reshape, screen, setup_window, show, uncut,
};
use crate::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Settings,
    Onboarding,
    /// Wayland, after a refused capture: "OpenCircle needs screenshot permission".
    Permission,
    /// OpenCircle Studio (`studio.rs`).
    Studio,
}

/// What a step is made from.
pub enum StepSource {
    Crop(Crop),
    /// The Studio's document, flattened on the step's thread.
    Doc(Box<crate::features::snip::annotate::Document>),
}

#[derive(Debug, Clone)]
pub enum Msg {
    Settings(settings::Message),
    /// Settings > History cleared what it was asked to: what is kept, and the recordings that
    /// wait behind the Undo pill (the App shows it).
    HistoryTidied(
        crate::shared::history::Counts,
        Option<crate::shared::history::Aside>,
    ),
    Onboarding(onboarding::Message),
    Permission(onboarding::Message),
    /// Any window closed (ours are forgotten; the overlay is `app::App`'s).
    Closed(window::Id),
    /// The OS asked a window to close (Alt+F4, the taskbar). Only Settings
    /// listens: it asks first when it has unsaved changes (#136).
    CloseRequest(window::Id),
    /// The OS light/dark mode, at start and on every change.
    OsTheme(iced::theme::Mode),
    /// From a pinned image's window.
    Pin(window::Id, PinMsg),
    /// The folder picker answered (`None` = cancelled).
    Folder(Option<std::path::PathBuf>),
    /// From a normal window's header or edges.
    Chrome(window::Id, chrome::Event),
    /// A window was resized (any of ours; the overlay's is `app::App`'s).
    Resized(window::Id, Size),
    /// Whether a normal window is maximised now (asked after every resize).
    Maximised(window::Id, bool),
    /// Settings as it looked, before the change that gives it another look.
    Restyle(window::Id, window::Screenshot, Box<settings::Message>),
    /// Settings as it looked, then the message that turns it to another page or option.
    Turn(window::Screenshot, Box<settings::Message>),
    /// The new look is there (the `n`th change's): its pictures are freed.
    Restyled(u32),
    /// A normal window's scale (asked when it opens, again when it moves to another monitor).
    Rescaled(window::Id, f32),
    /// Test hook step (see `test_hook`).
    Test(usize, String),
    TestShot(usize, &'static str, window::Screenshot),
    /// From the update card.
    UpdateCard(update_card::Msg),
    WhatsNew(whats_new::Msg),
    /// From the "What can I do?" card.
    /// Esc in a window (`widget::esc`): the host does what that window's widget asked.
    Esc(window::Id),
    /// F1 in one of our windows: Help.
    F1,
    /// From the update pill (`app::App` decides what its buttons do).
    UpdatePill(update_pill::Msg),
    /// A frame while the Updating pill's logo spins.
    PillFrame(Instant),
    /// The result of Settings > Check now.
    UpdateStatus(crate::shared::update::Answer),
    /// From the tray menu's window.
    TrayMenu(tray_menu::Msg),
    /// A window lost the keyboard focus (the tray menu closes then).
    Unfocused(window::Id),
    /// A frame while the touch button's slices move.
    MenuTick(Instant),
    /// A window got the keyboard (watched while the menu is up).
    Focused(window::Id),
    /// A tray menu row was chosen and the menu is gone: `app::App` runs it as if it came from the tray.
    Run(crate::Trigger),
    /// From the Steps strip.
    Steps(steps::Msg),
    /// A key in a window (the Steps strip's, when it has the focus).
    StepKey(window::Id, steps::Key),
    /// Ctrl+C in a window that nothing in it took (Settings: its page's Copy).
    CopyKey(window::Id),
    /// A window moved (the Steps strip docks once it stops).
    Moved(window::Id, Point),
    /// A dragged recording bar / result widget has not moved for `drag::SETTLE` (the move's
    /// number), then where it is (`drag::Settled`).
    BarSettle(u32),
    BarSettled(drag::Settled),
    ThumbSettle(u32),
    ThumbSettled(drag::Settled),
    /// Edit the strip's `i`th step in Snip: `app::App` opens it ("Update step N").
    EditStep(usize),
    /// From OpenCircle Studio's window; its own keys and file drops (any window: only
    /// the Studio's are kept).
    Studio(crate::features::snip::screens::studio::Msg),
    StudioEvent(window::Id, crate::features::snip::screens::studio::Msg),
    /// A picture read for the Studio; a Save for it landed (`true`: what waited
    /// on its question goes on); a Copy landed (its pill).
    StudioRead(Result<Crop, String>),
    /// The kept copy's picture, decoded for Restore.
    StudioRestored(Result<Crop, String>),
    /// A pin's drag-out file is written: the OS drag can start.
    PinDragReady(window::Id, DragReady),
    /// The clipboard read for Ctrl+V (a picture, or none) and where to paste text.
    StudioPasted(Option<Crop>, Option<iced::Point>),
    /// Pictures read to join the Steps (several files, a drop, the clipboard).
    StudioAddPictures(Vec<Crop>),
    /// The clipboard read for Paste as step (a picture, or none).
    StudioStepPasted(Option<Crop>),
    StudioSaved(
        Result<String, String>,
        crate::features::snip::screens::studio::Mark,
        bool,
    ),
    StudioToast(Result<String, String>),
    /// An export finished (the picture, the steps, a walkthrough): the file or folder it
    /// made, or why not. A card with Open and Show in folder follows.
    StudioExported(Result<std::path::PathBuf, String>),
    /// The "Exported" card's Open (the default app) and Show in folder.
    ExportedOpen,
    ExportedShow,
    /// A picture-panel action (the App runs it: `snip::app::studio_acts`).
    StudioAct(crate::features::snip::snip_more::Row),
    /// Copy text's text, read (the Studio): the clipboard, then the pill.
    StudioText(u32, Result<String, String>),
    /// Edit text: the picture's lines read (the Studio), for that picture.
    StudioLines(u32, Result<Vec<crate::features::translate::Line>, String>),
    /// Selectable text: the App reads the picture's words / runs a menu row; the words read, for that picture.
    StudioSelect(crate::features::snip::screens::studio::TextWork),
    StudioWords(
        u32,
        Result<Vec<crate::features::text_reading::app::word::Line>, String>,
    ),
    /// Edit text starts (the App reads the picture: `snip::app::studio_acts`).
    StudioEditText,
    /// Cut out starts (the App cuts), and its answer for that picture.
    StudioCutOut,
    StudioCut(u32, crate::features::snip::screens::studio::CutDone),
    /// The Studio's download card: Download / Try again, and dismissed.
    StudioDownload,
    StudioDismiss,
    /// The failure card's Show / Hide details and its fix.
    FailureDetails,
    FailureFix,
    /// A toast's action word was pressed (`Windows::toast_with`; the App decides).
    ToastAction,
    /// A frame while an action toast's timer line runs.
    ToastFrame,
    /// A walkthrough's encoder: a frame done, or its end.
    StudioWalk(studio::Walked),
    /// From the recording bar and the corner thumbnail (`snip::app::record` decides), and
    /// the beat their timers run on.
    Record(crate::features::snip::screens::record_bar::Msg),
    RecordResult(crate::features::snip::screens::record_result::Msg),
    TrimPlayer(crate::features::snip::screens::trim_player::Msg),
    TrimKey(
        window::Id,
        crate::features::snip::screens::trim_player::TrimKey,
    ),
    RecordTick(Instant),
    /// A-01: from the floating touch button.
    Touch(touch_button::Msg),
}

#[derive(Default)]
pub struct Windows {
    /// Restart now asked the Studio's unsaved-work question: when it is answered (the
    /// Studio sends Quit), the restart goes on; Cancel clears this.
    restart_after_asking: bool,
    settings: Option<(window::Id, settings::State)>,
    /// Settings going over into another look.
    restyle: Option<(window::Id, crossfade::Fade)>,
    restyles: u32,
    onboarding: Option<(window::Id, onboarding::State)>,
    permission: Option<(window::Id, onboarding::Access)>,
    pins: Vec<Pin>,
    /// Ctrl and the pointer, watched for the live pins on the click-through rule.
    watch: click::Watch,
    /// Small message windows (a pill each) and their text.
    toasts: Vec<(window::Id, String, Tone, Option<&'static str>)>,
    /// The failure card window (`failure`), and whether its details are open.
    failure: Option<(window::Id, failure::Failure, bool)>,
    /// Its fix just closed it: the next grab waits for it to leave the screen.
    pub(crate) card_closing: bool,
    /// Every toast's count (it goes when it runs out, on the app's beat); an action toast
    /// also draws it as a timer line (F5).
    toast_clock: Vec<(window::Id, Countdown)>,
    /// Where each toast opened (physical px): the result widget keeps off them (W-G).
    toast_at: Vec<(window::Id, platform::monitor::Place)>,
    /// A picture of the screen is being taken and the system can't leave our messages
    /// out of it: they wait in `held` (`hush`).
    quiet: bool,
    held: Vec<Held>,
    /// The Steps strip's Undo after Clear all: which clear, and its count.
    strip_undo: Option<(u32, Countdown)>,
    /// The "Exported" card (a toast window with two actions): its window and what it made.
    exported: Option<(window::Id, std::path::PathBuf)>,
    /// The update card (release notes), at most one.
    update_card: Option<(window::Id, update_card::Card)>,
    /// What this version changed, in its own window.
    news: Option<(window::Id, whats_new::News)>,
    /// The update pill above the tray, at most one, and when it opened (the
    /// Updating logo's turn).
    update_pill: Option<(window::Id, update_pill::Pill, Instant)>,
    /// Its logo's turn now (0..1).
    pill_turn: f32,
    /// The tray menu (Windows), at most one.
    tray_menu: Option<(window::Id, tray_menu::Menu)>,
    /// What each normal window's header knows (see `Chrome`).
    chrome: HashMap<window::Id, Chrome>,
    /// The Steps strip and its window (none until its first step is packed).
    steps: Option<(Option<window::Id>, Strip)>,
    /// Where the strip, the recording bar and the result widget were left, per screen.
    memory: memory::Memory,
    /// Our floating windows taken out of a grab (Linux, `leave_frame`).
    out: Option<Out>,
    /// Windows: the capture overlay's window (it lives for the whole run): the strip is
    /// owned by it, so it stays above it and gets its own clicks during Snip. Linux: none
    /// (the strip leaves every Snip grab and the overlay's time with the other widgets).
    pub overlay: Option<window::Id>,
    /// Snip's overlay shows now (`overlay_up`): the strip is never activated meanwhile.
    overlay_up: bool,
    /// OpenCircle Studio, at most one.
    studio: Option<(window::Id, crate::features::snip::screens::studio::Studio)>,
    /// The walkthrough encoder that runs: set to stop it.
    walk_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// The recording bar (R1) and the corner thumbnail (S2), at most one of each, and where the
    /// bar was dragged to (kept for the session; `grabbed`: a drag of it began).
    record_bar: Option<(window::Id, crate::features::snip::screens::record_bar::Bar)>,
    record_thumb: Option<(
        window::Id,
        crate::features::snip::screens::record_result::Thumb,
    )>,
    trim_player: Option<(
        window::Id,
        crate::features::snip::screens::trim_player::TrimPlayer,
    )>,
    /// Where the bar is now (physical px): a bar dragged to another screen stays there while the
    /// recording goes on. Gone with the bar; the next one starts from `memory`.
    record_spot: Option<(i32, i32)>,
    /// U-1: the running recording's silent-mic card had no room that isn't filmed: it is
    /// said once after Stop instead.
    pub mic_unheard: bool,
    bar_drag: drag::Drag,
    /// The scale of the screen the bar was last put on (0: not yet).
    bar_scale: f32,
    /// Where the recording bar's window was last put (opened or moved by us).
    record_placed: Option<Point>,
    /// The recording bar window's size as last put, and the screen and area it was shown for:
    /// a new Widget size puts it again (`widget_size_changed`).
    record_bar_size: Size,
    record_bar_for: Option<(Rectangle, Option<Rectangle>)>,
    /// (tests) where the recording bar's window opened.
    #[cfg(test)]
    record_opened_at: Option<Point>,
    /// The work area of the recording's screen (taskbar left out): where the bar and its lists stay.
    pub record_work: Rectangle,
    /// The recording's screen: the scale its widgets' logical px are read at (placed in physical px).
    pub record_place: platform::monitor::Place,
    thumb_drag: drag::Drag,
    /// The result widget's window is closed while the trim player is open (two widgets never
    /// show at once); its `Thumb` stays, and the window comes back with the player's close.
    thumb_away: bool,
    /// The screen the result widget was shown on (where it comes back to).
    thumb_screen: Rectangle,
    /// Where the result widget opened (physical px): a toast keeps off it (W-G).
    thumb_at: Option<Rectangle>,
    /// The Steps strip's window is hidden because Snip's toolbar sits over it (W-G).
    strip_covered: bool,
    /// The outlines of the zones hidden in the recording (R-06), one window each, and the area
    /// (logical px) each shows.
    zone_outlines: Vec<(window::Id, platform::monitor::Place)>,
    /// R-19: the ring around what is recorded: its windows, one a side, and what they show.
    area_border: Option<(
        Vec<window::Id>,
        crate::features::snip::screens::area_border::Ring,
    )>,
    /// A recording is on without a bar (the tray is its bar): the beat still runs.
    pub record_beat: bool,
    /// A-01: the floating touch button.
    touch: touch_button::Button,
}

/// What `Windows::leave_frame` took out of capture number `capture`'s grab.
#[derive(Default)]
struct Out {
    capture: u32,
    /// Where windows hide (X11): hidden, shown again as they are.
    hidden: Vec<window::Id>,
    /// Wayland (no hiding): closed, opened again after.
    pins: Vec<Pin>,
    steps: bool,
    /// The failure card (Wayland): its text and whether its details were open.
    failure: Option<(failure::Failure, bool)>,
}

/// A normal window's header state.
#[derive(Debug, Default, Clone, Copy)]
struct Chrome {
    maximised: bool,
    /// Physical px per logical px of the monitor the window is on (0: not asked yet).
    scale: f32,
    /// When the header was last pressed (a second press soon after = double-click).
    last_press: Option<Instant>,
}

/// Two header presses within this are a double-click (maximise / restore).
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

fn is_double_click(last: Option<Instant>, now: Instant) -> bool {
    last.is_some_and(|t| now.duration_since(t) <= DOUBLE_CLICK)
}

// ---- pinned images ----

/// A pinned image: its pixels live only as long as its window.
struct Pin {
    id: window::Id,
    image: image::Handle,
    /// What the window draws: `image`, or for a live pin the same with its corners
    /// masked to the frame's (made when the picture or zoom changes, not per redraw).
    shown: image::Handle,
    /// Logical size at zoom 1.
    base: Size,
    zoom: f32,
    /// The pointer is over it (the Copy / Save / Close bar shows).
    hover: bool,
    /// The PNG of its last drag-out (deleted with the pin).
    dragged: Option<DragFile>,
    /// A live pin: its source (dropped with the pin: the capture stops).
    live: Option<Live>,
}

/// What a live pin has beyond a still one.
struct Live {
    _source: live::Source,
    /// Physical px per logical px where it was pinned (a frame's size -> the window's).
    scale: f32,
    /// Its step in `OPACITY`.
    opacity: usize,
    /// Clicks pass through it now (the window ignores the pointer).
    through: bool,
    /// Ctrl decides `through` (`click::verdict`): the default where the desktop lets us read
    /// Ctrl and the pointer. Off: the pin's own button and the tray row decide.
    auto: bool,
    /// The pointer is over it without Ctrl: the hint shows.
    hint: bool,
}

/// A live pin's opacity steps (its button walks them) and their tooltips.
const OPACITY: [(f32, crate::shared::app_language::S); 4] = [
    (1.0, crate::shared::app_language::S::pin_op_100),
    (0.8, crate::shared::app_language::S::pin_op_80),
    (0.6, crate::shared::app_language::S::pin_op_60),
    (0.4, crate::shared::app_language::S::pin_op_40),
];
/// Live pins open at once: each holds a window capture and a thread.
pub const MAX_LIVE: usize = 4;

#[derive(Debug, Clone)]
pub enum PinMsg {
    /// Left button down: the OS moves the window.
    Drag,
    Zoom(mouse::ScrollDelta),
    Hover(bool),
    /// Left button down on the drag handle: OS drag of the image.
    DragOut,
    Copy,
    Save,
    Close,
    /// From a live pin's source.
    Live(live::Event),
    /// A live pin's next opacity step.
    Opacity,
    /// A live pin lets clicks pass through.
    ClickThrough,
    /// The pin's window handle (a live pin on the Ctrl rule starts being watched).
    Hwnd(Option<isize>),
    /// What the watch decided (`click::Watch`).
    Rule(click::Verdict),
}

/// A pin starts no bigger than this (logical px); a tall scrolling capture shrinks.
const PIN_MAX: Size = Size::new(1400.0, 900.0);
const PIN_ZOOM: std::ops::RangeInclusive<f32> = 0.1..=8.0;
/// Scroll pixels that count as one wheel notch.
const PIXELS_PER_NOTCH: f32 = 40.0;
/// The hover bar needs this much window (logical px) to fit; a live pin's
/// two more buttons need `LIVE_BAR_EXTRA` more width.
const PIN_BAR_ROOM: Size = Size::new(240.0, 80.0);
const LIVE_BAR_EXTRA: f32 = 80.0;

impl Pin {
    fn size(&self) -> Size {
        self.base * self.zoom
    }

    /// `shown` again, after `image` or the zoom changed.
    fn reshape(&mut self) {
        self.shown = match self.live {
            Some(_) => crate::shared::kit::thumb::round_handle(
                &self.image,
                self.size(),
                shape::radius(widget_e::PIN_CORNER),
                false,
            ),
            None => self.image.clone(),
        };
    }

    #[cfg(test)]
    fn crop(&self) -> Option<Crop> {
        crop_of(&self.image)
    }
}

#[cfg(test)]
thread_local! {
    /// Tests: the pixel copies this thread made for a pin (the UI thread must make none).
    static PIXEL_COPIES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// `image`'s pixels again, for a pin's Copy / Save / drag-out (a copy of up to 20 MB: never on
/// the UI thread); `None`: not RGBA pixels.
fn crop_of(image: &image::Handle) -> Option<Crop> {
    #[cfg(test)]
    PIXEL_COPIES.with(|n| n.set(n.get() + 1));
    let image::Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = image
    else {
        return None;
    };
    Some(Crop {
        width: *width,
        height: *height,
        rgba: pixels.to_vec(),
    })
}

/// The zoom a new pin starts at: 1, or less to fit `PIN_MAX`.
fn fit_zoom(base: Size) -> f32 {
    (PIN_MAX.width / base.width)
        .min(PIN_MAX.height / base.height)
        .min(1.0)
}

/// `zoom` after scrolling: 10 % per wheel notch, kept within `PIN_ZOOM`.
fn zoom_after(zoom: f32, delta: mouse::ScrollDelta) -> f32 {
    let notches = match delta {
        mouse::ScrollDelta::Lines { y, .. } => y,
        mouse::ScrollDelta::Pixels { y, .. } => y / PIXELS_PER_NOTCH,
    };
    (zoom * 1.1_f32.powf(notches)).clamp(*PIN_ZOOM.start(), *PIN_ZOOM.end())
}

/// Copy or Save of a pin: the registry's own finishing action.
fn finish(action: &Action, crop: Crop) {
    if let Run::Finish(run) = action.run
        && let Err(e) = run(crop)
    {
        crate::log!("{} failed: {e}", action.id);
    }
}

/// A live pin's Opacity and Click-through glyphs (in the subset font: `tests`).
const OPACITY_GLYPH: char = '\u{e5a0}'; // lucide "blend"
const THROUGH: char = '\u{e1c2}'; // lucide "mouse-pointer-2" (the design's plain cursor, also while active)

fn pin_view(pin: &Pin) -> Element<'_, PinMsg> {
    host::sized_view(WidgetKind::Pin, || pin_view_with(pin, dragout::SUPPORTED))
}

/// `pin_view`, with the drag-out chip on or off (it is Windows-only today).
fn pin_view_with(pin: &Pin, drag_out: bool) -> Element<'_, PinMsg> {
    use iced::widget::tooltip::Position as Side;
    const COPY: char = '\u{e0a2}'; // lucide "copy"
    const SAVE: char = '\u{e0b6}'; // lucide "download"
    let picture = image(pin.shown.clone())
        .width(Fill)
        .height(Fill)
        .content_fit(ContentFit::Fill);
    let mut layers = stack![picture];
    let size = pin.size();
    let room = len(PIN_BAR_ROOM.width) + pin.live.as_ref().map_or(0.0, |_| len(LIVE_BAR_EXTRA));
    if pin.hover && size.width >= room && size.height >= len(PIN_BAR_ROOM.height) {
        // the editing toolbar's Copy, Save and Drag chip: one look for one action
        let button = |glyph, message, label, keys| {
            hint(
                icon_button::icon_button(glyph, State::default(), Some(message)),
                label,
                Why::Keys(keys),
                Side::Bottom,
            )
        };
        // its word "Drag" says it: no tooltip (owner rule: only when it adds). On a
        // live pin it is a sixth item of the same tray, before the five icons.
        let drag = drag_out.then(|| chip::drag_out(PinMsg::DragOut, crate::t!(chip_drag)));
        let live = pin.live.as_ref().map(|l| {
            let tool = |glyph, message, label, on| {
                let state = State {
                    active: on,
                    focused: false,
                };
                let button = icon_button::pill_icon(glyph, state, Some(message));
                hint(button, label, Why::Icon, Side::Bottom)
            };
            row![
                tool(
                    OPACITY_GLYPH,
                    PinMsg::Opacity,
                    crate::shared::app_language::tr(OPACITY[l.opacity].1),
                    false
                ),
                tool(
                    THROUGH,
                    PinMsg::ClickThrough,
                    crate::t!(pin_through),
                    l.through
                ),
            ]
            .spacing(len(widget_e::SEGMENT_GAP))
        });
        let actions = row![
            button(COPY, PinMsg::Copy, crate::t!(c_copy), "Ctrl+C"),
            button(SAVE, PinMsg::Save, crate::t!(c_save), "Ctrl+S"),
            hint(
                icon_button::quiet_close(false, Some(PinMsg::Close)),
                crate::t!(sn_close),
                Why::Keys("Esc"),
                Side::Bottom,
            ),
        ]
        .spacing(len(widget_e::SEGMENT_GAP));
        // ONE style E tray: the icons sit straight on it (no raised segments)
        let controls = crate::dir_row![drag, live, actions]
            .spacing(len(widget_e::SEGMENT_GAP))
            .align_y(iced::Center);
        let bar = surface(Material::Tray, radius::FULL, controls).padding(iced::Padding::from([
            (len(widget_e::PIN_BAR_H) - len(size::ICON_BUTTON)) / 2.0,
            len(widget_e::PIN_BAR_PAD_X),
        ]));
        layers = layers.push(
            container(bar)
                .width(Fill)
                .height(Fill)
                .align_x(iced::alignment::Horizontal::Right)
                .align_y(iced::alignment::Vertical::Top)
                .padding(len(widget_e::PIN_BAR_INSET)),
        );
    }
    if let Some(live) = pin.live.as_ref().filter(|l| l.through && !pin.hover) {
        use crate::shared::kit::icon::glyph;
        // clicks pass through: a faint mark in the corner (the bar is out of reach), and where
        // the pointer is over it without Ctrl, how to take it
        let faint = crate::shared::kit::themes::c().text_muted;
        let mark = surface(
            Material::Tray,
            radius::FULL,
            glyph(THROUGH, widget_e::PIN_MARK).color(faint),
        )
        .padding(crate::shared::kit::tokens::space::BAR_PAD);
        layers = layers.push(
            container(mark)
                .width(Fill)
                .height(Fill)
                .align_x(iced::alignment::Horizontal::Right)
                .align_y(iced::alignment::Vertical::Top)
                .padding(len(widget_e::PIN_BAR_INSET)),
        );
        if live.hint {
            layers = layers.push(
                container(crate::shared::kit::surface::hint(crate::t!(pin_hold_ctrl)))
                    .width(Fill)
                    .height(Fill)
                    .center_x(Fill)
                    .align_y(iced::alignment::Vertical::Bottom)
                    .padding(len(widget_e::PIN_BAR_INSET)),
            );
        }
    }
    if pin.live.is_some() {
        // the design's rounded frame and thin look-coloured border (the OS's own
        // capture border, where Windows draws one, is not ours to change)
        let color = crate::shared::theme::accent_of(&crate::shared::config::look()).0;
        let framed = crate::shared::kit::surface::pin_frame(
            shape::radius(widget_e::PIN_CORNER),
            color,
            layers,
        );
        return mouse_area(framed)
            .on_press(PinMsg::Drag)
            .on_double_click(PinMsg::Close)
            .on_scroll(PinMsg::Zoom)
            .on_enter(PinMsg::Hover(true))
            .on_exit(PinMsg::Hover(false))
            .into();
    }
    // a thin rim around the picture (a pin window has no title bar)
    let pinned = surface(Material::Widget, 0.0, layers)
        .width(Fill)
        .height(Fill)
        .padding(1);
    mouse_area(pinned)
        .on_press(PinMsg::Drag)
        .on_double_click(PinMsg::Close)
        .on_scroll(PinMsg::Zoom)
        .on_enter(PinMsg::Hover(true))
        .on_exit(PinMsg::Hover(false))
        .into()
}

/// Ctrl+C and Ctrl+S in whichever window has the focus; `Windows::update`
/// ignores ids that are not pins (Esc is the one router's, `widget::esc`).
fn pin_keys() -> Subscription<Msg> {
    iced::event::listen_with(|event, _status, window| {
        let iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            ..
        }) = event
        else {
            return None;
        };
        let msg = match (&key, modifiers.command(), key.to_latin(physical_key)) {
            (_, true, Some('c')) => PinMsg::Copy,
            (_, true, Some('s')) => PinMsg::Save,
            _ => return None,
        };
        Some(Msg::Pin(window, msg))
    })
}

/// Ctrl+C that no widget took (a field copies its own selection), with its
/// window: `Msg::CopyKey`.
fn copy_keys() -> Subscription<Msg> {
    iced::event::listen_with(|event, status, window| match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            ..
        }) if status == iced::event::Status::Ignored
            && modifiers.command()
            && key.to_latin(physical_key) == Some('c') =>
        {
            Some(Msg::CopyKey(window))
        }
        _ => None,
    })
}

/// While the Steps strip is open: its window's moves (it docks once it stops)
/// and the keys of whichever window has the focus (`Windows::update` keeps
/// the strip's).
fn steps_events() -> Subscription<Msg> {
    iced::event::listen_with(|event, _status, window| match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            ..
        }) => {
            let named = match &key {
                keyboard::Key::Named(n) => Some(*n),
                _ => None,
            };
            let key = step_key(
                named,
                key.to_latin(physical_key),
                modifiers.command(),
                modifiers.shift(),
            )?;
            Some(Msg::StepKey(window, key))
        }
        _ => None,
    })
}

/// THE key map of the Steps strip: what a key is to it (`steps_events` for its own window, and
/// `strip_key` for the overlay's dispatcher). `named`: the key if it is a named one.
fn step_key(
    named: Option<keyboard::key::Named>,
    letter: Option<char>,
    ctrl: bool,
    shift: bool,
) -> Option<steps::Key> {
    use keyboard::key::Named;
    use steps::Key;
    Some(match (named, letter) {
        (Some(Named::ArrowUp), _) if ctrl => Key::MoveUp,
        (Some(Named::ArrowDown), _) if ctrl => Key::MoveDown,
        (Some(Named::ArrowUp), _) => Key::Up,
        (Some(Named::ArrowDown), _) => Key::Down,
        (Some(Named::Enter), _) => Key::Enter,
        (Some(Named::Delete), _) => Key::Delete,
        (_, Some('c')) if ctrl && shift => Key::CopyAll,
        (_, Some('c')) if ctrl => Key::Copy,
        (_, Some('z')) if ctrl => Key::Undo,
        _ => return None,
    })
}

/// The Steps strip's key an overlay event is (Snip's dispatcher hands it over while the strip
/// is never activated, `Windows::strip_takes`), through `step_key`. (The overlay's event does
/// not carry Shift: Ctrl+Shift+C reaches the strip as Ctrl+C.)
pub(crate) fn strip_key(
    event: &crate::features::circle::screens::overlay::Event,
) -> Option<steps::Key> {
    use crate::features::circle::screens::overlay::Event as E;
    use keyboard::key::Named;
    let (named, letter, ctrl) = match *event {
        E::Arrow {
            dx: 0,
            dy: -1,
            ctrl,
            ..
        } => (Some(Named::ArrowUp), None, ctrl),
        E::Arrow {
            dx: 0, dy: 1, ctrl, ..
        } => (Some(Named::ArrowDown), None, ctrl),
        E::Enter => (Some(Named::Enter), None, false),
        E::Delete => (Some(Named::Delete), None, false),
        E::Key { letter, ctrl } => (None, Some(letter), ctrl),
        _ => return None,
    };
    step_key(named, letter, ctrl, false)
}

/// A window moved to a monitor of another scale (per-monitor DPI): its lift follows (`Msg::Rescaled`).
fn rescale_events() -> Subscription<Msg> {
    iced::event::listen_with(|event, _, window| match event {
        iced::Event::Window(window::Event::Rescaled(s)) => Some(Msg::Rescaled(window, s)),
        _ => None,
    })
}

/// Every window's moves: the Steps strip docks once it stops, a dragged recording bar or result
/// widget keeps its spot. Without this the drag never reached `record_spot` (U-06 item 1).
fn move_events() -> Subscription<Msg> {
    iced::event::listen_with(|event, _, window| match event {
        iced::Event::Window(window::Event::Moved(at)) => Some(Msg::Moved(window, at)),
        _ => None,
    })
}

fn trim_events() -> Subscription<Msg> {
    use crate::features::snip::screens::trim_player::TrimKey;
    use iced::keyboard::key::Named;
    iced::event::listen_with(|event, _, window| match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            let coarse = modifiers.shift();
            let k = match key {
                keyboard::Key::Named(Named::Space) => TrimKey::Space,
                keyboard::Key::Named(Named::ArrowLeft) => TrimKey::Left { coarse },
                keyboard::Key::Named(Named::ArrowRight) => TrimKey::Right { coarse },
                keyboard::Key::Named(Named::Tab) => TrimKey::Tab,
                _ => return None,
            };
            Some(Msg::TrimKey(window, k))
        }
        _ => None,
    })
}

/// A card's window fades out, then closes (its x; owner, 2026-12-30: "not suddenly").
fn leave(id: window::Id) -> Task<Msg> {
    fade(id, false, POPUP, true).chain(close(id))
}

impl Windows {
    /// The Steps strip's window, once open.
    fn steps_window(&self) -> Option<window::Id> {
        self.steps.as_ref().and_then(|(id, _)| *id)
    }

    /// The Steps strip's window while it is up and shown (physical px): what a toolbar beside an area
    /// keeps off (`dock::beside`).
    pub fn steps_place(&self) -> Option<platform::monitor::Place> {
        let (id, strip) = self.steps.as_ref()?;
        // (hidden out of Snip's grab, X11: its window is not there to keep off)
        let id = id.filter(|id| self.out.as_ref().is_none_or(|o| !o.hidden.contains(id)));
        id.map(|_| strip.place())
    }

    /// A strip window up on `monitor` at `spot` (logical px in its work area).
    #[cfg(test)]
    pub(crate) fn show_steps_at(&mut self, monitor: platform::monitor::Place, spot: Point) {
        let mut strip = Strip::new(monitor, [0.0; 4], false);
        strip.set_spot(spot);
        self.steps = Some((Some(window::Id::unique()), strip));
    }

    /// `steps_place` as a rectangle.
    pub fn steps_rect(&self) -> Option<Rectangle> {
        self.steps_place().map(|p| p.rect())
    }

    /// Steps in the strip (`None`: no strip, or it says "Steps cleared"):
    /// Snip's toolbar shows "Add step N" while there is one.
    pub fn steps(&self) -> Option<usize> {
        let (_, strip) = self.steps.as_ref().filter(|(_, s)| !s.cleared)?;
        Some(strip.len())
    }

    /// The Studio holds the steps from now on: the strip's window goes, the steps stay
    /// (`Msg::Closed` keeps them while a Studio is open).
    pub(super) fn strip_yields_to_studio(&mut self) -> Task<Msg> {
        match self.steps.as_ref() {
            Some((Some(id), strip)) if !strip.cleared => close(*id),
            _ => Task::none(),
        }
    }

    /// The strip's `i`th step's capture (to edit it).
    pub fn step_crop(&self, i: usize) -> Option<Crop> {
        self.steps.as_ref()?.1.crop(i)
    }

    /// Adds `crop` (a snip, annotated and flattened) as the next step, or in
    /// place of the `update`th; packed on a thread. The first step opens the
    /// strip on `monitor`, inside its work area.
    pub fn add_step(
        &mut self,
        crop: Crop,
        update: Option<usize>,
        monitor: platform::monitor::Place,
    ) -> Task<Msg> {
        self.add_step_of(StepSource::Crop(crop), update, monitor)
    }

    /// `add_step` of the Studio's document: flattened on the thread too, and the Studio's sidebar
    /// shows a place for the step at once (`Studio::step_pending`).
    pub fn add_step_of(
        &mut self,
        source: StepSource,
        update: Option<usize>,
        monitor: platform::monitor::Place,
    ) -> Task<Msg> {
        let fresh = match &self.steps {
            None => true,
            Some((_, strip)) => strip.cleared && update.is_none(),
        };
        if fresh {
            // a cleared strip's steps go now (its window shows the new strip)
            let id = self.steps.take().and_then(|(id, _)| id);
            let rtl = crate::shared::kit::dir::rtl(); // the strip docks on the side the text starts
            let mut strip = Strip::new(monitor, screen::insets(monitor), rtl);
            if let Some((x, y)) = self.memory.get(
                memory::STEPS,
                host::behaviours(WidgetKind::StepsStrip).remember,
                monitor.origin,
            ) {
                strip.set_spot(Point::new(x as f32, y as f32));
            }
            self.steps = Some((id, strip));
        }
        let studio_scroll = match (update, &mut self.studio) {
            (None, Some((_, s))) => {
                s.step_pending(1);
                s.take_scroll().map_or_else(Task::none, |to| {
                    iced::widget::operation::scroll_to(
                        crate::features::snip::screens::studio::CANVAS,
                        to,
                    )
                })
            }
            _ => Task::none(),
        };
        let work = crate::app::background::background(move |tx| {
            let crop = match source {
                StepSource::Crop(crop) => crop,
                StepSource::Doc(doc) => crate::features::snip::annotate::render(&doc),
            };
            let _ = tx.unbounded_send(steps::Step::new(&crop).map(std::sync::Arc::new));
        })
        .map(move |made| match made {
            Ok(step) => Msg::Steps(steps::Msg::Ready(step, update)),
            Err(e) => {
                crate::log!("[opencircle] step not added: {e}");
                Msg::Steps(steps::Msg::Failed(e))
            }
        });
        Task::batch([work, studio_scroll])
    }

    fn on_steps(&mut self, msg: steps::Msg) -> Task<Msg> {
        let Some((id, strip)) = &mut self.steps else {
            return Task::none();
        };
        let window = *id;
        let todo = match msg {
            // F12: the step's place stays, red, and the one error card says what to do
            steps::Msg::Failed(why) => {
                strip.failed = true;
                let place = strip.place();
                let resize = match window {
                    Some(id) => self.place_steps(id, place),
                    None => Task::none(),
                };
                return Task::batch([resize, self.failure(failure::step_failed(why))]);
            }
            steps::Msg::Ready(step, update) => {
                // past the twelve, a step is not added: the pill says so
                let refused = match update {
                    Some(i) => {
                        strip.replace(i, step);
                        false
                    }
                    None => !strip.push(step),
                };
                if refused {
                    crate::log!("[opencircle] steps full: not added");
                }
                strip.cleared = false;
                strip.failed = false;
                crate::log!(
                    "[opencircle] steps: {} ({} KB in memory)",
                    strip.len(),
                    strip.bytes() / 1024
                );
                let place = strip.place();
                let placed = match window {
                    // an open Studio is the one place for the steps
                    None if self.studio.is_some() => Task::none(),
                    None => self.open_steps(place),
                    Some(id) => self.place_steps(id, place),
                };
                return match refused {
                    true => Task::batch([
                        placed,
                        self.toast(crate::t!(sn_steps_full_tip), false, None, TOAST_MS),
                    ]),
                    false => placed,
                };
            }
            steps::Msg::Expire(n) => {
                return match window {
                    Some(id) if strip.cleared && strip.clears == n => close(id),
                    _ => Task::none(),
                };
            }
            steps::Msg::Copied(ok) => return self.steps_toast(ok),
            // stopped: its window's scale now says which monitor it is on
            steps::Msg::Settle(n) => {
                return match window {
                    Some(id) => {
                        window::scale_factor(id).map(move |k| Msg::Steps(steps::Msg::Docked(n, k)))
                    }
                    None => Task::none(),
                };
            }
            // the Studio's steps are never lost by the strip's x: its window just goes
            steps::Msg::Clear if self.studio.is_some() => {
                return window.map_or_else(Task::none, close);
            }
            msg => {
                let todo = strip.update(msg);
                // where the user left it on this screen: the next strip opens there
                if let Some((screen, at)) = strip.spot() {
                    let how = host::behaviours(WidgetKind::StepsStrip).remember;
                    let at = (at.x.round() as i32, at.y.round() as i32);
                    self.memory.set(memory::STEPS, how, screen, at); // (and the next run's)
                }
                todo
            }
        };
        let Some(todo) = todo else {
            return Task::none();
        };
        match (todo, window) {
            // (no window yet: its first step is still being packed)
            (steps::Do::Drag | steps::Do::Resize | steps::Do::Cleared, None) => Task::none(),
            (steps::Do::Drag, Some(id)) => drag::start(id),
            (steps::Do::Resize, Some(id)) => {
                let place = strip.place();
                self.place_steps(id, place)
            }
            (steps::Do::Cleared, Some(id)) => {
                let clears = strip.clears;
                let place = strip.place();
                let place = self.place_steps(id, place);
                // (`expire` closes it on the beat)
                let rule = Dismiss::once(steps::UNDO_MS);
                self.strip_undo = Some((clears, Countdown::new(rule, Instant::now())));
                place
            }
            (steps::Do::Wait(moves), _) => {
                crate::app::background::settle(moves, |n| Msg::Steps(steps::Msg::Settle(n)))
            }
            (steps::Do::OpenStudio, _) => self.open_studio(None),
            // the same Snip as the shortcut: its toolbar then offers "Add step N"
            (steps::Do::AddStep, _) => Task::done(start_snip()),
            (steps::Do::Edit(i), _) => Task::done(Msg::EditStep(i)),
            // (decode + encode + clipboard all off the UI thread)
            (steps::Do::Copy(i), _) => {
                let step = strip.step(i);
                crate::app::background::background(move |tx| {
                    let ok = step.and_then(|s| s.crop()).is_some_and(copy_image);
                    let _ = tx.unbounded_send(ok);
                })
                .map(|ok| Msg::Steps(steps::Msg::Copied(ok)))
            }
            (steps::Do::CopyAll, _) => {
                use crate::shared::kit::themes::c;
                let held = strip.held();
                let colours = [c().bg, c().accent, c().rim].map(|c| c.into_rgba8());
                let rtl = strip.rtl;
                crate::app::background::background(move |tx| {
                    let crops = steps::decode_all(&held);
                    let ok = steps::stack_numbered(&crops, colours, rtl).is_some_and(copy_image);
                    let _ = tx.unbounded_send(ok);
                })
                .map(|ok| Msg::Steps(steps::Msg::Copied(ok)))
            }
        }
    }

    /// Puts the strip's window `id` at `place`. Wayland: winit applies a
    /// program's resize without a `Resized` event, so iced kept drawing the old
    /// size and the compositor stretched it (Copy all pushed out of the window):
    /// the strip's window is replaced by one opened at the new size instead.
    fn place_steps(&mut self, id: window::Id, place: platform::monitor::Place) -> Task<Msg> {
        if platform::monitor::can_hide_windows() {
            return platform::monitor::place_window(id, place);
        }
        let open = self.open_steps(place); // the strip's window is the new one now
        Task::batch([open, close(id)])
    }

    /// The strip's window at `place` (physical px): floating (so out of
    /// captures), faded in once there.
    fn open_steps(&mut self, place: platform::monitor::Place) -> Task<Msg> {
        // never a Snip target nor in its grab, and above its overlay (P-09)
        let (id, open) = host::open(
            WidgetKind::StepsStrip,
            window::Settings {
                size: place.size(),
                position: Position::Specific(place.logical_origin()),
                visible: false,
                resizable: false,
                ..window::Settings::default()
            },
            host::sized(WidgetKind::StepsStrip, || half(steps::RADIUS)),
            POPUP,
        );
        if let Some((window, _)) = &mut self.steps {
            *window = Some(id);
        }
        // Windows: owned by the overlay (always above it, its clicks its own) and, while the
        // overlay is up, never activated (the keys stay with the overlay, which hands the
        // strip its own): P-09, G7
        let b = host::behaviours(WidgetKind::StepsStrip);
        let locked = match (self.overlay, self.overlay_up) {
            (Some(_), true) => focus::lock(id),
            _ => Task::none(),
        };
        let above = stacking::on_open(b, id, self.overlay);
        spawn::placed(id, open.chain(locked), Some(place), POPUP).chain(above)
    }

    /// Snip's overlay shows (`up`) or went. Windows: while it is up a click on the strip never
    /// activates it (its keys reach it through the overlay, `strip_takes`); once it is gone
    /// the strip takes keys after a click. (The App asks for the unlock only after the focus
    /// is handed back from the strip, `refocus_from_strip`.)
    pub fn overlay_up(&mut self, up: bool) -> Task<Msg> {
        self.overlay_up = up;
        if !up {
            let back = self.cover_strip(false);
            return back.chain(self.overlay_up_locks(up));
        }
        self.overlay_up_locks(up)
    }

    fn overlay_up_locks(&self, up: bool) -> Task<Msg> {
        match (self.steps_window(), self.overlay) {
            (Some(id), Some(_)) if up => focus::lock(id),
            (Some(id), Some(_)) => focus::unlock(id),
            _ => Task::none(),
        }
    }

    /// W-G: Snip's toolbar is (`over`) the shown Steps strip: the toolbar wins, as it must stay
    /// reachable (the strip is owned by the overlay, always above it), so the strip's window steps
    /// aside while they overlap and is shown again when they do not.
    pub fn cover_strip(&mut self, over: bool) -> Task<Msg> {
        let Some(id) = self.steps_window().filter(|_| over != self.strip_covered) else {
            return Task::none();
        };
        self.strip_covered = over;
        match over {
            true => window::set_mode(id, window::Mode::Hidden),
            false => show(id, window::Mode::Windowed),
        }
    }

    /// The strip's window is hidden under Snip's toolbar (`cover_strip`).
    #[cfg(test)]
    pub fn strip_covered(&self) -> bool {
        self.strip_covered
    }

    /// Whether the strip takes `key` from the overlay's dispatcher: it is open and a step is
    /// picked (a click or the arrows). With none picked the overlay's own keys stay its own
    /// (Enter takes the screen, the arrows nudge the area).
    pub fn strip_takes(&self) -> bool {
        // (Windows only: elsewhere the strip is out of Snip and the overlay has no owner)
        self.overlay.is_some()
            && self.overlay_up
            && self.steps_window().is_some()
            && self.strip_focus().is_some()
    }

    /// Lets go of the strip's picked step.
    pub fn strip_unpick(&mut self) {
        if let Some((_, s)) = &mut self.steps {
            s.unpick();
        }
    }

    /// The step the strip's keys act on.
    pub fn strip_focus(&self) -> Option<usize> {
        self.steps.as_ref().and_then(|(_, s)| s.focus())
    }

    /// Windows: the strip above every overlay window again (the ones over the other
    /// screens open after the first): topmost, never activated.
    pub fn raise_strip(&self) -> Task<Msg> {
        match self.steps_window() {
            Some(id) => stacking::reraise(host::behaviours(WidgetKind::StepsStrip), id),
            None => Task::none(),
        }
    }

    /// Whether a window that answers Esc is open (`esc::pressed` listens only then).
    fn hears_esc(&self) -> bool {
        !self.pins.is_empty()
            || self.tray_menu.is_some()
            || self.failure.is_some()
            || self.trim_player_window().is_some()
    }

    /// The widget kind of the window `id`, for the kinds that answer Esc.
    fn esc_kind(&self, id: window::Id) -> Option<WidgetKind> {
        if self.pins.iter().any(|p| p.id == id) {
            Some(WidgetKind::Pin)
        } else if self.failure.as_ref().is_some_and(|(w, ..)| *w == id) {
            Some(WidgetKind::Failure)
        } else if self.tray_menu.as_ref().is_some_and(|(w, _)| *w == id) {
            Some(WidgetKind::TrayMenu)
        } else if self.trim_player_window() == Some(id) {
            Some(WidgetKind::TrimPlayer)
        } else {
            None
        }
    }

    /// Esc in the window `id` (`esc::pressed`, the only listener): what its widget asked,
    /// `Behaviours::esc`. A window that is no widget's (the key feed reports every window)
    /// does nothing.
    fn on_esc(&mut self, id: window::Id) -> Task<Msg> {
        use crate::features::snip::screens::trim_player::TrimKey;
        // An open failure card closes on Esc in ANY of our windows (as before the router)
        let failure = self.failure_close();
        let Some(kind) = self.esc_kind(id) else {
            return failure;
        };
        let routed = match host::behaviours(kind).esc {
            Esc::Close => match kind {
                WidgetKind::Pin => self.on_pin(id, PinMsg::Close),
                WidgetKind::Failure => self.failure_close(),
                WidgetKind::TrayMenu => {
                    self.update(Msg::TrayMenu(tray_menu::Msg::Key(tray_menu::Key::Escape)))
                }
                _ => close(id),
            },
            // the trim player's own question (the App answers it: `TrimKey::Esc`)
            Esc::Ask => Task::done(Msg::TrimKey(id, TrimKey::Esc)),
            Esc::Ignore | Esc::Back => Task::none(),
        };
        Task::batch([failure, routed])
    }

    /// "Copied" (or why not) under the strip.
    fn steps_toast(&mut self, ok: bool) -> Task<Msg> {
        let text = match ok {
            true => copy::COPIED_PILL.to_string(),
            false => t!(pill_cant_copy).to_string(),
        };
        let text = text.as_str();
        let Some((_, strip)) = &self.steps else {
            return Task::none();
        };
        let at = strip.under(toast_size(text));
        self.toast(text, ok, Some(at), TOAST_MS)
    }
}

/// The message that starts a Snip (what the tray's Snip does): the Steps strip's "+" and the
/// Studio's New snip send it.
fn start_snip() -> Msg {
    Msg::Run(crate::Trigger::Quick(
        Instant::now(),
        crate::shared::config::QuickAction {
            action: "snip".into(),
            shortcut: String::new(),
            target: crate::shared::config::Target::Circle,
            live: false,
        },
    ))
}

/// `crop` on the clipboard through THE copy path (Win+V history too).
fn copy_image(crop: Crop) -> bool {
    match copy::ACTION.run {
        Run::Finish(run) => run(crop).is_ok(),
        _ => false,
    }
}

/// What the tray's row `entry` starts, once what just left the screen is off it (a capture waits
/// `SETTLE`: a thread sleeps, the UI never waits).
fn run_settled(entry: platform::tray::Entry) -> Task<Msg> {
    let trigger = entry.trigger(std::time::Instant::now());
    let settle = match entry.captures() {
        true => platform::tray::SETTLE,
        false => Duration::ZERO,
    };
    Task::future(async move {
        let (done, wait) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            std::thread::sleep(settle);
            let _ = done.send(());
        });
        let _ = wait.await;
        Msg::Run(trigger)
    })
}

/// F1 (Help) in whichever of our windows has the focus.
fn help_key() -> Subscription<Msg> {
    iced::event::listen_with(|event, _status, _window| match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::F1),
            ..
        }) => Some(Msg::F1),
        _ => None,
    })
}

/// While the tray menu is open: its keys (Esc is the router's; it has the focus; it closes when it loses it) and
/// any window's focus loss.
fn tray_menu_events() -> Subscription<Msg> {
    use keyboard::key::Named;
    iced::event::listen_with(|event, _status, window| match event {
        iced::Event::Window(window::Event::Unfocused) => Some(Msg::Unfocused(window)),
        iced::Event::Window(window::Event::Focused) => Some(Msg::Focused(window)),
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(named),
            ..
        }) => {
            let key = match named {
                Named::ArrowUp => tray_menu::Key::Up,
                Named::ArrowDown => tray_menu::Key::Down,
                Named::Enter | Named::Space => tray_menu::Key::Enter,
                _ => return None,
            };
            Some(Msg::TrayMenu(tray_menu::Msg::Key(key)))
        }
        _ => None,
    })
}

impl Windows {
    /// Call from `boot`: applies the saved theme, reads the OS theme, and opens
    /// the onboarding when there is no config file yet (first run).
    pub fn start(&mut self) -> Task<Msg> {
        theme::apply(config::current().theme);
        crate::shared::kit::motion::refresh();
        let mut tasks = vec![iced::system::theme().map(Msg::OsTheme), test_hook()];
        // first run (no file) or one whose onboarding was closed before Finish
        let exists = Config::path().map(|p| p.exists());
        if let Some(exists) = exists.filter(|e| !config::current().onboarded(*e)) {
            if !exists {
                // from now on the file exists, but onboarding is not over until its Finish
                config::update_in_background(|c| c.general.onboarding_pending = true);
            }
            tasks.push(self.open(Kind::Onboarding));
        } else {
            tasks.push(self.taken_once(crate::shared::platform::hotkey::taken_shortcuts()));
        }
        Task::batch(tasks)
    }

    /// With no tray to reach the app from: the onboarding while it is open (first run), else Settings.
    pub fn open_main(&mut self) -> Task<Msg> {
        self.open(match self.onboarding.is_some() {
            true => Kind::Onboarding,
            false => Kind::Settings,
        })
    }

    /// Shortcuts another app holds (`taken`, refused at the start): one quiet
    /// notice, once; the next start with the same ones says nothing (Settings
    /// shows each such row's note).
    fn taken_once(&mut self, taken: Vec<String>) -> Task<Msg> {
        let told = config::current().general.shortcuts_taken_shown;
        let notice = taken_notice(&taken, &told);
        if taken != told {
            std::thread::spawn(move || {
                if let Err(e) = config::update(|c| c.general.shortcuts_taken_shown = taken) {
                    crate::log!("[opencircle] the taken shortcuts were not saved: {e}");
                }
            });
        }
        match notice {
            Some(text) => self.toast(&text, Tone::Neutral, None, NOTICE_MS),
            None => Task::none(),
        }
    }

    /// The Settings window is open.
    pub(crate) fn settings_open(&self) -> bool {
        self.settings.is_some()
    }

    /// The open window of this kind, if any.
    pub(crate) fn id(&self, kind: Kind) -> Option<window::Id> {
        match kind {
            Kind::Settings => self.settings.as_ref().map(|(id, _)| *id),
            Kind::Onboarding => self.onboarding.as_ref().map(|(id, _)| *id),
            Kind::Permission => self.permission.as_ref().map(|(id, _)| *id),
            Kind::Studio => self.studio_window(),
        }
    }

    /// Pins `crop` (physical px, `scale` per logical px: its monitor's) in its
    /// own always-on-top window, its top-left at `at` (physical desktop px, on
    /// any monitor) or centred. Any number can be open.
    pub fn pin(&mut self, crop: Crop, at: Option<(i32, i32)>, scale: f32) -> Task<Msg> {
        self.open_pin(crop, at, scale, 0.0).1
    }

    fn open_pin(
        &mut self,
        crop: Crop,
        at: Option<(i32, i32)>,
        scale: f32,
        corner: f32,
    ) -> (window::Id, Task<Msg>) {
        let scale = scale.max(0.1);
        let base = Size::new(crop.width as f32, crop.height as f32) * (1.0 / scale);
        let zoom = fit_zoom(base);
        let px = |v: f32| (v * scale).round() as u32;
        let place = at.map(|origin| platform::monitor::Place {
            origin,
            px: (px(base.width * zoom), px(base.height * zoom)),
            scale,
        });
        let (id, open) = host::open(
            WidgetKind::Pin,
            window::Settings {
                size: base * zoom,
                position: spawn::position(place, Position::Centered),
                // placed first, then faded in (below)
                visible: place.is_none(),
                resizable: false,
                ..window::Settings::default()
            },
            corner, // a still picture: square; a live pin: the design's rounded frame
            POPUP,
        );
        // At its exact place in physical px before it shows: iced places a new
        // window in logical px at the scale of the monitor it opens on, not the
        // one it goes to (#149; a pin of another screen at another scale).
        let open = spawn::placed(id, open, place, POPUP);
        crate::log!("[opencircle] pinned {}x{}", crop.width, crop.height);
        let handle = image::Handle::from_rgba(crop.width, crop.height, crop.rgba);
        self.pins.push(Pin {
            id,
            shown: handle.clone(),
            image: handle,
            base,
            zoom,
            hover: false,
            dragged: None,
            live: None,
        });
        (id, open)
    }

    /// Live pins open now.
    fn live_pins(&self) -> usize {
        self.pins.iter().filter(|p| p.live.is_some()).count()
    }

    /// A live pin of `region` (physical desktop px) of the window `source`,
    /// showing `first` until the window's first frame: a pin (as `pin`) whose
    /// picture keeps following that part of the window (`capture::live`). At
    /// most `MAX_LIVE`; a region beside the window's client area is refused (a toast).
    pub fn live_pin(
        &mut self,
        source: isize,
        region: crate::shared::platform::capture::window_rect::WinRect,
        first: Crop,
        at: Option<(i32, i32)>,
        scale: f32,
    ) -> Task<Msg> {
        if self.live_pins() >= MAX_LIVE {
            return self.toast(t!(pill_pins_max), Tone::Neutral, None, TOAST_MS);
        }
        let Some(pick) = (live::geom(source).ok()).and_then(|g| live::pick(region, &g)) else {
            let text = t!(pill_pins_pick);
            return self.toast(text, Tone::Neutral, None, TOAST_MS);
        };
        let (id, open) = self.open_pin(first, at, scale, shape::radius(widget_e::PIN_CORNER));
        // passing clicks through is the default where Ctrl can be read to take them back
        let auto = pointer::can_probe();
        let open = match auto {
            true => open
                .chain(click_through::set(id, true))
                .chain(platform::windows::hwnd(id).map(move |raw| Msg::Pin(id, PinMsg::Hwnd(raw)))),
            false => open,
        };
        let (tx, rx) = iced::futures::channel::mpsc::unbounded();
        let (source, run) = live::source(source, pick, move |e| tx.unbounded_send(e).is_ok());
        if let Err(e) = std::thread::Builder::new()
            .name("live pin".into())
            .spawn(run)
        {
            crate::log!("cannot start a thread: {e}");
        }
        if let Some(pin) = self.pins.last_mut() {
            pin.live = Some(Live {
                _source: source,
                scale,
                opacity: 0,
                through: auto,
                auto,
                hint: false,
            });
            pin.reshape();
        }
        crate::log!("[opencircle] live pin {}x{} of a window", pick.w, pick.h);
        let frames = Task::stream(rx).map(move |e| Msg::Pin(id, PinMsg::Live(e)));
        Task::batch([open, frames])
    }

    /// The tray menu's "Make pins clickable": every live pin takes clicks again.
    fn clickable_pins(&mut self) -> Task<Msg> {
        let through = self.pins.iter_mut().filter_map(|p| {
            let live = p.live.as_mut().filter(|l| l.through || l.auto)?;
            let was = std::mem::replace(&mut live.through, false);
            (live.auto, live.hint) = (false, false);
            self.watch.active(p.id, false);
            was.then(|| click_through::set(p.id, false))
        });
        Task::batch(through.collect::<Vec<_>>())
    }

    /// (auto, through, hint) of the first live pin: what the Ctrl rule decided (tests).
    #[cfg(test)]
    fn rule_state(&self) -> (bool, bool, bool) {
        let l = self.pins[0].live.as_ref().unwrap();
        (l.auto, l.through, l.hint)
    }

    /// Some live pin lets clicks pass through (the tray menu offers them back).
    fn pins_through(&self) -> bool {
        (self.pins.iter()).any(|p| p.live.as_ref().is_some_and(|l| l.through))
    }

    /// A small message window: the toast pill (`screens::toast`) with `text`,
    /// floating over everything for `ms`, at `at` (physical desktop px, its
    /// monitor's scale) or centred. `tone` colours its dot (`true` = done,
    /// `false` = failed). The window is exactly the pill (see `floating`), so
    /// nothing shows around it.
    pub fn toast(
        &mut self,
        text: &str,
        tone: impl Into<Tone>,
        at: Option<platform::monitor::Place>,
        ms: u64,
    ) -> Task<Msg> {
        self.toast_with(text, tone, at, ms, None)
    }

    /// `toast` with an action word after the text ("Snip closed . Undo"):
    /// pressing it sends `Msg::ToastAction`.
    pub fn toast_with(
        &mut self,
        text: &str,
        tone: impl Into<Tone>,
        at: Option<platform::monitor::Place>,
        ms: u64,
        action: Option<&'static str>,
    ) -> Task<Msg> {
        let size = match action {
            Some(a) => spoken_as(WidgetKind::Toast, || {
                crate::shared::kit::toast::size_with_action(text, a)
            }),
            None => toast_size(text),
        };
        self.toast_window(text, tone, at, ms, action, size).1
    }

    /// "Exported . <name>" with Open and Show in folder, for what an export made at
    /// `path`; it dismisses itself (one card at a time).
    pub fn exported(&mut self, path: std::path::PathBuf) -> Task<Msg> {
        self.exported_for(path, EXPORTED_MS)
    }

    fn exported_for(&mut self, path: std::path::PathBuf, ms: u64) -> Task<Msg> {
        if self.quiet {
            self.hold_card(path, ms);
            return Task::none();
        }
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let text = crate::shared::app_language::fmt(
            crate::shared::app_language::S::st_exported_card,
            &[&name],
        );
        let old = self.exported.take().map(|(id, _)| close(id));
        let size = spoken_as(WidgetKind::Toast, || {
            crate::shared::kit::toast::size_with_actions(
                &text,
                &[t!(st_card_open), t!(st_show_folder)],
            )
        });
        let (id, open) = self.toast_window(&text, true, None, ms, None, size);
        self.exported = Some((id, path));
        Task::batch([old.unwrap_or_else(Task::none), open])
    }

    /// The card's Open (`open`) or Show in folder; the card goes.
    fn exported_act(&mut self, open: bool) -> Task<Msg> {
        let Some((id, path)) = self.exported.take() else {
            return Task::none();
        };
        let done = match open {
            true => platform::sys::open::open_file(&path),
            false => platform::sys::open::show_in_folder(&path),
        };
        if let Err(e) = done {
            crate::log!("[opencircle] cannot open {}: {e}", path.display());
        }
        close(id)
    }

    /// The toast window of `size`: its pill is `text`, gone after `ms`.
    fn toast_window(
        &mut self,
        text: &str,
        tone: impl Into<Tone>,
        at: Option<platform::monitor::Place>,
        ms: u64,
        action: Option<&'static str>,
        size: Size,
    ) -> (window::Id, Task<Msg>) {
        let tone = tone.into();
        if self.quiet {
            self.hold_toast(text, tone, at, ms, action);
            return (window::Id::unique(), Task::none());
        }
        // a new message replaces the old one at once; one with an action word (Undo), an
        // error (only a newer error takes its place) and the "Exported" card stay, and the
        // new one keeps off them
        let card = self.exported.as_ref().map(|(id, _)| *id);
        let old: Vec<window::Id> = (self.toasts.iter())
            .filter(|(id, _, shown, action)| {
                action.is_none()
                    && Some(*id) != card
                    && (*shown != Tone::Error || tone == Tone::Error)
            })
            .map(|(id, ..)| *id)
            .collect();
        self.toasts.retain(|(id, ..)| !old.contains(id));
        self.toast_clock.retain(|(id, _)| !old.contains(id));
        self.toast_at
            .retain(|(t, _)| self.toasts.iter().any(|(i, ..)| i == t));
        let kept: Vec<Rectangle> = self.toast_at.iter().map(|(_, p)| p.rect()).collect();
        let replaced = Task::batch(old.into_iter().map(gone_now));
        let at = at.map(|mut p| {
            for r in &kept {
                if p.rect().intersects(r) {
                    p.origin.1 = (r.y - p.px.1 as f32 - 8.0 * p.scale).round() as i32;
                }
            }
            p
        });
        // none asked: centred on the active screen (owner, 2026-11-29), off the Steps strip and
        // the result widget (W-G)
        let at = at.or_else(|| {
            let centred = Spot::Centre.place_active(None, size, false)?;
            let work = screen::work_area(screen::active(None)?).rect();
            let blocked: Vec<Rectangle> = (self.steps_rect().into_iter())
                .chain(self.thumb_at.filter(|_| self.record_thumb.is_some()))
                .chain(kept.iter().copied())
                .collect();
            let to = crate::shared::widget::spot::clear_of(
                centred.rect(),
                work,
                centred.scale,
                &blocked,
            );
            Some(platform::monitor::Place {
                origin: (to.x.round() as i32, to.y.round() as i32),
                ..centred
            })
        });
        let (id, open) = host::open(
            WidgetKind::Toast,
            window::Settings {
                size,
                position: spawn::position(at, Position::Centered),
                // placed first, then faded in (below)
                visible: at.is_none(),
                resizable: false,
                ..window::Settings::default()
            },
            host::sized(WidgetKind::Toast, || half(toast::RADIUS)),
            TOAST,
        );
        // At its exact place in physical px before it fades in (its rise moves
        // from there): iced places a new window in logical px at the scale of
        // the monitor it opens on, not the one it goes to (#149).
        let open = spawn::placed(id, open, at, TOAST);
        self.toast_at.extend(at.map(|p| (id, p)));
        self.toasts.push((id, text.to_string(), tone, action));
        // gone after `ms` (on the beat, `expire`): fades out
        self.toast_clock
            .push((id, Countdown::new(Dismiss::once(ms), Instant::now())));
        (id, Task::batch([replaced, open]))
    }

    /// An action toast's timer line is on screen (it needs the frame clock).
    fn timer_lines(&self) -> bool {
        (self.toasts.iter()).any(|(.., action)| action.is_some())
    }

    /// Something here counts down on the beat (`expire`).
    pub(crate) fn counting(&self) -> bool {
        !self.toast_clock.is_empty() || self.strip_undo.is_some()
    }

    /// The beat came at `now`: the toasts whose time is up fade out, and a cleared strip's
    /// Undo runs out. One clock, no thread per toast.
    pub fn expire(&mut self, now: Instant) -> Task<Msg> {
        let hold = Hold::default();
        let mut gone = Vec::new();
        for (id, count) in &mut self.toast_clock {
            if count.tick(now, hold) {
                gone.push(*id);
            }
        }
        self.toast_clock.retain(|(id, _)| !gone.contains(id));
        let mut tasks: Vec<_> = gone.into_iter().map(close).collect();
        if let Some((n, count)) = &mut self.strip_undo
            && count.tick(now, hold)
        {
            let n = *n;
            self.strip_undo = None;
            tasks.push(Task::done(Msg::Steps(steps::Msg::Expire(n))));
        }
        Task::batch(tasks)
    }

    /// Closes the toasts that carry an action word (the "Snip closed . Undo" pill): one
    /// slot, one pill on screen.
    pub fn close_action_toasts(&mut self) -> Task<Msg> {
        self.drop_held_actions();
        let gone: Vec<window::Id> = (self.toasts.iter())
            .filter(|(.., action)| action.is_some())
            .map(|(id, ..)| *id)
            .collect();
        self.toasts.retain(|(.., action)| action.is_none());
        self.toast_clock.retain(|(id, _)| !gone.contains(id));
        Task::batch(gone.into_iter().map(close))
    }

    /// The open toasts' text and whether each says done (tests).
    #[cfg(test)]
    pub fn toasts(&self) -> Vec<(String, bool)> {
        (self.toasts.iter())
            .map(|(_, text, tone, _)| (text.clone(), *tone == Tone::Ok))
            .collect()
    }

    /// Forgets the open ones, so a test sees only what comes next.
    #[cfg(test)]
    pub fn clear_toasts(&mut self) {
        self.take_toasts();
        self.held.clear();
    }

    /// Help (F1 in any of our windows, the tray row): the main window on its Help page.
    pub fn open_help(&mut self) -> Task<Msg> {
        self.open_page(settings::Section::Help)
    }

    /// Someone new to the app: its setup is open.
    pub fn first_run(&self) -> bool {
        self.onboarding.is_some()
    }

    /// The main window on `section`.
    fn open_page(&mut self, section: settings::Section) -> Task<Msg> {
        let was = self.id(Kind::Settings).is_some();
        let open = self.open(Kind::Settings);
        let page = settings::Message::Section(section);
        let page = match was {
            true => self.update(Msg::Settings(page)),
            // (a window just opening has no picture to turn from)
            false => self.settings_message(page),
        };
        Task::batch([open, page])
    }

    /// Whether Help shows (tests).
    #[cfg(test)]
    pub fn help_open(&self) -> bool {
        (self.settings.as_ref()).is_some_and(|(_, s)| s.shows(settings::Section::Help))
    }

    /// The update card (release notes) with `card`; replaces an open one's content.
    pub fn update_card(&mut self, card: update_card::Card) -> Task<Msg> {
        let size = spoken_as(WidgetKind::UpdateCard, || card.size());
        let old = self.update_card.take().map(|(id, _)| id);
        // Wayland can't resize it in place (`monitor::resize`): a new window replaces it
        let reuse = old.filter(|_| platform::monitor::can_hide_windows());
        if let Some(id) = reuse {
            self.update_card = Some((id, card));
            let radius = host::sized(WidgetKind::UpdateCard, || half(update_card::RADIUS));
            return platform::monitor::resize(id, size).chain(platform::windows::cut(id, radius));
        }
        let place = Spot::Centre.place_active(None, size, false);
        let (id, open) = host::open(
            WidgetKind::UpdateCard,
            window::Settings {
                size,
                position: spawn::position(place, Position::Centered),
                visible: place.is_none(),
                resizable: false,
                ..window::Settings::default()
            },
            host::sized(WidgetKind::UpdateCard, || half(update_card::RADIUS)),
            POPUP,
        );
        self.update_card = Some((id, card));
        let open = spawn::placed(id, open, place, POPUP);
        match old {
            Some(old) => Task::batch([open, close(old)]),
            None => open,
        }
    }

    /// What's new (`whats_new`): one at a time, on the active screen's middle.
    pub fn open_news(&mut self) -> Task<Msg> {
        if let Some((id, _)) = &self.news {
            return foreground(*id);
        }
        let Some(news) = whats_new::News::new() else {
            return Task::none();
        };
        let size = spoken_as(WidgetKind::UpdateCard, || news.size());
        let place = Spot::Centre.place_active(None, size, false);
        let (id, open) = host::open(
            WidgetKind::UpdateCard,
            window::Settings {
                size,
                position: spawn::position(place, Position::Centered),
                visible: place.is_none(),
                resizable: false,
                ..window::Settings::default()
            },
            host::sized(WidgetKind::UpdateCard, || half(whats_new::RADIUS)),
            POPUP,
        );
        self.news = Some((id, news));
        spawn::placed(id, open, place, POPUP)
    }

    /// The update pill (`pill`; `None` = it goes): docked above the tray, bottom
    /// right of the main screen, 16 px from its edge and 12 px above the taskbar
    /// (GNOME on Wayland places it itself). Never takes the focus. A new pill
    /// replaces the open one.
    pub fn update_pill(&mut self, pill: Option<update_pill::Pill>) -> Task<Msg> {
        let old = self.update_pill.take().map(|(id, ..)| close(id));
        let Some(pill) = pill else {
            return old.unwrap_or_else(Task::none);
        };
        let size = spoken_as(WidgetKind::UpdatePill, || pill.size());
        let place = pill_place(size);
        let (id, open) = host::open(
            WidgetKind::UpdatePill,
            window::Settings {
                size,
                position: spawn::position(place, Position::Default),
                visible: place.is_none(),
                resizable: false,
                ..window::Settings::default()
            },
            host::sized(WidgetKind::UpdatePill, || half(update_pill::RADIUS)),
            TOAST,
        );
        let open = spawn::placed(id, open, place, TOAST);
        self.update_pill = Some((id, pill, Instant::now()));
        self.pill_turn = 0.0;
        Task::batch([old.unwrap_or_else(Task::none), open])
    }

    /// The config was written outside Settings: an open Settings window shows it.
    pub fn refresh_config(&mut self) {
        if let Some((_, s)) = &mut self.settings {
            s.adopt(&crate::shared::config::current());
        }
    }

    /// The update's state changed (a check answered, an update now waits):
    /// Settings > General shows it.
    pub fn refresh_update(&mut self) {
        if let Some((_, s)) = &mut self.settings {
            let waiting = crate::shared::update::offer().map(|o| (o.version, o.how));
            s.set_update(waiting, crate::shared::update::checked());
        }
    }

    /// The update pill shown now, if any.
    pub fn shown_pill(&self) -> Option<&update_pill::Kind> {
        self.update_pill.as_ref().map(|(_, p, _)| &p.kind)
    }

    /// The What's new card of the update waiting now (Settings > What's new).
    fn whats_next(&mut self) -> Task<Msg> {
        match crate::shared::update::offer() {
            Some(o) => self.update_card(update_card::Card::preview(&o.version, &o.notes, &o.url)),
            None => Task::none(),
        }
    }

    /// The tray menu at the tray icon (`icon`: physical px), with the keyboard; `live_on` = live
    /// translate runs (its row's ✓). An open one goes first (a second right-click).
    pub fn tray_menu(&mut self, icon: [i32; 4], live_on: bool) -> Task<Msg> {
        let cfg = config::current();
        let mut menu = tray_menu::Menu::new(&cfg.labs, &cfg, live_on);
        if let Some(label) = platform::tray::update_label() {
            menu = menu.with_update(label);
        }
        if self.pins_through() {
            menu = menu.with_click_pins();
        }
        spoken(|| menu.fit(config::widget_size(), platform::tray::room(icon)));
        let size = host::sized(WidgetKind::TrayMenu, || spoken(|| menu.size()));
        let place = platform::tray::menu_place(icon, size);
        crate::log!(
            "[opencircle] tray menu at {:?} (icon {icon:?})",
            place.origin
        );
        self.open_menu(menu, size, place)
    }

    /// The tray menu's window, for the tray icon or the touch button: an open one goes first.
    fn open_menu(
        &mut self,
        menu: tray_menu::Menu,
        size: Size,
        place: platform::monitor::Place,
    ) -> Task<Msg> {
        let before = match self.tray_menu.take() {
            Some((id, _)) => window::close(id),
            None => Task::none(),
        };
        let how = menu.motion();
        let (id, open) = host::open(
            WidgetKind::TrayMenu,
            window::Settings {
                size,
                position: Position::Specific(place.logical_origin()),
                resizable: false,
                ..window::Settings::default()
            },
            host::sized(WidgetKind::TrayMenu, || {
                shape::radius(half(tray_menu::RADIUS))
            }),
            how,
        );
        self.tray_menu = Some((id, menu));
        // the exact place in physical px, whatever scale iced moved the window at
        let placed = platform::monitor::place_window(id, place);
        Task::batch([
            before,
            open.discard()
                .chain(placed)
                .chain(focus::gain(host::behaviours(WidgetKind::TrayMenu), id)),
        ])
    }

    /// The tray menu leaves; a chosen `entry` runs once it is off the screen (a capturing one
    /// after the screen redrew what it covered too).
    fn leave_tray_menu(&mut self, entry: Option<platform::tray::Entry>) -> Task<Msg> {
        // the touch button's slices go back into it first
        if let Some((_, menu)) = self.tray_menu.as_mut()
            && menu.play_out(entry)
        {
            return Task::none();
        }
        let Some((id, menu)) = self.tray_menu.take() else {
            return Task::none();
        };
        if menu.is_touch() && entry.is_none() && !self.touch_went_elsewhere() {
            self.touch_give_back();
        }
        let Some(entry) = entry else {
            return close(id);
        };
        if entry == platform::tray::Entry::ClickPins {
            return Task::batch([close(id), self.clickable_pins()]);
        }
        // the button's rows act on the button's screen
        if menu.is_touch() && entry.captures() {
            self.touch_aim();
        }
        // after the fade-out (`close` waits for it)
        close(id).chain(run_settled(entry))
    }

    /// Linux: our floating windows that are out of captures (`Behaviours::leaves`: by
    /// their `Capture`, so a new `Out` widget is covered; the toast is the one `In`
    /// that leaves) out of capture number `capture`'s grab: no OS call keeps a window
    /// out of an X11 grab or the Wayland portal's shot (Windows: every floating window
    /// is out of every capture, `windows::floating`, so `None` there). `snip`: Snip's
    /// grab keeps `Out` ones in (it may pick one) and drops the unpicked (the strip).
    /// Hidden where windows hide, else closed (pills for good; the others open again in
    /// `back_in_frame`). `None`: nothing new to take out (the grab needn't wait).
    pub fn leave_frame(&mut self, capture: u32, snip: bool) -> Option<Task<Msg>> {
        if cfg!(windows) {
            // only our messages may be in it: the system refused to keep one out
            return self.clear_for_picture();
        }
        self.leave_frame_as(capture, platform::monitor::can_hide_windows(), snip)
    }

    pub(crate) fn leave_frame_as(
        &mut self,
        capture: u32,
        can_hide: bool,
        snip: bool,
    ) -> Option<Task<Msg>> {
        let leaves = |kind| host::behaviours(kind).leaves(snip);
        let had = self.out.is_some();
        let mut out = self.out.take().unwrap_or_default();
        out.capture = capture; // still out: this grab's now
        let mut gone: Vec<window::Id> = Vec::new();
        if leaves(WidgetKind::Toast) {
            gone.extend(self.take_toasts());
        }
        if leaves(WidgetKind::TrayMenu) {
            gone.extend(self.tray_menu.take().map(|(id, _)| id));
        }
        // (closed, not hidden: `sync_touch` opens it again)
        if leaves(WidgetKind::TouchButton) {
            gone.extend(self.take_touch());
        }
        let mut hide: Vec<window::Id> = Vec::new();
        if can_hide {
            for (kind, _) in host::WIDGETS.iter().filter(|(k, _)| leaves(*k)) {
                for id in self.hideable(*kind) {
                    if !out.hidden.contains(&id) {
                        out.hidden.push(id);
                        hide.push(id);
                    }
                }
            }
        } else {
            // ponytail: what can't hide is closed only where it opens again (pins, strip,
            // failure card); the recording widgets stay in a Wayland grab.
            if leaves(WidgetKind::Pin) {
                let pins = std::mem::take(&mut self.pins);
                gone.extend(pins.iter().map(|p| p.id));
                out.pins.extend(pins);
            }
            let steps = (self.steps.as_mut())
                .filter(|_| leaves(WidgetKind::StepsStrip))
                .and_then(|(id, _)| id.take());
            out.steps |= steps.is_some();
            gone.extend(steps);
            if leaves(WidgetKind::Failure)
                && let Some((id, failure, open)) = self.failure.take()
            {
                gone.push(id);
                out.failure = Some((failure, open));
            }
        }
        if gone.is_empty() && hide.is_empty() {
            self.out = had.then_some(out);
            return None;
        }
        // at once (no fade): the grab follows
        let hide = hide
            .into_iter()
            .map(|id| window::set_mode(id, window::Mode::Hidden));
        let tasks: Vec<_> = gone.into_iter().map(gone_now).chain(hide).collect();
        crate::log!(
            "[opencircle] {} floating windows out of the grab",
            tasks.len()
        );
        self.out = Some(out);
        Some(Task::batch(tasks))
    }

    /// The open windows of `kind` that can be hidden for a grab (every kind is listed:
    /// a new one does not compile until it says where its window is).
    fn hideable(&self, kind: WidgetKind) -> Vec<window::Id> {
        use WidgetKind::*;
        let one = |id: Option<window::Id>| id.into_iter().collect::<Vec<_>>();
        match kind {
            Pin => self.pins.iter().map(|p| p.id).collect(),
            StepsStrip => one(self.steps_window()),
            Failure => one(self.failure.as_ref().map(|(id, ..)| *id)),
            RecordBar => one(self.record_bar.as_ref().map(|(id, _)| *id)),
            ResultWidget => one(self.record_thumb_window()),
            TrimPlayer => one(self.trim_player_window()),
            ZoneOutline => self.zone_outlines.iter().map(|(id, _)| *id).collect(),
            AreaBorder => (self.area_border.iter())
                .flat_map(|(ids, _)| ids.clone())
                .collect(),
            UpdateCard => {
                let card = self.update_card.iter().map(|(id, _)| *id);
                card.chain(self.news.iter().map(|(id, _)| *id)).collect()
            }
            UpdatePill => one(self.update_pill.as_ref().map(|(id, ..)| *id)),
            // closed for good (a pill, a menu) or not ours (the chat, `App::leave_frame`;
            // the live controller, its step's mask)
            Toast | TrayMenu | AiChat | LiveController | TouchButton | TouchBin => Vec::new(),
        }
    }

    /// The error card is up.
    #[cfg(test)]
    pub fn failed_shown(&self) -> bool {
        self.failure.is_some()
    }

    /// Some window is out of a grab (`leave_frame`).
    #[cfg(test)]
    pub fn out_of_frame(&self) -> bool {
        self.out.is_some()
    }

    /// The windows `leave_frame` took out of capture `capture`'s grab (any
    /// capture's: `None`) come back: shown again, or opened again where they
    /// can't hide (the strip at its place; pins and the card where the
    /// desktop puts them: Wayland places new windows itself).
    pub fn back_in_frame(&mut self, capture: Option<u32>) -> Task<Msg> {
        if capture.is_some_and(|n| self.out.as_ref().is_some_and(|o| o.capture != n)) {
            return Task::none();
        }
        let Some(out) = self.out.take() else {
            return Task::none();
        };
        crate::log!("[opencircle] floating windows back");
        let mut tasks: Vec<Task<Msg>> = (out.hidden.into_iter())
            .map(|id| show(id, window::Mode::Windowed))
            .collect();
        for mut pin in out.pins {
            // ponytail: a live pin's frames stay keyed by its first window (Wayland has no live pins).
            let (id, open) = host::open(
                WidgetKind::Pin,
                window::Settings {
                    size: pin.base * pin.zoom,
                    resizable: false,
                    ..window::Settings::default()
                },
                0.0,
                POPUP,
            );
            pin.id = id;
            self.pins.push(pin);
            tasks.push(open.discard());
        }
        let place = self.steps.as_ref().map(|(_, strip)| strip.place());
        if let Some(place) = place.filter(|_| out.steps) {
            tasks.push(self.open_steps(place));
        }
        // (a card shown during the grab, a failed capture's, is newer: it stays)
        if let Some((failure, open)) = out.failure.filter(|_| self.failure.is_none()) {
            tasks.push(self.show_failure(failure, open));
        }
        Task::batch(tasks)
    }

    /// Something the user is in the middle of lives in a window: Settings,
    /// onboarding, the permission prompt or a pinned image (an update waits).
    pub fn busy(&self) -> bool {
        self.settings.is_some()
            || self.onboarding.is_some()
            || self.permission.is_some()
            || !self.pins.is_empty()
            || self.steps.is_some()
            || self.out.is_some()
            || self.studio.is_some()
    }

    /// Opens the window, or focuses it when it is already open.
    pub fn open(&mut self, kind: Kind) -> Task<Msg> {
        if kind == Kind::Studio {
            return self.open_studio(None);
        }
        if let Some(id) = self.id(kind) {
            crate::log!("[opencircle] {kind:?} window is open: focusing it");
            return window::minimize(id, false).chain(window::gain_focus(id));
        }
        crate::log!("[opencircle] opening the {kind:?} window");
        // from a shortcut in the shell's overview (the permission window), or
        // a second launch's token: in front, not behind the overview (#173)
        #[cfg(target_os = "linux")]
        crate::shared::platform::sys::shell::leave_overview();
        activate_next();
        let (id, open) = normal(kind);
        match kind {
            Kind::Settings => {
                self.settings = Some((id, settings::State::open()));
                self.refresh_update();
            }
            Kind::Onboarding => self.onboarding = Some((id, onboarding::State::open())),
            Kind::Permission => self.permission = Some((id, onboarding::Access::Unasked)),
            Kind::Studio => unreachable!(),
        }
        self.chrome.insert(id, Chrome::default());
        // the preview stage decodes at the px it is shown at
        let scale = window::scale_factor(id).map(|s| Msg::Settings(settings::Message::Scale(s)));
        let height = window::size(id).map(|s| Msg::Settings(settings::Message::Height(s.height)));
        let width = window::size(id).map(|s| Msg::Settings(settings::Message::Width(s.width)));
        let open = open.discard().chain(window::gain_focus(id));
        let rescaled = window::scale_factor(id).map(move |s| Msg::Rescaled(id, s));
        let open = open.chain(rescaled);
        match kind {
            Kind::Settings => open.chain(scale).chain(height).chain(width),
            _ => open,
        }
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        let task = self.handle(msg);
        // A shortcut field that records gets the keys: the global shortcuts are
        // held off until it stops (a key set, Esc, another page, the window closed).
        // The Try it step of onboarding gets them too (it ticks the pressed key).
        let recording = self.settings.as_ref().is_some_and(|(_, s)| s.recording())
            || (self.onboarding.as_ref()).is_some_and(|(_, s)| s.trying());
        crate::shared::platform::hotkey::suspend(recording);
        task
    }

    /// `msg` changes how all of Settings looks: a colour theme, the big preview opening or closing.
    fn fades(&self, msg: &settings::Message) -> bool {
        use settings::Message as M;
        let Some((_, s)) = &self.settings else {
            return false;
        };
        let (now, picks) = (s.draft().theme, &s.draft().appearance);
        let another = match msg {
            M::Theme(t) => *t != now,
            M::ThemePick(id) => *id != picks.dark && *id != picks.light,
            M::PreviewMax(_) => true,
            _ => false,
        };
        another && !crate::shared::kit::motion::reduced()
    }

    /// `msg` turns Settings to another page or option (`kit::page_turn`).
    fn turns(&self, msg: &settings::Message) -> bool {
        let settings = self.settings.as_ref();
        settings.is_some_and(|(_, s)| s.turns(msg)) && !crate::shared::kit::motion::reduced()
    }

    fn handle(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::HistoryTidied(kept, _) => {
                return self.handle(Msg::Settings(settings::Message::Kept(kept)));
            }
            Msg::Settings(settings::Message::Caption(caption)) => {
                if let Some(id) = self.id(Kind::Settings) {
                    return self.on_chrome(id, chrome::Event::from(caption));
                }
            }
            // a page key is Settings' only in Settings' window
            Msg::Settings(settings::Message::PageKey(at, _))
                if self.id(Kind::Settings) != Some(at) => {}
            // another look for the whole window, or the big preview over the page: first a picture
            // of it as it is, which then goes over into the new one
            Msg::Settings(msg) if self.fades(&msg) => {
                let (Some(id), msg) = (self.id(Kind::Settings), Box::new(msg)) else {
                    return Task::none();
                };
                let mut msg = Some(msg);
                return window::screenshot(id).map(move |shot| {
                    let msg = msg
                        .take()
                        .unwrap_or_else(|| Box::new(settings::Message::Tick));
                    Msg::Restyle(id, shot, msg)
                });
            }
            // another page, or another option of a page's tabs: a picture first, which goes out
            Msg::Settings(msg) if self.turns(&msg) => {
                let Some(id) = self.id(Kind::Settings) else {
                    return Task::none();
                };
                let mut msg = Some(Box::new(msg));
                return window::screenshot(id).map(move |shot| {
                    let msg = msg
                        .take()
                        .unwrap_or_else(|| Box::new(settings::Message::Tick));
                    Msg::Turn(shot, msg)
                });
            }
            Msg::Turn(shot, msg) => {
                if let Some((_, s)) = &mut self.settings {
                    s.looked(shot);
                }
                return self.settings_message(*msg);
            }
            Msg::Restyle(id, shot, msg) => {
                self.restyle = Some((id, crossfade::Fade::from(shot)));
                self.restyles += 1;
                let n = self.restyles;
                let done = crate::app::background::background(|tx| {
                    std::thread::sleep(crossfade::LONG + Duration::from_millis(200));
                    let _ = tx.unbounded_send(());
                });
                return Task::batch([
                    self.settings_message(*msg),
                    done.map(move |()| Msg::Restyled(n)),
                ]);
            }
            Msg::Restyled(n) if n == self.restyles => self.restyle = None,
            Msg::Restyled(_) => {}
            Msg::Settings(msg) => {
                // A new Widget size takes effect at once: the running config carries it (Settings
                // saves it with the rest, through its own path below) and every open widget
                // takes it now.
                let early = match &msg {
                    settings::Message::WidgetSize(size) => {
                        config::set_widget_size(*size);
                        self.widget_size_changed()
                    }
                    _ => Task::none(),
                };
                return Task::batch([early, self.settings_message(msg)]);
            }
            // through Settings' own path, so its auto-save write runs
            Msg::Folder(dir) => return self.handle(Msg::Settings(settings::Message::Folder(dir))),
            Msg::Pin(id, msg) => return self.on_pin(id, msg),
            Msg::Steps(msg) => {
                // a step made for the Studio's sidebar arrived (or failed): its place goes
                if let (true, Some((_, s))) = (
                    matches!(msg, steps::Msg::Ready(_, None) | steps::Msg::Failed(_)),
                    &mut self.studio,
                ) {
                    s.step_pending(-1);
                }
                return self.on_steps(msg);
            }
            Msg::StepKey(id, key) if self.steps_window() == Some(id) => {
                return self.on_steps(steps::Msg::Key(key));
            }
            Msg::Moved(id, at) if self.record_bar_window() == Some(id) => {
                return self.bar_moved(at);
            }
            Msg::Moved(id, at) if self.record_thumb_window() == Some(id) => {
                return self.thumb_moved(at);
            }
            Msg::BarSettle(n) => return self.bar_settle(n),
            Msg::BarSettled(at) => self.bar_settled(at),
            Msg::ThumbSettle(n) => return self.thumb_settle(n),
            Msg::ThumbSettled(at) => self.thumb_settled(at),
            Msg::Moved(id, at) if self.steps_window() == Some(id) => {
                return self.on_steps(steps::Msg::Moved(at));
            }
            Msg::CopyKey(id) => {
                let copy = (self.settings.as_ref())
                    .filter(|(settings, _)| *settings == id)
                    .and_then(|(_, state)| settings::copy_key(state));
                if let Some(copy) = copy {
                    return self.update(Msg::Settings(copy));
                }
            }
            Msg::StepKey(..) | Msg::Moved(..) | Msg::EditStep(_) => {}
            // the recording's are the App's (`snip::app::record`): it takes them first
            Msg::Record(_)
            | Msg::RecordResult(_)
            | Msg::TrimPlayer(_)
            | Msg::TrimKey(..)
            | Msg::RecordTick(_) => {}
            Msg::PinDragReady(id, ready) => {
                // (the pin may be gone, or the button up: then nothing is dragged)
                if let Some(pin) = self.pins.iter_mut().find(|p| p.id == id)
                    && let Some((mut file, crop)) = ready.take()
                {
                    if let Err(e) = dragout::start_if_held(&mut file, &crop, false) {
                        crate::log!("[opencircle] {e}");
                    }
                    pin.dragged = Some(file);
                }
            }
            Msg::Studio(msg) => return self.on_studio(msg),
            Msg::StudioEvent(id, msg) if self.studio_window() == Some(id) => {
                return self.on_studio(msg);
            }
            // Ctrl released in any window: the Studio's flag must not stick
            Msg::StudioEvent(
                _,
                msg @ (crate::features::snip::screens::studio::Msg::Ctrl(_)
                | crate::features::snip::screens::studio::Msg::Mods(..)),
            ) => {
                return self.on_studio(msg);
            }
            Msg::StudioEvent(..) => {}
            Msg::StudioRead(read) => return self.studio_read(read),
            Msg::StudioRestored(read) => return self.studio_restored(read),
            Msg::StudioPasted(image, at) => return self.studio_pasted(image, at),
            Msg::StudioAddPictures(crops) => return self.studio_add_pictures(crops),
            Msg::StudioStepPasted(image) => return self.studio_step_pasted(image),
            Msg::StudioSaved(saved, mark, then) => return self.studio_saved(saved, mark, then),
            // (`app::App` takes it before here.)
            Msg::StudioAct(_) | Msg::StudioEditText | Msg::StudioCutOut | Msg::StudioSelect(_) => {}
            Msg::StudioWords(epoch, read) => {
                let out = match self.studio_mut() {
                    Some(s) => s.set_words(epoch, read),
                    None => return Task::none(),
                };
                return self.studio_outcome(out);
            }
            Msg::StudioCut(epoch, done) => {
                let out = match self.studio_mut() {
                    Some(s) => s.set_cut(epoch, done),
                    None => return Task::none(),
                };
                return self.studio_outcome(out);
            }
            Msg::StudioLines(epoch, read) => {
                let out = match self.studio_mut() {
                    Some(s) => s.set_lines(epoch, read),
                    None => return Task::none(),
                };
                return self.studio_outcome(out);
            }
            Msg::StudioDownload | Msg::StudioDismiss | Msg::ToastAction | Msg::ToastFrame => {}
            Msg::FailureDetails => return self.failure_details(),
            Msg::FailureFix => return self.failure_fix(),
            Msg::StudioText(epoch, read) => return self.studio_copy_text(epoch, read),
            Msg::StudioWalk(walked) => return self.on_walked(walked),
            Msg::StudioExported(Ok(path)) => return self.exported(path),
            Msg::StudioExported(Err(e)) => return self.toast(&e, false, None, TOAST_MS),
            Msg::ExportedOpen => return self.exported_act(true),
            Msg::ExportedShow => return self.exported_act(false),
            Msg::StudioToast(done) => {
                let ok = done.is_ok();
                let text = done.unwrap_or_else(|e| e);
                return self.toast(&text, ok, None, TOAST_MS);
            }
            Msg::UpdateStatus(status) => {
                if let Some((_, state)) = &mut self.settings {
                    settings::update(state, settings::Message::UpdateStatus(status));
                }
                self.refresh_update();
            }
            Msg::WhatsNew(msg) => {
                let Some((id, news)) = &mut self.news else {
                    return Task::none();
                };
                match msg {
                    whats_new::Msg::Drag => return drag::start(*id),
                    whats_new::Msg::Open(page) => news.open(page),
                    whats_new::Msg::Notes => {
                        let version = crate::shared::whats_new::VERSION;
                        open_url(&format!(
                            "{}/tag/v{version}",
                            crate::shared::update::RELEASES
                        ));
                    }
                    whats_new::Msg::App => {
                        let (id, section) = (*id, news.section());
                        return Task::batch([self.open_page(section), leave(id)]);
                    }
                    whats_new::Msg::Close => return leave(*id),
                }
            }
            Msg::UpdateCard(msg) => {
                let Some((id, card)) = &self.update_card else {
                    return Task::none();
                };
                let id = *id;
                match msg {
                    update_card::Msg::Drag => return drag::start(id),
                    update_card::Msg::Close => return leave(id),
                    update_card::Msg::Link(url) => open_url(&url),
                    update_card::Msg::Page => open_url(&card.url),
                    update_card::Msg::Fold(i) => {
                        let mut card = card.clone();
                        card.fold(i);
                        return self.update_card(card);
                    }
                }
            }
            Msg::F1 => return self.open_help(),
            Msg::Esc(window) => return self.on_esc(window),
            Msg::UpdatePill(_) => {} // the App's (`App::on_update_pill`)
            Msg::PillFrame(now) => {
                if let Some((_, _, opened)) = &self.update_pill {
                    self.pill_turn = crate::shared::kit::spinner::turn(now.duration_since(*opened));
                }
            }
            Msg::Onboarding(onboarding::Message::Caption(caption)) => {
                if let Some(id) = self.id(Kind::Onboarding) {
                    return self.on_chrome(id, chrome::Event::from(caption));
                }
            }
            Msg::Onboarding(msg) => {
                if let Some((id, state)) = &mut self.onboarding {
                    let outcome = onboarding::update(state, msg);
                    let keys = state.take_key_jobs();
                    let keys = Task::batch(keys.into_iter().map(|job| {
                        crate::app::background::background(move |tx| {
                            let _ = tx.unbounded_send(job.run());
                        })
                        .map(|k| {
                            Msg::Onboarding(onboarding::Message::Settings(
                                settings::Message::ApiKey(k),
                            ))
                        })
                    }));
                    match outcome {
                        onboarding::Outcome::Finished(before, cfg) => {
                            let id = *id;
                            self.onboarding = None;
                            let notice = tray_notice(&cfg.shortcut);
                            // (the save made `cfg` current: compare with `before`)
                            apply_from(&before, cfg);
                            return Task::batch([
                                keys,
                                window::close(id),
                                self.toast(&notice, Tone::Neutral, None, NOTICE_MS),
                            ]);
                        }
                        onboarding::Outcome::AskScreenshot => {
                            return Task::batch([keys, ask_screenshot(Msg::Onboarding)]);
                        }
                        onboarding::Outcome::None => return keys,
                    }
                }
            }
            Msg::Permission(msg) => {
                if let Some((id, access)) = &mut self.permission {
                    let id = *id;
                    if onboarding::ask(access, msg) == onboarding::Outcome::AskScreenshot {
                        return ask_screenshot(Msg::Permission);
                    }
                    if *access == onboarding::Access::Allowed {
                        self.permission = None;
                        return window::close(id);
                    }
                }
            }
            Msg::TrayMenu(msg) => {
                let outcome = self.tray_menu.as_mut().and_then(|(_, m)| m.update(msg));
                return match outcome {
                    Some(tray_menu::Outcome::Run(entry)) => self.leave_tray_menu(Some(entry)),
                    Some(tray_menu::Outcome::Close) => self.leave_tray_menu(None),
                    // the menu stays, so he sees the switch move
                    Some(tray_menu::Outcome::TouchButton(on)) => self.touch_set(on),
                    None => Task::none(),
                };
            }
            Msg::MenuTick(now) => {
                let Some((_, menu)) = self.tray_menu.as_mut() else {
                    return Task::none();
                };
                let done = menu.tick(now);
                // the run's frame gaps, for the log (the VM's frame budget)
                if !menu.moving() {
                    let what = match menu.closing() {
                        true => "slices-closing",
                        false => "slices-opening",
                    };
                    crate::app::log_gaps(what, &menu.frames);
                }
                if let Some(entry) = done {
                    return self.leave_tray_menu(entry);
                }
            }
            Msg::Focused(id) => {
                if let Some((_, menu)) = self.tray_menu.as_mut().filter(|(m, _)| *m == id) {
                    menu.focused = true;
                }
            }
            // (X11 says "unfocused" to a new window before it ever had the focus: only a
            // focus it HAD can be lost)
            // A click outside it (or Alt+Tab): the menu goes, like the OS's.
            Msg::Unfocused(id)
                if (self.tray_menu.as_ref()).is_some_and(|(m, t)| *m == id && t.focused) =>
            {
                if self.tray_menu.as_ref().is_some_and(|(_, m)| m.is_touch()) {
                    self.touch_menu_lost();
                }
                return self.leave_tray_menu(None);
            }
            // focus left the Studio: a Ctrl release may have gone elsewhere
            Msg::Unfocused(id) if self.studio_window() == Some(id) => {
                let _ = self.on_studio(crate::features::snip::screens::studio::Msg::Focus(false));
                return self.on_studio(crate::features::snip::screens::studio::Msg::Ctrl(false));
            }
            Msg::Unfocused(_) => {}
            Msg::Touch(msg) => return self.touch_message(msg),
            // `app::App` takes it before here.
            Msg::Run(_) => {}
            Msg::Chrome(id, event) => return self.on_chrome(id, event),
            Msg::Resized(id, size) => {
                if self.id(Kind::Settings) == Some(id) {
                    let h = size.height;
                    let _ = self.handle(Msg::Settings(settings::Message::Height(h)));
                    let _ = self.handle(Msg::Settings(settings::Message::Width(size.width)));
                }
                if self.studio_window() == Some(id) {
                    let _ =
                        self.on_studio(crate::features::snip::screens::studio::Msg::Resized(size));
                }
                if self.chrome.contains_key(&id) {
                    return window::is_maximized(id).map(move |on| Msg::Maximised(id, on));
                }
                return reshape(id);
            }
            Msg::Rescaled(id, scale) => {
                if let Some(c) = self.chrome.get_mut(&id) {
                    c.scale = scale;
                }
            }
            Msg::Maximised(id, on) => {
                if let Some(c) = self.chrome.get_mut(&id) {
                    c.maximised = on;
                }
            }
            Msg::CloseRequest(id) => {
                if self.id(Kind::Settings) == Some(id) || self.studio_window() == Some(id) {
                    return self.close_window(id);
                }
            }
            Msg::Closed(id) => {
                platform::windows::forget(id);
                self.touch_closed(id);
                if self.exported.as_ref().is_some_and(|(e, _)| *e == id) {
                    self.exported = None;
                }
                self.chrome.remove(&id);
                if self.record_bar_window() == Some(id) {
                    self.record_bar = None;
                }
                // (its own window closing while the trim player has it away is not its end)
                if self.record_thumb_window() == Some(id) && !self.thumb_away {
                    self.record_thumb = None;
                }
                if self.trim_player_window() == Some(id) {
                    self.trim_player = None;
                }
                self.zone_outlines.retain(|(w, _)| *w != id);
                if self
                    .area_border
                    .as_ref()
                    .is_some_and(|(b, _)| b.contains(&id))
                {
                    self.area_border = None;
                }
                self.toasts.retain(|(t, ..)| *t != id);
                self.toast_clock.retain(|(t, _)| *t != id);
                if self.failure.as_ref().is_some_and(|(f, ..)| *f == id) {
                    self.failure = None;
                }
                self.news.take_if(|(n, _)| *n == id);
                if self.update_card.as_ref().is_some_and(|(c, _)| *c == id) {
                    self.update_card = None;
                }
                if self.update_pill.as_ref().is_some_and(|(p, ..)| *p == id) {
                    self.update_pill = None;
                }
                if self.tray_menu.as_ref().is_some_and(|(m, _)| *m == id) {
                    self.tray_menu = None;
                }
                self.pins.retain(|p| p.id != id); // the OS closed it: free the pixels
                self.watch.remove(id); // and never read its handle again
                if self.steps_window() == Some(id) {
                    self.strip_covered = false;
                    match self.studio {
                        // the Studio holds the steps now: only the strip's window goes
                        Some(_) => self.steps.iter_mut().for_each(|(w, _)| *w = None),
                        None => self.steps = None, // the steps go with it (memory only)
                    }
                }
                if self.id(Kind::Permission) == Some(id) {
                    self.permission = None;
                }
                if self.studio_window() == Some(id) {
                    // an encode that runs stops, and writes no file
                    if let Some(stop) = &self.walk_cancel {
                        stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    self.studio = None; // its picture and history are freed
                    self.restart_after_asking = false; // (a question it asked dies with it)
                    // the steps it held (no strip window) go with it: the Studio owned them,
                    // and its own Save / Don't save question covered unsaved work
                    if self.steps.as_ref().is_some_and(|(w, _)| w.is_none()) {
                        self.steps = None;
                    }
                    crate::features::snip::annotate::clear_clipboard();
                    crate::shared::platform::sys::mem::trim_heap_soon();
                    return Task::none();
                }
                let ours =
                    self.id(Kind::Settings) == Some(id) || self.id(Kind::Onboarding) == Some(id);

                if self.id(Kind::Settings) == Some(id) {
                    crate::shared::kit::glow::forget(); // About's texture
                    // a Studio-row change still waiting behind a write in flight lands anyway
                    if let Some((_, mut state)) = self.settings.take()
                        && let Some(job) = state.studio_flush()
                    {
                        std::thread::spawn(move || {
                            job.run();
                        });
                    }
                }
                if self.id(Kind::Onboarding) == Some(id) {
                    self.onboarding = None;
                }
                if ours {
                    // Closed without saving: undo the live theme preview.
                    theme::apply(config::current().theme);
                    // the window's state, glyphs and pixels are freed: give them back
                    // (a beat later, once the renderer has dropped its buffers)
                    crate::shared::platform::sys::mem::trim_heap_soon();
                    return Task::none();
                }
            }
            Msg::OsTheme(mode) => theme::set_os(mode),
            Msg::Test(step, what) => return self.test_step(step, &what),
            Msg::TestShot(step, name, shot) => save_test_shot(step, name, &shot),
        }
        Task::none()
    }

    /// Closes `id`, except Settings with unsaved changes: it asks first (its footer).
    fn close_window(&mut self, id: window::Id) -> Task<Msg> {
        if self.studio_window() == Some(id) {
            return self.close_studio();
        }
        if let Some((sid, state)) = &mut self.settings
            && *sid == id
            && !state.close_requested()
        {
            // the question's Cancel (Keep editing) takes the focus: Enter keeps editing
            let cancel = iced::widget::operation::focus(crate::shared::kit::focus::CANCEL);
            return Task::batch([window::gain_focus(id), cancel]);
        }
        window::close(id)
    }

    /// The header and edges of a normal window.
    fn on_chrome(&mut self, id: window::Id, event: chrome::Event) -> Task<Msg> {
        let resizable = self.mode(id).resizable;
        let c = self.chrome.entry(id).or_default();
        match event {
            chrome::Event::Caption(Caption::Drag) => {
                let now = Instant::now();
                if resizable && is_double_click(c.last_press, now) {
                    c.last_press = None;
                    window::toggle_maximize(id)
                } else {
                    c.last_press = Some(now);
                    drag::start(id)
                }
            }
            chrome::Event::Caption(Caption::Minimise) => window::minimize(id, true),
            chrome::Event::Caption(Caption::Maximise) if resizable => window::toggle_maximize(id),
            chrome::Event::Caption(Caption::Maximise) => Task::none(),
            chrome::Event::Caption(Caption::Close) => self.close_window(id),
            chrome::Event::Resize(direction) if !c.maximised => window::drag_resize(id, direction),
            chrome::Event::Resize(_) => Task::none(),
        }
    }

    /// What the header offers this window.
    fn mode(&self, id: window::Id) -> chrome::Mode {
        chrome::Mode {
            resizable: self.id(Kind::Settings) == Some(id) || self.studio_window() == Some(id),
            maximised: self.chrome.get(&id).is_some_and(|c| c.maximised),
        }
    }

    fn on_pin(&mut self, id: window::Id, msg: PinMsg) -> Task<Msg> {
        let Some(at) = self.pins.iter().position(|p| p.id == id) else {
            return Task::none(); // not a pin (the key feed reports every window)
        };
        let pin = &mut self.pins[at];
        match msg {
            PinMsg::Drag => drag::start(id),
            PinMsg::Hover(on) => {
                pin.hover = on;
                Task::none()
            }
            PinMsg::Zoom(delta) => {
                pin.zoom = zoom_after(pin.zoom, delta);
                pin.reshape();
                platform::monitor::resize(id, pin.size())
            }
            // the file is written off the UI thread; the OS drag starts when it is there
            // (`DragReady`; a button let go meanwhile is a click: nothing is dragged)
            PinMsg::DragOut => {
                pin.dragged = None; // one temp file per pin
                let image = pin.image.clone();
                crate::app::background::background(move |tx| {
                    let made = crop_of(&image).and_then(|crop| match DragFile::write(&crop) {
                        Ok(file) => Some((file, crop)),
                        Err(e) => {
                            crate::log!("[opencircle] drag-out: {e}");
                            None
                        }
                    });
                    let _ = tx.unbounded_send(DragReady::new(made));
                })
                .map(move |ready| Msg::PinDragReady(id, ready))
            }
            PinMsg::Copy | PinMsg::Save => {
                let action = if matches!(msg, PinMsg::Copy) {
                    &copy::ACTION
                } else {
                    &save::ACTION
                };
                let image = pin.image.clone();
                crate::app::background::background::<()>(move |_| {
                    if let Some(crop) = crop_of(&image) {
                        finish(action, crop);
                    }
                })
                .discard()
            }
            PinMsg::Close => {
                // the image goes when the window has (`Closed`): it fades out first
                close(id)
            }
            PinMsg::Live(live::Event::Frame(crop)) => {
                let Some(live) = &pin.live else {
                    return Task::none();
                };
                let base = Size::new(crop.width as f32, crop.height as f32) * (1.0 / live.scale);
                pin.image = image::Handle::from_rgba(crop.width, crop.height, crop.rgba);
                let resized = base != pin.base;
                pin.base = base;
                pin.reshape();
                if !resized {
                    return Task::none();
                }
                // the window was resized or changed DPI: the pin keeps the crop's shape
                platform::monitor::resize(id, pin.size())
            }
            PinMsg::Live(live::Event::Gone) => {
                let gone = self.toast(t!(pill_pin_gone), Tone::Neutral, None, TOAST_MS);
                Task::batch([close(id), gone])
            }
            PinMsg::Live(live::Event::Failed(e)) => {
                crate::log!("[opencircle] live pin: {e}");
                pin.live = None; // a still pin from here
                let text = t!(pill_pin_still);
                self.toast(text, false, None, TOAST_MS)
            }
            PinMsg::Opacity => {
                let Some(live) = &mut pin.live else {
                    return Task::none();
                };
                live.opacity = (live.opacity + 1) % OPACITY.len();
                opacity(id, OPACITY[live.opacity].0)
            }
            PinMsg::ClickThrough => {
                let Some(live) = &mut pin.live else {
                    return Task::none();
                };
                live.through = true;
                live.auto = pointer::can_probe(); // back to the Ctrl rule where it can run
                if live.auto {
                    self.watch.active(id, true);
                }
                pin.hover = false; // it gets no pointer from now on
                click_through::set(id, true)
            }
            PinMsg::Hwnd(raw) => {
                let (true, Some(raw)) = (pin.live.as_ref().is_some_and(|l| l.auto), raw) else {
                    return Task::none();
                };
                self.watch.add(id, raw);
                match self.watch.stream() {
                    Some(rx) => Task::stream(rx).map(|(id, v)| Msg::Pin(id, PinMsg::Rule(v))),
                    None => Task::none(),
                }
            }
            PinMsg::Rule(v) => {
                let Some(live) = pin.live.as_mut().filter(|l| l.auto) else {
                    return Task::none(); // latched clickable meanwhile
                };
                live.hint = v.hint;
                if v.through == live.through {
                    return Task::none();
                }
                live.through = v.through;
                if v.through {
                    pin.hover = false;
                }
                click_through::set(id, v.through)
            }
        }
    }

    /// Every window's view. A normal window's (Settings, onboarding, the permission prompt, the
    /// Studio: the ones with a `Chrome`) is lifted off the row Windows cuts from its bottom
    /// (`shape::shift_for`): the ONE place, in that window's own scale and maximised state.
    pub fn view(&self, window: window::Id) -> Option<Element<'_, Msg>> {
        self.view_cut(window, cfg!(windows))
    }

    /// The logical px a normal window's view is lifted by (0: not a normal window).
    fn lift(&self, window: window::Id, windows: bool) -> f32 {
        self.chrome
            .get(&window)
            .map_or(0.0, |c| shape::shift_for(windows, c.maximised, c.scale))
    }

    fn view_cut(&self, window: window::Id, windows: bool) -> Option<Element<'_, Msg>> {
        let lift = self.lift(window, windows);
        let view = self.view_of(window)?;
        Some(match lift > 0.0 {
            true => crate::shared::kit::floating_card::lifted(view, lift),
            false => view,
        })
    }

    fn view_of(&self, window: window::Id) -> Option<Element<'_, Msg>> {
        if let Some(button) = self.touch_view(window) {
            return Some(button);
        }
        if let Some(rec) = self.record_bar_view(window) {
            return Some(rec);
        }
        if let Some((_, strip)) = self.steps.as_ref().filter(|(w, _)| *w == Some(window)) {
            let view = host::sized_view(WidgetKind::StepsStrip, || {
                strip.view(shape::radius(half(steps::RADIUS)))
            });
            return Some(view.map(Msg::Steps));
        }
        if let Some(pin) = self.pins.iter().find(|p| p.id == window) {
            let id = pin.id;
            return Some(pin_view(pin).map(move |msg| Msg::Pin(id, msg)));
        }
        if let Some((_, card)) = self.update_card.as_ref().filter(|(c, _)| *c == window) {
            let radius = host::sized(WidgetKind::UpdateCard, || {
                shape::radius(half(update_card::RADIUS))
            });
            let view = host::sized_view(WidgetKind::UpdateCard, || {
                spoken(|| update_card::view(card, radius))
            });
            return Some(view.map(Msg::UpdateCard));
        }
        if let Some((_, news)) = self.news.as_ref().filter(|(n, _)| *n == window) {
            let radius = host::sized(WidgetKind::UpdateCard, || {
                shape::radius(half(whats_new::RADIUS))
            });
            let view = host::sized_view(WidgetKind::UpdateCard, || {
                spoken(|| whats_new::view(news, radius))
            });
            return Some(view.map(Msg::WhatsNew));
        }
        if let Some((_, pill, _)) = self.update_pill.as_ref().filter(|(p, ..)| *p == window) {
            let radius = host::sized(WidgetKind::UpdatePill, || {
                shape::radius(half(update_pill::RADIUS))
            });
            let still = crate::shared::kit::motion::reduced();
            let view = host::sized_view(WidgetKind::UpdatePill, || {
                spoken(|| update_pill::view(pill, radius, self.pill_turn, still))
            });
            return Some(view.map(Msg::UpdatePill));
        }
        if let Some((_, menu)) = self.tray_menu.as_ref().filter(|(m, _)| *m == window) {
            let view = || spoken(|| tray_menu::view(menu));
            let view = host::sized_view(WidgetKind::TrayMenu, view);
            return Some(view.map(Msg::TrayMenu));
        }
        if let Some(card) = self.failure_view(window) {
            return Some(card);
        }
        if let (Some((id, _)), Some((_, text, tone, _))) = (
            &self.exported,
            self.toasts.iter().find(|(t, ..)| *t == window),
        ) && *id == window
        {
            let radius = host::sized(WidgetKind::Toast, || shape::radius(half(toast::RADIUS)));
            return Some(host::sized_view(WidgetKind::Toast, || {
                spoken(|| {
                    crate::shared::kit::toast::with_actions(
                        text,
                        *tone,
                        radius,
                        vec![
                            (t!(st_card_open), Msg::ExportedOpen),
                            (t!(st_show_folder), Msg::ExportedShow),
                        ],
                    )
                })
            }));
        }
        if let Some((_, text, tone, action)) = self.toasts.iter().find(|(t, ..)| *t == window) {
            let radius = host::sized(WidgetKind::Toast, || shape::radius(half(toast::RADIUS)));
            return Some(host::sized_view(WidgetKind::Toast, || match action {
                Some(a) => spoken(|| {
                    let pill = crate::shared::kit::toast::with_action(
                        text,
                        *tone,
                        radius,
                        a,
                        Msg::ToastAction,
                    );
                    // the thin timer line along the pill's foot, running out
                    let left = (self.toast_clock.iter().find(|(t, _)| *t == window))
                        .map_or(1.0, |(_, c)| c.left_at(Instant::now()));
                    let full =
                        crate::shared::kit::toast::size_with_action(text, a).width - 2.0 * radius;
                    let line = container(iced::widget::Space::new())
                        .width((full * left).max(0.0))
                        .height(len(TIMER_H))
                        .style(|_| {
                            container::Style::default()
                                .background(crate::shared::kit::themes::c().accent)
                        });
                    let line = container(line)
                        .width(Fill)
                        .height(Fill)
                        .align_x(iced::alignment::Horizontal::Center)
                        .align_y(iced::alignment::Vertical::Bottom);
                    stack![pill, line].into()
                }),
                None => spoken(|| toast::view(text, *tone, radius)),
            }));
        }
        if let Some((id, state)) = &self.settings
            && *id == window
        {
            // Settings draws the design's own header (logo, title, auto-save pill).
            let mode = self.mode(window);
            let page = settings::view(state, mode.maximised).map(Msg::Settings);
            let fade = (self.restyle.as_ref()).filter(|(of, _)| *of == window);
            let page = crossfade::through(page, fade.map(|(_, f)| f.clone()));
            return Some(chrome::with_edges(page, mode, move |e| {
                Msg::Chrome(window, e)
            }));
        }
        if let Some((_, studio)) = self.studio.as_ref().filter(|(s, _)| *s == window) {
            let mode = self.mode(window);
            let steps = self
                .steps
                .as_ref()
                .map_or(&[][..], |(_, strip)| strip.steps());
            // Settings > Studio > Theme: the Studio's own (None = follow OpenCircle's)
            let own = crate::features::snip::screens::studio::preferences::theme_of(
                &config::current().studio,
            );
            // (built under it, then DRAWN under it too: kit styles read the theme at draw
            // time, and every window is built before any is drawn: `studio::themed`)
            let before = crate::shared::kit::themes::current();
            if let Some(theme) = own {
                crate::shared::kit::themes::set(theme);
            }
            let page = crate::features::snip::screens::studio::view(studio, steps, mode.maximised)
                .map(Msg::Studio);
            crate::shared::kit::themes::set(before);
            let page = match own {
                Some(theme) => studio::themed(page, theme),
                None => page,
            };
            return Some(chrome::with_edges(page, mode, move |e| {
                Msg::Chrome(window, e)
            }));
        }
        if let Some((id, state)) = &self.onboarding
            && *id == window
        {
            // Onboarding draws the design's own header too (fixed size: no edges).
            return Some(onboarding::view(state).map(Msg::Onboarding));
        }
        let page = match &self.permission {
            Some((id, access)) if *id == window => {
                onboarding::prompt_view(access).map(Msg::Permission)
            }
            _ => return None,
        };
        Some(chrome::frame(
            crate::shared::kit::logo::logo(16),
            crate::t!(win_t_perm_head),
            self.mode(window),
            page,
            move |e| Msg::Chrome(window, e),
        ))
    }

    pub fn title(&self, window: window::Id) -> &'static str {
        if self.touch_window() == Some(window) {
            return crate::t!(l_hero);
        }
        if self.pins.iter().any(|p| p.id == window) {
            return crate::t!(win_t_pin);
        }
        if self.steps_window() == Some(window) {
            return crate::t!(win_t_steps);
        }
        if self.id(Kind::Permission) == Some(window) {
            return crate::t!(o_needs_shots);
        }
        if self.studio_window() == Some(window) {
            return crate::t!(st_title);
        }
        if self.record_bar_window() == Some(window)
            || self.record_thumb_window() == Some(window)
            || self.trim_player_window() == Some(window)
            || self.zone_outlines.iter().any(|(w, _)| *w == window)
            || self
                .area_border
                .as_ref()
                .is_some_and(|(b, _)| b.contains(&window))
        {
            return crate::t!(win_t_record);
        }
        if self.update_card.as_ref().is_some_and(|(c, _)| *c == window)
            || self.news.as_ref().is_some_and(|(n, _)| *n == window)
        {
            return crate::t!(win_t_update);
        }
        if self
            .update_pill
            .as_ref()
            .is_some_and(|(p, ..)| *p == window)
        {
            return crate::t!(win_t_update_status);
        }
        if let Some((_, menu)) = self.tray_menu.as_ref().filter(|(m, _)| *m == window) {
            // the slices are one canvas: the title says which has the keys
            return menu.focused_name().unwrap_or_else(|| crate::t!(win_t_menu));
        }
        match (self.id(Kind::Settings), self.id(Kind::Onboarding)) {
            (Some(id), _) if id == window => crate::shared::APP,
            (_, Some(id)) if id == window => crate::t!(o_title),
            _ => "OpenCircle",
        }
    }

    /// Whether a window of ours needs to hear its own moves (`move_events`).
    pub(crate) fn wants_moves(&self) -> bool {
        self.steps_window().is_some() || self.record_bar.is_some() || self.record_thumb.is_some()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        let keys = match &self.settings {
            Some((_, state)) => settings::subscription(state).map(Msg::Settings),
            None => Subscription::none(),
        };
        let welcome = match &self.onboarding {
            Some((_, state)) => onboarding::subscription(state).map(Msg::Onboarding),
            None => Subscription::none(),
        };
        Subscription::batch([
            self.touch_subscription().map(Msg::Touch),
            match self.tray_menu.as_ref().is_some_and(|(_, m)| m.moving()) {
                true => crate::shared::kit::motion::frames().map(Msg::MenuTick),
                false => Subscription::none(),
            },
            welcome,
            window::close_events().map(Msg::Closed),
            window::close_requests().map(Msg::CloseRequest),
            window::resize_events().map(|(id, size)| Msg::Resized(id, size)),
            rescale_events(),
            iced::system::theme_changes().map(Msg::OsTheme),
            keys,
            match self.settings {
                Some(_) => copy_keys(),
                None => Subscription::none(),
            },
            if self.pins.is_empty() {
                Subscription::none()
            } else {
                pin_keys()
            },
            // F1 in any of our windows; Esc closes the card
            help_key(),
            match self.hears_esc() {
                true => esc::pressed().map(Msg::Esc),
                false => Subscription::none(),
            },
            match self.tray_menu {
                Some(_) => tray_menu_events(),
                None => Subscription::none(),
            },
            match self.timer_lines() && !crate::shared::kit::motion::reduced() {
                true => crate::shared::kit::motion::frames().map(|_| Msg::ToastFrame),
                false => Subscription::none(),
            },
            match self.steps_window() {
                Some(_) => steps_events(),
                None => Subscription::none(),
            },
            match self.wants_moves() {
                true => move_events(),
                false => Subscription::none(),
            },
            match &self.studio {
                Some((_, s)) => studio::studio_events(s.waiting(), s.recording()),
                None => Subscription::none(),
            },
            // the Studio's sidebar page slides (a frame clock only while it moves)
            match &self.studio {
                Some((_, s)) if s.moving() && !crate::shared::kit::motion::reduced() => {
                    crate::shared::kit::motion::frames()
                        .map(|t| Msg::Studio(crate::features::snip::screens::studio::Msg::Frame(t)))
                }
                _ => Subscription::none(),
            },
            match self.trim_player_window() {
                Some(_) => trim_events(),
                None => Subscription::none(),
            },
            // the recording's timer, thumbnail slide-away and trim player playback/saving
            match (&self.record_bar, &self.record_thumb, &self.trim_player) {
                (_, _, Some((_, tp))) if tp.playing => {
                    crate::shared::kit::motion::frames().map(Msg::RecordTick)
                }
                (None, None, None) if !self.record_beat => Subscription::none(),
                _ => crate::shared::kit::motion::beats().map(Msg::RecordTick),
            },
            // the Updating pill's logo turns (a frame clock only while it shows)
            match &self.update_pill {
                Some((_, p, _)) if p.spins() && !crate::shared::kit::motion::reduced() => {
                    crate::shared::kit::motion::frames().map(Msg::PillFrame)
                }
                _ => Subscription::none(),
            },
        ])
    }

    /// Test hook, `OPENCIRCLE_TEST_OPEN=settings,shot,settings,shot`: one step every
    /// 1.5 s. `settings` = the tray's Settings item, `permission` / `toast` / `toast-error` / `notice` / `update` / `whatsnew` = those windows (`close-card` closes the card), `max` = maximise or restore Settings, `light`/`dark`/`save` and `next`/`finish` = the same clicks in Settings / onboarding, `close` = the X button on Settings, `step` / `failure` = a Steps strip with a step, a failure card, `pin` / `zoom` / `unpin` = a pin of the test frame, the wheel over it, closing it, `problem` = an unsaveable edit, `restart-update` = Restart now on a waiting update, `shot` = save the open window as
    /// `$OPENCIRCLE_TEST_DIR/<kind>-<step>.png`, `quit`.
    fn test_step(&mut self, step: usize, what: &str) -> Task<Msg> {
        match what {
            "settings" => self.open(Kind::Settings),
            "permission" => self.open(Kind::Permission),
            "toast" => self.toast("Copied", true, None, TOAST_MS),
            "toast-error" => self.toast("Couldn't save the picture", false, None, TOAST_MS),
            "notice" => self.toast(
                &tray_notice("Ctrl+Shift+Space"),
                Tone::Neutral,
                None,
                TOAST_MS,
            ),
            "whatsnew" => self.open_news(),
            "update" => {
                const NOTES: &str = "## Fixes\n- [A crash](https://example.com) when the screen sleeps\n- Text selection on a second screen";
                let url = "https://example.com";
                self.update_card(update_card::Card::preview("9.9.9", NOTES, url))
            }
            "close-card" => self
                .update_card
                .as_ref()
                .map_or_else(Task::none, |(id, _)| close(*id)),
            "max" => self
                .id(Kind::Settings)
                .map_or_else(Task::none, window::toggle_maximize),
            "shot" => {
                // The newest pin first, else Settings, else Onboarding.
                let open = (self.pins.last().map(|p| ("pin", p.id)))
                    .or_else(|| Some(("settings", self.id(Kind::Settings)?)))
                    .or_else(|| Some(("onboarding", self.id(Kind::Onboarding)?)));
                let Some((name, id)) = open else {
                    return Task::none();
                };
                window::screenshot(id).map(move |shot| Msg::TestShot(step, name, shot))
            }
            "pin" => match crate::shared::platform::capture::monitor_under_cursor() {
                // The test frame (OPENCIRCLE_TEST_FRAME) or the screen, 400x300 of it.
                Ok(f) => {
                    let (w, h) = (f.width.min(400), f.height.min(300));
                    let rgba = (0..h)
                        .flat_map(|y| {
                            let from = (y * f.width * 4) as usize;
                            f.rgba[from..from + (w * 4) as usize].iter().copied()
                        })
                        .collect();
                    let crop = Crop {
                        width: w,
                        height: h,
                        rgba,
                    };
                    self.pin(crop, Some((200, 150)), 1.0)
                }
                Err(e) => {
                    crate::log!("test pin failed: {e}");
                    Task::none()
                }
            },
            // a Steps strip with one step (the test frame or the screen, 400x300 of it)
            "step" => match crate::shared::platform::capture::monitor_under_cursor() {
                Ok(f) => {
                    let (w, h) = (f.width.min(400), f.height.min(300));
                    let rgba = (0..h)
                        .flat_map(|y| {
                            let from = (y * f.width * 4) as usize;
                            f.rgba[from..from + (w * 4) as usize].iter().copied()
                        })
                        .collect();
                    let place = platform::monitor::Place {
                        origin: (0, 0),
                        px: (f.width, f.height),
                        scale: 1.0,
                    };
                    self.add_step(
                        Crop {
                            width: w,
                            height: h,
                            rgba,
                        },
                        None,
                        place,
                    )
                }
                Err(e) => {
                    crate::log!("test step failed: {e}");
                    Task::none()
                }
            },
            // the floating widgets of glass (G-04), each opened, changed or closed by hand
            "result" => {
                use crate::features::snip::screens::record_result::Thumb;
                let thumb = Thumb {
                    wave: (0..60).map(|i| ((i * 37) % 50) as f32 / 50.0).collect(),
                    pinned: true,
                    ..Thumb::new(true, std::time::Duration::from_secs(75))
                };
                self.show_record_thumb(thumb, Rectangle::with_size(Size::new(1280.0, 720.0)))
            }
            "result-grow" | "result-shrink" => {
                let tall = if what == "result-grow" { 295.0 } else { 204.0 };
                (self.record_thumb_window()).map_or_else(Task::none, |id| {
                    platform::monitor::resize(id, Size::new(380.0, tall))
                })
            }
            "result-close" => self.close_record_thumb(),
            "bar" | "bar-menu" => {
                use crate::features::snip::screens::record_bar::{Bar, Menu, Phase};
                let bar = Bar {
                    phase: Phase::Recording,
                    elapsed: std::time::Duration::from_secs(42),
                    menu: if what == "bar" {
                        Menu::None
                    } else {
                        Menu::Options
                    },
                    ..Bar::new(false)
                };
                let screen = Rectangle::with_size(Size::new(1280.0, 720.0));
                self.show_record_bar(bar, screen, None)
            }
            "pill" => self.update_pill(Some(update_pill::Pill::new(update_pill::Kind::Ready {
                version: "9.9.9".into(),
                how: crate::shared::update::How::Restart,
            }))),
            "failure" => self.failure(failure::capture_failed("test".into())),
            // the wheel over the newest pin: it grows 10 % a notch, through `monitor::resize`
            "zoom" => match self.pins.last().map(|p| p.id) {
                Some(id) => self.on_pin(
                    id,
                    PinMsg::Zoom(mouse::ScrollDelta::Lines { x: 0.0, y: 4.0 }),
                ),
                None => Task::none(),
            },
            "unpin" => {
                let last = self.pins.last().map(|p| p.id);
                last.map_or_else(Task::none, |id| self.on_pin(id, PinMsg::Close))
            }
            "light" | "dark" => {
                let theme = if what == "light" {
                    Theme::Light
                } else {
                    Theme::Dark
                };
                self.update(Msg::Settings(settings::Message::Theme(theme)))
            }
            "save" => self.update(Msg::Settings(settings::Message::Save)),
            // A draft Settings cannot save yet (no model for a custom server): closing asks.
            "problem" => self.update(Msg::Settings(settings::Message::Provider(
                crate::shared::config::Provider::OpenaiCompatible,
            ))),
            "close" => match self.id(Kind::Settings) {
                Some(id) => self.close_window(id),
                None => Task::none(),
            },
            "next" => self.update(Msg::Onboarding(onboarding::Message::Next)),
            "finish" => self.update(Msg::Onboarding(onboarding::Message::Finish)),
            "restart-update" => Task::done(Msg::Run(crate::Trigger::RestartToUpdate)),
            "quit" => iced::exit(),
            _ => Task::none(),
        }
    }
}

/// Speak the new config's language if it differs, and say so: onboarding picks
/// `general.language`, which the app follows while `app_language` is empty.
fn follow_language(old: &Config, new: &Config) -> bool {
    use crate::shared::app_language::{apply, of_config};
    let changed = of_config(&old.general) != of_config(&new.general);
    if changed {
        apply(&new.general);
    }
    changed
}

/// A saved config becomes the running one: theme, shortcuts (only if they changed; on
/// Wayland a re-bind closes and reopens the portal session) and the shared config every
/// panel reads. `old` = the one running before (a write has already made the new one
/// current, so `current()` can no longer tell what changed).
fn apply_from(old: &Config, cfg: Config) {
    theme::apply(cfg.theme);
    match platform::system_glass::any() {
        true => theme::apply_system_glass(&cfg),
        false => theme::apply_glass(&cfg),
    }
    if old.shortcut != cfg.shortcut
        || old.quick_actions != cfg.quick_actions
        || old.labs != cfg.labs
    {
        crate::shared::platform::hotkey::reload(&cfg);
    }
    let language_changed = follow_language(old, &cfg);
    crate::shared::platform::autostart::apply(&cfg);
    // Keep chat history turned off: what was kept goes now, nothing more is written
    if old.chat.keep_history && !cfg.chat.keep_history {
        crate::features::ask_ai::chats::forget_all();
    }
    // Recent captures likewise
    if old.snip.history && !cfg.snip.history {
        std::thread::spawn(crate::shared::history::recent::clear);
    }
    let labs_changed = old.labs != cfg.labs;
    config::set_current(cfg);
    if labs_changed || language_changed {
        crate::shared::platform::tray::refresh(); // reads the config just set
    }
}

impl Windows {
    /// A message of the Settings window: its own `update`, then what the outcome asks of us
    /// (the auto-save write among them: it must always run, or the window saves nothing again).
    fn settings_message(&mut self, msg: settings::Message) -> Task<Msg> {
        // A landed write takes effect even if the window was closed meanwhile.
        if let settings::Message::Written(done) = &msg
            && let Some((before, now)) = done.landed()
        {
            apply_from(before, now.clone());
        }
        if matches!(msg, settings::Message::StudioWritten)
            && let Some((_, s)) = &mut self.studio
        {
            s.prefs_reread();
        }
        if let Some((id, state)) = &mut self.settings {
            let id = *id;
            let outcome = settings::update(state, msg);
            let leaving = state.leaving();
            let extras = settings_extras(state);
            let keys = state.take_key_jobs();
            let keys = Task::batch(keys.into_iter().map(|(song, job)| {
                crate::app::background::background(move |tx| {
                    let _ = tx.unbounded_send(job.run());
                })
                .map(move |k| {
                    Msg::Settings(match song {
                        true => settings::Message::SongKey(k),
                        false => settings::Message::ApiKey(k),
                    })
                })
            }));
            let keys = Task::batch([keys, extras]);
            match outcome {
                settings::Outcome::Saved(_) => {} // applied above, when the write landed
                settings::Outcome::Write(w) => return Task::batch([keys, write_task(w)]),
                settings::Outcome::Browse => return Task::batch([keys, pick_folder()]),
                // Settings > Studio's button: the Studio opens with its preferences dialog
                settings::Outcome::Try(entry) => {
                    // the window out of the way, then as the tray's row runs it
                    let away = (self.id(Kind::Settings))
                        .map_or(Task::none(), |id| window::minimize(id, true));
                    let run = run_settled(entry);
                    return Task::batch([keys, away.chain(run)]);
                }
                settings::Outcome::ShowSaved(path) => {
                    if let Err(e) = platform::sys::open::show_in_folder(&path) {
                        crate::log!("[opencircle] cannot show {}: {e}", path.display());
                    }
                }
                settings::Outcome::ShowWelcome => {
                    return Task::batch([keys, self.open(Kind::Onboarding)]);
                }
                // a Studio row: written like the Studio's own dialog, which reads it again
                settings::Outcome::StudioChanged => {
                    // written off the UI thread (fsync); the Studio reads it on `StudioWritten`
                    let Some(job) = state.studio_write() else {
                        return keys;
                    };
                    return Task::batch([
                        keys,
                        crate::app::background::background(move |tx| {
                            let _ = tx.unbounded_send(job.run());
                        })
                        .map(Msg::Settings),
                    ]);
                }
                settings::Outcome::OpenStudioPreferences => {
                    return Task::batch([
                        keys,
                        self.open_studio(None),
                        Task::done(Msg::Studio(
                            crate::features::snip::screens::studio::Msg::OpenPrefs,
                        )),
                    ]);
                }
                settings::Outcome::OpenLink(url) => open_url(&url),
                settings::Outcome::CopyDiagnostics => {
                    let report =
                        crate::shared::diagnostics::report(&crate::shared::config::current());
                    let toast = match crate::features::circle::actions::copy::text(report) {
                        Ok(()) => self.toast(t!(pill_diag), true, None, TOAST_MS),
                        Err(e) => {
                            crate::log!("[opencircle] copy diagnostics failed: {e}");
                            self.toast(t!(pill_cant_copy), false, None, TOAST_MS)
                        }
                    };
                    return Task::batch([keys, toast]);
                }
                settings::Outcome::CheckUpdate => crate::shared::update::check_now(),
                settings::Outcome::RestartToUpdate => {
                    return Task::batch([
                        keys,
                        Task::done(Msg::Run(crate::Trigger::RestartToUpdate)),
                    ]);
                }
                settings::Outcome::WhatsNew => {
                    return Task::batch([keys, self.whats_next()]);
                }
                settings::Outcome::History(clear) => {
                    let tidy = crate::app::background::background(move |tx| {
                        let _ = tx.unbounded_send(crate::shared::history::tidy(&clear));
                    });
                    let kept = tidy.map(|(k, aside)| Msg::HistoryTidied(k, aside));
                    return Task::batch([keys, kept]);
                }
                settings::Outcome::Fetch(key, names) => {
                    let fetch = crate::app::background::background(move |tx| {
                        use settings::previews::online;
                        let ok = online::files(&names).is_some_and(|f| online::fetch(&f).is_ok());
                        let _ = tx.unbounded_send(ok);
                    });
                    let done =
                        fetch.map(move |ok| Msg::Settings(settings::Message::Fetched(key, ok)));
                    return Task::batch([keys, done]);
                }
                settings::Outcome::ScrollTo(y) => {
                    return Task::batch([keys, reveal_hit(y)]);
                }
                settings::Outcome::ScrollBy(y) => {
                    let page = crate::features::settings::search::PAGE;
                    let by = crate::shared::kit::scroll::glide::<Msg>(page, y);
                    return Task::batch([keys, iced::advanced::widget::operate(by)]);
                }
                settings::Outcome::Page(views) => {
                    let page = crate::features::settings::search::PAGE;
                    let paged = crate::shared::kit::scroll::paged::<Msg>(page, views);
                    return Task::batch([keys, iced::advanced::widget::operate(paged)]);
                }
                settings::Outcome::Focus(field) => {
                    return Task::batch([keys, iced::widget::operation::focus(field)]);
                }
                settings::Outcome::LoadModels(job) => {
                    let load = crate::app::background::background(move |tx| {
                        let _ = tx.unbounded_send(job.run());
                    });
                    let done =
                        load.map(|(ai, n)| Msg::Settings(settings::Message::ModelsLoaded(ai, n)));
                    return Task::batch([keys, done]);
                }
                settings::Outcome::Glossaries(job) => {
                    return Task::batch([
                        keys,
                        crate::app::background::background(move |tx| {
                            let _ = tx.unbounded_send(job.run());
                        })
                        .map(|m| Msg::Settings(settings::Message::Glossaries(m))),
                    ]);
                }
                settings::Outcome::SignIn(job) => {
                    let run = crate::app::background::background(move |tx| {
                        let _ = tx.unbounded_send(job.run());
                    });
                    let done =
                        run.map(|(id, got)| Msg::Settings(settings::Message::SignedIn(id, got)));
                    return Task::batch([keys, done]);
                }
                settings::Outcome::UpdateModels => {
                    let update = crate::app::background::background(move |tx| {
                        let (pairs, _) = crate::features::translate::mt::installed();
                        let progress = |done: u64, total: u64| {
                            let _ = tx.unbounded_send(settings::Message::ModelsProgress(
                                done as f32 / total.max(1) as f32,
                            ));
                        };
                        let got = match crate::features::translate::mt::update(&pairs, progress) {
                            // Cancel: not a failure (the row is counted again)
                            Err(crate::features::text_reading::OcrError::Stopped) => Ok(()),
                            got => got.map_err(|e| {
                                crate::features::text_reading::screens::model_download::why(&e)
                            }),
                        };
                        let _ = tx.unbounded_send(settings::Message::ModelsUpdated(got));
                    });
                    return Task::batch([keys, update.map(Msg::Settings)]);
                }
                settings::Outcome::AddPair(at) => {
                    let pair = &crate::features::translate::mt::PAIRS[at];
                    let add = crate::app::background::background(move |tx| {
                        let progress = |done: u64, total: u64| {
                            let _ = tx.unbounded_send(settings::Message::PairProgress(
                                done as f32 / total.max(1) as f32,
                            ));
                        };
                        let got = match crate::features::translate::mt::add(pair, progress) {
                            // Cancel: not a failure (the pair is simply not added)
                            Err(crate::features::text_reading::OcrError::Stopped) => Ok(()),
                            got => got.map_err(|e| {
                                crate::features::text_reading::screens::model_download::why(&e)
                            }),
                        };
                        let _ = tx.unbounded_send(settings::Message::PairAdded(got));
                    });
                    return Task::batch([keys, add.map(Msg::Settings)]);
                }
                settings::Outcome::None => {}
            }
            if leaving {
                return Task::batch([keys, window::close(id)]);
            }
            return keys;
        }
        Task::none()
    }
}

/// The update pill's place: the tray's corner, the main screen's bottom right, 16 px in and 12 px
/// over the taskbar.
fn pill_place(size: Size) -> Option<platform::monitor::Place> {
    platform::monitor::places()
        .into_iter()
        .min_by_key(|m| (m.origin.0 != 0 || m.origin.1 != 0, m.origin))
        .map(|m| {
            Spot::Corner(Corner::BottomRight, 16.0, 12.0).place(screen::work_area(m), size, false)
        })
}

/// Settings' write, off the UI thread (it answers `Message::Written`).
#[cfg(not(test))]
fn write_task(w: settings::Write) -> Task<Msg> {
    crate::app::background::background(move |tx| {
        let _ = tx.unbounded_send(w.run());
    })
    .map(|d| Msg::Settings(settings::Message::Written(d)))
}

#[cfg(test)]
thread_local! {
    /// Tests: the writes Settings asked for, run by the test (a task is not run in a test).
    static PENDING_WRITES: std::cell::RefCell<Vec<settings::Write>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn write_task(w: settings::Write) -> Task<Msg> {
    PENDING_WRITES.with(|p| p.borrow_mut().push(w));
    Task::none()
}

// ---- the normal window; the others and `open` are in `platform::windows` (a test forbids any other opener) ----

/// A normal window (Settings, Onboarding, the permission prompt): no OS title bar,
/// our own header (`kit::header`), centred, our logo as its icon.
fn normal(kind: Kind) -> (window::Id, Task<window::Id>) {
    normal_at(kind, None)
}

/// `normal`, the Studio at `fit` (its monitor's work area: `studio_fit`).
fn normal_at(kind: Kind, fit: Option<StudioFit>) -> (window::Id, Task<window::Id>) {
    let mut position = Position::Centered;
    let (size, min_size, resizable) = match kind {
        Kind::Settings => {
            let (size, min, at) = settings_placement();
            position = at.map_or(position, Position::Specific);
            (size, Some(min), true)
        }
        Kind::Onboarding => (onboarding::WINDOW_SIZE, None, false),
        Kind::Permission => (onboarding::PROMPT_SIZE, None, false),
        Kind::Studio => match fit {
            Some(f) => {
                position = Position::Specific(f.fit.at);
                (f.fit.size, Some(f.fit.min), true)
            }
            None => {
                use crate::features::snip::screens::studio::{MIN, SIZE};
                (SIZE, Some(MIN), true)
            }
        },
    };
    let settings = window::Settings {
        size,
        min_size,
        resizable,
        decorations: false,
        position,
        // Settings asks about unsaved changes first (`Msg::CloseRequest`).
        exit_on_close_request: !matches!(kind, Kind::Settings | Kind::Studio),
        ..window::Settings::default()
    };
    #[cfg(windows)]
    let settings = window::Settings {
        // Windows 11 rounds the corners (10 ignores it) and keeps the shadow.
        platform_specific: window::settings::PlatformSpecific {
            corner_preference: window::settings::platform::CornerPreference::Round,
            undecorated_shadow: true,
            ..Default::default()
        },
        ..settings
    };
    platform::windows::open(settings)
}

/// The work area (taskbar and panels out, on any edge) of the monitor under the pointer: the
/// ONE place a normal window (Settings, the Studio) finds where it may open. Logical px.
#[derive(Clone, Copy)]
struct PointerWork {
    at: Point,
    work: Size,
    /// The monitor's physical px per logical px.
    scale: f32,
}

#[cfg(test)]
thread_local! {
    /// Tests: the screen the pointer is on (the machine's own is not asked).
    static TEST_SCREEN: std::cell::Cell<Option<PointerWork>> = const { std::cell::Cell::new(None) };
}

/// `None` where screens can't be listed (the OS then centres the window).
fn pointer_work() -> Option<PointerWork> {
    #[cfg(test)]
    if let Some(w) = TEST_SCREEN.with(std::cell::Cell::get) {
        return Some(w);
    }
    use crate::shared::platform::capture;
    let monitors = capture::monitor_list();
    let m = monitors[capture::choose(&monitors, None, capture::pointer())?];
    let (x, y, w, h) = m.rect;
    let s = m.scale.max(0.1);
    let origin = Point::new(x as f32 / s, y as f32 / s);
    let full = Size::new(w as f32 / s, h as f32 / s);
    let [l, t, r, b] = platform::monitor::work_insets(origin, full, s);
    Some(PointerWork {
        at: Point::new(origin.x + l, origin.y + t),
        work: Size::new(full.width - l - r, full.height - t - b),
        scale: s,
    })
}

/// Where the Studio opens: sized and centred inside the pointer's work area with a margin.
/// `place` is the same spot in physical px (Windows / X11), for the exact move after the
/// window exists: iced's logical position is read at another monitor's scale when the DPIs
/// differ. Wayland: the compositor places the window, only the size has to fit.
#[derive(Clone, Copy)]
struct StudioFit {
    fit: platform::monitor::Fit,
    place: Option<platform::monitor::Place>,
}

fn studio_fit() -> Option<StudioFit> {
    use crate::features::snip::screens::studio::{MIN, SIZE};
    let w = pointer_work()?;
    let fit = platform::monitor::fit_window(w.at, w.work, SIZE, MIN);
    let place = platform::monitor::can_hide_windows().then(|| platform::monitor::Place {
        origin: (
            (fit.at.x * w.scale).round() as i32,
            (fit.at.y * w.scale).round() as i32,
        ),
        px: (
            (fit.size.width * w.scale).round() as u32,
            (fit.size.height * w.scale).round() as u32,
        ),
        scale: w.scale,
    });
    Some(StudioFit { fit, place })
}

/// Settings' opening size, smallest size and centred origin (logical px) in the pointer's
/// work area (a taskbar or panel on any edge is out). The origin is `None` where screens
/// can't be listed (the OS then centres it).
fn settings_placement() -> (Size, Size, Option<Point>) {
    let Some(w) = pointer_work() else {
        let (size, min) = settings::window_limits(settings::WINDOW_SIZE * 1.2);
        return (size, min, None);
    };
    let (size, min) = settings::window_limits(w.work);
    let at = Point::new(
        w.at.x + (w.work.width - size.width) / 2.0,
        w.at.y + (w.work.height - size.height) / 2.0,
    );
    (size, min, Some(at))
}

/// Closed at once, with no fade.
fn gone_now(id: window::Id) -> Task<Msg> {
    forget(id);
    window::close(id)
}

/// Settings' page scrolled to its marked row (a search hit), else `at` of the way down.
fn reveal_hit(at: f32) -> Task<Msg> {
    use crate::features::settings::search::PAGE;
    use crate::shared::kit::{scroll, setting_row::MARKED};
    iced::advanced::widget::operate(scroll::reveal::<Msg>(PAGE, MARKED, at))
}

/// How long a confirmation toast shows (the design's 1800 ms).
pub const TOAST_MS: u64 = 1800;
/// The "Exported" card stays this long (it has buttons to reach).
const EXPORTED_MS: u64 = 8000;

/// The timer line's thickness on an action toast.
const TIMER_H: f32 = 2.0;

/// How long the first-run tray notice shows (longer than a confirmation: it is read).
pub const NOTICE_MS: u64 = 6000;

/// The notice after onboarding (the window closes, the app lives on in the tray); it
/// names the shortcut that is really configured.
pub fn tray_notice(shortcut: &str) -> String {
    let keys = crate::features::settings::key_labels(shortcut).join("+");
    crate::shared::app_language::fmt(S::pill_tray, &[&keys])
}

/// The start notice for shortcuts another app holds (`taken`); none when
/// `told` (the last notice's) names them all.
pub fn taken_notice(taken: &[String], told: &[String]) -> Option<String> {
    if taken.iter().all(|k| told.contains(k)) {
        return None;
    }
    let keys: Vec<String> = (taken.iter())
        .map(|k| crate::features::settings::key_labels(k).join("+"))
        .collect();
    let key = match keys.len() {
        1 => S::pill_taken_one,
        _ => S::pill_taken_many,
    };
    Some(crate::shared::app_language::fmt(key, &[&keys.join(", ")]))
}

/// A toast's window size (logical px): the pill's (`screens::toast::size`).
pub fn toast_size(text: &str) -> Size {
    spoken_as(WidgetKind::Toast, || toast::size(text))
}

/// `build` with the layout direction of the app's language (the floating
/// widgets of part 2a: sizes are measured, and views built, in it).
fn spoken<T>(build: impl FnOnce() -> T) -> T {
    let _dir = crate::shared::kit::dir::scope(crate::shared::app_language::rtl());
    build()
}

/// `spoken`, at the Widget size when `kind` is `sized` (its window size, measured as it is drawn).
fn spoken_as<T>(kind: WidgetKind, build: impl FnOnce() -> T) -> T {
    spoken(|| host::sized(kind, build))
}

/// One screenshot request on its own thread (Wayland), sent while the window asking
/// has the focus; the answer comes back as `Allowed` to `to`.
fn ask_screenshot(to: fn(onboarding::Message) -> Msg) -> Task<Msg> {
    crate::app::background::background(|tx| {
        #[cfg(target_os = "linux")]
        let answer = crate::shared::platform::capture::portal::allow();
        #[cfg(not(target_os = "linux"))]
        let answer = Ok(());
        let _ = tx.unbounded_send(answer);
    })
    .map(move |answer| to(onboarding::Message::Allowed(answer)))
}

fn test_hook() -> Task<Msg> {
    let Some(script) = crate::shared::platform::sys::test_hook("OPENCIRCLE_TEST_OPEN")
        .and_then(|s| s.into_string().ok())
    else {
        return Task::none();
    };
    crate::app::background::background(move |tx| {
        for (i, what) in script.split(',').enumerate() {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let _ = tx.unbounded_send((i, what.to_string()));
        }
    })
    .map(|(i, what)| Msg::Test(i, what))
}

/// The folder picker (native dialog) on its own thread; answers `Msg::Folder`.
fn pick_folder() -> Task<Msg> {
    let start = crate::app::background::background(|tx| {
        let picked = rfd::FileDialog::new()
            .set_title(crate::t!(dlg_folder))
            .pick_folder();
        let _ = tx.unbounded_send(picked);
    });
    start.map(Msg::Folder)
}

/// Opens `url` in the browser if it is one plain web link (`search_in_browser::open_link`).
pub fn open_url(url: &str) {
    if let Err(e) = crate::shared::platform::sys::open::open_link(url) {
        crate::log!("cannot open {url}: {e}");
    }
}

fn save_test_shot(step: usize, name: &str, shot: &window::Screenshot) {
    let Some(dir) = crate::shared::platform::sys::test_hook("OPENCIRCLE_TEST_DIR") else {
        return;
    };
    let name = format!("{name}-{step}.png");
    let path = std::path::Path::new(&dir).join(name);
    let result =
        crate::shared::picture::write_png(&path, shot.size.width, shot.size.height, &shot.rgba);
    if let Err(e) = result {
        crate::log!("test shot failed: {e}");
    }
}

mod click;
mod failure;
pub mod host;
mod hush;
pub use failure::capture_failed;
mod record;
#[cfg(test)]
pub(crate) use record::bar_spot;
pub use record::work_rect;
mod studio;
#[cfg(test)]
mod tests;
pub(crate) mod touch_button;

/// What a Settings update asked for besides its outcome, batched with it: the microphones listed
/// off the UI thread (answered as `Message::Mics`) and a scroll the outcome had no room for.
fn settings_extras(state: &mut settings::State) -> Task<Msg> {
    let mics = state.take_mics_wanted().then(|| {
        crate::app::background::background(move |tx| {
            let kind = crate::shared::platform::audio::Kind::Mic(None);
            let found = crate::shared::platform::audio::devices(kind).unwrap_or_default();
            let found: Vec<_> = found.into_iter().map(|d| (d.id, d.name)).collect();
            let _ = tx.unbounded_send(found);
        })
        .map(|m| Msg::Settings(settings::Message::Mics(m)))
    });
    let scroll = state.take_scroll().map(reveal_hit);
    Task::batch(mics.into_iter().chain(scroll))
}
