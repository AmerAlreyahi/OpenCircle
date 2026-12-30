//! The overlay's view.

use crate::t;
use iced::widget::{canvas, container, image, opaque, pin, space, stack};
use iced::window::{self};
use iced::{ContentFit, Element, Fill, Point, Rectangle, Size, Vector};

use crate::features::circle::actions::qr;
use crate::shared::config;

use crate::app::message::{Message, Purpose};
use crate::app::screens::toast;
use crate::features::circle::screens::bar::geometry as bar;
use crate::features::circle::screens::context_menu;
use crate::features::circle::screens::edge as border;
use crate::features::circle::screens::overlay;
use crate::features::snip::screens::pick;
use crate::features::snip::screens::snip_toolbar::canvas::ScreenMap;
use crate::features::text_reading::app::word;
use crate::shared::kit::panel_frame as card;
use crate::shared::kit::{glass, motion, surface};

use super::{App, CHIP_SPACE, LINK_WIDTH, QR_WIDTH, SELECT_WIDTH, SLIDE, TextMode};

impl App {
    /// The screen dims (outside the selection, or all of it): not while the
    /// translation's Original shows (the page as it was), and never under a tool.
    pub(crate) fn dims(&self) -> bool {
        let original = (self.o.translate.as_ref()).is_some_and(|(_, s)| s.original_shown());
        !original
            && (self.o.translate.is_none() || self.o.selection.is_some())
            && self.tool().is_none()
    }

    /// How much of the screen edge's glow shows on `window` (`None`: the
    /// starting screen's): the mouse's screen (`screens::Glow`), and in Snip
    /// only while nothing is picked: it says "the screen is frozen"; over a
    /// picked area (the live area, long capture) it would read as "the whole
    /// screen was captured", so the area's outline alone shows (owner, 2026-10-31).
    pub(crate) fn edge_glow(&self, window: Option<window::Id>) -> f32 {
        match &self.o.purpose {
            Purpose::Snip(s) if s.scroll.is_some() || self.o.edit.is_some() => 0.0,
            _ => self.o.glow.at(window),
        }
    }

