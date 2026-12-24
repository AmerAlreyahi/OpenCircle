//! Opening an overlay: the capture, the frame, showing and closing the window.

use crate::shared::app_language::{S, Said};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::futures::channel::oneshot;
use iced::widget::image;
use iced::window::{self, Level, Mode};
use iced::{Point, Size, Task};

use crate::features::settings::labs::BarButton;
use crate::features::text_reading;
use crate::features::{
    circle::actions::{Action, Run, save},
    text_reading::text,
};
use crate::shared::config;
use crate::shared::platform::capture::{self, CaptureError};

use crate::app::background::background;
use crate::app::message::{BarKeys, Hiding, Message, PillPlace, Purpose, Shot};
use crate::app::opening::Opening;
use crate::features::circle::app::quick;
use crate::features::circle::app::quick::{Quick, Start};
use crate::features::snip::screens::pick::Snip;
use crate::shared::kit::{glass, motion};
use crate::shared::platform::monitor::place_window;
use crate::shared::platform::shape;
use crate::shared::widget::screen::bottom_inset;
use crate::{
    app::windows,
    features::{circle::screens::overlay, snip::screens::pick},
};

use super::{App, UIA_WINDOWS, capture_timeout};
use crate::shared::picture::{self, Crop};

/// How long the grab waits for the screen to redraw without our floating
/// windows (`App::leave_frame`): GNOME animates a closing window for ~150 ms
/// (at 80 ms the Ubuntu VM's portal shot still held a fading Steps strip).
pub(crate) const LEAVE_FRAME: Duration = Duration::from_millis(250);

