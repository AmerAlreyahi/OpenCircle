//! The icon font (a Lucide subset, `assets/lucide/`) and its glyphs by name, and the few
//! solid marks a line font can't draw ([`Art`]).
use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::widget::Tree;
use iced::advanced::{Layout, Renderer as _, Widget, layout, mouse, renderer};
use iced::widget::canvas::{self, Path, path::Builder};
use iced::widget::{Text, text};
use iced::{Element, Font, Length, Point, Rectangle, Renderer, Size, Theme, Vector};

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

/// A Snip bar group's own mark, drawn in the button's ink like a glyph (on a 24 grid).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Art {
    /// Shapes: one square, 2 px lines.
    Square,
    /// Draw: a solid pencil.
    Pencil,
    /// Text: a heavy T.
    Text,
    /// Hide: a mosaic.
    Mosaic,
}

/// `art` at `px`.
pub fn art<'a, Message: 'a>(art: Art, px: f32) -> Element<'a, Message> {
    Element::new(Drawn(art, super::scale::len(px)))
}

struct Drawn(Art, f32);

impl<Message> Widget<Message, Theme, Renderer> for Drawn {
    fn size(&self) -> Size<Length> {
        Size::new(self.1.into(), self.1.into())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, self.1, self.1)
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        draw_art(&mut frame, self.0, self.1 / 24.0, style.text_color);
        renderer.with_translation(Vector::new(bounds.x, bounds.y), |renderer| {
            renderer.draw_geometry(frame.into_geometry());
        });
    }
}

fn draw_art(frame: &mut canvas::Frame, art: Art, k: f32, ink: iced::Color) {
    let p = |x: f32, y: f32| Point::new(x * k, y * k);
    let line = |b: &mut Builder, x, y| b.line_to(p(x, y));
    let turn = |b: &mut Builder, c: (f32, f32), to: (f32, f32)| {
        b.quadratic_curve_to(p(c.0, c.1), p(to.0, to.1));
    };
    let curve = |b: &mut Builder, c: (f32, f32), d: (f32, f32), to: (f32, f32)| {
        b.bezier_curve_to(p(c.0, c.1), p(d.0, d.1), p(to.0, to.1));
    };
    match art {
        Art::Square => {
            let side = Size::new(17.0 * k, 17.0 * k);
            let square = Path::new(|b| b.rounded_rectangle(p(3.5, 3.5), side, (3.0 * k).into()));
            let stroke = canvas::Stroke::default()
                .with_width(2.0 * k)
                .with_color(ink);
            frame.stroke(&square, stroke);
        }
        Art::Pencil => {
            let pencil = Path::new(|b| {
                // the cap
                b.move_to(p(20.7, 3.3));
                curve(b, (19.45, 2.05), (17.45, 2.05), (16.2, 3.3));
                line(b, 14.7, 4.8);
                line(b, 19.2, 9.3);
                line(b, 20.7, 7.8);
                curve(b, (21.95, 6.55), (21.95, 4.55), (20.7, 3.3));
                b.close();
                // the body and its point
                b.move_to(p(13.3, 6.2));
                line(b, 3.6, 15.9);
                turn(b, (3.25, 16.25), (3.1, 16.75));
                line(b, 1.8, 21.2);
                turn(b, (1.6, 22.4), (2.8, 22.2));
                line(b, 7.25, 20.9);
                turn(b, (7.75, 20.75), (8.1, 20.4));
                line(b, 17.8, 10.7);
                b.close();
            });
            frame.fill(&pencil, ink);
        }
        Art::Text => {
            let t = Path::new(|b| {
                b.move_to(p(4.0, 3.5));
                line(b, 20.0, 3.5);
                turn(b, (21.0, 3.5), (21.0, 4.5));
                line(b, 21.0, 8.0);
                curve(b, (21.0, 9.33), (19.0, 9.33), (19.0, 8.0));
                line(b, 19.0, 7.0);
                line(b, 14.0, 7.0);
                line(b, 14.0, 19.0);
                line(b, 15.5, 19.0);
                curve(b, (16.83, 19.0), (16.83, 21.0), (15.5, 21.0));
                line(b, 8.5, 21.0);
                curve(b, (7.17, 21.0), (7.17, 19.0), (8.5, 19.0));
                line(b, 10.0, 19.0);
                line(b, 10.0, 7.0);
                line(b, 5.0, 7.0);
                line(b, 5.0, 8.0);
                curve(b, (5.0, 9.33), (3.0, 9.33), (3.0, 8.0));
                line(b, 3.0, 4.5);
                turn(b, (3.0, 3.5), (4.0, 3.5));
                b.close();
            });
            frame.fill(&t, ink);
        }
        Art::Mosaic => {
            const SHADES: [f32; 9] = [1.0, 0.45, 0.8, 0.35, 0.9, 0.5, 0.75, 0.4, 1.0];
            const AT: [f32; 3] = [2.5, 9.3, 16.1];
            let cell = Size::new(5.4 * k, 5.4 * k);
            for (i, shade) in SHADES.into_iter().enumerate() {
                let at = p(AT[i % 3], AT[i / 3]);
                let square = Path::new(|b| b.rounded_rectangle(at, cell, k.into()));
                let ink = iced::Color {
                    a: ink.a * shade,
                    ..ink
                };
                frame.fill(&square, ink);
            }
        }
    }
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
