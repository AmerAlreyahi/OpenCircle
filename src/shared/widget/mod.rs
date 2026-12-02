//! The widget kit: what a floating widget declares (`Behaviours`), and the one place that
//! opens its window (`spawn`) and decides what shows in captures (`capture`). Window LOGIC
//! over `platform::windows`, not styling (that is `kit`). The registry of kinds is
//! `app::windows::host::WIDGETS`: a widget is one line there.
//!
//! K1 applies `capture` only; every other field is today's value as plain data, applied
//! by its slice (K2 `open_at`, K3 `drag`/`remember`, K4 `dock`, K5 `esc`/`keys`/`over_snip`/
//! `after_hand_off`, K6 `dismiss`/`click_through`, K8 `sized`). No trait, no builder.
pub(crate) mod capture;
pub mod drag;
pub mod memory;
pub(crate) mod screen;
pub(crate) mod spawn;
pub mod spot;

pub use capture::Capture;

/// Where a widget opens (the kind of `spot::Spot` it asks for; applied from slice K2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenAt {
    Corner,
    BesideArea,
    At,
    Centre,
}

/// Whether a dragged spot is kept, per screen (`memory`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remember {
    No,
    Session,
    /// Also in the next run, under this key (`memory`).
    Saved(&'static str),
}

/// How it docks (applied from slice K4). `Anchors` is the overlay's main bar, not in the host yet.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dock {
    None,
    Sides,
    Anchors,
    BesideArea,
}

/// What Esc does in its window (applied from slice K5). `Back` is the overlay's, not in the host yet.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Esc {
    Ignore,
    Close,
    Back,
    Ask,
}

/// Whether it may take the keyboard (applied from slice K5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    Never,
    OnClick,
}

/// Goes away by itself after `ms` (applied from slice K6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dismiss {
    pub ms: u64,
    pub pause_on_hover: bool,
    pub pause_on_drag: bool,
}

/// What a widget opts into. Values are today's behaviour, kind by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Behaviours {
    pub open_at: OpenAt,
    /// A press on it moves it, across monitors.
    pub drag: bool,
    pub remember: Remember,
    pub dock: Dock,
    pub esc: Esc,
    /// In, out of, or out of and never picked in captures (applied now, `capture`).
    pub capture: Capture,
    /// Linux: `Windows::leave_frame` takes it out of Snip's grab (applied now: the
    /// toast is `In` for captures yet leaves the grab, so this is not `Capture`).
    pub leaves_grab: bool,
    pub keys: Keys,
    /// Stays clickable above Snip's overlay.
    pub over_snip: bool,
    /// Back on top after a browser hand-off.
    pub after_hand_off: bool,
    pub dismiss: Option<Dismiss>,
    pub click_through: bool,
    /// Follows the W-02 widget size.
    pub sized: bool,
}

impl Behaviours {
    /// A floating widget that is out of captures and asks for nothing else.
    pub const BASE: Behaviours = Behaviours {
        open_at: OpenAt::At,
        drag: false,
        remember: Remember::No,
        dock: Dock::None,
        esc: Esc::Ignore,
        capture: Capture::Out,
        leaves_grab: false,
        keys: Keys::OnClick,
        over_snip: false,
        after_hand_off: false,
        dismiss: None,
        click_through: false,
        sized: false,
    };
}