impl App {
    /// Captures on a thread: a Wayland portal may wait minutes for the user's OK.
    /// `snip`: Snip mode in this kind; also lists the windows, while the overlay is
    /// still hidden.
    /// After `CAPTURE_TIMEOUT` the capture is given up (the next trigger works) and
    /// its answer, if it still comes, is dropped.
    pub(crate) fn capture(&mut self, at: Instant, snip: Option<pick::Kind>) -> Task<Message> {
        // the window in front, before the overlay takes the focus: every capture
        // (main, Translate, Live, Snip) tells the glossary which game it is
        capture::window_rect::remember_focused();
        // (A result widget stays: it is part of the screen a Snip can pick, owner 2026-11-29;
        // a new recording closes the last one itself, `record_key`.)
        // every capture starts as no recording's pick (the record-video key sets it after this
        // call): a pick that was never finished can never turn Alt+A into a recording
        self.record_next = false;
        self.hide_next = None;
        self.captures = self.captures.wrapping_add(1);
        let n = self.captures;
        (self.capturing, self.grabbing) = (Some(n), true);
        (self.grab_snips, self.retry) = (snip.is_some(), self.asked.take());
        #[cfg(target_os = "linux")]
        let wayland = crate::shared::platform::sys::session::wayland_session();
        #[cfg(not(target_os = "linux"))]
        let wayland = false;
        let give_up = capture_timeout(wayland);
        let timeout = background(move |tx| {
            std::thread::sleep(give_up);
            let _ = tx.unbounded_send(());
        })
        .map(move |()| Message::CaptureTimedOut(n));
        #[cfg(target_os = "linux")]
        let timeout = Task::batch([
            timeout,
            background(|tx| {
                std::thread::sleep(super::CAPTURE_SLOW);
                let _ = tx.unbounded_send(());
            })
            .map(move |()| Message::CaptureSlow(n)),
        ]);
        // Circle to Search freezes every monitor (`app::screens`).
        let all = snip.is_none() && matches!(self.next, Purpose::Search);
        // Snip picking an area at once: the overlay gets ready meanwhile (`pre_show`).
        let early = snip.is_some_and(|k| k.picks()) && config::current().snip.delay == 0;
        // (`background` starts its thread at once: made only when the grab may run)
        // A-01: a tap on the touch button: its screen, not the pointer's
        let from = self.windows.take_tap();
        let shot = move || {
            background(move |tx| {
                // (a closure: its returns end the grab, then `Done`)
                (|| {
                    let Some(kind) = snip else {
                        // The monitor the mouse is on first: its overlay opens on it;
                        // then the others.
                        // The windows as frozen, listed beside the grab (the overlay
                        // isn't up yet): the bar's Snip outlines them (`snip_here`).
                        let mut listing = Some(std::thread::spawn(capture::window_rect::list));
                        let mut first = true;
                        capture::mouse_first(all, from, |mut frame| {
                            // our own edge glow (Live translate) is never frozen
                            if let Ok(frame) = &mut frame {
                                crate::shared::on_screen::take_out_of(frame);
                            }
                            let grabbed = match (std::mem::take(&mut first), frame) {
                                (true, frame) => Grabbed::Active(frame.map(|frame| {
                                    let (place, image) = pick::screen_of(frame);
                                    let windows = (listing.take().map(|l| l.join()))
                                        .and_then(Result::ok)
                                        .unwrap_or_default();
                                    Shot {
                                        origin: place.logical_origin(),
                                        size: place.size(),
                                        image,
                                        scale: place.scale,
                                        snip: None,
                                        windows: (windows.into_iter())
                                            .map(|w| {
                                                let rect = pick::desktop_rect(w.rect);
                                                pick::Pick::window(rect, &w.title, w.handle)
                                            })
                                            .collect(),
                                    }
                                })),
                                (false, Ok(frame)) => {
                                    let (place, image) = pick::screen_of(frame);
                                    Grabbed::Other(place, image)
                                }
                                (false, Err(_)) => return, // (`mouse_first` hands over none)
                            };
                            let _ = tx.unbounded_send(grabbed);
                        });
                        return;
                    };
                    let chosen = |m: &capture::Monitor| {
                        if !early {
                            return;
                        }
                        let (x, y, w, h) = m.rect;
                        let place = pick::Place {
                            origin: (x, y),
                            px: (w, h),
                            scale: m.scale,
                        };
                        let _ = tx.unbounded_send(Grabbed::Chosen(place));
                    };
                    let _ = tx.unbounded_send(Grabbed::Active(Self::snip_shot(kind, from, chosen)));
                })();
                let _ = tx.unbounded_send(Grabbed::Done);
            })
            .map(move |grabbed| match grabbed {
                Grabbed::Active(shot) => Message::Captured(n, at, shot),
                Grabbed::Other(place, image) => Message::Screen(n, place, image),
                Grabbed::Chosen(place) => Message::Chosen(n, place),
                Grabbed::Done => Message::Grabbed(n),
            })
        };
        // our windows leave the frame first (Linux), the screen redraws; Snip's
        // grab has the pickable ones in (owner, 2026-11-10): they leave once it
        // is over, before its overlay shows (`Message::Captured`); the unpicked
        // (the strip) are out of its picture too
        // a message said over the frozen screen (the record-video key, pressed before it
        // closes: "Copied", or Wayland's "Saved") goes first, and the overlay with it: it is
        // in no picture (B-12)
        let said =
            self.o.is_some() && (self.o.toast.take().is_some() | self.o.result.take().is_some());
        // (not a Wayland pinned chat's overlay: closing it hands the chat over, which the
        // grab takes straight back; without its pill it may stay)
        let hands_over = self.chat.is_some() && self.chat_win.is_none() && !self.own_window();
        let closed = match said && !hands_over {
            true => self.close(),
            false => Task::none(),
        };
        let out = self.leave_frame(n, snip.is_some());
        let wait = grab_wait(out.is_some() || said, self.overlay_gone, Instant::now());
        let shot = match wait.is_zero() {
            true => shot(),
            false => {
                let mut shot = Some(shot);
                let redrawn = background(move |tx| {
                    std::thread::sleep(wait);
                    let _ = tx.unbounded_send(());
                });
                (out.unwrap_or_else(Task::none).discard().chain(redrawn))
                    .then(move |()| shot.take().map_or_else(Task::none, |shot| shot()))
            }
        };
        Task::batch([closed, shot, timeout])
    }

    /// "Save full screen": the grabbed screen goes to the save folder. A press that waited
    /// gets the next grab now.
    fn save_screen(&mut self, shot: Shot) -> Task<Message> {
        let again = std::mem::replace(&mut self.next, Purpose::Search);
        let saved = save_frame((shot.origin, shot.size, shot.scale, None), shot.image);
        if self.saves_waiting == 0 {
            return saved;
        }
        self.saves_waiting -= 1;
        self.next = again;
        self.asked = self.retry.clone();
        Task::batch([saved, self.capture(Instant::now(), None)])
    }

