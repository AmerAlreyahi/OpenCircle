//! Whether a widget shows in screen captures (the user's screenshots, recordings, Snip).
//! One value per kind, in `app::windows::host::WIDGETS`; `spawn` turns it into the window
//! calls (Windows: display affinity and `no_pick`) and `Windows::leave_frame` (Linux) reads
//! `Behaviours::leaves_grab`.

/// How a widget meets captures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capture {
    /// Never in one (Windows keeps it out; Linux `leave_frame`), but Snip may pick it.
    Out,
    /// Out of every capture and never a Snip target, nor lifted into its grab (the strip, zone outlines).
    OutUnpicked,
    /// Shows in captures (updates, What's new, toasts, the result widget, the trim player).
    In,
}

impl Capture {
    /// Shows in captures: no exclusion is asked of the OS.
    pub const fn seen(self) -> bool {
        matches!(self, Capture::In)
    }

    /// Never picked nor lifted into Snip's grab (`no_pick`).
    pub const fn unpicked(self) -> bool {
        matches!(self, Capture::OutUnpicked)
    }
}

#[cfg(test)]
mod tests {
    use super::Capture::*;

    #[test]
    fn each_value_maps_to_the_flags_the_openers_had() {
        assert!(In.seen() && !In.unpicked());
        assert!(!Out.seen() && !Out.unpicked());
        assert!(!OutUnpicked.seen() && OutUnpicked.unpicked());
    }
}
