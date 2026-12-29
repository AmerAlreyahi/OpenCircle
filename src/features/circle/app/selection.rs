//! The selection: overlay events, grabbing, moving, snapping, remembering.

use std::time::{Duration, Instant};

use iced::{Point, Rectangle, Size, Task, Vector};

use crate::features::circle::actions;
use crate::shared::config::{self, SelectStyle};

use crate::app::background::background;
use crate::app::message::{Grab, Message, Purpose};
use crate::features::snip::screens::snip_toolbar::SnipToolbar;
use crate::features::text_reading::app::word;
use crate::features::{circle::screens::overlay, snip::screens::pick, translate::screens::pill};

use crate::app::App;
use crate::app::monitors::keep_on;

impl App {
    /// The strip's key `event` is, while Snip's overlay is up and the strip takes keys.
    fn strip_key_of(
        &self,
        event: &overlay::Event,
    ) -> Option<crate::features::snip::screens::steps::Key> {
        match (&self.o.purpose, self.windows.strip_takes()) {
            (Purpose::Snip(_), true) => crate::app::windows::strip_key(event),
            _ => None,
        }
    }

    pub(crate) fn on_overlay(&mut self, event: overlay::Event) -> Task<Message> {
        if let overlay::Event::Alt(alt) = event {
            self.o.alt = alt;
            return Task::none();
        }
        // A click on the overlay lets go of the strip's picked step: its keys are the overlay's.
        if matches!(event, overlay::Event::Press { .. }) {
            self.windows.strip_unpick();
        }
        // The capture widget is drawn inside this window: a press on it is the widget's (its grip
        // drags it), and while it is dragged the pick sees nothing (U-06 item 7).
        if self.pick_switch_on() || self.o.bar_drag.is_some() {
            let widget = Rectangle::new(self.bar_at(), self.dock_size());
            match event {
                overlay::Event::Press { at, .. } if widget.contains(at) => return Task::none(),
                // Audio has no area to pick: a click on the screen starts it, as Record does
                overlay::Event::Press { .. }
                    if self.pick_switch_on()
                        && matches!(&self.o.purpose, Purpose::Snip(s) if s.mode() == pick::Mode::Audio) =>
                {
                    return self.on_pick_record();
                }
                overlay::Event::Move(_) | overlay::Event::Hover(_) | overlay::Event::Release
                    if self.o.bar_drag.is_some() && matches!(self.o.purpose, Purpose::Snip(_)) =>
                {
                    return Task::none();
                }
                _ => {}
            }
        }
        // The right-click menu: opens on a right press on the selected text, then drives itself.
        match event {
            _ if self.o.menu.is_some() => {
                if let Some(task) = self.menu_event(event) {
                    return task;
                }
            }
            overlay::Event::Context(at) => return self.open_context(Some(at)),
            overlay::Event::ContextKey => return self.open_context(None),
            _ => {}
        }
        // A drag let go before the band under its press was read waits for
        // it, with the keys after it (Ctrl+C); a new press goes on without.
        if let Some(held) = &mut self.o.held {
            match event {
                overlay::Event::Press { .. } => {
                    let released = self.release_held();
                    return Task::batch([released, self.on_overlay(event)]);
                }
                overlay::Event::Hover(_) | overlay::Event::Move(_) => {}
                _ => {
                    held.push(event);
                    return Task::none();
                }
            }
        }
        // Shift+Enter is Snip's (every screen); elsewhere it is Enter.
        let event = match event {
            overlay::Event::ShiftEnter if !matches!(self.o.purpose, Purpose::Snip(_)) => {
                overlay::Event::Enter
            }
            event => event,
        };
        // Long capture: Enter and Ctrl+C are Copy, Ctrl+S Save (as the
        // toolbar's buttons); the rest of the overlay is still.
        if self.scroll().is_some() {
            use crate::features::snip::screens::long_capture::Finish;
            let how = match event {
                overlay::Event::Enter
                | overlay::Event::Key {
                    letter: 'c',
                    ctrl: true,
                } => Finish::Copy,
                overlay::Event::Key {
                    letter: 's',
                    ctrl: true,
                } => Finish::Save,
                _ => return Task::none(),
            };
            return self.on_snip(crate::features::snip::screens::pick::Msg::Finish(how));
        }
        // The editor, a toast or a timer's pill has the screen.
        if self.o.edit.as_ref().is_some_and(SnipToolbar::is_open)
            || self.o.toast.is_some()
            || self.o.result.is_some() // (Wayland: the overlay shows the Copied pill, then goes)
            || self.snip_pill()
        {
            return Task::none();
        }
        // Zoom and pan move the view; pointer events go on in image px.
        let event = match event {
            overlay::Event::Zoom { at, notches } => {
                if self.can_zoom() {
                    if let Some(stepped) = self.step_box(at, notches) {
                        return stepped;
                    }
                    self.zoom_by(at, notches);
                } else if let Purpose::Snip(snip) = &mut self.o.purpose {
                    snip.walk(notches); // control -> window -> screen, and back
                }
                return Task::none();
            }
            overlay::Event::PanStart(at) => {
                // a zoom on its way stops where it is (on whole frame px)
                if self.o.zoom.take().is_some() {
                    self.o.view = self.o.view.panned(iced::Vector::ZERO);
                }
                self.o.pan = self.can_zoom().then_some((at, self.o.view));
                self.frame_times.borrow_mut().clear(); // the log's "pan" line
                return Task::none();
            }
            overlay::Event::PanMove(at) => {
                if let Some((from, start)) = self.o.pan {
                    self.o.view = start.panned(at - from);
                }
                return Task::none();
            }
            // drawn with its usual filter again (`App::view_moving`)
            overlay::Event::PanEnd => {
                if self.o.pan.take().is_some() {
                    self.log_frames("pan");
                }
                return Task::none();
            }
            // A lost touch: the press ends and no circle, pick or text selection completes.
            overlay::Event::Cancel => {
                let o = &mut *self.o;
                (o.drawing, o.grab, o.text_press) = (false, None, None);
                if let Some(mode) = &mut o.text_mode {
                    mode.picking = false;
                }
                if std::mem::take(&mut o.adding)
                    && let Some((sel, stroke)) = o.others.pop()
                {
                    (o.selection, o.stroke) = (Some(sel), stroke); // the earlier one stays
                } else {
                    o.stroke.clear();
                }
                if let Some(tool) = self.tool_mut() {
                    tool.ruler.release();
                }
                return Task::none();
            }
            overlay::Event::ZoomReset => {
                self.zoom_to(self.o.view.reset());
                return Task::none();
            }
            overlay::Event::Press { at, shift } => {
                self.o.bar_focus = None; // a click puts the focus back on the overlay
                overlay::Event::Press {
                    at: self.o.view.to_image(at),
                    shift,
                }
            }
            overlay::Event::Move(at) => overlay::Event::Move(self.o.view.to_image(at)),
            overlay::Event::Hover(at) => overlay::Event::Hover(self.o.view.to_image(at)),
            event => event,
        };
        // The colour picker or the ruler has the screen.
        if self.tool().is_some() {
            return self.on_tool_event(event);
        }
        // Snip: the loupe follows the pointer; a drag's ends snap to edges.
        let event = match (&mut self.o.purpose, event) {
            (Purpose::Snip(snip), overlay::Event::Press { at, shift }) => {
                snip.point(at);
                overlay::Event::Press {
                    at: snip.press(at),
                    shift,
                }
            }
            (Purpose::Snip(snip), overlay::Event::Move(at)) => {
                snip.point(at);
                overlay::Event::Move(snip.snap(at))
            }
            (Purpose::Snip(snip), overlay::Event::Hover(at)) => {
                snip.hover(at);
                overlay::Event::Hover(at)
            }
            // the drag is over: a stale press would hide the capture widget when the pick
            // comes back (the editor's Back) and make Esc cancel a drag that is not there
            (Purpose::Snip(snip), overlay::Event::Release) => {
                snip.cancel_press();
                overlay::Event::Release
            }
            (_, event) => event,
        };
        // Over a translation: a tap opens a block's word card, E / A are the
        // card's; a new selection leaves the translation.
        let o = &mut *self.o;
        if let Some((id, session)) = &mut o.translate {
            let id = *id;
            let scale = o.scale;
            let shown_copy = (session.text_only()
                && matches!(
                    event,
                    overlay::Event::Key {
                        letter: 'c',
                        ctrl: true
                    }
                ))
            .then(|| match &o.word {
                None => session.translated_text(),
                Some(w) => {
                    let rects: Vec<Rectangle> = (w.rects().iter())
                        .map(|r| {
                            Rectangle::new(
                                Point::new(r.x * scale, r.y * scale),
                                Size::new(r.width * scale, r.height * scale),
                            )
                        })
                        .collect();
                    session.translated_over(&rects)
                }
            })
            .flatten();
            match event {
                // (the Add to glossary form is typing: its keys are the field's)
                overlay::Event::Enter if session.adding() => {
                    return self.on_translate(id, pill::Msg::Add(pill::glossary::AddMsg::Save));
                }
                overlay::Event::Key { .. } if session.adding() => return Task::none(),
                overlay::Event::Key {
                    letter: 'g',
                    ctrl: false,
                } if session.has_card() => {
                    return self.on_translate(id, pill::Msg::AddStart);
                }
                overlay::Event::Key {
                    letter: 'e',
                    ctrl: false,
                } if session.has_card() => {
                    return self.on_translate(id, pill::Msg::Explain);
                }
                overlay::Event::Key {
                    letter: 'a',
                    ctrl: false,
                } if session.has_card() => {
                    return self.on_translate(id, pill::Msg::Ask);
                }
                // Selected words translated in place: Ctrl+C copies the TRANSLATED text (W112),
                // of every shown word when none is picked, else of the picked translated
                // words; other picked words copy as ever
                overlay::Event::Key {
                    letter: 'c',
                    ctrl: true,
                } if session.text_only() && (o.word.is_none() || shown_copy.is_some()) => {
                    return match shown_copy {
                        Some(text) => self.copy_text(text),
                        None => Task::none(),
                    };
                }
                // Snip's key (the bar's Snip, hidden under the translation)
                overlay::Event::Key { letter, ctrl }
                    if !session.has_card()
                        && actions::for_key(&o.labs, letter, ctrl)
                            .is_some_and(|a| a.id == crate::features::snip::action::ACTION.id) =>
                {
                    return self.snip_here(None);
                }
                // Words translated in place (W116): only the translate key (R replaces this
                // translation; with nothing picked it translates the whole screen) and the
                // selection's Ctrl+A / Ctrl+C go the normal way; the mouse too, so other words
                // can be picked. Every other key stays swallowed.
                overlay::Event::Key { letter, ctrl }
                    if !(session.text_only()
                        && (ctrl && matches!(letter, 'a' | 'c')
                            || actions::for_key(&o.labs, letter, ctrl).is_some_and(|a| {
                                a.id == crate::features::translate::action::ACTION.id
                            }))) =>
                {
                    return Task::none();
                }
                overlay::Event::Enter | overlay::Event::Space => return Task::none(),
                // (a press on text is a selection: its release ends that and the translation
                // stays; a tap INSIDE a translated block opens its word card instead)
                overlay::Event::Release if session.text_only() && o.text_press.is_some() => {
                    let tap = (o.text_press.as_ref())
                        .filter(|t| overlay::is_tap(t, o.view.zoom()))
                        .and_then(|t| t.first().copied())
                        .map(|p| Point::new(p.x * scale, p.y * scale))
                        .filter(|p| session.translated_at(*p));
                    if let Some(p) = tap {
                        (o.text_press, o.word, o.selection) = (None, None, None);
                        o.stroke.clear();
                        o.drawing = false;
                        session.click(p);
                        return Task::none();
                    }
                }
                overlay::Event::Release if overlay::select(&o.stroke, 1.0).is_none() => {
                    let at = o.stroke.last().copied().unwrap_or(Point::ORIGIN);
                    session.click(Point::new(at.x * scale, at.y * scale));
                    self.o.drawing = false;
                    self.o.stroke.clear();
                    return Task::none();
                }
                overlay::Event::Release => self.o.translate = None,
                _ => {}
            }
        }
        // With other screens: each screen's frames during a press (the log's
        // "drag" lines; one screen far behind the other was the lag of a box
        // across two screens).
        let snip = matches!(self.o.purpose, Purpose::Snip(_));
        match event {
            // Snip: the frame times of a drag (the 0.1.3 gate: p95 under 16 ms).
            overlay::Event::Press { .. } if snip => self.frame_times.borrow_mut().clear(),
            overlay::Event::Release if snip => self.log_frames("snip drag"),
            overlay::Event::Press { .. } => self.clear_screen_frames(),
            overlay::Event::Release => self.log_screen_frames(),
            _ => {}
        }
        match event {
            // Select-text mode: a press on the box picks words, a drag stretches them.
            overlay::Event::Press {
                at: p,
                shift: false,
            } if self.picks_text_at(p) => {
                let (area, unit) = (self.area(), self.click(p));
                if let Some(mode) = &mut self.o.text_mode {
                    let lines = mode.lines.clone().unwrap_or_default();
                    mode.picked = word::Picked::new(lines, area, p, unit);
                    mode.picking = mode.picked.is_some();
                }
            }
            overlay::Event::Move(p) if self.o.text_mode.as_ref().is_some_and(|m| m.picking) => {
                if let Some(picked) = self.o.text_mode.as_mut().and_then(|m| m.picked.as_mut()) {
                    picked.extend(p);
                }
            }
            overlay::Event::Release if self.o.text_mode.as_ref().is_some_and(|m| m.picking) => {
                if let Some(mode) = &mut self.o.text_mode {
                    mode.picking = false;
                }
            }
            overlay::Event::Press { at: p, shift } => {
                self.o.pointer = p;
                // A new selection: the panel and the edits were about the old one.
                self.o.ai_chat = None;
                self.o.text_mode = None;
                self.o.morph = None;
                self.o.edit = None;
                self.o.scan = None;
                self.taps = self.taps.wrapping_add(1); // a tap still reading is stale
                let unit = self.click(p);
                if !shift && let Some(grab) = self.grab_at(p) {
                    self.o.grab = Some(grab);
                    return Task::none();
                }
                // On text (once the screen is read): selected like in a document.
                // Shift+click stretches the text selection there.
                if shift
                    && self.text_at(p, unit).is_some()
                    && let Some(word) = &mut self.o.word
                    && word.extend(p)
                {
                    self.select_word();
                    self.o.text_press = Some(vec![p]);
                    return Task::none();
                }
                if !shift && let Some(word) = self.text_at(p, unit) {
                    self.o.word = Some(word);
                    self.o.text_used = true;
                    self.select_word();
                    self.o.text_press = Some(vec![p]);
                    return Task::none();
                }
                // Shift keeps the selection and adds the next one.
                self.o.adding = shift && matches!(self.o.purpose, Purpose::Search);
                match self.o.selection.take() {
                    Some(sel) if self.o.adding => {
                        let o = &mut *self.o;
                        o.others.push((sel, std::mem::take(&mut o.stroke)));
                    }
                    _ => self.o.others.clear(),
                }
                self.o.stroke = vec![p];
                self.o.drawing = true;
                let boxes = match self.o.purpose {
                    Purpose::Search | Purpose::Quick(..) => self.look_for_boxes(p),
                    _ => Task::none(),
                };
                // perhaps on text not read yet: its band now
                return Task::batch([boxes, self.read_more()]);
            }
            overlay::Event::Move(p) if self.o.text_press.is_some() => return self.drag_text(p),
            overlay::Event::Move(p) if self.o.grab.is_some() => self.drag_grab(p),
            overlay::Event::Move(p) if self.o.drawing => {
                // Snip draws a box, never a loop: only the press and the pointer
                // count, so dragging back shrinks it (owner, 2026-11-04).
                if matches!(self.o.purpose, Purpose::Snip(_)) {
                    self.o.stroke.truncate(1);
                }
                self.o.stroke.push(p);
            }
            overlay::Event::Move(_) => {}
            overlay::Event::Hover(p) => {
                self.o.pointer = p;
                // Snip's Window mode: the window under the pointer lights up.
                if let Purpose::Snip(snip) = &self.o.purpose
                    && snip.kind == pick::Kind::Window
                {
                    match snip.window_at(p) {
                        Some(w) if self.o.selection.map(|s| s.area) != Some(w) => self.select(w),
                        Some(_) => {}
                        None => {
                            self.o.selection = None;
                            self.o.stroke.clear();
                        }
                    }
                }
            }
            overlay::Event::Release if self.o.text_press.take().is_some() => {
                if self.o.word.as_ref().is_some_and(word::Picked::is_empty) {
                    self.o.word = None; // a click on text: nothing selected
                }
                return self.selected();
            }
            overlay::Event::Release if let Some(grab) = self.o.grab.take() => {
                return if grab.moved {
                    self.selected()
                } else {
                    self.tap(grab.from) // a click on the selection
                };
            }
            // A drag that may have begun on text not read yet: the band under
            // its press decides (text or a stroke) once read (`release_held`).
            overlay::Event::Release
                if !self.o.adding
                    && let Some(&start) = self.o.stroke.first()
                    && self.o.reading.is_some_and(|band| band.contains(start))
                    && !self.text_known(start)
                    && !overlay::is_tap(&self.o.stroke, self.o.view.zoom()) =>
            {
                self.o.held = Some(Vec::new());
            }
            overlay::Event::Release => {
                self.o.drawing = false;
                let mut settle = Task::none();
                let zoom = self.o.view.zoom();
                let mut settled = self.settle_on_desk(zoom);
                // Snap: the stroke becomes a rounded box (it morphs there).
                if let Some((sel, kept)) = &mut settled
                    && self.snaps()
                {
                    if sel.kind != overlay::Kind::Drag {
                        self.o.morph = Some((kept.clone(), Instant::now()));
                        settle = background(|tx| {
                            std::thread::sleep(overlay::MORPH + Duration::from_millis(20));
                            let _ = tx.unbounded_send(());
                        })
                        .map(|()| Message::Settled);
                    }
                    let area = self.settled_box(sel.area, sel.kind);
                    (*sel, *kept) = overlay::snap(area);
                }
                self.o.selection = settled.as_ref().map(|(sel, _)| *sel);
                let drawn = match settled {
                    Some((_, kept)) => std::mem::replace(&mut self.o.stroke, kept),
                    None => self.o.stroke.clone(),
                };
                if let Purpose::Snip(snip) = &self.o.purpose {
                    let area = self.o.selection.map(|s| s.area);
                    let at = drawn.last().copied().unwrap_or(Point::ORIGIN);
                    let next = snip.pick(area, at, self.o.screen);
                    self.remember_region();
                    return self.snip_next(next);
                }
                if std::mem::take(&mut self.o.adding)
                    && self.o.selection.is_none()
                    && let Some((sel, stroke)) = self.o.others.pop()
                {
                    // Nothing added (a tap, a line): the last one is current again.
                    (self.o.selection, self.o.stroke) = (Some(sel), stroke);
                    // Shift+click on text with words picked: stretch them there.
                    if sel.kind == overlay::Kind::Word
                        && self.o.word.is_some()
                        && overlay::is_tap(&drawn, zoom)
                    {
                        return self.extend_words(drawn[0]);
                    }
                    return Task::none();
                }
                if self.o.selection.is_some() {
                    self.o.word = None;
                } else if overlay::is_tap(&drawn, zoom) {
                    return self.tap(drawn[0]);
                }
                return Task::batch([self.selected(), settle]);
            }
            // Snip's pick screen: P / V / A and Tab drive the Picture | Video | Audio switch.
            overlay::Event::Key {
                letter: letter @ ('p' | 'v' | 'a'),
                ctrl: false,
            } if self.pick_switch_on() => {
                let mode = pick::Mode::of_key(letter).unwrap_or(pick::Mode::Picture);
                return self.on_pick_mode(mode);
            }
            overlay::Event::Tab { back } if self.pick_switch_on() && !self.bottom_bar_shown() => {
                if let Purpose::Snip(s) = &self.o.purpose {
                    let next = s.mode().cycled(back);
                    return self.on_pick_mode(next);
                }
            }
            // Tab moved the focus onto a bar button: Enter / Space press it.
            overlay::Event::Enter | overlay::Event::Space
                if let Some(stop) = self.o.bar_focus
                    && self.bottom_bar_shown() =>
            {
                return self.activate(stop);
            }
            overlay::Event::Tab { back } if self.bottom_bar_shown() => return self.tab_bar(back),
            // The capture widget with Audio chosen: Enter presses its Record.
            overlay::Event::Enter
                if self.pick_switch_on()
                    && matches!(&self.o.purpose, Purpose::Snip(s) if s.mode() == pick::Mode::Audio) =>
            {
                return self.on_pick_record();
            }
            // Windows: the Steps strip is never activated during Snip, so a key the overlay
            // has no use above (menu, held keys, long capture, editor, bar focus) goes on to
            // the strip when a step is picked (G7, P-09).
            event if let Some(key) = self.strip_key_of(&event) => {
                let msg = crate::app::windows::Msg::Steps(
                    crate::features::snip::screens::steps::Msg::Key(key),
                );
                return self.windows.update(msg).map(Message::Windows);
            }
            // Snip: Enter takes the whole screen the pointer is on.
            overlay::Event::Enter if let Purpose::Snip(snip) = &self.o.purpose => {
                let next = snip.full();
                return self.snip_next(Some(next));
            }
            // Snip: Shift+Enter takes every screen as one picture.
            overlay::Event::ShiftEnter if let Purpose::Snip(snip) = &self.o.purpose => {
                let next = snip.all();
                return self.snip_next(Some(next));
            }
            overlay::Event::Enter if matches!(self.o.purpose, Purpose::Search) => {
                return self.run(actions::default_for(&config::current()));
            }
            // Ctrl+A: all the text on the screen.
            overlay::Event::Key {
                letter: 'a',
                ctrl: true,
            } if self.reads_text() => {
                // all of it once read (the rest is read now, nearest the pointer first)
                self.o.want_all = true;
                self.o.text_used = true;
                let done = self.more_text();
                return Task::batch([done, self.read_more()]);
            }
            overlay::Event::Key { letter, ctrl } if matches!(self.o.purpose, Purpose::Search) => {
                // Nothing selected: Ask AI, Translate and Edit take the whole screen
                // (as the bottom bar's buttons do).
                let bar = match actions::for_key(&self.o.labs, letter, ctrl).map(|a| a.id) {
                    Some(id) if id == crate::features::ask_ai::ask::ACTION.id => {
                        Some(Message::AskButton)
                    }
                    Some(id) if id == crate::features::translate::action::ACTION.id => {
                        Some(Message::TranslateScreen)
                    }
                    Some(id) if id == crate::features::snip::action::ACTION.id => {
                        Some(Message::EditScreen)
                    }
                    _ => None,
                };
                if let (None, Some(message)) = (self.o.selection, bar) {
                    return self.update(message);
                }
                if let Some(action) = actions::for_key(&self.o.labs, letter, ctrl) {
                    return self.run(action);
                }
            }
            // Snip: Ctrl+C copies what a click would capture here (the picked area,
            // else the window or control outlined under the pointer), whatever
            // `snip.after` says, and ends Snip as the toolbar's Copy does (owner, 2026-12-24:
            // one press; a click is what opens the toolbar). Only while a picture is picked: not
            // for a recording, its Hide or a live pin.
            overlay::Event::Key {
                letter: 'c',
                ctrl: true,
            } if matches!(&self.o.purpose, Purpose::Snip(s)
                if s.mode() == pick::Mode::Picture && s.hide.is_none() && !s.live_pin) =>
            {
                let Purpose::Snip(snip) = &self.o.purpose else {
                    return Task::none();
                };
                let at = snip.pointer.unwrap_or(Point::ORIGIN);
                let area = self.o.selection.map(|s| s.area);
                let Some(pick::Next::Edit(area)) = snip.pick(area, at, self.o.screen) else {
                    return Task::none();
                };
                self.select(area);
                let Some(crop) = self.crop() else {
                    return Task::none();
                };
                crate::shared::history::recent::remember(&crop); // as a click's pick
                return self.finish(&actions::copy::ACTION, crop);
            }
            overlay::Event::Arrow {
                dx,
                dy,
                ctrl,
                shift,
            } => self.nudge(dx, dy, ctrl, shift),
            overlay::Event::Enter
            | overlay::Event::ShiftEnter
            | overlay::Event::Space
            | overlay::Event::Tab { .. }
            | overlay::Event::Alt(_)
            | overlay::Event::Key { .. } => {}
            // mapped above
            overlay::Event::Zoom { .. }
            | overlay::Event::PanStart(_)
            | overlay::Event::PanMove(_)
            | overlay::Event::PanEnd
            | overlay::Event::ZoomReset
            | overlay::Event::Context(_)
            | overlay::Event::ContextKey
            | overlay::Event::Delete
            | overlay::Event::Cancel => {}
        }
        Task::none()
    }