    /// The running long capture's outline, picture, hint and note, drawn by
    /// the window of the screen it runs on (`window` is that one).
    pub(crate) fn long_view(&self, window: window::Id) -> Option<Element<'_, Message>> {
        let long = self.scroll()?;
        let on = self.long_on();
        (long.window.unwrap_or(self.overlay) == window).then(|| {
            let look = crate::shared::theme::accent_of(&config::look());
            let bar = self.long_bar();
            long.view(on.work, bar, look).map(Message::Snip)
        })
    }

    /// What lies under `window`'s widgets, as they are drawn on it (`kit::glass`): `picture` as
    /// `view` shows it, dimmed as `overlay::Overlay` dims it, Snip's marks, the edge's glow.
    // ponytail: a drawn stroke's clear part is its box, and the mark being drawn joins once it is
    // let go; sample the drawn layers if that ever shows.
    fn under_widgets(
        &self,
        window: window::Id,
        picture: &image::Handle,
        view: &overlay::View,
        (scale, size): (f32, Size),
        lens: ScreenMap,
        dims: bool,
    ) -> glass::Backdrop {
        let (idle, outside) = crate::shared::theme::dims(&config::look());
        let picked = self.o.selection.is_some() || !self.o.others.is_empty();
        let mut pictures = vec![(picture.clone(), view.frame_on_screen())];
        if let Some(edit) = self.o.edit.as_ref().filter(|e| e.is_open()) {
            let marks = edit.marked_pictures().into_iter();
            pictures.extend(marks.map(|(p, at)| {
                let at = Rectangle::new(lens.to_window(at.position()), at.size() * lens.k);
                (p, at)
            }));
        }
        let mode = match self.o.purpose {
            Purpose::Snip(_) => border::Mode::Snip,
            _ => border::Mode::Overlay,
        };
        let on = (window != self.overlay).then_some(window);
        glass::Backdrop {
            window,
            pictures,
            scale,
            dim: match (picked, dims) {
                (true, _) => outside.a,
                (false, true) => idle.a,
                (false, false) => 0.0,
            },
            clear: (self.o.selection).map(|s| view.rect_to_screen(s.area)),
            glow: border::under(mode, size, scale, self.edge_glow(on)),
        }
    }

    pub(crate) fn view(&self, window: window::Id) -> Element<'_, Message> {
        let screen = self.o.screens.iter().find(|s| s.window == window);
        let ours = window == self.overlay || screen.is_some();
        let Some(frame) = (self.o.frame.as_ref()).filter(|_| ours && glass::wanted()) else {
            let view = self.window_view(window);
            return match crate::shared::platform::system_glass::any() {
                true => glass::first(view),
                false => view,
            };
        };
        let under = match screen {
            Some(s) => {
                let at = (s.place.scale, s.place.size());
                let lens = super::monitors::screen_map_of(self.o.place(), s.place);
                let dims = self.tool().is_none();
                self.under_widgets(window, &s.frame, &s.view, at, lens, dims)
            }
            None => {
                let own = matches!(self.o.purpose, Purpose::Snip(_));
                let translated = (self.o.translate.as_ref()).filter(|_| !own);
                let shown = translated.and_then(|(_, s)| s.image()).unwrap_or(frame);
                let at = (self.o.scale, self.o.screen);
                let (view, dims) = (&self.o.view, self.dims());
                let mut under = self.under_widgets(window, shown, view, at, ScreenMap::ONE, dims);
                let part = translated.and_then(|(_, s)| s.part());
                if let (Some((part, area)), None) = (part, view.crop())
                    && let Some((_, at)) = view.patch_in_view(area)
                {
                    under.pictures.push((part.clone(), at));
                }
                under
            }
        };
        glass::behind(under, glass::build(|| self.window_view(window)))
    }

    fn window_view(&self, window: window::Id) -> Element<'_, Message> {
        if let Some(page) = self.windows.view(window) {
            return page.map(Message::Windows);
        }
        if let Some(live) = &self.live {
            if live.window() == Some(window) {
                return live.view().map(Message::Live);
            }
            if live.controller() == Some(window) {
                return live.controller_view().map(Message::Live);
            }
        }
        // the AI chat in its own window (`ai_chat::ChatWindow`)
        if let Some((at, size)) = (self.chat_win.as_ref())
            .filter(|w| w.id == window)
            .map(|w| w.inside())
        {
            let hover = self.o.is_some() && self.o.chat_hover;
            let Some((id, panel)) = self.chat_shown() else {
                return space().into(); // (closing)
            };
            let card = glass::over_system(|| {
                (panel.view(Rectangle::with_size(at.size()), at.size(), hover))
                    .map(move |msg| Message::AiChat(id, msg))
            });
            if at.size() == size {
                return card;
            }
            // its inner edge held (W61): the panel at its spot in the wide window,
            // whose cut shows only the panel; the rest on the panel's surface, so
            // a step the cut takes before this frame shows a solid panel
            let card = pin(card).position(at.position());
            let under = surface::surface(surface::Material::Widget, 0.0, space());
            return stack![under.width(Fill).height(Fill), card]
                .width(size.width)
                .height(size.height)
                .into();
        }
        if let Some(screen) = self.o.screens.iter().find(|s| s.window == window) {
            return self.screen_view(screen);
        }
        let Some(frame) = &self.o.frame else {
            return space().into();
        };
        let snip = match &self.o.purpose {
            Purpose::Snip(snip) => Some(snip),
            _ => None,
        };
        // Scrolling, the timer, the toast: the window is only a pill (Wayland:
        // the pill over the frame, see `pill_window`).
        if self.can_hide
            && let Some(pill) = snip.and_then(|s| s.pill_view())
        {
            return pill.map(Message::Snip);
        }
        let picked: Vec<Rectangle> = (self.o.text_mode.as_ref())
            .and_then(|m| m.picked.as_ref())
            .map_or_else(Vec::new, word::Picked::rects);
        // The plain dim (nothing selected) while the view moves: folded into
        // the zoomed frame's drawing (`overlay::Zoomed`), one pass.
        let dim = self.dims();
        let dim_frame = (self.view_moving() && dim)
            .then_some(())
            .filter(|_| self.o.selection.is_none() && self.o.others.is_empty())
            .map(|_| crate::shared::theme::dims(&config::look()).0.a);
        let overlay = overlay::Overlay {
            stroke: &self.o.stroke,
            selection: self.o.selection,
            others: &self.o.others,
            view: self.o.view,
            zooming: self.view_moving(),
            handles: self.handles(),
            opening: self.opening,
            first_draw: &self.first_draw,
            frame_times: &self.frame_times,
            hover: snip.is_some_and(|s| s.kind.picks() && s.scroll.is_none())
                && self.o.edit.is_none(),
            dim: dim && dim_frame.is_none(),
            live_drag: snip.is_some(),
            look: config::look(),
            morph: (self.o.morph.as_ref()).map(|(from, at)| (from.as_slice(), *at)),
            words: (self.o.text_mode.as_ref()).map_or(&[], |m| m.boxes.as_slice()),
            picked,
            text: match matches!(self.o.purpose, Purpose::Search) && !self.page_translated() {
                true => self.lines_iter().map(|l| l.bounds).collect(),
                false => Vec::new(),
            },
            waiting: self.text_waiting(),
            target: self.menu_target(),
        };
        // (Snip's More pastes its translation into the picture: no frame of the session's)
        let own = matches!(self.o.purpose, Purpose::Snip(_));
        let translation = (self.o.translate.as_ref())
            .filter(|_| !own)
            .and_then(|(_, s)| s.image());
        // The frame is its own layer: iced draws a canvas's images above its shapes.
        let mut shown = image(translation.unwrap_or(frame).clone())
            .width(Fill)
            .height(Fill)
            .content_fit(ContentFit::Fill);
        match self.o.view.crop() {
            Some(part) => shown = shown.crop(part), // zoomed in
            // pixel for pixel: no filtering (a full redraw, e.g. while the dim
            // fades in, costs a copy, not a resample)
            None => shown = shown.filter_method(image::FilterMethod::Nearest),
        }
        // At rest (not zoomed, no translation): pixel for pixel (`overlay::Frozen`).
        let shown: Element<'_, Message> = match translation {
            // zooming or panning: Nearest (fractions of a frame px)
            _ if self.view_moving() => {
                let picture = translation.unwrap_or(frame);
                let zoomed = overlay::Zoomed {
                    picture,
                    view: self.o.view,
                    dim: dim_frame.unwrap_or(0.0),
                };
                canvas(zoomed).width(Fill).height(Fill).into()
            }
            None if self.o.view.crop().is_none() => {
                let scale = self.o.scale;
                let frozen = overlay::Frozen { frame, scale };
                canvas(frozen).width(Fill).height(Fill).into()
            }
            _ => shown.into(),
        };
        // What is translated so far: only its area, over the frame (no copy of the
        // whole frame per partial).
        let part = (self.o.translate.as_ref())
            .filter(|_| !own)
            .and_then(|(_, s)| s.part())
            .and_then(|(handle, area)| {
                let (crop, at) = self.o.view.patch_in_view(area)?;
                let patch = image(handle.clone())
                    .width(at.width)
                    .height(at.height)
                    .content_fit(ContentFit::Fill)
                    .crop(crop)
                    .filter_method(image::FilterMethod::Nearest);
                Some(Element::from(pin(patch).position(at.position())))
            });
        let mut layers = stack![shown];
        if let Some(part) = part {
            layers = layers.push(part);
        }
        layers = layers.extend([
            Element::from(canvas(overlay).width(Fill).height(Fill)).map(Message::Overlay),
            // static: drawn once, with the window's fade-in
            border::view(
                if snip.is_some() {
                    border::Mode::Snip
                } else {
                    border::Mode::Overlay
                },
                self.o.scale,
                false,
                self.edge_glow(None),
            ),
        ]);
        if let Some(edit) = &self.o.edit {
            if edit.is_open() {
                // the toolbar once the bar has turned into it, in its place
                // (Snip's: unless it docks on another screen)
                let at = self.bar_at();
                let here = self.toolbar_on().is_none_or(|w| w == self.overlay);
                let toolbar = (self.swapped() >= 1.0 && here).then_some(at);
                // long capture: its outline, picture and hint under the toolbar
                // (on its own screen's window)
                if let Some(shown) = self.long_view(self.overlay) {
                    layers = layers.push(shown);
                }
                layers = layers.push(edit.view(
                    self.o.screen,
                    toolbar,
                    ScreenMap::ONE,
                    Message::Annotate,
                    Message::BarGrab,
                ));
                if toolbar.is_none() {
                    layers = layers.push(self.morphing_bar(at));
                }
                // More's results over the picture: the AI chat, the translation's
                // pill and cards, the text reader's download card by the toolbar
                if let Some(cards) = self.cards() {
                    layers = layers.push(cards);
                }
                if let Some(note) = self.reader_note() {
                    let bar = Rectangle::new(at, edit.bar_size());
                    layers = layers.push(self.beside_bar(note, bar, self.o.screen.height));
                }
                layers = layers.extend(self.tip_layer());
                return layers.extend(self.pill_view()).into();
            }
            layers = layers.extend(edit.flat_view());
        }
        // Snip: the loupe beside the pointer (under the hint), while it is
        // on this screen (another screen's window draws its own).
        if self.o.edit.is_none()
            && let Some(loupe) = snip
                .filter(|s| s.scroll.is_none() && s.tool.is_none())
                .filter(|s| {
                    let p = s.pointer.unwrap_or(Point::ORIGIN);
                    s.monitor_at(p) == Rectangle::with_size(self.o.screen)
                })
                .and_then(|s| {
                    let look = crate::shared::theme::accent_of(&config::look());
                    let (view, screen) = (self.o.view, self.o.screen);
                    s.guides(frame, self.o.scale, view, screen, self.snip_drag(), look)
                })
        {
            layers = layers.push(loupe.map(Message::Snip));
        }
        let top = if let Some(pill) = snip.and_then(|s| s.pill_view()) {
            pill.map(Message::Snip) // Wayland only (above)
        } else if let Some(toast) = self.o.toast {
            container(surface::hint(crate::shared::app_language::tr(toast.0)))
                .center_x(Fill)
                .padding(HINT_EDGE)
                .into()
        } else if let Some((id, song)) = &self.o.song {
            let id = *id;
            song.view(self.o.screen)
                .map(move |msg| Message::Song(id, msg))
        } else if let Some(cards) = self.cards() {
            cards
        } else if let Some(snip) = snip {
            let look = crate::shared::theme::accent_of(&config::look());
            match (&snip.scroll, &snip.tool) {
                // (drawn with the toolbar, above)
                (Some(_), _) => space().into(),
                // the colour picker or the ruler, with its toolbar here
                (None, Some(tool)) => {
                    let (scale, view, screen) = (self.o.scale, self.o.view, self.o.screen);
                    let hinting = snip.hinting;
                    (tool.view(
                        frame,
                        scale,
                        view,
                        screen,
                        true,
                        hinting,
                        &self.colours,
                        look,
                    ))
                    .map(pick::Msg::Tool)
                }
                (None, None) => snip.view_with(self.pick_switch_on()),
            }
            .map(Message::Snip)
        } else if let Some(selection) = self.o.selection {
            match self.o.purpose {
                Purpose::Search if !self.o.drawing && !self.settling() => {
                    let ui = self.selection_ui(selection, self.overlay);
                    // (the protected-window hint takes that spot)
                    match self.protected_capture() {
                        true => ui,
                        false => stack![ui, selection_keys()].into(),
                    }
                }
                _ => space().into(),
            }
        } else {
            // slides down into place as the overlay opens
            let hint = container(surface::hint(super::hint()))
                .center_x(Fill)
                .padding(HINT_EDGE);
            let rise = (1.0 - self.appeared()) * SLIDE;
            glass::moved(hint.into(), move |_, _| Vector::new(0.0, -rise))
        };
        layers = layers.push(top);
        // the capture widget, where the main bar sits (`bar_at`)
        if self.pick_switch_on() && self.bar_window() == self.overlay {
            let rise = (1.0 - self.appeared()) * SLIDE;
            let at = self.bar_at() + Vector::new(0.0, rise);
            layers = layers.push(self.arriving(self.capture_widget(), at));
        }
        if self.bottom_bar_shown() {
            // slides up into place as the overlay opens
            let rise = (1.0 - self.appeared()) * SLIDE;
            let at = self.bar_at() + Vector::new(0.0, rise);
            // (on another screen: that screen's window draws it)
            if self.bar_window() == self.overlay {
                layers = layers.push(match self.swapped() > 0.0 {
                    true => self.morphing_bar(at), // the toolbar turning back into it
                    false => self.arriving(self.bottom_bar(), at),
                });
                if let Some(note) = self.reader_note() {
                    let bar = Rectangle::new(at, self.bar_size().1);
                    layers = layers.push(self.beside_bar(note, bar, self.o.screen.height));
                }
            }
        }
        // Beside a panel (an auto-search's): the chips.
        if let (Some(_), Some(selection), Purpose::Search, false) = (
            &self.o.ai_chat,
            self.o.selection,
            &self.o.purpose,
            self.o.drawing || self.settling(),
        ) {
            layers = layers.push(self.selection_ui(selection, self.overlay));
        }
        // The pinned chat over everything on its side (Wayland: else its own window).
        if let Some(chat) = self
            .pinned_drawn()
            .filter(|_| self.draws_chat() && self.chat_window() == self.overlay)
        {
            let id = chat.id;
            let at = self.chat_rect();
            let card = chat.panel.view(at, self.o.screen, self.o.chat_hover);
            let card = card.map(move |msg| Message::AiChat(id, msg));
            layers = layers.push(lifted(card, at, chat.panel.held));
        }
        // A black capture (DRM / protected window): say so, but keep Copy, Save and Text.
        if self.protected_capture() {
            let room = self.room();
            let pill = container(surface::hint(super::protected()))
                .center_x(room.width)
                .padding(HINT_EDGE);
            layers = layers.push(iced::widget::pin(pill).position(room.position()));
        }
        // The right-click menu on the selected text, over everything but the pill.
        if let Some(m) = &self.o.menu {
            // the menu takes every press on it (rows, padding, separators); a press (or right
            // press) anywhere else closes it and goes no further, as in the Studio
            let menu = opaque(context_menu::view(m).map(Message::ContextMenu));
            layers = layers.push(opaque(
                iced::widget::mouse_area(pin(menu).position(m.at))
                    .on_press(Message::ContextMenu(context_menu::Msg::Close))
                    .on_right_press(Message::ContextMenu(context_menu::Msg::Close)),
            ));
        }
        layers = layers.extend(self.tip_layer());
        layers.extend(self.pill_view()).into()
    }

    /// A black capture (DRM / protected window) is selected: its hint shows.
    fn protected_capture(&self) -> bool {
        self.o.selection.is_some() && self.o.scan.as_ref().is_some_and(|s| s.protected)
    }

    /// The AI chat card, or the translation's pill and cards (main mode's
    /// result cards; Snip's More shows them over the picked area too).
    fn cards(&self) -> Option<Element<'_, Message>> {
        // (Snip's More: Ask AI's quick question has no window of its own while
        // Snip is up, `sync_chat_window`: the overlay draws it, as it did before)
        let snip_asks = matches!(self.o.purpose, Purpose::Snip(_));
        let draws = self.draws_chat() || snip_asks;
        if self.o.ai_chat.is_some() && (!draws || self.chat_window() != self.overlay) {
            return Some(space().into()); // (its own window, or another screen's, draws the card)
        }
        if let Some((id, panel)) = &self.o.ai_chat {
            let id = *id;
            let at = self.chat_card_at();
            let card = (panel.view(at, self.o.screen, self.o.chat_hover))
                .map(move |msg| Message::AiChat(id, msg));
            return Some(lifted(grow(card, at, self.chat_grown()), at, panel.held));
        }
        let (id, session) = self.o.translate.as_ref()?;
        let id = *id;
        Some(
            session
                .view(self.o.screen, self.chat_card_at(), self.o.chat_hover)
                .map(move |msg| Message::Translate(id, msg)),
        )
    }

    /// Wayland: the Copy / Save pill drawn over the frame at its place, with its
    /// rounded corners (no window there can be cut to it: `toast_for`).
    fn pill_view(&self) -> Option<Element<'_, Message>> {
        let (text, ok, at) = self.o.result.as_ref()?;
        let pill = toast::view(text, (*ok).into(), toast::RADIUS);
        Some(pin(pill).position(*at).into())
    }

    /// Snip: the box dragged so far (its stroke's span, image px), while drawing.
    pub(crate) fn snip_drag(&self) -> Option<Rectangle> {
        if !self.o.drawing || self.o.stroke.is_empty() {
            return None;
        }
        let (lo, hi) = (self.o.stroke.iter()).fold(
            (
                Point::new(f32::MAX, f32::MAX),
                Point::new(f32::MIN, f32::MIN),
            ),
            |(lo, hi), p| {
                (
                    Point::new(lo.x.min(p.x), lo.y.min(p.y)),
                    Point::new(hi.x.max(p.x), hi.y.max(p.y)),
                )
            },
        );
        Some(Rectangle::new(
            lo,
            Size::new((hi.x - lo.x).max(0.0), (hi.y - lo.y).max(0.0)),
        ))
    }

    /// The part of the overlay a result card leaves free (all of it without
    /// one): the bar, chips, popup and pills go there.
    pub(crate) fn room(&self) -> Rectangle {
        let card = match (&self.o.ai_chat, self.pinned_drawn()) {
            (Some(_), _) => Some(self.chat_card_at()),
            (None, Some(_)) => Some(self.chat_rect()),
            (None, None) => None,
        };
        let card = card.filter(|_| self.o.chat_on.is_none()); // (on another screen: all is free here)
        card::free(self.o.screen, card)
    }

    /// Where the bar goes, for the chips to keep off it (it is drawn over them).
    pub(crate) fn chip_bar(&self) -> Option<Rectangle> {
        (self.bottom_bar_shown()).then(|| Rectangle::new(self.bar_target(), self.dock_size()))
    }

    /// What floats around `selection`: only small chips ("Select text" under a
    /// snapped box, a QR code's); every action is in the bottom bar.
    /// Drawn by `window` only if the selection is on that screen (the rule of
    /// everything dragged across screens, `screen_holding`), in its own px (#147).
    pub(crate) fn selection_ui(
        &self,
        selection: overlay::Selection,
        window: iced::window::Id,
    ) -> Element<'_, Message> {
        let held = self.o.view.rect_to_screen(selection.area);
        if self.window_of(self.screen_holding(held)) != window {
            return space().into();
        }
        let (view, room, bar) = match self.o.screens.iter().find(|s| s.window == window) {
            None => (self.o.view, self.room(), self.chip_bar()),
            Some(s) => {
                let card = (self.o.ai_chat.is_some() || self.chat.is_some())
                    .then(|| s.view.rect_to_screen(self.chat_rect()))
                    .filter(|_| self.chat_window() == window);
                let bar = (self.bottom_bar_shown() && self.bar_window() == window)
                    .then(|| Rectangle::new(self.bar_target(), self.dock_size()))
                    .map(|r| s.view.rect_to_screen(r));
                (s.view, card::free(s.place.size(), card), bar)
            }
        };
        let area = view.rect_to_screen(selection.area);
        let mut layers = stack![];
        let mut below = area;
        if selection.kind == overlay::Kind::Snap {
            let label = match &self.o.text_mode {
                None => t!(bar_select_text),
                Some(TextMode { lines: None, .. }) => t!(bar_reading),
                Some(_) => t!(wn_done),
            };
            let size = Size::new(SELECT_WIDTH, bar::HEIGHT);
            let at = chips_at(area, size, room, bar);
            below = area.union(&Rectangle::new(at, size));
            let chip = crate::features::circle::screens::bar::view::action_chip(
                label.into(),
                Message::SelectText,
            );
            let chip = container(chip).center_x(SELECT_WIDTH);
            layers = layers.push(iced::widget::pin(opaque(chip)).position(at));
        }
        if let Some(text) = self.o.scan.as_ref().and_then(|s| s.qr.as_deref()) {
            let open = qr::web_url(text).map(|_| Message::Qr(qr::Act::Open));
            let chip = crate::features::circle::screens::bar::view::qr_chip(
                text,
                Message::Qr(qr::Act::Copy),
                open,
            );
            let size = Size::new(QR_WIDTH, bar::HEIGHT);
            let at = chips_at(below, size, room, bar);
            let chip = container(chip).center_x(QR_WIDTH);
            below = below.union(&Rectangle::new(at, size));
            layers = layers.push(iced::widget::pin(opaque(chip)).position(at));
        }
        // A link or email in the selected words: a click-only chip to open it.
        if let Some(entity) = self.chip_entity() {
            let open = Message::OpenEntity(entity.clone());
            let chip = crate::features::circle::screens::bar::view::link_chip(&entity, open);
            let size = Size::new(LINK_WIDTH, bar::HEIGHT);
            let at = chips_at(below, size, room, bar);
            let chip = container(chip).center_x(LINK_WIDTH);
            layers = layers.push(iced::widget::pin(opaque(chip)).position(at));
        }
        layers.into()
    }
}