    /// Presses of "Save full screen" that waited for ANOTHER capture's grab are saved from
    /// its frame: the screen as pressed, before its overlay is over it.
    pub(crate) fn save_waiting(&mut self, shot: &Result<Shot, CaptureError>) -> Task<Message> {
        match (shot, &self.next) {
            (_, &Purpose::Quick(Quick::Action(a), t)) if quick::is_screen_save(a.id, t) => {
                Task::none() // (its own grab: `save_screen`)
            }
            (Ok(shot), _) => {
                let place = (shot.origin, shot.size, shot.scale, None);
                let waiting = std::mem::take(&mut self.saves_waiting);
                Task::batch((0..waiting).map(|_| save_frame(place, shot.image.clone())))
            }
            (Err(_), _) => Task::none(), // (`open` says so and drops them)
        }
    }

    /// Linux: our floating windows out of capture `n`'s grab (`Windows::leave_frame`;
    /// Windows keeps them out of every capture). The chat's own window hides
    /// till the grab is over (X11, `grabbed`: then it is live above the
    /// overlay), or goes where windows can't hide (the overlay draws the chat).
    /// `None`: none was there.
    pub(crate) fn leave_frame(&mut self, n: u32, snip: bool) -> Option<Task<Message>> {
        let out = (self.windows.leave_frame(n, snip)).map(|out| out.map(Message::Windows));
        // a failure card's "Try again" closed it just now: it leaves the screen first too
        let card = std::mem::take(&mut self.windows.card_closing);
        let out = out.or_else(|| card.then(Task::none));
        let own = self.own_window();
        let gone = match self.chat_win.as_mut() {
            _ if cfg!(windows) || snip => None, // (Snip's grab may pick the chat)
            Some(w) if own && !w.hidden => {
                (w.out, w.hidden) = (true, true);
                Some(window::set_mode(w.id, Mode::Hidden))
            }
            Some(_) if !own && !self.can_hide => {
                self.chat_left = true;
                Some(self.unfloat_chat())
            }
            _ => None,
        };
        match (out, gone) {
            (None, None) => None,
            (out, gone) => Some(Task::batch([
                out.unwrap_or_else(Task::none),
                gone.unwrap_or_else(Task::none),
            ])),
        }
    }

    /// Capture `n`'s grab is done. A newer one (a press that waited) still needs our
    /// windows out; else what left the frame comes back, unless the overlay is up (then
    /// when it closes, `close`: no window over it).
    pub(crate) fn grabbed(&mut self, n: u32) -> Task<Message> {
        if n != self.captures {
            return Task::none();
        }
        self.grabbing = false;
        if let Some(w) = &mut self.chat_win {
            w.out = false; // (shown again by `sync_chat_window`)
        }
        match self.o.is_some() {
            true => Task::none(),
            false => self.grab_over(Some(n)),
        }
    }

    /// No overlay holds the screen after a grab (`None`: a cancelled one): the floating
    /// windows and Wayland's pinned chat come back.
    pub(crate) fn grab_over(&mut self, n: Option<u32>) -> Task<Message> {
        let chat = match std::mem::take(&mut self.chat_left) {
            true => self.float_chat(),
            false => Task::none(),
        };
        let back = self.windows.back_in_frame(n).map(Message::Windows);
        Task::batch([chat, back])
    }

    /// Snip: every monitor at once (the overlay shows the pointer's, then follows
    /// the pointer) and every window; `chosen` gets the pointer's monitor first
    /// (`App::pre_show`).
    pub(crate) fn snip_shot(
        kind: pick::Kind,
        from: Option<(i32, i32)>,
        chosen: impl FnOnce(&capture::Monitor),
    ) -> Result<Shot, CaptureError> {
        let crate::features::snip::capture::frozen::Snapshot {
            frames,
            on,
            windows,
            foreground,
        } = crate::features::snip::capture::frozen::snapshot(
            config::current().snip.cursor,
            from,
            chosen,
        )?;
        let windows = (windows.into_iter())
            .map(|w| pick::Pick::window(pick::desktop_rect(w.rect), &w.title, w.handle))
            .collect();
        let screens: Vec<_> = frames.into_iter().map(pick::screen_of).collect();
        let (place, image) = screens.get(on).cloned().ok_or("no monitor found")?;
        Ok(Shot {
            origin: place.logical_origin(),
            size: place.size(),
            image,
            scale: place.scale,
            snip: Some((kind, windows, foreground, screens)),
            windows: Vec::new(),
        })
    }