    /// The frame can be zoomed: Circle to Search and quick actions (Snip, the
    /// editor and a translation draw at 1x).
    pub(crate) fn can_zoom(&self) -> bool {
        matches!(self.o.purpose, Purpose::Search | Purpose::Quick(..))
            && self.o.edit.is_none()
            && self.o.translate.is_none()
    }

    /// The selection shows its handles (and can be resized / moved) while the
    /// action bar is there.
    pub(crate) fn handles(&self) -> bool {
        let snapped = self
            .o
            .selection
            .is_some_and(|s| s.kind == overlay::Kind::Snap);
        matches!(self.o.purpose, Purpose::Search)
            && !self.o.drawing
            && (self.o.ai_chat.is_none() || snapped)
            && self.o.edit.is_none()
            && self.o.translate.is_none()
    }

    /// A press at `p` (image px) on the selection: a corner or an edge resizes
    /// it; inside moves it, unless the press is on text (that selects text).
    pub(crate) fn grab_at(&self, p: Point) -> Option<Grab> {
        // Selected text is not a box: a press on it starts a new selection.
        let sel = (self.o.selection).filter(|s| self.handles() && s.kind != overlay::Kind::Word)?;
        let on_screen = self.o.view.rect_to_screen(sel.area);
        let grip = overlay::grip_at(sel.kind, on_screen, self.o.view.to_screen(p));
        let inside = sel.area.contains(p)
            && (self.o.alt
                || self.o.text_mode.is_none() && self.text_at(p, word::Unit::Caret).is_none());
        (grip.is_some() || inside).then(|| Grab {
            grip,
            from: p,
            start: (sel, self.o.stroke.clone()),
            moved: false,
        })
    }