impl App {
    /// The bar at `at`, or on its way there where it takes another's place.
    pub(crate) fn arriving<'a>(
        &self,
        bar: Element<'a, Message>,
        at: Point,
    ) -> Element<'a, Message> {
        let k = self.arrival();
        let bar = grow(bar, Rectangle::new(at, self.dock_size()), k);
        let rise = Vector::new(0.0, (1.0 - k) * motion::ARRIVE_RISE);
        iced::widget::pin(bar).position(at + rise).into()
    }
}

/// The card at `at`, `grown` of the way open: from `motion::OPEN_SCALE` to its
/// size, about its own middle (the design's open, without its fade: the CPU
/// renderer has no alpha for a group of widgets). Plain once open.
pub(crate) fn grow(card: Element<'_, Message>, at: Rectangle, grown: f32) -> Element<'_, Message> {
    if grown >= 1.0 {
        return card;
    }
    let s = motion::OPEN_SCALE + (1.0 - motion::OPEN_SCALE) * grown;
    let middle = at.center();
    glass::scaled(card, s, move |bounds, _| {
        (middle - bounds.center()) * (1.0 - s)
    })
}

/// A card at `at` picked up (`held`): `motion::DRAG_SCALE` about its middle
/// while dragged, 1 once let go (or with reduced motion).
pub(crate) fn lifted<'a>(
    card: Element<'a, Message>,
    at: Rectangle,
    held: bool,
) -> Element<'a, Message> {
    if !held || motion::reduced() {
        return card;
    }
    let (s, middle) = (motion::DRAG_SCALE, at.center());
    glass::scaled(card, s, move |bounds, _| {
        (middle - bounds.center()) * (1.0 - s)
    })
}

