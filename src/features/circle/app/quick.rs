//! Quick actions (DESIGN.md "Quick actions"): what a quick action id does, and
//! which area it runs on for its target.
use iced::{Rectangle, Size};

use crate::features::circle::actions::{self, Action, save};
use crate::shared::config::Target;
use crate::shared::platform::hotkey::QuickId;

/// What a quick action runs once it has its area.
#[derive(Debug, Clone, Copy)]
pub enum Quick {
    /// A registry action, as if its button was pressed (`opencircle run copy`).
    Action(&'static Action),
    /// Read the text and put it on the clipboard (a toast says so).
    CopyText,
    /// Ask AI, with "Explain" already sent.
    Explain,
    /// Song search: listen at once (no area).
    Song,
}

impl Quick {
    /// `None` = not a quick action here (snip is its own mode) or an unknown id.
    pub fn for_id(id: &QuickId) -> Option<Quick> {
        match id {
            QuickId::CopyText => Some(Quick::CopyText),
            QuickId::AiExplain => Some(Quick::Explain),
            QuickId::SongSearch => Some(Quick::Song),
            id => actions::ACTIONS
                .iter()
                .find(|a| id == a.id)
                .map(Quick::Action),
        }
    }
}

/// "Save full screen" (`save` on the whole screen): grabbed and written with no overlay.
pub fn is_screen_save(id: &str, target: Target) -> bool {
    id == save::ACTION.id && target == Target::FullScreen
}

/// Where a quick action starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Start {
    /// Show the overlay; the first selection runs the action (no action bar).
    Select,
    /// Run at once on this area (logical px of the monitor).
    Area(Rectangle),
}

/// The start for `target` on a `screen`-sized monitor; `last` = the previous
/// selection on this monitor. No previous selection: the user draws one.
pub fn start(target: Target, screen: Size, last: Option<Rectangle>) -> Start {
    let whole = Rectangle::with_size(screen);
    match target {
        Target::FullScreen => Start::Area(whole),
        // Window is a snip target; for any other action it is a drawn area.
        Target::Circle | Target::Window => Start::Select,
        // A previous region now (partly) off screen (resolution change) is clipped.
        Target::LastRegion => last
            .and_then(|r| r.intersection(&whole))
            .map_or(Start::Select, Start::Area),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Point;

    const SCREEN: Size = Size::new(1920.0, 1080.0);

    #[test]
    fn targets_resolve_to_an_area_or_a_selection() {
        let whole = Rectangle::with_size(SCREEN);
        let last = Rectangle::new(Point::new(100.0, 900.0), Size::new(800.0, 120.0));
        assert_eq!(start(Target::FullScreen, SCREEN, None), Start::Area(whole));
        assert_eq!(
            start(Target::FullScreen, SCREEN, Some(last)),
            Start::Area(whole)
        );
        assert_eq!(start(Target::Circle, SCREEN, Some(last)), Start::Select);
        assert_eq!(start(Target::Window, SCREEN, Some(last)), Start::Select);
        assert_eq!(
            start(Target::LastRegion, SCREEN, Some(last)),
            Start::Area(last)
        );
        // No previous region: draw one.
        assert_eq!(start(Target::LastRegion, SCREEN, None), Start::Select);
        // Remembered on a bigger screen: clipped, or drawn anew when fully off.
        let wide = Rectangle::new(Point::new(1800.0, 1000.0), Size::new(400.0, 200.0));
        assert_eq!(
            start(Target::LastRegion, SCREEN, Some(wide)),
            Start::Area(Rectangle::new(
                Point::new(1800.0, 1000.0),
                Size::new(120.0, 80.0)
            ))
        );
        let gone = Rectangle::new(Point::new(2500.0, 100.0), Size::new(100.0, 100.0));
        assert_eq!(start(Target::LastRegion, SCREEN, Some(gone)), Start::Select);
    }

    #[test]
    fn quick_ids_map_to_what_they_run() {
        assert!(matches!(
            Quick::for_id(&QuickId::from_name("copy_text")),
            Some(Quick::CopyText)
        ));
        assert!(matches!(
            Quick::for_id(&QuickId::from_name("ai_explain")),
            Some(Quick::Explain)
        ));
        assert!(matches!(
            Quick::for_id(&QuickId::from_name("song_search")),
            Some(Quick::Song)
        ));
        for id in ["lens", "ai", "text", "translate", "edit", "copy", "save"] {
            assert!(
                matches!(Quick::for_id(&QuickId::from_name(id)), Some(Quick::Action(a)) if a.id == id),
                "{id}"
            );
        }
        // Snip is its own mode.
        assert!(Quick::for_id(&QuickId::from_name("snip")).is_none());
        assert!(Quick::for_id(&QuickId::from_name("")).is_none());
    }
}
