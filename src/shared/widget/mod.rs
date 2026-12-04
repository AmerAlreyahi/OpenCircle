//! The widget kit: what a floating widget declares (`Behaviours`), and the one place that
//! opens its window (`spawn`) and decides what shows in captures (`capture`). Window LOGIC
//! over `platform::windows`, not styling (that is `kit`). The registry of kinds is
//! `app::windows::host::WIDGETS`: a widget is one line there.
//!
//! Applied so far: `capture` (K1), `esc`, `keys`, `over_snip` and `after_hand_off` (K5); every
//! other field is today's value as plain data, applied by its slice (K2 `open_at`, K3
//! `drag`/`remember`, K4 `dock`, K6 `dismiss`/`click_through`, K8 `sized`). No trait, no builder.
pub(crate) mod capture;
pub(crate) mod click_through;
pub mod dismiss;
pub mod dock;
pub mod drag;
pub(crate) mod esc;
pub(crate) mod focus;
pub mod memory;
pub mod scale;
pub(crate) mod screen;
pub(crate) mod spawn;
pub mod spot;
pub(crate) mod stacking;

pub use capture::Capture;
pub use dismiss::Dismiss;
pub use dock::Dock;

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

/// What Esc does in its window (`esc`). `Back` is the overlay's, not in the host yet.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Esc {
    Ignore,
    Close,
    Back,
    Ask,
}

/// Whether it may take the keyboard (`focus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    Never,
    OnClick,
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
    /// Linux: leaves a grab although `capture` is `In` (the toast: `Windows::leave_frame`).
    /// Every other widget leaves by its `capture`: see `leaves`.
    pub leaves_grab: bool,
    pub keys: Keys,
    /// Stays clickable above Snip's overlay.
    pub over_snip: bool,
    /// Back on top after a browser hand-off.
    pub after_hand_off: bool,
    pub dismiss: Option<Dismiss>,
    pub click_through: bool,
    /// Windows: drawn through DirectComposition (per-pixel alpha). `false`: a plain window cut
    /// to its shape (the area ring, W-F2).
    pub composed: bool,
    /// Follows the W-02 widget size.
    pub sized: bool,
}

impl Behaviours {
    /// Linux: `Windows::leave_frame` takes it out before a grab. Snip's grab keeps `Out`
    /// widgets in (it may pick one) and `In` ones (owner, 2026-11-10); it drops the unpicked.
    pub const fn leaves(&self, snip: bool) -> bool {
        match snip {
            true => self.capture.unpicked(),
            false => self.leaves_grab || !self.capture.seen(),
        }
    }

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
        composed: true,
        sized: false,
    };
}
