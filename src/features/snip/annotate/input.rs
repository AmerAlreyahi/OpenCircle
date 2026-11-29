//! What the pointer and the keys mean to the editor: which item shows its
//! handles, the cursor, canvas <-> image coordinates, key -> message.
//! (The canvas that draws and feeds these is `features::snip::screens::snip_toolbar::canvas`.)
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::mouse;
use iced::{Point, Rectangle};

use super::objects::StudioKey;
use super::{
    Annotator, Drag, Menu, Message, PRESETS, Shape, TOOLS, Tool, area, callout, label, select, text,
};

impl Annotator {
    /// The item that shows its handles (never a frame): the one drawn, moved
    /// or typed, else the selected one. Pen and highlighter strokes never do
    /// (Ctrl+drag or Select moves them by the stroke itself).
    pub(crate) fn framed(&self) -> Option<&super::Item> {
        let item = (self.pending.as_ref().map(|p| &p.item))
            .or_else(|| self.doc.selected.and_then(|i| self.doc.items.get(i)))?;
        (!matches!(item.shape, Shape::Pen(_) | Shape::Highlighter(_))).then_some(item)
    }

    /// The pointer over `p` (image px): grabbing while something moves; a resize
    /// cursor on the selection's handles; a move cursor on what a press moves
    /// (with Select, or `ctrl` held).
    pub(crate) fn cursor(&self, p: Point, ctrl: bool) -> mouse::Interaction {
        use mouse::Interaction as I;
        match self.pending.as_ref().map(|p| &p.drag) {
            Some(Drag::Move { .. }) => return I::Grabbing,
            Some(Drag::Draw | Drag::Handle(..)) => return I::Crosshair,
            Some(Drag::Type) | None => {}
        }
        // Snip's live area: its handles and edges, and a move inside.
        if self.movable {
            let grip = match &self.area_drag {
                Some(drag) => Some(drag.grip),
                None => area::grip_at(self.doc.view(), p, area::REACH / self.zoom),
            };
            match grip {
                Some(area::Grip::Move) => return I::Grabbing,
                Some(area::Grip::Edge(_, 0)) => return I::ResizingHorizontally,
                Some(area::Grip::Edge(0, _)) => return I::ResizingVertically,
                Some(area::Grip::Edge(x, y)) if x == y => return I::ResizingDiagonallyDown,
                Some(area::Grip::Edge(..)) => return I::ResizingDiagonallyUp,
                None => {}
            }
        }
        let reach = super::REACH / self.zoom;
        let handle = (self.doc.selected.and_then(|i| self.doc.items.get(i)))
            .and_then(|item| select::handle_at(item, p, reach));
        match (handle, self.tool) {
            (Some(select::Handle::Corner(c)), _) if c % 2 == 0 => I::ResizingDiagonallyDown,
            (Some(select::Handle::Corner(_)), _) => I::ResizingDiagonallyUp,
            (Some(_), _) => I::Grab, // an end, the bend, a callout's tip
            (None, Tool::Select) if select::hit(&self.doc.items, p, reach).is_some() => I::Grab,
            (None, Tool::Select) if self.movable && self.doc.view().contains(p) => I::Grab,
            (None, Tool::Select) => I::default(),
            // Ctrl+drag moves what is under it (`Message::PressMove`).
            (None, _) if ctrl && select::hit(&self.doc.items, p, reach).is_some() => I::Move,
            (None, Tool::Text | Tool::Label | Tool::Callout) => I::Text,
            (None, _) => I::Crosshair,
        }
    }

    /// While a step's note is typed: where the note's text starts (image px)
    /// and its size; its pill is drawn beside the badge.
    pub(crate) fn note_origin(&self, at: Point, radius: f32) -> (Point, f32) {
        let size = (radius * 1.1).max(12.0 / self.zoom);
        (
            at + iced::Vector::new(radius * 1.6, -text::line_height(size) / 2.0),
            size,
        )
    }

    /// Where the caret is while text is typed (image px, its top) and the font
    /// size.
    pub(crate) fn caret(&self) -> Option<(Point, f32)> {
        if !self.typing() {
            return None;
        }
        let item = self.framed()?;
        let at_end = |origin: Point, s: &str, size: f32| (origin + text::caret(s, size), size);
        match &item.shape {
            Shape::Text {
                at,
                text,
                size,
                style,
                wrap,
            } => Some((*at + text::caret_styled(text, *size, *style, *wrap), *size)),
            Shape::Callout { at, text, size, .. } => {
                Some(at_end(callout::text_origin(*at, text, *size), text, *size))
            }
            Shape::Label { at, text, size } => {
                Some(at_end(label::text_origin(*at, *size), text, *size))
            }
            Shape::Arrow { a, text, .. } => {
                let size = label::arrow_size(item.width);
                let at = label::centred(*a, text, size);
                Some(at_end(label::text_origin(at, size), text, size))
            }
            Shape::Step { at, radius, note } => {
                let (origin, size) = self.note_origin(*at, *radius);
                Some(at_end(origin, note, size))
            }
            _ => None,
        }
    }

