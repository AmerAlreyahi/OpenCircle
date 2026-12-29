//! The icon font (a Lucide subset, `assets/lucide/`) and its glyphs by name.
use iced::Font;
use iced::widget::{Text, text};

/// The icon font; registered with the others (`text::FONTS`).
pub const FONT_BYTES: &[u8] = include_bytes!("../../../assets/lucide/lucide-subset.ttf");
pub const FONT: Font = Font::with_name("lucide");

/// The kit's icons (each joins with its first screen).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// lucide "x".
    Close,
    /// lucide "download" (an update to get).
    Download,
    /// lucide "check" (done: an update installed).
    Check,
    /// lucide "minus", "square", "copy": a window's minimise, maximise and
    /// restore caption buttons.
    Minimise,
    Maximise,
    Restore,
    /// lucide "arrow-up" and "square": a question's Send and Stop.
    Send,
    Stop,
    /// lucide "type" (text recognition) and "languages" (translation): the
    /// model download card's emblems.
    Text,
    Translate,
    /// lucide "corner-down-left" (the AI field's "AI ↵" badge) and "star"
    /// (About's Star button): bundled, so no system font draws them.
    Enter,
    Star,
    /// lucide "screen-share": the AI field's Include screen.
    Screen,
    /// lucide "pin" (the AI chat stays open), "pin-off" (a pinned chat's
    /// unpin) and "arrow-left" (a drawer's back).
    Pin,
    Unpin,
    Back,
    /// lucide "grip-vertical": a drag-out handle (the Drag chip's dots).
    Grip,
    /// lucide "image" (Snip's size chip: the picture) and "ellipsis" (More).
    Picture,
    More,
    /// lucide "search": a list's search field.
    Search,
    /// lucide "chevron-down" / "chevron-up": a list's opener, closed / open;
    /// "arrow-right": the language pill's source -> target.
    ChevronDown,
    ChevronUp,
    /// lucide "chevron-left" / "chevron-right": on to a task's steps (Help).
    ChevronLeft,
    ChevronRight,
    /// lucide "bell" and "circle-help": the title bar's notifications, the sidebar's Help.
    Bell,
    Help,
    /// lucide "lock" (Privacy: Security) and "globe".
    Lock,
    Globe,
    /// lucide "monitor" and "list" (Appearance's tabs).
    Monitor,
    List,
    /// OpenRouter's mark (`assets/lucide/openrouter.svg`).
    OpenRouter,
    Forward,
    /// lucide "rotate-ccw" (Restart now), "shield" (Windows asks for permission)
    /// and "external-link" (a page in the browser: the release notes, Get it).
    Restart,
    Shield,
    External,
    /// lucide "circle-alert" (the AI error card).
    Alert,
    /// lucide "book-a" (the translate pill's glossary).
    Glossary,
    /// lucide "eye" (the translate pill's Original toggle).
    Eye,
    /// lucide "flag".
    Flag,
    /// lucide "circle".
    Circle,
    /// lucide "refresh-cw".
    Refresh,
    /// lucide "zap".
    Zap,
    /// lucide "target".
    Target,
    /// lucide "settings".
    Settings,
    /// lucide "palette".
    Palette,
    /// lucide "circle-arrow-out-up-right".
    CircleArrowOut,
    /// lucide "message-circle".
    Chat,
    /// lucide "scissors".
    Scissors,
    /// lucide "audio-lines" (Capture's Audio tab).
    AudioLines,
    /// lucide "maximize-2" (the Settings preview's show bigger).
    Maximize2,
    /// lucide "aperture": Capture (the Settings page, the bar's button).
    Aperture,
    /// lucide "sparkles".
    Sparkles,
    /// lucide "music".
    Music,
    /// lucide "keyboard".
    Keyboard,
    /// lucide "puzzle".
    Puzzle,
    /// lucide "info".
    Info,
    /// lucide "flask-conical".
    Flask,
    /// lucide "pause", "play", "trash-2", "mic", "mic-off", "video", "audio-lines":
    /// the recording bar and the recording thumbnail.
    Pause,
    Play,
    Trash,
    Mic,
    MicOff,
    Video,
    Waveform,
    /// lucide "volume-2" / "volume-x": the recording bar's PC sound toggle.
    Volume2,
    VolumeX,
    /// lucide "plus" (Add a language pair).
    Plus,
    /// lucide "camera" (Snip's pick switch: Picture).
    Camera,
    /// lucide "focus" (Circle to Search: brackets round a small square).
    Focus,
    /// lucide "code" (About: Source code).
    Code,
    /// lucide "file-text" (About: Licence).
    FileText,
    /// lucide "heart" (About: Credits).
    Heart,
    /// lucide "clock", "table", "copy" (the AI chat: History, a table, Copy).
    Clock,
    Table,
    Copy,
    /// lucide "pencil" (the AI chat: edit a question).
    Pencil,
}