    /// Resizes / moves the grabbed selection to the pointer at `p` (image px),
    /// never off the screen. A freehand loop scales with its box; anything
    /// else becomes that box.
    pub(crate) fn drag_grab(&mut self, p: Point) {
        let o = &mut *self.o;
        let desk = o.desk();
        let Some(grab) = &mut o.grab else { return };
        let zoom = o.view.zoom();
        grab.moved |= !overlay::is_tap(&[grab.from, p], zoom);
        if !grab.moved {
            return;
        }
        let (start, stroke) = &grab.start;
        let min = overlay::MIN_SIDE / zoom;
        let delta = p - grab.from;
        let on = |to: Point| {
            Point::new(
                to.x.clamp(desk.x, desk.x + desk.width),
                to.y.clamp(desk.y, desk.y + desk.height),
            )
        };
        let area = match grab.grip {
            // the corner follows the pointer from where it was grabbed (a bracket arm is off it)
            Some(overlay::Grip::Corner(c)) => overlay::resize(
                start.area,
                c,
                on(overlay::corner(start.area, c) + delta),
                min,
            ),
            // (an edge's coordinate is its first corner's)
            Some(overlay::Grip::Edge(e)) => overlay::resize_edge(
                start.area,
                e,
                on(overlay::corner(start.area, e) + delta),
                min,
            ),
            None => keep_on(desk, start.area + delta),
        };
        let kind = match start.kind {
            overlay::Kind::Loop | overlay::Kind::Scribble | overlay::Kind::Snap => start.kind,
            overlay::Kind::Drag | overlay::Kind::Word => overlay::Kind::Drag,
        };
        o.morph = None;
        o.stroke = overlay::refit(stroke, start.area, area);
        o.selection = Some(overlay::Selection { area, kind });
        o.word = None; // the words are no longer what is selected
    }

