//! Circle to Search: its reader (Text reading). How a drawn selection looks has no row any more
//! (owner, 2026-12-28): Snap to box for everyone, and whoever had chosen As drawn keeps it.
use iced::Element;

use super::super::state::{Message, State};

pub fn view(state: &State) -> Element<'_, Message> {
    page_for(state, cfg!(windows))
}

/// The page for a platform (a parameter so both branches run in the Linux tests).
pub(in crate::features::settings) fn page_for(
    state: &State,
    windows: bool,
) -> Element<'_, Message> {
    super::text_reading::section_for(state, windows)
}