impl Icon {
    #[cfg(test)]
    pub const ALL: [Icon; 76] = [
        Icon::Close,
        Icon::Download,
        Icon::Check,
        Icon::Minimise,
        Icon::Maximise,
        Icon::Restore,
        Icon::Send,
        Icon::Stop,
        Icon::Text,
        Icon::Translate,
        Icon::Enter,
        Icon::Star,
        Icon::Screen,
        Icon::Pin,
        Icon::Unpin,
        Icon::Back,
        Icon::Grip,
        Icon::Picture,
        Icon::More,
        Icon::Search,
        Icon::ChevronDown,
        Icon::ChevronUp,
        Icon::ChevronLeft,
        Icon::ChevronRight,
        Icon::Bell,
        Icon::Help,
        Icon::Lock,
        Icon::Globe,
        Icon::Monitor,
        Icon::List,
        Icon::OpenRouter,
        Icon::Forward,
        Icon::Restart,
        Icon::Shield,
        Icon::External,
        Icon::Alert,
        Icon::Glossary,
        Icon::Eye,
        Icon::Flag,
        Icon::Circle,
        Icon::Refresh,
        Icon::Zap,
        Icon::Target,
        Icon::Settings,
        Icon::Palette,
        Icon::CircleArrowOut,
        Icon::Chat,
        Icon::Scissors,
        Icon::Aperture,
        Icon::Maximize2,
        Icon::AudioLines,
        Icon::Sparkles,
        Icon::Music,
        Icon::Keyboard,
        Icon::Puzzle,
        Icon::Info,
        Icon::Flask,
        Icon::Pause,
        Icon::Play,
        Icon::Trash,
        Icon::Mic,
        Icon::MicOff,
        Icon::Video,
        Icon::Waveform,
        Icon::Volume2,
        Icon::VolumeX,
        Icon::Plus,
        Icon::Camera,
        Icon::Focus,
        Icon::Code,
        Icon::FileText,
        Icon::Heart,
        Icon::Clock,
        Icon::Table,
        Icon::Copy,
        Icon::Pencil,
    ];

    /// A directional icon as the layout direction reads it: Back and Forward
    /// swap in RTL; icons that don't point stay as they are.
    pub fn directed(self) -> Icon {
        match (self, super::dir::rtl()) {
            (Icon::Back, true) => Icon::Forward,
            (Icon::Forward, true) => Icon::Back,
            (icon, _) => icon,
        }
    }