    /// Canvas px → image px.
    pub(crate) fn to_image(&self, p: Point) -> Point {
        let v = self.doc.view();
        Point::new(v.x + p.x / self.zoom, v.y + p.y / self.zoom)
    }

    pub(crate) fn to_display_point(&self, p: Point) -> Point {
        let v = self.doc.view();
        Point::new((p.x - v.x) * self.zoom, (p.y - v.y) * self.zoom)
    }

    pub(crate) fn to_display(&self, r: Rectangle) -> Rectangle {
        Rectangle::new(self.to_display_point(r.position()), r.size() * self.zoom)
    }

    /// What a key does: typing while a text is edited; Esc closes the picker
    /// (its hex field has the keys); otherwise tool letters and shortcuts.
    pub(crate) fn key(
        &self,
        key: &Key,
        latin: Option<char>,
        modifiers: Modifiers,
        text: Option<&str>,
    ) -> Option<Message> {
        // a menu, sheet or narrow overlay of the window is up: it has the keys
        if self.keys_blocked {
            return None;
        }
        if self.typing() {
            return match key {
                Key::Named(Named::Escape) => Some(Message::Finish),
                Key::Named(Named::Backspace) => Some(Message::Backspace),
                Key::Named(Named::Enter) => Some(Message::Type("\n".into())),
                _ if modifiers.command() && latin.map(|c| c.to_ascii_lowercase()) == Some('v') => {
                    Some(Message::Paste(None))
                }
                // Ctrl+B = Bold for the text being typed
                _ if self.studio
                    && modifiers.command()
                    && latin.map(|c| c.to_ascii_lowercase()) == Some('b') =>
                {
                    Some(Message::TextStyle(text::Style {
                        bold: !self.text_style.bold,
                        ..self.text_style
                    }))
                }
                // (Ctrl+Z ends the typing and undoes it: `Message::Undo`)
                _ if modifiers.command() => {
                    match (latin.map(|c| c.to_ascii_lowercase()), modifiers.shift()) {
                        (Some('z'), false) => Some(Message::Undo),
                        (Some('z'), true) | (Some('y'), _) => Some(Message::Redo),
                        _ => None,
                    }
                }
                _ => text
                    .filter(|t| !t.is_empty() && !t.chars().any(char::is_control))
                    .map(|t| Message::Type(t.to_string())),
            };
        }
        if self.menu == Some(Menu::Colour) {
            return matches!(key, Key::Named(Named::Escape)).then_some(Message::Picker);
        }
        // R-11: the area's menu (opened by a right press): arrows walk its rows, Enter runs
        // one, Esc or the Menu key again closes it.
        if self.area_menu.is_some() {
            match key {
                Key::Named(Named::ArrowUp) => return Some(Message::MenuStep(true)),
                Key::Named(Named::ArrowDown) => return Some(Message::MenuStep(false)),
                Key::Named(Named::Home) => return Some(Message::MenuEdge(false)),
                Key::Named(Named::End) => return Some(Message::MenuEdge(true)),
                Key::Named(Named::Enter | Named::Space) => return Some(Message::Activate),
                Key::Named(Named::Escape | Named::ContextMenu) => {
                    return Some(Message::AreaMenuClose);
                }
                Key::Named(Named::F10) if modifiers.shift() => {
                    return Some(Message::AreaMenuClose);
                }
                _ => {}
            }
        }
        // R-11: the Menu key / Shift+F10 opens the area's menu at its centre
        if self.movable
            && !self.studio
            && (matches!(key, Key::Named(Named::ContextMenu))
                || (matches!(key, Key::Named(Named::F10)) && modifiers.shift()))
        {
            return Some(Message::AreaMenu(None));
        }
        // More's and Pin's menus: arrows walk its rows, Enter runs one, Esc closes it.
        if matches!(self.menu, Some(Menu::More | Menu::Pin)) {
            match key {
                Key::Named(Named::ArrowUp) => return Some(Message::MenuStep(true)),
                Key::Named(Named::ArrowDown) => return Some(Message::MenuStep(false)),
                Key::Named(Named::Home) => return Some(Message::MenuEdge(false)),
                Key::Named(Named::End) => return Some(Message::MenuEdge(true)),
                Key::Named(Named::Enter | Named::Space) => return Some(Message::Activate),
                _ => {}
            }
        }
        // Hide's own keys while its tool is on: 1-3 its strength, Shift+B the
        // next style (plain B is the tool's own key; R / E / P stay the Rect /
        // Ellipse / Pen tools: Hide's shape is picked in its options).
        if self.tool == Tool::Blur && !modifiers.command() && !modifiers.alt() {
            let letter = latin.map(|c| c.to_ascii_lowercase());
            let own = match (letter, modifiers.shift()) {
                (Some('b'), true) => Some(Message::BlurCycle),
                (Some(d @ '1'..='3'), _) => Some(Message::BlurCell(
                    super::Width::ALL[d as usize - '1' as usize],
                )),
                _ => None,
            };
            if own.is_some() {
                return own;
            }
        }
        if self.studio {
            match self.studio_keys(key, latin, modifiers) {
                StudioKey::Do(message) => return Some(message),
                StudioKey::Ignore => return None,
                StudioKey::Pass => {}
            }
        }
        // the focus is in the options row: the arrows walk it (the toolbar maps them to Tab steps,
        // mirrored right to left, where the row reads from the right)
        if self.movable
            && self.row_at > 0
            && self
                .focus
                .is_some_and(|f| (self.row_at..self.row_end).contains(&f))
        {
            match key {
                Key::Named(Named::ArrowLeft) => return Some(Message::RowStep(-1, 0)),
                Key::Named(Named::ArrowRight) => return Some(Message::RowStep(1, 0)),
                Key::Named(Named::ArrowUp) => return Some(Message::RowStep(0, -1)),
                Key::Named(Named::ArrowDown) => return Some(Message::RowStep(0, 1)),
                _ => {}
            }
        }
        let arrow = match key {
            Key::Named(Named::ArrowLeft) => Some((-1, 0)),
            Key::Named(Named::ArrowRight) => Some((1, 0)),
            Key::Named(Named::ArrowUp) => Some((0, -1)),
            Key::Named(Named::ArrowDown) => Some((0, 1)),
            _ => None,
        };
        if let Some(arrow) = arrow.filter(|_| self.movable) {
            let keys = (modifiers.command(), modifiers.shift(), modifiers.alt());
            return Some(Message::Nudge(arrow, keys));
        }
        // Snip: Tab walks the toolbar, Enter / Space press what it is on;
        // Enter with nothing focused copies, or adds the step while the
        // Steps strip is open (full: copies); Ctrl+Enter = Add to steps.
        if self.movable {
            let steps = self.steps.is_some() || self.updating.is_some();
            match key {
                Key::Named(Named::Tab) => return Some(Message::Focus(modifiers.shift())),
                Key::Named(Named::Enter) if modifiers.command() => return Some(Message::AddStep),
                Key::Named(Named::Enter | Named::Space) if self.focus.is_some() => {
                    return Some(Message::Activate);
                }
                Key::Named(Named::Enter) if steps && self.adds_step() => {
                    return Some(Message::AddStep);
                }
                Key::Named(Named::Enter) => return Some(Message::Copy),
                _ => {}
            }
        }
        // Alt+C / Alt+V: copy and paste an item's style (they are not in the colour picker)
        if modifiers.alt() && !modifiers.command() {
            match latin.map(|c| c.to_ascii_lowercase()) {
                Some('c') => return Some(Message::CopyStyle),
                Some('v') => return Some(Message::PasteStyle),
                _ => {}
            }
        }
        match key {
            Key::Named(Named::Escape) if self.picking => Some(Message::Eyedropper),
            Key::Named(Named::Escape) => match self.menu {
                Some(menu) => Some(Message::Menu(menu)),
                None => Some(Message::Back),
            },
            Key::Named(Named::Delete | Named::Backspace) => Some(Message::Delete),
            _ => match (
                modifiers.command(),
                modifiers.shift(),
                latin?.to_ascii_lowercase(),
            ) {
                (true, false, 'z') => Some(Message::Undo),
                (true, true, 'z') | (true, _, 'y') => Some(Message::Redo),
                (true, _, 'c') => Some(Message::Copy),
                (true, _, 's') => Some(Message::Save),
                (true, false, 'v') => Some(Message::Paste(None)),
                // Ctrl: plain P is the Pen tool.
                (true, _, 'p') => Some(Message::PinButton),
                // Snip: the picture, drawings kept, into OpenCircle Studio.
                (true, _, 'e') if self.movable && !self.capturing => Some(Message::OpenStudio),
                (false, _, 'd') => Some(Message::Eyedropper),
                (false, _, digit @ '1'..='9') => {
                    let i = digit as usize - '1' as usize;
                    (i < PRESETS.len()).then_some(Message::Preset(i))
                }
                (false, _, letter) => TOOLS
                    .iter()
                    .find(|t| t.key == letter)
                    .map(|t| Message::Tool(t.tool)),
                _ => None,
            },
        }
    }
}