    pub(crate) fn open(&mut self, at: Instant, shot: Result<Shot, CaptureError>) -> Task<Message> {
        self.capturing = None;
        let shot = match shot {
            Ok(shot) => shot,
            Err(e) => {
                self.record_next = false;
                self.saves_waiting = 0;
                self.unshow();
                crate::log!("capture failed: {e}");
                self.next = Purpose::Search;
                if e.is_cancel() {
                    return Task::none(); // the user closed the desktop's dialog: nothing to say
                }
                if !e.is_refused() {
                    // F12: the one error card says so (a silent failure looked like nothing happened)
                    let mut card = crate::app::windows::capture_failed(e.to_string());
                    if let (Some((_, again)), Some(asked)) = (&mut card.fix, self.retry.take()) {
                        *again = asked;
                    }
                    return self.windows.failure(card).map(Message::Windows);
                }
                // Wayland: the desktop asks for permission only while we are in front.
                return self
                    .windows
                    .open(windows::Kind::Permission)
                    .map(Message::Windows);
            }
        };
        crate::log!(
            "[opencircle] capture {}x{} took {} ms",
            shot.size.width * shot.scale,
            shot.size.height * shot.scale,
            at.elapsed().as_millis()
        );
        if let Purpose::Quick(Quick::Action(action), target) = self.next
            && quick::is_screen_save(action.id, target)
        {
            return self.save_screen(shot);
        }
        let size = shot.size;
        let purpose = std::mem::replace(&mut self.next, Purpose::Search);
        self.windows.strip_unpick(); // a step picked before this Snip keeps no keys
        self.o.start(Opening {
            purpose,
            windows: shot.windows,
            ..Opening::default()
        });
        self.set_frame(shot.image, shot.scale, shot.origin, size);
        self.find_chat(shot.origin);
        self.o.helper = Some(Arc::new(text_reading::hold()));
        self.o.ocr_ready = text::models_present();
        self.frame_times.borrow_mut().clear();
        self.opening = self.opening.wrapping_add(1);
        self.first_draw.set(Some((at, size)));
        self.hiding = Hiding::No;
        let cfg = config::current();
        self.o.appear = None; // its first frame is t = 0
        self.o.pill = BarButton::Search;
        self.o.bar_anchor = cfg.bar.anchor;
        self.o.bar_now = None;
        self.o.bar_glide = None;
        motion::refresh();
        glass::set(glass_wanted(cfg.glass_effect));
        self.o.behaviour = cfg.selection;
        self.o.bar_keys = BarKeys::of(&cfg);
        self.o.labs = cfg.labs;
        let mut first = None;
        let mut extras = Task::none();
        let mut timer = None;
        let mut step = None;
        if let Some((kind, windows, foreground, screens)) = shot.snip {
            let mut snip = Snip::new(
                windows,
                self.place(),
                crate::features::snip::capture::scroll::can_scroll(),
                foreground,
            );
            // Every other monitor gets its window over its frame once the
            // opening is up (`app::screens`, as Circle to Search): one area may
            // span them.
            let start = self.place();
            self.o.waiting = (screens.into_iter())
                .filter(|(p, _)| p.origin != start.origin)
                .collect();
            snip.set_monitors(self.monitors());
            if let Some(frame) = &self.o.frame {
                snip.set_frame(frame.clone(), self.o.scale);
            }
            first = snip.start(kind, size); // Full = the whole screen at once
            snip.opened_at(crate::features::snip::app::snip::pointer_now());
            let wait = config::current().snip.delay;
            let tool = self.tool_next.take();
            step = self.picked_next.take();
            if step.is_some() {
                (first, self.timed) = (None, true); // no pick, no timer: the step is picked
            }
            if !std::mem::take(&mut self.timed) && wait > 0 && first.is_none() && tool.is_none() {
                timer = Some(wait); // Settings > Snip > Timer: hide, count down, capture again
            }
            let (reader, read) = std::sync::mpsc::channel();
            if cfg!(windows) {
                snip.read_later(reader, UIA_WINDOWS); // else dropped: no controls
            }
            snip.live_pin = std::mem::take(&mut self.live_next);
            if std::mem::take(&mut self.record_next) {
                snip.start_video();
            }
            snip.hide = self.hide_next.take();
            self.o.purpose = Purpose::Snip(Box::new(snip));
            extras = Task::batch([self.snip_extras(read), self.snip_undo_drop()]);
            if let Some(tool) = tool {
                extras = Task::batch([extras, self.start_tool(tool)]);
            }
        }
        let Purpose::Quick(quick, target) = self.o.purpose else {
            // a step of the Steps strip to update: picked at once ("Update
            // step N"); a long capture finished on Wayland: picked as well
            if let Some((i, crop)) = step {
                let _ = self.snip_routed(crop, false, false);
                if let Some(edit) = &mut self.o.edit {
                    edit.annotator.updating = i;
                }
            }
            let next = match (first, timer) {
                (Some(next), _) => self.snip_next(Some(next)),
                (None, Some(secs)) => self.on_snip(pick::Msg::Delay(secs)),
                (None, None) => Task::none(),
            };
            if self.snip_pill() {
                return Task::batch([next, extras]); // the toast is the window
            }
            self.note_reader();
            // Windows OCR reads the whole screen while the overlay comes up
            // (#62: ready ~0.1 s after its first frame); the helper waits (#123).
            let text = match self.system_text() {
                true => self.read_more(),
                false => Task::none(),
            };
            return Task::batch([next.chain(self.shown()), extras, text]);
        };
        if let Quick::Song = quick {
            let song = self.run_quick(quick); // listens at once, no area
            return self.show().chain(song);
        }
        let Start::Area(area) = quick::start(target, size, self.last_region()) else {
            return self.show(); // the first selection runs it
        };
        self.select(area);
        if let Quick::Action(
            action @ Action {
                run: Run::Finish(_),
                ..
            },
        ) = quick
        {
            // Copy, Save: nothing to show; the window stays hidden.
            let done = self.run(action);
            self.hiding = Hiding::No;
            return done;
        }
        let run = self.run_quick(quick);
        self.show().chain(run)
    }