    pub const fn glyph(self) -> char {
        match self {
            Icon::Close => '\u{e1b1}',
            Icon::Download => '\u{e0b6}',
            Icon::Check => '\u{e070}',
            Icon::Minimise => '\u{e11f}',
            Icon::Maximise => '\u{e16a}',
            Icon::Restore => '\u{e0a2}',
            Icon::Send => '\u{e04e}',
            Icon::Stop => '\u{e16a}',
            Icon::Text => '\u{e197}',
            Icon::Translate => '\u{e103}',
            Icon::Enter => '\u{e0a5}',
            Icon::Star => '\u{e179}',
            Icon::Screen => '\u{e152}',
            Icon::Pin => '\u{e258}',
            Icon::Unpin => '\u{e2b5}',
            Icon::Back => '\u{e04c}',
            Icon::Grip => '\u{e0ee}',
            Icon::Picture => '\u{e0f9}',
            Icon::More => '\u{e0ba}',
            Icon::Search => '\u{e154}',
            Icon::ChevronDown => '\u{e071}',
            Icon::ChevronUp => '\u{e074}',
            Icon::ChevronLeft => '\u{e072}',
            Icon::ChevronRight => '\u{e073}',
            Icon::Bell => '\u{e05d}',
            Icon::Help => '\u{e082}',
            Icon::Lock => '\u{e10e}',
            Icon::Globe => '\u{e0eb}',
            Icon::Monitor => '\u{e120}',
            Icon::List => '\u{e10b}',
            Icon::OpenRouter => '\u{e900}',
            Icon::Forward => '\u{e04d}',
            Icon::Restart => '\u{e14b}',
            Icon::Shield => '\u{e15b}',
            Icon::External => '\u{e0bd}',
            Icon::Alert => '\u{e07b}',
            Icon::Glossary => '\u{e548}',
            Icon::Eye => '\u{e0be}',
            Icon::Flag => '\u{e0d6}',
            Icon::Circle => '\u{e07a}',
            Icon::Refresh => '\u{e148}',
            Icon::Zap => '\u{e1b3}',
            Icon::Target => '\u{e183}',
            Icon::Settings => '\u{e157}',
            Icon::Palette => '\u{e1dc}',
            Icon::CircleArrowOut => '\u{e3fe}',
            Icon::Chat => '\u{e119}',
            Icon::Scissors => '\u{e151}',
            Icon::Aperture => '\u{e044}',
            Icon::Maximize2 => '\u{e116}',
            Icon::AudioLines => '\u{e55e}',
            Icon::Sparkles => '\u{e416}',
            Icon::Music => '\u{e125}',
            Icon::Keyboard => '\u{e283}',
            Icon::Puzzle => '\u{e29b}',
            Icon::Info => '\u{e0fe}',
            Icon::Focus => '\u{e29d}',
            Icon::Flask => '\u{e0da}',
            Icon::Pause => '\u{e131}',
            Icon::Play => '\u{e13f}',
            Icon::Trash => '\u{e18d}',
            Icon::Mic => '\u{e11b}',
            Icon::MicOff => '\u{e11c}',
            Icon::Video => '\u{e1a4}',
            Icon::Waveform => '\u{e55e}',
            Icon::Volume2 => '\u{e1aa}',
            Icon::VolumeX => '\u{e1ab}',
            Icon::Plus => '\u{e140}',
            Icon::Camera => '\u{e068}',
            Icon::Code => '\u{e097}',
            Icon::FileText => '\u{e0d0}',
            Icon::Heart => '\u{e0f5}',
            Icon::Clock => '\u{e08b}',
            Icon::Table => '\u{e180}',
            Icon::Copy => '\u{e0a2}',
            Icon::Pencil => '\u{e1f8}',
        }
    }
}

/// `icon` at `px`.
pub fn icon<'a>(icon: Icon, px: f32) -> Text<'a> {
    text(icon.glyph()).font(FONT).size(super::scale::len(px))
}

/// A raw glyph of the icon font at `px` (a tool's icon).
pub fn glyph<'a>(glyph: char, px: f32) -> Text<'a> {
    text(glyph).font(FONT).size(super::scale::len(px))
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_icon_is_in_the_subset_font() {
        let script = include_str!("../../../assets/lucide/subset.sh");
        for icon in super::Icon::ALL {
            let code = format!("U+{:04X}", icon.glyph() as u32);
            assert!(script.contains(&code), "add {code} ({icon:?}) to subset.sh");
        }
    }
}