    /// An arrow key on the box (`overlay::Event::Arrow`): 1 px (Shift: 10) on
    /// the overlay, kept on the screen and over the minimum size.
    pub(crate) fn nudge(&mut self, dx: i8, dy: i8, resize: bool, big: bool) {
        let Some(sel) = self
            .o
            .selection
            .filter(|s| self.handles() && s.kind != overlay::Kind::Word)
        else {
            return;
        };
        let one = self.o.view.to_image(Point::new(1.0, 1.0)) - self.o.view.to_image(Point::ORIGIN);
        let by = Vector::new(dx as f32 * one.x, dy as f32 * one.y) * if big { 10.0 } else { 1.0 };
        let min = overlay::MIN_SIDE / self.o.view.zoom();
        let a = sel.area;
        let desk = self.o.desk();
        let area = if resize {
            let fit = |len: f32, at: f32, max: f32| (len).min(max - at).max(min);
            Rectangle::new(
                a.position(),
                Size::new(
                    fit(a.width + by.x, a.x, desk.x + desk.width),
                    fit(a.height + by.y, a.y, desk.y + desk.height),
                ),
            )
        } else {
            keep_on(desk, a + by)
        };
        self.o.morph = None;
        self.o.ai_chat = None;
        self.o.text_mode = None;
        self.o.scan = None;
        self.o.stroke = overlay::refit(&self.o.stroke, a, area);
        self.o.selection = Some(overlay::Selection { area, ..sel });
        self.o.word = None;
        self.remember_region();
    }