    /// The frozen frame of the monitor at `origin` (logical px, `size`) becomes
    /// what the overlay shows.
    pub(crate) fn set_frame(
        &mut self,
        image: image::Handle,
        scale: f32,
        origin: Point,
        size: Size,
    ) {
        let px = |v: f32| (v * scale).round() as u32;
        self.o.view = overlay::View::new(px(size.width), px(size.height), size);
        self.o.zoom = None;
        self.o.frame = Some(image);
        self.o.scale = scale;
        self.o.screen = size;
        self.o.origin = origin;
        self.o.work_inset = bottom_inset(origin, size, scale);
    }

    /// The shown monitor in physical desktop px.
    pub(crate) fn place(&self) -> pick::Place {
        self.o.place()
    }

    /// Shows the (hidden or pill-sized) window over the whole monitor, or opens
    /// it full-screen where it was closed (see `can_hide_windows`).
    pub(crate) fn show(&mut self) -> Task<Message> {
        if !self.overlay_open {
            windows::activate_next();
            let (id, open) = windows::screen(overlay_window(Some(self.o.screen)));
            crate::log!("[opencircle] overlay window opened");
            (self.overlay, self.overlay_open) = (id, true);
            let chat = self.unfloat_chat();
            return open.discard().chain(windows::foreground(id)).chain(chat);
        }
        // Shown fully clear: it fades in as a whole once its first full frame
        // is drawn (`Message::Frame`), so the CPU never redraws a fade.
        let clear = match shape::can_fade() {
            true => {
                self.o.reveal = Some(Instant::now());
                if self.first_draw.get().is_none() {
                    self.first_draw.set(Some((Instant::now(), self.o.screen)));
                }
                windows::opacity(self.overlay, 0.0)
            }
            // no fade to wait for: the chat's window goes once the overlay is up
            false => Task::none(),
        };
        let chat = match shape::can_fade() {
            true => Task::none(), // at the reveal (`Message::Frame`)
            false => self.unfloat_chat(),
        };
        // (Windows: from now a click on the Steps strip never activates it: its keys come
        // through the overlay)
        let strip = self.windows.overlay_up(true).map(Message::Windows);
        self.show_steps(self.place(), clear, chat).chain(strip)
    }

    /// Snip: the overlay shows on the monitor it will open on, fully clear,
    /// while the screen is grabbed (`Message::Chosen`): showing the window
    /// (~130 ms on the VM, most of it going full-screen) overlaps the grab
    /// instead of following it. Only a ready hidden window that fades (Windows):
    /// a clear layered window is in no GDI grab and our windows are never
    /// listed. `open` then only fades it in; a capture that ends without
    /// opening hides it again (`unshow`).
    pub(crate) fn pre_show(&mut self, place: pick::Place) -> Task<Message> {
        let ready = self.can_hide
            && shape::can_fade()
            && self.overlay_open
            && self.hiding == Hiding::No
            && self.o.is_none()
            && !self.pre_shown;
        if !ready {
            return Task::none();
        }
        self.pre_shown = true;
        let clear = windows::opacity(self.overlay, 0.0);
        self.show_steps(place, clear, Task::none())
    }