/// Where the chips (`size`) go: centred under the box `area`, `CHIP_SPACE`
/// below it, else above it, else under the bar (`dock`) when the bar is on
/// the box's other side; inside `room` (logical px), never on the box or the
/// bar unless the box fills the screen.
pub(crate) fn chips_at(
    area: Rectangle,
    size: Size,
    room: Rectangle,
    dock: Option<Rectangle>,
) -> Point {
    let x = (area.center_x() - size.width / 2.0)
        .min(room.x + room.width - bar::GAP - size.width)
        .max(room.x + bar::GAP);
    let (top, bottom) = (room.y + bar::GAP, room.y + room.height - bar::GAP);
    let below = area.y + area.height + CHIP_SPACE;
    let above = area.y - CHIP_SPACE - size.height;
    let past_bar = dock.map(|d| d.y + d.height + CHIP_SPACE);
    let free = |y: &f32| {
        *y >= top
            && *y + size.height <= bottom
            && dock.is_none_or(|d| {
                d.intersection(&Rectangle::new(Point::new(x, *y), size))
                    .is_none()
            })
            && Rectangle::new(Point::new(x, *y), size)
                .intersection(&area)
                .is_none()
    };
    let y = [below, above]
        .into_iter()
        .chain(past_bar)
        .find(free)
        .unwrap_or(bottom - size.height); // the box fills the screen: on it, at the bottom
    Point::new(x, y)
}

/// The freeze hint's and the key hint's distance from the screen's top edge.
const HINT_EDGE: f32 = 24.0;

/// After a selection, the keys that act on it (F3): "Ctrl+C Copy · Ctrl+S Save", on the
/// freeze hint's spot at the top.
pub(crate) fn selection_keys<'a>() -> Element<'a, Message> {
    use crate::shared::app_language::{S, tr};
    let groups = [
        (Some("Ctrl+C"), tr(S::bar_key_copy)),
        (Some("Ctrl+S"), tr(S::bar_key_save)),
    ];
    container(crate::shared::kit::key_hint::key_hint(&groups))
        .center_x(Fill)
        .padding(HINT_EDGE)
        .into()
}