    /// The selection on the shown monitor, for `last_region`.
    pub(crate) fn remember_region(&mut self) {
        if let Some(sel) = self.o.selection {
            self.regions.retain(|(origin, _)| *origin != self.o.origin);
            self.regions.push((self.o.origin, sel.area));
        }
    }

    /// A selection was made (drawn, moved, a word tapped): remembered, and a
    /// quick action waiting for it runs. No selection: the stroke goes.
    pub(crate) fn selected(&mut self) -> Task<Message> {
        if self.o.selection.is_none() {
            self.o.stroke.clear();
            return Task::none();
        }
        self.remember_region();
        match (&self.o.purpose, self.o.selection) {
            (Purpose::Quick(quick, _), _) => {
                let quick = *quick;
                self.run_quick(quick)
            }
            // A tapped word is text OCR just read: no QR code, not protected.
            (Purpose::Search, Some(sel)) if sel.kind != overlay::Kind::Word => self.scan(sel.area),
            _ => Task::none(),
        }
    }

    /// Makes `area` the selection, drawn as a dragged rectangle.
    pub(crate) fn select(&mut self, area: Rectangle) {
        self.o.selection = Some(overlay::Selection {
            area,
            kind: overlay::Kind::Drag,
        });
        self.o.stroke = vec![area.position(), area.position() + Vector::from(area.size())];
    }

    /// A finished stroke snaps to a box (`[selection] style`; not in Snip).
    pub(crate) fn snaps(&self) -> bool {
        self.o.behaviour.style == SelectStyle::Snap
            && matches!(self.o.purpose, Purpose::Search | Purpose::Quick(..))
    }

    /// The selection's box (image px), or nothing.
    pub(crate) fn area(&self) -> Rectangle {
        self.o.selection.map(|s| s.area).unwrap_or_default()
    }

    /// The previous selection on the shown monitor.
    pub(crate) fn last_region(&self) -> Option<Rectangle> {
        let mine = self
            .regions
            .iter()
            .find(|(origin, _)| *origin == self.o.origin);
        mine.map(|(_, area)| *area)
    }
}