    /// `show` for the opening, unless `pre_show` did already: then it only
    /// waits for its first frame to fade in.
    fn shown(&mut self) -> Task<Message> {
        if !std::mem::take(&mut self.pre_shown) {
            return self.show();
        }
        self.o.reveal = Some(Instant::now());
        Task::none()
    }

    /// A capture ended without opening: the window `pre_show` showed is hidden
    /// again (the steps `close` takes).
    pub(crate) fn unshow(&mut self) {
        if std::mem::take(&mut self.pre_shown) {
            windows::clear_now(self.overlay);
            self.hiding = Hiding::Empty;
        }
    }

    /// The steps that show the overlay over the monitor at `place`: `clear`
    /// (its opacity) first, `chat` last.
    fn show_steps(
        &self,
        place: pick::Place,
        clear: Task<Message>,
        chat: Task<Message>,
    ) -> Task<Message> {
        // Place and size the window to cover the monitor BEFORE set_mode shows it:
        // iced makes it visible before going full-screen, so whatever is shown
        // first must already cover the monitor (no small black box flash).
        let show = windows::uncut(self.overlay)
            .map(Message::Windows)
            .chain(clear)
            .chain(place_window(self.overlay, place))
            .chain(windows::show(self.overlay, Mode::Fullscreen))
            .chain(windows::foreground(self.overlay));
        // (Windows: topmost again once it fades in, `relevel`)
        show.chain(chat)
    }

    /// A hand-off to the browser drops the overlay out of the topmost band
    /// behind iced's back (`search_in_browser::hand_off_foreground`): Normal then
    /// AlwaysOnTop makes it apply again. At the fade-in, not in `show_steps`:
    /// each step is a round trip the first frame waited for (~30 ms on the VM).
    pub(crate) fn relevel(&self) -> Task<Message> {
        #[cfg(windows)]
        return window::set_level(self.overlay, Level::Normal)
            .chain(window::set_level(self.overlay, Level::AlwaysOnTop));
        #[cfg(not(windows))]
        Task::none()
    }

    /// Shows `message` over the frame for a moment, then closes the overlay.
    pub(crate) fn toast_then_close(&mut self, message: Said) -> Task<Message> {
        self.o.toast = Some(message);
        Self::hold_then_close()
    }

    /// `ToastDone` once a pill over the frame has been read (it then closes).
    pub(crate) fn hold_then_close() -> Task<Message> {
        background(|tx| {
            std::thread::sleep(Duration::from_millis(900));
            let _ = tx.unbounded_send(());
        })
        .map(|()| Message::ToastDone)
    }

    /// Test hook: shoot what the overlay shows after the next frame, then close.
    pub(crate) fn test_shot(&self) -> Task<Message> {
        // No message (= no relayout) in between: a relayout drops the text
        // editor's drawn text.
        let overlay = self.overlay;
        background(|tx| {
            std::thread::sleep(Duration::from_millis(150));
            let _ = tx.unbounded_send(());
        })
        .then(move |()| window::screenshot(overlay))
        .map(Message::TestShot)
    }

    /// Frees the frame and drops the panel (stopping its work); Lens pages go
    /// once old enough. The window is shrunk and hidden in steps (see `Hiding`).
    pub(crate) fn close(&mut self) -> Task<Message> {
        // Wayland: a pinned chat drawn on the overlay: its own window comes up
        // over the same spot first (no blank beat); the overlay goes when it is
        // up. Elsewhere the chat has its window already: nothing changes for it.
        if self.o.is_some() && self.chat.is_some() && self.chat_win.is_none() && !self.own_window()
        {
            return self.float_chat().chain(Task::done(Message::ChatHandedOver));
        }
        // a long capture ends with it; the window shows in screenshots again
        let mut chat = Task::none();
        if let Some(long) = self.scroll() {
            long.stop();
            chat = windows::hide_from_capture(self.overlay, false).map(Message::Windows);
        }
        // Everything the opening held goes at once (the panel, translate and
        // song stop; the next show clears the window again).
        // a pinned chat goes on in its own window
        let chat = chat.chain(self.float_chat());
        let Some(opening) = self.o.take() else {
            return Task::none(); // closed already
        };
        if !cfg!(windows) {
            self.overlay_gone = Some(Instant::now()); // its windows fade out (`grab_wait`)
        }
        // the other monitors' windows go with it, at once; what left the frame is back
        let back = self.windows.back_in_frame(None).map(Message::Windows);
        // Windows: the focus Windows gave the (never activated) Steps strip goes back to the
        // user's app, once the overlay is hidden (P-09)
        let (snip_foreground, picked_record) = match &opening.purpose {
            Purpose::Snip(snip) => (Some(snip.foreground), snip.record),
            _ => (None, false),
        };
        let refocus = match snip_foreground {
            Some(prior)
                if !picked_record
                    && refocus_armed(true, self.windows.steps().is_some(), cfg!(windows)) =>
            {
                background(move |tx| {
                    std::thread::sleep(Duration::from_millis(250));
                    capture::window_rect::refocus_from_strip(prior);
                    let _ = tx.unbounded_send(());
                })
                .discard()
            }
            // a recording's pick: the keyboard goes back to the app the user was in (W-H)
            Some(prior) if refocus_after_pick_armed(picked_record, cfg!(windows)) => {
                background(move |tx| {
                    std::thread::sleep(Duration::from_millis(250));
                    capture::window_rect::refocus_after_pick(prior);
                    let _ = tx.unbounded_send(());
                })
                .discard()
            }
            _ => Task::none(),
        };
        // the strip takes keys after a click again, once the focus is back with the user's app
        let unlock = self.windows.overlay_up(false).map(Message::Windows);
        let chat = Task::batch([
            chat,
            crate::app::monitors::close_all(&opening.screens),
            back,
            refocus.chain(unlock),
        ]);
        glass::forget();
        drop(opening); // the panel, translate, song, helper and frame stop or free themselves
        // hidden or closed alike: the editor's glyphs go with the opening
        crate::features::snip::annotate::free_glyphs();
        if self.can_hide {
            // a chat kept clear under Snip is back first, over the picture of it (one frame,
            // no screen without it)
            if let Some(w) = self.chat_win.as_mut().filter(|w| w.hidden && !w.out)
                && crate::shared::platform::shape::can_fade()
            {
                w.hidden = false;
                windows::opacity_now(w.id, 1.0);
            }
            // Gone at once: the hide steps draw the empty view (the theme's
            // background) full-screen, then restore the window from full-screen,
            // all while it is still shown. Unseen, at opacity 0 (`show` clears
            // and fades it in again).
            windows::clear_now(self.overlay);
            self.hiding = Hiding::Empty;
            return chat;
        }
        if !std::mem::take(&mut self.overlay_open) {
            return chat; // never shown (Copy, Save)
        }
        crate::log!("[opencircle] overlay window closed");
        // the window's buffers are freed after the close: trim then, not now
        crate::shared::platform::sys::mem::trim_heap_soon();
        chat.chain(window::close(self.overlay))
    }
}

/// The glass the overlay's widgets are drawn with (`None`: solid): the config's switch, unless the
/// system asks for plain surfaces.
fn glass_wanted(on: bool) -> Option<glass::Strength> {
    use crate::shared::platform::sys::effects;
    (on && !effects::plain()).then(|| match effects::light_glass() {
        true => glass::Strength::Light,
        false => glass::Strength::DEFAULT,
    })
}

/// How long a grab waits for the screen to redraw without our windows: the
/// whole `LEAVE_FRAME` when some just left it (`left`), else what is left of it
/// since the last opening's windows went (`gone`, Linux: an Esc then the shortcut
/// at once froze the closing overlay, its chips and all, into the next frame).
/// Closing the overlay arms the focus hand-back (`window_rect::refocus_from_strip`) for a Snip
/// with steps on Windows only: the strip is the one window that can be left holding the focus.
pub(crate) fn refocus_armed(snip: bool, steps: bool, windows: bool) -> bool {
    snip && steps && windows
}

/// Closing the overlay of a recording's pick arms the focus hand-back (`window_rect::refocus_after_pick`)
/// on Windows: the recording's own windows open as it hides, and the system gives one of them the keys.
pub(crate) fn refocus_after_pick_armed(record: bool, windows: bool) -> bool {
    record && windows
}

pub(crate) fn grab_wait(left: bool, gone: Option<Instant>, now: Instant) -> Duration {
    match (left, gone) {
        (true, _) => LEAVE_FRAME,
        (false, Some(gone)) => LEAVE_FRAME.saturating_sub(now.saturating_duration_since(gone)),
        (false, None) => Duration::ZERO,
    }
}

/// What a capture's thread hands over: the overlay's monitor, then each other
/// one (snip: before them, where the overlay will open).
enum Grabbed {
    /// The grab is over (every monitor's).
    Done,
    Chosen(pick::Place),
    Active(Result<Shot, CaptureError>),
    Other(pick::Place, image::Handle),
}

/// One "Save full screen" picture: written by the save queue (full size, the user's format
/// and folder), its pill once it is.
fn save_frame(place: PillPlace, image: image::Handle) -> Task<Message> {
    let config = config::current();
    let (tx, rx) = oneshot::channel();
    save::queued(move || {
        let _ = tx.send(
            (match image {
                // (unshared, the frame's own buffer: no second copy)
                image::Handle::Rgba {
                    width,
                    height,
                    pixels,
                    ..
                } => Ok(Crop {
                    width,
                    height,
                    rgba: pixels.into(),
                }),
                _ => Err(Said(S::pill_not_saved).to_string()),
            })
            .and_then(|crop| save::screen(crop, &config)),
        );
    });
    saved_answer(place, rx)
}

/// The save job's answer. A job that died (a panic) said nothing: not saved.
fn saved_answer(place: PillPlace, rx: oneshot::Receiver<Result<String, String>>) -> Task<Message> {
    Task::future(rx).then(move |result| {
        let result = result.unwrap_or_else(|_| Err(Said(S::pill_not_saved).to_string()));
        Task::done(Message::Saved(place, result))
    })
}

/// The overlay window: hidden (pre-created), or full-screen at `size`. Never on
/// the taskbar (Windows): it leaves full-screen visible while it closes (`Hiding`).
pub(crate) fn overlay_window(shown: Option<Size>) -> window::Settings {
    #[cfg(windows)]
    let platform_specific = window::settings::PlatformSpecific {
        skip_taskbar: true,
        ..Default::default()
    };
    #[cfg(not(windows))]
    let platform_specific = Default::default();
    window::Settings {
        platform_specific,
        size: shown.unwrap_or(window::Settings::default().size),
        visible: shown.is_some(),
        fullscreen: shown.is_some(),
        decorations: false,
        // Every non-Windows system (X11 and Wayland alike): a window with fixed size hints
        // (min = max = its first size, 1024x768) cannot be made full-screen by a window
        // manager such as GNOME's on X11: it sat 1024x768 under the top bar, 29 px low (U-E).
        // Without the hints full-screen and `place_window` cover the whole monitor at its
        // origin. Windows keeps its frame-less fixed window.
        resizable: cfg!(not(windows)),
        level: Level::AlwaysOnTop,
        exit_on_close_request: false,
        ..window::Settings::default()
    }
}

/// Test hook: on Esc, save what the overlay shows before closing (WSLg can't grab it).
pub(crate) const TEST_SHOT: &str = "OPENCIRCLE_TEST_SHOT";

pub(crate) fn save_test_shot(shot: &window::Screenshot) {
    let Some(path) = crate::shared::platform::sys::test_hook(TEST_SHOT) else {
        return;
    };
    let result = picture::write_png(path.as_ref(), shot.size.width, shot.size.height, &shot.rgba);
    if let Err(e) = result {
        crate::log!("test shot failed: {e}");
    }
}

#[cfg(test)]
mod overlay_tests {
    use super::*;

    /// U-E: the overlay window (every non-Windows system) carries no fixed-size hints (min = max = 1024x768 kept GNOME's
    /// X11 window manager from making it full-screen: it sat 29 px low, off the monitor).
    #[test]
    fn u_e_the_overlay_can_be_made_full_screen_by_the_window_manager() {
        let shown = overlay_window(Some(Size::new(956.0, 835.0)));
        assert!(shown.fullscreen);
        assert_eq!(shown.resizable, cfg!(not(windows)));
    }
}

#[cfg(test)]
mod saved_answer_tests {
    use super::*;

    /// S01-5: a save job that dies says so.
    #[test]
    fn s01_5_a_save_job_that_dies_says_not_saved() {
        use iced::futures::StreamExt;
        let (tx, rx) = oneshot::channel();
        drop(tx);
        let place = (Point::ORIGIN, Size::new(4.0, 4.0), 1.0, None);
        let task = saved_answer(place, rx);
        let said: Vec<_> = iced::futures::executor::block_on(
            iced_runtime::task::into_stream(task).unwrap().collect(),
        );
        let not_saved = Said(S::pill_not_saved).to_string();
        assert!(matches!(
            &said[..],
            [iced_runtime::Action::Output(Message::Saved(_, Err(e)))] if *e == not_saved
        ));
    }
}
