//! Message dispatch: every message to its handler.

use crate::shared::app_language::{S, Said};
use std::time::Instant;

use iced::window::{self, Mode};
use iced::{Point, Rectangle, Size, Task, Vector};

use crate::Trigger;
use crate::features::settings::labs;
use crate::features::text_reading;
use crate::features::text_reading::text;
use crate::shared::config;

use crate::app::background::background;
use crate::app::keys;
use crate::app::message::{Hiding, Message, Purpose};
use crate::features::circle::actions::save;
use crate::features::circle::app::quick;
use crate::features::circle::app::quick::Quick;
use crate::features::circle::screens::bar::geometry as bar;
use crate::features::snip::screens::snip_toolbar::SnipToolbar;
use crate::features::snip::snip_more as more;
use crate::shared::kit::motion;
use crate::shared::kit::panel_frame as card;
use crate::shared::platform::capture::CaptureError;
use crate::shared::platform::hotkey::QuickId;
use crate::shared::platform::monitor;
use crate::{
    app::windows,
    features::{circle::screens::overlay, snip::screens::pick},
};

use super::capture::{TEST_SHOT, save_test_shot};
use super::{App, BAR_MORPH, CAPTURE_TIMEOUT, GLIDE, REVEAL_WAIT, Reader, SHRINK_FRAMES, SHRUNK};

/// Snip's toolbar rises this far from the area as it opens (the design).
const RISE: f32 = 24.0;
/// Snip's toolbar steps aside from a dragged handle this near (the design).
const STEP_ASIDE: f32 = 12.0;

impl App {
    /// Every message, then the chat's own window brought in line with it
    /// (`sync_chat_window`).
    pub(crate) fn update(&mut self, message: Message) -> Task<Message> {
        if let Message::Lapse(at) = message {
            return self.lapse(at);
        }
        if matches!(message, Message::Tip(_) | Message::TipFade(_)) {
            return self.on_tip(message);
        }
        let mut task = self.handle(message);
        self.studio_gone();
        if self.o.is_some() && self.o.close_when_idle && self.ends_tool() {
            self.o.close_when_idle = false;
            task = Task::batch([task, self.close()]);
        }
        // A-01: the touch button is up exactly while it may show
        let video = match crate::shared::platform::windows::keeps_out() {
            true => self.grabbing, // (its windows are out of every picture)
            false => self.taking_picture(),
        };
        let busy = self.capturing.is_some() || self.o.is_some() || video;
        let touch = (self.windows)
            .sync_touch(crate::shared::config::touch_button(), self.can_hide, busy)
            .map(Message::Windows);
        let task = Task::batch([task, touch]);
        let hush = self
            .windows
            .hush(self.taking_picture(), self.o.is_some())
            .map(Message::Windows);
        Task::batch([task, hush, self.sync_chat_window(), self.tips_tick()])
    }

    /// A picture of the screen is being taken: a grab, a long capture or a video (its
    /// 3, 2, 1 included). Our messages stay off the screen meanwhile (B-12).
    fn taking_picture(&self) -> bool {
        use crate::features::snip::record::state::State;
        self.grabbing
            || self.cast.is_some()
            || self.scroll().is_some()
            || matches!(
                self.rec.state,
                State::Countdown(_)
                    | State::Recording { audio_only: false }
                    | State::Paused { audio_only: false }
            )
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        // Late answers for an overlay closed meanwhile (a panel, translate, OCR,
        // song, a frame...) are dropped: nothing of a closed opening comes back.
        if self.o.is_none() && !works_closed(&message) {
            return Task::none();
        }
        // what a failed grab's "Try again" repeats (`App::capture` keeps it)
        if let Message::Trigger(t @ (Trigger::Capture(_) | Trigger::Quick(..))) = &message {
            self.asked = Some(t.clone());
        }
        match message {
            // unsaved Studio drawings ask first (Save / Don't save / Cancel); the
            // answer sends Quit again
            Message::Trigger(Trigger::Quit) if let Some(ask) = self.windows.quit_studio() => {
                ask.map(Message::Windows)
            }
            // ... or, when it was Restart now that asked, the restart goes on
            Message::Trigger(Trigger::Quit) if self.windows.take_restart() => {
                self.restart_to_update()
            }
            Message::Trigger(Trigger::Quit) => {
                self.record_shutdown();
                save::wait_written(save::QUIT_WAIT);
                self.on_quit();
                iced::exit()
            }
            Message::Trigger(Trigger::OpenSettings) => self
                .windows
                .open(windows::Kind::Settings)
                .map(Message::Windows),
            Message::Trigger(Trigger::OpenStudio(file)) => {
                self.windows.open_studio_file(file).map(Message::Windows)
            }
            // (answered in `update`, before this)
            Message::Tip(_) | Message::TipFade(_) | Message::Lapse(_) => Task::none(),
            Message::Trigger(Trigger::OpenHelp) => self.windows.open_help().map(Message::Windows),
            Message::Trigger(Trigger::TouchButton) => self
                .windows
                .touch_set(!crate::shared::config::touch_button())
                .map(Message::Windows),
            Message::Trigger(Trigger::NoTray) => self.windows.open_main().map(Message::Windows),
            Message::Trigger(Trigger::TrayMenu(icon)) => self
                .windows
                .tray_menu(icon, self.live.is_some())
                .map(Message::Windows),
            // a tray menu row: as if it came from the tray
            Message::Windows(windows::Msg::Run(trigger)) => {
                let task = self.update(Message::Trigger(trigger));
                // A-01: a tap's place is for this run only: it started no capture (the
                // capture that did has taken it), so a later key opens by the pointer
                self.windows.take_tap();
                task
            }
            // a step double-clicked (or Enter on it): Snip opens with it, unless busy
            Message::Windows(windows::Msg::EditStep(i)) => {
                match self.capturing.is_some() || self.o.frame.is_some() {
                    true => Task::none(),
                    false => self.edit_step(i),
                }
            }
            Message::Windows(windows::Msg::StudioAct(row)) => self.studio_act(row),
            Message::Windows(windows::Msg::StudioEditText) => self.studio_edit_text(),
            Message::Windows(windows::Msg::StudioSelect(work)) => self.studio_select(work),
            Message::Windows(windows::Msg::StudioCutOut) => self.studio_cut_out(),
            Message::Windows(windows::Msg::StudioDownload) => self.studio_download(),
            Message::Windows(windows::Msg::StudioDismiss) => self.studio_dismissed(),
            Message::Windows(windows::Msg::HistoryTidied(kept, aside)) => {
                // (Settings is told what is kept: the message itself must not come back here)
                let shown = self.update(Message::Windows(windows::Msg::Settings(
                    crate::features::settings::Message::Kept(kept),
                )));
                match aside {
                    Some(aside) => Task::batch([shown, self.record_history_aside(aside)]),
                    None => shown,
                }
            }
            Message::Windows(windows::Msg::ToastAction) if self.windows.touch_undo_pending() => {
                self.windows.touch_undo().map(Message::Windows)
            }
            Message::Windows(windows::Msg::ToastAction) if self.rec_discard_pending() => {
                self.record_discard_undo()
            }
            Message::Windows(windows::Msg::ToastAction) if self.rec_saved_show_pending() => {
                self.record_saved_show()
            }
            Message::Windows(windows::Msg::ToastAction) => self.snip_undo_restore(),
            Message::RecDiscardGone(n) => self.record_discard_gone(n),
            Message::RecStart => self.record_start_cleared(),
            Message::RecRepaired(dir, recent, on) => self.record_repaired(dir, recent, on),
            Message::RecWave(file, wave) => self.record_wave(file, wave),
            // never alongside another undo: the Studio, Settings or the chat may mean it
            Message::SnipUndoKey if self.undo_key_is_taken() => Task::none(),
            Message::SnipUndoKey => self.snip_undo_restore(),
            Message::SnipUndoGone(n) => {
                if self.snip_undo.as_ref().is_some_and(|(k, _)| *k == n) {
                    self.snip_undo = None;
                }
                Task::none()
            }
            Message::Windows(windows::Msg::UpdatePill(msg)) => self.on_update_pill(msg),
            Message::Windows(windows::Msg::Record(msg)) => self.on_record_bar(msg),
            Message::Windows(windows::Msg::RecordResult(msg)) => self.on_record_result(msg),
            Message::Windows(windows::Msg::TrimPlayer(msg)) => self.on_trim_player(msg),
            Message::Windows(windows::Msg::TrimKey(id, key))
                if self.windows.trim_player_window() == Some(id) =>
            {
                self.on_trim_player(crate::features::snip::screens::trim_player::Msg::Key(key))
            }
            Message::Windows(windows::Msg::RecordTick(at)) => self.on_record_tick(at),
            Message::Trigger(Trigger::Record(row)) => self.on_record_row(row),
            Message::Windows(msg) => self.windows.update(msg).map(Message::Windows),
            // A hidden (Labs) feature does nothing, whoever asks (no shortcut or tray
            // item reaches here; this is the one place that also covers a late trigger).
            Message::Trigger(Trigger::Quick(_, qa))
                if !labs::quick_on(&config::current().labs, &qa) =>
            {
                match qa.live && !crate::features::live_translate::available() {
                    true => {
                        crate::log!("[opencircle] Live translate is not available in this version")
                    }
                    false => crate::log!("[opencircle] \"{}\" is off (Settings > Labs)", qa.action),
                }
                Task::none()
            }
            Message::Trigger(Trigger::Update(event)) => self.on_update(event),
            Message::Trigger(Trigger::RestartToUpdate) => self.restart_to_update(),
            Message::UpdateTick => self.update_tick(),
            // the rebuilt view shows the actions (nothing runs by itself)
            Message::Settled => Task::none(),
            Message::Trigger(Trigger::Quick(at, qa))
                if qa.live && qa.action == crate::features::translate::action::ACTION.id =>
            {
                self.toggle_live(at)
            }
            // the recording keys: start, or the same key again = stop and save
            Message::Trigger(Trigger::Quick(at, qa))
                if matches!(qa.action, QuickId::RecordVideo | QuickId::RecordAudio) =>
            {
                self.record_key(qa.action == QuickId::RecordAudio, at)
            }
            // the Quick button's tools, at the pointer (again: they close); never over a capture
            Message::Trigger(Trigger::Quick(_, qa)) if qa.action == QuickId::QuickButton => {
                match self.o.is_none() && self.capturing.is_none() {
                    true => self.windows.quick_tools().map(Message::Windows),
                    false => Task::none(),
                }
            }
            // Esc in another window of ours leaves Ready / 3, 2, 1 alone
            Message::RecordEscape(id)
                if self
                    .windows
                    .record_bar_window()
                    .is_some_and(|bar| bar != id) =>
            {
                Task::none()
            }
            Message::RecordEscape(_) => self.update(Message::Escape),
            // Esc in Ready or during 3, 2, 1 cancels it (nothing is saved); a pick open over it takes its
            // own Esc first. A video that was started from a pick goes one step back: the select
            // mode again, with the widget (Esc steps back ONE level)
            Message::Escape
                if (self.rec.state.is_counting() || self.rec.state.is_ready())
                    && self.capturing.is_none()
                    && self.o.is_none() =>
            {
                let from_pick = matches!(
                    self.rec.state,
                    crate::features::snip::record::state::State::Countdown(_)
                        | crate::features::snip::record::state::State::Picking
                        | crate::features::snip::record::state::State::Asking
                ) && self.rec.picked_video();
                let cancelled = self.record_esc();
                match from_pick {
                    true => {
                        Task::batch([cancelled, self.record_key(false, std::time::Instant::now())])
                    }
                    false => cancelled,
                }
            }
            // Esc while recording or paused does nothing (a pick over it still takes its Esc); it
            // closes an error card and ends a recording still waiting for the desktop
            Message::Escape
                if (self.rec.state.is_live()
                    || matches!(
                        self.rec.state,
                        crate::features::snip::record::state::State::Error(_)
                    ))
                    && self.capturing.is_none()
                    && self.o.is_none() =>
            {
                self.record_esc()
            }
            Message::Live(msg) => self.on_live(msg),
            Message::Translate(id, msg) => self.on_translate(id, msg),
            Message::ChatHome(screen) => self.chat_home(screen),
            Message::StudioTranslate(id, msg) => self.on_studio_translate(id, msg),
            Message::StudioReader(epoch, step) => self.on_studio_reader(epoch, step),
            // Wayland: a long capture going on with its overlay gone ends by its
            // pop-up, the tray or any shortcut (Done: Snip opens with the page picked)
            Message::Trigger(Trigger::LongCapture(how)) => self.cast_finish(how),
            // Wayland: "Save full screen" never ends a long capture, and can't be taken
            // during one (its pop-up would be in the picture)
            Message::Trigger(Trigger::Quick(_, qa))
                if self.cast.is_some() && quick::is_screen_save(&qa.action, qa.target) =>
            {
                crate::log!("[opencircle] save full screen: not during a long capture");
                Task::none()
            }
            Message::Trigger(Trigger::Capture(_) | Trigger::Quick(..)) if self.cast.is_some() => {
                self.cast_finish(crate::features::snip::capture::scroll::Finish::Done)
            }
            Message::Snip(pick::Msg::Progress(update)) if self.cast.is_some() => {
                self.cast_progress(update)
            }
            Message::Snip(pick::Msg::Done(stitched)) if self.cast.is_some() => {
                self.cast_done(stitched)
            }
            // "Save full screen" pressed while a screen is being grabbed (its own or another
            // capture's): it waits its turn, so every press saves a file
            Message::Trigger(Trigger::Quick(_, qa))
                if self.capturing.is_some()
                    && self.o.frame.is_none()
                    && !self.grab_snips
                    && quick::is_screen_save(&qa.action, qa.target) =>
            {
                self.saves_waiting += 1;
                Task::none()
            }
            Message::Trigger(Trigger::Capture(_) | Trigger::Quick(..))
                if self.capturing.is_some() =>
            {
                crate::log!("[opencircle] shortcut ignored: a capture is still on its way");
                Task::none()
            }
            // Snip (Alt+A, tray) over a translation: Snip the translated page
            Message::Trigger(Trigger::Quick(_, qa))
                if qa.action == "snip" && self.o.frame.is_some() && self.o.translate.is_some() =>
            {
                self.snip_here(None)
            }
            // The Studio has the keyboard: the same keys act on its picture
            Message::Trigger(Trigger::Quick(_, qa))
                if self.windows.studio_takes_quick_keys() && more::row_of(&qa).is_some() =>
            {
                match more::row_of(&qa) {
                    Some(row) => self.studio_act(row),
                    None => Task::none(),
                }
            }
            // Snip has an area: Copy text / Ask AI / Translate's own keys act on it
            // instead of starting a capture (the keys More shows)
            Message::Trigger(Trigger::Quick(_, qa)) if self.more_row_of(&qa).is_some() => {
                match self.more_row_of(&qa) {
                    Some(row) => self.run_more(row),
                    None => Task::none(),
                }
            }
            // Open but maybe behind another app (Alt+Tab, a click elsewhere): its
            // keys (Esc) went there. The shortcut brings it back in front, with
            // the keyboard, instead of nothing happening.
            Message::Trigger(Trigger::Capture(_) | Trigger::Quick(..))
                if self.o.frame.is_some() =>
            {
                crate::log!(
                    "[opencircle] shortcut while the overlay is open: brought to the front"
                );
                windows::foreground(self.overlay)
            }
            Message::Trigger(Trigger::Capture(at)) => {
                self.next = Purpose::Search;
                self.capture(at, None)
            }
            Message::Trigger(Trigger::Quick(at, qa)) => {
                self.next = Purpose::Search;
                // the live pin quick action is a snip whose pick is pinned live
                self.live_next = qa.action == crate::shared::platform::hotkey::QuickId::LivePin;
                if qa.action == "snip" || self.live_next {
                    return self.capture(at, Some(pick::Kind::for_target(qa.target)));
                }
                // the colour picker, the ruler: a snip that opens with it
                if let Some(tool) = crate::features::snip::screens::tools::for_action(&qa.action) {
                    self.tool_next = Some(tool);
                    return self.capture(at, Some(pick::Kind::Region));
                }
                match Quick::for_id(&qa.action) {
                    Some(q) => self.next = Purpose::Quick(q, qa.target),
                    None => {
                        crate::log!("unknown action {}; opening the overlay", qa.action)
                    }
                }
                self.capture(at, None)
            }
            // Cancelled or timed out meanwhile: the frame is dropped (the portal's
            // file is already deleted).
            Message::Captured(n, ..) if self.capturing != Some(n) => Task::none(),
            Message::Captured(n, at, shot) => {
                // Snip's grab had our floating windows in (`App::capture`): out
                // now (Linux), not over its overlay
                let out = match &shot {
                    Ok(s) if s.snip.is_some() => self.leave_frame(n, false),
                    _ => None,
                };
                let queued = self.save_waiting(&shot);
                let opened = self.open(at, shot);
                if self.o.is_some() {
                    self.o.capture = n; // its other monitors' frames are this one's
                }
                Task::batch([
                    out.unwrap_or_else(Task::none),
                    opened,
                    queued,
                    self.check_song_key(),
                ])
            }
            Message::SongKey => Task::none(), // remembered by `music::check_key`
            // Song search is opt-in: without a key the button opens its setup
            // (Settings > Song search) and nothing is recorded.
            Message::SongStart => self.song(self.has_song_key()),
            Message::Song(id, msg) => self.on_song(id, msg),
            Message::Chosen(n, place) if self.capturing == Some(n) => self.pre_show(place),
            Message::Chosen(..) => Task::none(),
            Message::Grabbed(n) => self.grabbed(n),
            Message::CaptureTimedOut(n) if self.capturing == Some(n) => {
                self.grabbing = false;
                crate::log!(
                    "capture failed: no screenshot after {} s; try again",
                    CAPTURE_TIMEOUT.as_secs()
                );
                // as a grab that failed (with no words of the system's): the error card
                // says so, nothing waits on
                let none = CaptureError::Failed(String::new());
                let said = self.open(Instant::now(), Err(none));
                Task::batch([said, self.grab_over(Some(n))])
            }
            // cancelled, or opened by a grab that then died or never answered: it is over
            // all the same, and messages stop waiting for it (B-12)
            Message::CaptureTimedOut(n) => {
                self.grabbing &= n != self.captures;
                Task::none()
            }
            #[cfg(target_os = "linux")]
            Message::CaptureSlow(n) => {
                if self.capturing == Some(n) {
                    crate::shared::platform::sys::shell::leave_overview();
                }
                Task::none()
            }
            Message::Escape if self.capturing.is_some() => {
                self.record_next = false;
                self.saves_waiting = 0;
                self.unshow();
                crate::log!("[opencircle] capture cancelled");
                self.capturing = None;
                self.next = Purpose::Search;
                self.grab_over(None)
            }
            Message::Overlay(event) => self.on_overlay(event),
            Message::Screen(n, place, frame) => self.add_screen(n, place, frame),
            Message::ScreenEvent(window, event) => self.on_screen_event(window, event),
            Message::PointerOn(window) => {
                self.pointer_on(window, Instant::now());
                Task::none()
            }
            // an unpinned chat (C2) with no overlay is a normal window: Esc closes it
            Message::Escape if self.o.is_none() => {
                self.release_unpinned_chat();
                Task::none()
            }
            // the right-click menu's Esc closes it, not the overlay
            Message::Escape | Message::EscapeTaken if self.close_context() => Task::none(),
            // Esc in the middle of a drag cancels the drag: back to the select mode, the widget
            // shown, nothing selected (one level back, never the close)
            Message::Escape
                if self.o.edit.is_none()
                    && matches!(&self.o.purpose, Purpose::Snip(s) if s.pressing()) =>
            {
                if let Purpose::Snip(s) = &mut self.o.purpose {
                    s.cancel_press();
                }
                self.o.selection = None;
                self.on_overlay(crate::features::circle::screens::overlay::Event::Cancel)
            }
            // Esc on the capture widget after a mode was chosen: back to the plain select mode
            // (the widget stays; the next Esc steps back further)
            Message::Escape
                if self.pick_switch_on()
                    && self.capturing.is_none()
                    && matches!(&self.o.purpose, Purpose::Snip(s) if s.chosen) =>
            {
                if let Purpose::Snip(s) = &mut self.o.purpose {
                    s.unchoose();
                }
                Task::none()
            }
            // Esc on the capture widget (nothing picked): back to the main bar it came from, or
            // cancel (an open menu took its Esc above)
            Message::Escape if self.pick_switch_on() && self.capturing.is_none() => {
                self.snip_back()
            }
            Message::ContextMenu(msg) => self.on_context_menu(msg),
            // the quiet x is Esc (the card, the menu, the picker, the translation ... first)
            Message::BarClose => self.update(Message::Escape),
            // translate's open language list: Esc closes the list (a second, translate)
            Message::Escape | Message::EscapeTaken
                if (self.o.translate.as_ref()).is_some_and(|(_, s)| s.picker_open()) =>
            {
                if let Some((_, s)) = self.o.translate.as_mut() {
                    s.close_picker();
                }
                Task::none()
            }
            // long capture's Esc is its Cancel: back to the picked area
            Message::Escape if self.scroll().is_some() => self.on_snip(pick::Msg::Finish(
                crate::features::snip::screens::long_capture::Finish::Cancel,
            )),
            // a screen tool's closes it (back to the picked area, if it came from there)
            Message::Escape if self.tool().is_some() => {
                self.on_tool(crate::features::snip::screens::tools::Msg::Close)
            }
            // The editor has its own Esc (finish typing, close the picker, back).
            Message::Escape if self.o.edit.as_ref().is_some_and(SnipToolbar::is_open) => {
                Task::none()
            }
            Message::Escape if crate::shared::platform::sys::test_hook(TEST_SHOT).is_some() => {
                self.test_shot()
            }
            // The editor's Esc went back to the bar: the same key's Escape
            // (it may come after) doesn't close the overlay too.
            Message::Escape if self.o.esc_back => {
                self.o.esc_back = false;
                Task::none()
            }
            // the capture widget's Esc is its Back (the main bar, when it came from there)
            Message::Escape if self.pick_switch_on() => self.snip_back(),
            Message::Escape => self.cancel_snip(),
            Message::EscapeTaken
                if self.o.edit.is_some()
                    || self.o.esc_back
                    || self.capturing.is_some()
                    || self.scroll().is_some()
                    || self.tool().is_some() =>
            {
                self.update(Message::Escape)
            }
            // A field took it: it was that field's Esc (a second one closes).
            Message::EscapeTaken => Task::none(),
            Message::Field(keys::Keyed::Left) => {
                self.o.bar_focus = None;
                Task::none()
            }
            // (a click put the focus in the bar's field: Tab goes on from there)
            Message::Field(keys::Keyed::Focus) => {
                self.o.bar_focus = Some(bar::Stop::Field);
                Task::none()
            }
            Message::Field(keys::Keyed::Copy) => self.on_overlay(overlay::Event::Key {
                letter: 'c',
                ctrl: true,
            }),
            Message::Annotate(msg) => self.on_snip_toolbar(msg),
            Message::SnipPasted(clip, at) => {
                if let Some(edit) = &mut self.o.edit {
                    edit.annotator.paste_picture_or_text(clip, at);
                }
                Task::none()
            }
            Message::Snip(msg) => self.on_snip(msg),
            Message::Confirm(place, result) => self.toast_for(place, result),
            // a "Save full screen" written meanwhile: its pill never draws in, or closes,
            // an overlay opened since
            Message::Saved(place, result) => self.toast_beside(place, result),
            Message::ThenClose(Some(pill)) => self.toast_then_close(pill),
            Message::ThenClose(None) => self.close(),
            Message::SearchOpened(opened) => self.on_search_opened(opened),
            Message::TextRead(copied) if self.o.toast.is_some() => {
                self.o.toast = Some(match copied {
                    Ok(()) => Said(S::pill_text_copied),
                    Err(e) => {
                        crate::log!("copy text failed: {e}");
                        Said(S::pill_no_text_copied)
                    }
                });
                Self::hold_then_close()
            }
            Message::TextRead(_) => Task::none(), // closed meanwhile
            Message::MoreRead(opening, id, read) => self.on_more_read(opening, id, read),
            Message::Scanned(area, scan) => {
                if self.o.selection.map(|s| s.area) == Some(area) {
                    self.o.scan = Some(scan);
                }
                Task::none()
            }
            Message::Qr(act) => self.on_qr(act),
            Message::OpenEntity(entity) => self.open_entity(entity),
            Message::ToastDone if self.o.toast.is_some() || self.o.result.is_some() => {
                self.end_snip()
            }
            Message::ToastDone => Task::none(),
            Message::AiChat(id, msg) => self.on_ai_chat(id, msg),
            Message::ChatMoved(id, at) => self.chat_moved(id, at),
            Message::ChatFile(window, msg) => {
                let over = self.chat_win.as_ref().is_some_and(|w| w.id == window);
                match self.chat_shown().map(|(id, _)| id).filter(|_| over) {
                    Some(id) => self.on_ai_chat(id, msg),
                    None => Task::none(),
                }
            }
            Message::ChatSettle(moves) => self.chat_settle(moves),
            Message::ChatHandedOver => self.close(),
            Message::ChatDocked(moves, k) => self.chat_docked(moves, k, &monitor::places()),
            Message::ChatResizedOn(id, p) => self.chat_resized(id, p),
            Message::ChatResizeEnd => {
                self.chat_resize = None;
                Task::none()
            }
            Message::ChatFrame(now) => {
                if let Some(chat) = &mut self.chat {
                    chat.panel.tick(now);
                }
                self.chat_glide(now)
            }
            Message::Run(action) => self.run(action),
            Message::Tapped(what, read) => self.on_tapped(what, read),
            Message::SelectText => self.select_text(),
            Message::TextLines(area, read) => {
                self.on_text_lines(area, read);
                Task::none()
            }
            Message::BarGrab => {
                let at = self.bar_at();
                self.o.bar_drag = Some((None, at));
                if let Some(edit) = &mut self.o.edit {
                    edit.annotator.held = true; // lifted while it follows the pointer
                    self.o.bar_was = Some(self.o.bar_left);
                }
                (self.o.bar_now, self.o.bar_glide, self.o.bar_eased) = (Some(at), None, None);
                self.frame_times.borrow_mut().clear();
                Task::none()
            }
            // While held its target follows the pointer (kept on screen); the
            // frames ease it there (`Frame`), never a jump per mouse event.
            Message::BarMovedOn(window, p) => {
                let p = self.start_px(window, p);
                self.update(Message::BarMoved(p))
            }
            Message::BarMoved(p) => {
                if let Some((last, at)) = self.o.bar_drag {
                    // where the pointer holds it; `bar_target` keeps it whole
                    // on the screen holding most of it
                    let at = last.map_or(at, |from| at + (p - from));
                    if self.o.edit.is_none() {
                        let held = Rectangle::new(at, self.dock_size());
                        self.o.bar_on = self.screen_holding(held);
                    }
                    self.o.bar_drag = Some((Some(p), at));
                }
                Task::none()
            }
            // Let go: it glides to the nearest spot, remembered.
            // (where it is held: whole on one screen, `bar_target`)
            Message::BarReleased => {
                let held = self.o.bar_drag.is_some().then(|| self.bar_target());
                self.o.bar_drag = None;
                match held {
                    // the capture widget stays where it is dropped, and the nearest spot is
                    // remembered for the main bar (one remembered spot)
                    Some(at) if self.pick_switch_on() => {
                        self.o.bar_left = Some(at);
                        self.dock_bar(at);
                        self.o.bar_eased = None;
                        self.remember_bar()
                    }
                    // Snip's toolbar stays where it is dropped (this area only)
                    Some(at) if self.o.edit.as_ref().is_some_and(|e| e.annotator.movable) => {
                        self.o.bar_left = Some(at);
                        self.o.bar_was = None;
                        if let Some(edit) = &mut self.o.edit {
                            edit.annotator.held = false;
                        }
                        self.o.bar_eased = None;
                        self.log_frames("toolbar drag");
                        Task::none()
                    }
                    Some(at) => {
                        self.dock_bar(at);
                        crate::log!("[opencircle] bar docked: {:?}", self.o.bar_anchor);
                        self.log_frames("bar drag");
                        self.o.bar_eased = None; // the glide goes on from where it is drawn
                        self.remember_bar()
                    }
                    None => Task::none(),
                }
            }
            Message::CardMovedOn(window, p) => {
                let p = self.start_px(window, p);
                self.update(Message::CardMoved(p))
            }
            Message::CardMoved(p) => {
                if let Some((how, last)) = self.o.chat_drag {
                    if let (true, card::Drag::Resize) = (self.o.chat_docks, how) {
                        // (in the docked screen's own px) from where it started, on
                        // whole px: only the inner edge moves, the outer one stays put
                        let (screen, _, origin, k) = self.chat_room();
                        let (from, start) = match self.o.chat_sized {
                            Some(started) => started,
                            None => {
                                let r = self.chat_rect();
                                let local = Rectangle::new(
                                    Point::ORIGIN + (r.position() - origin) * k,
                                    r.size() * k,
                                );
                                *self.o.chat_sized.insert((p, local))
                            }
                        };
                        let by = (p - from) * k;
                        let by = Vector::new(by.x.round(), by.y.round());
                        self.chat_width = Some(card::drag(start, how, by, screen).width);
                    } else if let (Some(from), true) = (last, self.o.chat_docks) {
                        self.o.chat_off += p - from;
                        self.o.chat_glide = None;
                    } else if let Some(from) = last {
                        let at = self.chat_card_at();
                        self.card = Some(card::drag(at, how, p - from, self.o.screen));
                    }
                    self.o.chat_drag = Some((how, Some(p)));
                }
                Task::none()
            }
            // Let go: the card stays where the user put it, until the overlay closes.
            Message::CardReleased => {
                // let go: back to scale 1 and the plain edge
                if let Some((_, p)) = &mut self.o.ai_chat {
                    p.held = false;
                }
                if let Some(chat) = &mut self.chat {
                    chat.panel.held = false;
                }
                self.o.chat_sized = None;
                match self.o.chat_drag.take() {
                    Some((card::Drag::Move, _)) if self.o.chat_docks => {
                        self.dock_chat(Instant::now());
                        self.log_frames("chat drag");
                    }
                    Some((card::Drag::Move, _)) => self.log_frames("card drag"),
                    Some((card::Drag::Resize, _)) => self.log_frames("card resize"),
                    None => {}
                }
                Task::none()
            }
            Message::AskInput(text) => {
                self.o.ask = text;
                Task::none()
            }
            // The AI field (the new design): Enter, its logo or its "AI ↵" badge.
            // A question asks about the selection (before one: the whole
            // screen); an empty field opens Ask AI with its presets.
            Message::IncludeScreen => {
                self.o.include = !self.o.include;
                Task::none()
            }
            Message::AskSubmit | Message::AskButton => {
                let question = std::mem::take(&mut self.o.ask);
                let question = (!question.trim().is_empty()).then_some(question);
                match self.stacked().or_else(|| self.whole()) {
                    Some(crop) => self.open_chat(crop, question),
                    None => Task::none(),
                }
            }
            Message::Pill(pill) => {
                self.o.pill = pill;
                self.on_pill(pill)
            }
            // Live translate runs over the live screen: the frozen one goes.
            Message::LiveToggle => {
                let closing = self.close();
                closing.chain(self.toggle_live(Instant::now()))
            }
            // the bar's Snip with nothing selected: Snip's pick step
            Message::EditScreen => self.snip_here(None),
            Message::TranslateScreen => {
                self.o.others.clear();
                self.o.word = None;
                self.select(Rectangle::with_size(self.o.screen));
                self.start_translate()
            }
            // the other monitors' windows once the opening is over
            Message::Frame(now) if !self.o.waiting.is_empty() && self.appeared() >= 1.0 => {
                let shown = self.show_waiting();
                Task::batch([shown, self.update(Message::Frame(now))])
            }
            Message::Frame(now) => {
                self.o.esc_back = false;
                // Snip: the windows' controls are read once the frame is up.
                if self.first_draw.get().is_none()
                    && let Purpose::Snip(snip) = &mut self.o.purpose
                {
                    snip.start_reading();
                }
                // Shown fully clear: once its first full frame is up (or after
                // REVEAL_WAIT), the window fades in and the opening's clock starts.
                let mut revealed = Task::none();
                if let Some(since) = self.o.reveal {
                    if self.first_draw.get().is_some()
                        && now.saturating_duration_since(since) < REVEAL_WAIT
                    {
                        return Task::none();
                    }
                    self.o.reveal = None;
                    self.o.appear = None;
                    self.frame_times.borrow_mut().clear();
                    let fade = windows::fade(self.overlay, true, windows::POPUP, true);
                    revealed = Task::batch([self.relevel(), fade.chain(self.unfloat_chat())]);
                }
                // a new result card grows open from its first frame
                self.o.chat_open = match (&self.o.ai_chat, self.o.chat_open) {
                    (Some((id, _)), Some((was, shown, _))) if *id == was => {
                        Some((was, shown, shown.at(now)))
                    }
                    (Some((id, _)), _) => {
                        let shown = motion::Shown::opening(motion::WIDGET, now);
                        Some((*id, shown, shown.at(now)))
                    }
                    (None, _) => None,
                };
                // the chat's logo spinner turning while the AI has not answered
                if let Some((_, panel)) = &mut self.o.ai_chat {
                    panel.tick(now);
                }
                self.tick_text(now);
                self.step_zoom(now);
                if let Some(chat) = &mut self.chat {
                    chat.panel.tick(now);
                }
                self.o.glow.tick(now);
                if let Some(edit) = &mut self.o.edit {
                    edit.tick(now);
                }
                // the chat card docking where it was let go
                if let Some((began, from, _)) = self.o.chat_glide {
                    let t = motion::progress(began, now, motion::DOCK, motion::Curve::Standard);
                    self.o.chat_glide = (t < 1.0).then_some((began, from, t));
                }
                let opening = self.appearing() || self.o.appear.is_none();
                let gliding = self.o.bar_glide.is_some();
                // every motion by the clock since it began (`motion`)
                self.o.appear = match self.o.appear {
                    Some((start, t)) if t < 1.0 => {
                        Some((start, motion::done(start, now, overlay::APPEAR)))
                    }
                    None => Some((now, motion::done(now, now, overlay::APPEAR))),
                    done => done,
                };
                // whatever else now stands at the bar's spot arrives there
                let dock = self.docked();
                if self.changes_dock() {
                    // (at its own place, not gliding there from the other's)
                    (self.o.bar_now, self.o.bar_glide) = (None, None);
                }
                self.o.arrived = Some(match self.o.arrived {
                    Some((d, at, t)) if d == dock && t >= 1.0 => (d, at, t),
                    Some((d, at, _)) if d == dock => (d, at, motion::done(at, now, motion::ARRIVE)),
                    Some(_) if !self.appearing() && dock.is_some() => {
                        (dock, now, motion::done(now, now, motion::ARRIVE))
                    }
                    _ => (dock, now, 1.0), // (it slides in with the opening)
                });
                let (target, was) = (self.swap_target(), self.o.swap);
                // to the toolbar (enter) or back to the bar (exit), from where it is
                self.o.swap_at = match self.o.swap_at {
                    Some(m @ (_, _, to)) if to == target => Some(m),
                    _ if self.o.swap == target => None,
                    _ => Some((now, self.o.swap, target)),
                };
                if let Some((began, from, to)) = self.o.swap_at {
                    let length = BAR_MORPH; // the design: the same rise both ways
                    let t = match self.o.purpose {
                        Purpose::Search => motion::done(began, now, length),
                        _ => 1.0, // Snip has no bar to turn into the toolbar
                    };
                    self.o.swap = from + (to - from) * t;
                    if t >= 1.0 {
                        self.o.swap_at = None;
                    }
                }
                if self.o.bar_drag.is_some() {
                    let to = self.bar_target();
                    let since = self.o.bar_eased.map_or(motion::FRAME, |t| now - t);
                    // onto another screen: there at once (a glide would cross the bezel)
                    let was = Rectangle::new(self.bar_at(), self.dock_size());
                    let at =
                        match self.o.edit.is_none() && self.screen_holding(was) != self.o.bar_on {
                            true => to,
                            false => bar::follow(self.bar_at(), to, since),
                        };
                    // caught up, the frames stop: the next move starts a fresh beat
                    self.o.bar_eased = (at != to).then_some(now);
                    self.o.bar_now = Some(at);
                } else {
                    let to = self.bar_target();
                    // Snip's toolbar: while the area is moved or resized it
                    // stays where it is (no glide per move: the 0.1.3 frame
                    // budget; the design: no jitter), unless the dragged
                    // handle comes within 12 px of it: then it jumps clear;
                    // let go, it glides to its dock (OPEN, expo-out). It rises
                    // `RISE` px from the area on the pick.
                    let snip = self.o.edit.as_ref().filter(|e| e.annotator.movable);
                    let held = snip.is_some_and(|e| e.annotator.area_held());
                    let size = self.dock_size();
                    let near = |at: Point| {
                        let handle = snip.and_then(|e| {
                            let p = e.annotator.area_handle()?;
                            Some(p + (e.canvas_rect().position() - Point::ORIGIN))
                        });
                        let bar = Rectangle::new(at, size).expand(STEP_ASIDE);
                        handle.is_some_and(|p| bar.contains(p))
                    };
                    let (length, curve) = match snip {
                        Some(_) => (motion::OPEN, motion::Curve::Out),
                        None => (GLIDE, motion::Curve::Standard),
                    };
                    self.o.bar_now = Some(match (self.o.bar_now, self.o.bar_glide) {
                        (Some(at), _) if held && !near(at) => at,
                        _ if held => to,
                        (None, _) if snip.is_some() && !motion::reduced() => {
                            let area = snip.map(SnipToolbar::canvas_rect).unwrap_or_default();
                            let rise = if to.y >= area.y { -RISE } else { RISE };
                            let from = to + Vector::new(0.0, rise);
                            self.o.bar_glide = Some((now, from, to));
                            from
                        }
                        // turning into the toolbar (or back): it stays on its spot
                        _ if self.o.swap != was => to,
                        (Some(at), _) if at == to => to,
                        // on its way there already
                        (Some(_), Some((began, from, end))) if end == to => {
                            let t = motion::progress(began, now, length, curve);
                            from + (to - from) * t
                        }
                        // a new place: it glides there from where it is
                        (Some(at), _) => {
                            self.o.bar_glide = Some((now, at, to));
                            at
                        }
                        (None, _) => to,
                    });
                    if self.o.bar_now == Some(to) {
                        self.o.bar_glide = None;
                    }
                }
                // Snip's toolbar where no side clears the Steps strip (a wide one at XL): it
                // stays reachable, the strip steps aside while they overlap (W-G)
                let over = self.snip_dock().is_some_and(|_| {
                    let bar = Rectangle::new(self.bar_at(), self.dock_size());
                    (self.windows.steps_place()).is_some_and(|p| {
                        bar.intersects(&crate::app::monitors::area_of(self.o.place(), p))
                    })
                });
                revealed = Task::batch([
                    revealed,
                    self.windows.cover_strip(over).map(Message::Windows),
                ]);
                // The glide's own frames: none from before it (the idle time
                // since the last one, e.g. between keyboard nudges, is no frame).
                match (gliding, self.o.bar_glide.is_some()) {
                    (false, true) if !opening => self.frame_times.borrow_mut().clear(),
                    (true, false) if !opening => self.log_frames("bar glide"),
                    _ => {}
                }
                if !opening || self.appearing() {
                    return revealed;
                }
                // The opening animation is over: its frame times to the log
                // (the VM's budget), then the text reader's helper starts.
                self.log_frames("opening animation");
                Task::batch([revealed, self.warm()])
            }
            Message::ScreenText(opening, band, read)
                if opening == self.opening && self.o.frame.is_some() =>
            {
                self.o.reading = None;
                match read {
                    Ok(lines) => {
                        let system = self.o.text_by == Some(text_reading::Source::System);
                        let source = self.o.text_by.unwrap_or(text_reading::Source::Helper);
                        let screen = self.o.screen;
                        // (Windows OCR's closer read replaces its quick one)
                        let first = self.o.screen_text.add_read(source, band, lines, screen);
                        // (#169: the first lines under the pointer, and all of
                        // them: the VM's timings; Windows: the second reader's
                        // last band is the end, if one reads)
                        let whole = self.o.screen_text.is_whole(self.o.screen.height);
                        if first {
                            self.log_mark("[opencircle] first lines under the pointer");
                        }
                        let other = system && text_reading::reads_other_scripts();
                        if whole && !other && (first || !system) {
                            self.log_mark("[opencircle] screen text ready");
                        }
                        let done = self.more_text();
                        let released = self.release_held();
                        let other = self.read_other_scripts();
                        Task::batch([done, released, self.read_more(), other])
                    }
                    // Windows OCR couldn't (no recognizer, #63): the helper reads
                    Err(e) if self.o.text_by == Some(text_reading::Source::System) => {
                        crate::log!("[opencircle] Windows OCR didn't read the screen: {e}");
                        self.o.text_by = Some(text_reading::Source::Helper);
                        self.note_reader();
                        let released = self.release_held();
                        Task::batch([released, self.warm(), self.read_more()])
                    }
                    // (the next press tries again; the helper backs off by itself)
                    Err(e) => {
                        crate::log!("[opencircle] reading the screen's text failed: {e}");
                        self.release_held()
                    }
                }
            }
            Message::ScreenText(..) => Task::none(), // closed or opened again meanwhile
            Message::ScreenOther(opening, band, read)
                if opening == self.opening && self.o.frame.is_some() =>
            {
                self.o.other_reading = None;
                match read {
                    Ok(lines) => {
                        if !lines.is_empty() {
                            crate::log!(
                                "[opencircle] the second reader added {} lines",
                                lines.len()
                            );
                        }
                        let screen = self.o.screen;
                        self.o.screen_text.add_extra(band, lines, screen);
                        let done = self.more_text();
                        Task::batch([done, self.read_other_scripts()])
                    }
                    Err(e) => {
                        crate::log!("[opencircle] the second reader didn't read: {e}");
                        self.o.other_read = true; // (the next opening tries again)
                        Task::none()
                    }
                }
            }
            Message::ScreenOther(..) => Task::none(),
            Message::ScreenFound(opening, found) if opening == self.opening => {
                self.o.screen_text.set_found(found);
                Task::none()
            }
            Message::ScreenFound(..) => Task::none(),
            // the second reader read all it had to at once: no more bands
            Message::ScreenOtherDone(opening) if opening == self.opening => {
                let screen = self.o.screen;
                self.o
                    .screen_text
                    .add_extra(Rectangle::with_size(screen), Vec::new(), screen);
                Task::none()
            }
            Message::ScreenOtherDone(_) => Task::none(),
            Message::ScreenNoise(opening, n) if opening == self.opening => {
                self.note_noise(n);
                Task::none()
            }
            Message::ScreenNoise(..) => Task::none(),
            Message::ScreenLines(opening, window, read)
                if opening == self.opening && self.o.frame.is_some() =>
            {
                self.on_screen_lines(window, read)
            }
            Message::ScreenLines(..) => Task::none(),
            // Off Windows (no Windows OCR, #62) the whole screen is read now,
            // gently, band by band from the pointer out: the I-beam shows over
            // text before any press, as it does on Windows.
            Message::Warmed(opening) if opening == self.opening && !cfg!(windows) => {
                self.o.text_used = true;
                self.read_more()
            }
            Message::Warmed(_) => Task::none(),
            // Only on this click: nothing is downloaded without it.
            Message::ReaderDownload if self.o.frame.is_some() => {
                self.o.reader = Reader::Downloading(0.0);
                if cfg!(test) {
                    return Task::none(); // never the network
                }
                // ponytail: closed mid-download, the download goes on unseen; a
                // click on the next opening's note starts a second one (the
                // checksums catch a clash). Share one download if that shows up.
                let opening = self.opening;
                let rec = self.o.script_reader;
                background(move |tx| {
                    crate::features::text_reading::app::text::download_steps(rec, |step| {
                        let _ = tx.unbounded_send(step);
                    });
                })
                .map(move |step| Message::Reader(opening, step))
            }
            Message::Reader(opening, step) if opening == self.opening && self.o.frame.is_some() => {
                match step {
                    Ok(text::Progress::Download(done)) => self.o.reader = Reader::Downloading(done),
                    Ok(text::Progress::Reading) => {
                        (self.o.ocr_ready, self.o.reader) = (text::models_present(), Reader::Idle);
                        // the reader for the script found: it reads at once (sheet b8)
                        if self.o.script_reader.take().is_some() {
                            return self.read_again();
                        }
                        self.note_reader();
                        // Copy text was waiting for the models: now copy.
                        if std::mem::take(&mut self.o.copy_after) {
                            if self.more_editing() {
                                return self.more_after_download();
                            }
                            return self.run_quick(Quick::CopyText);
                        }
                        return self.warm();
                    }
                    Err(e) => self.o.reader = Reader::Failed(e),
                }
                Task::none()
            }
            Message::ReaderDismiss => {
                self.o.copy_after = false;
                self.o.script_reader = None;
                self.o.reader = Reader::Idle;
                Task::none()
            }
            Message::ReaderDownload | Message::Reader(..) => Task::none(),
            // Leave full-screen while still shown (on Windows, leaving it while hidden
            // restores a placement saved while visible: shows it again), then shrink.
            // open() resizes it back before showing.
            Message::Drawn if self.hiding == Hiding::Empty => {
                self.hiding = Hiding::Shrinking(0);
                window::set_mode(self.overlay, Mode::Windowed).chain(
                    crate::shared::platform::monitor::resize(self.overlay, Size::new(1.0, 1.0)),
                )
            }
            Message::Resized(size)
                if matches!(self.hiding, Hiding::Shrinking(_))
                    && size.width.max(size.height) < SHRUNK =>
            {
                self.hiding = Hiding::Shrunk;
                Task::none()
            }
            Message::Drawn
                if matches!(
                    self.hiding,
                    Hiding::Shrunk | Hiding::Shrinking(SHRINK_FRAMES..)
                ) =>
            {
                self.hiding = Hiding::No;
                // Panel threads (PNG, HTTP, OCR I/O) leave freed memory in their
                // own malloc arenas; give it back to the OS while idle.
                crate::shared::platform::sys::mem::trim_heap();
                window::set_mode(self.overlay, Mode::Hidden)
            }
            Message::Drawn => {
                if let Hiding::Shrinking(frames) = &mut self.hiding {
                    *frames += 1;
                }
                Task::none()
            }
            Message::Resized(_) => Task::none(),
            Message::TestShot(shot) => {
                save_test_shot(&shot);
                self.close()
            }
        }
    }
}

/// The messages that mean something while no overlay is open (a trigger, a
/// capture's answer, the other windows, live translate, the hide steps, a
/// Copy / Save pill, a snip timer's shot); every other one needs the opening.
pub(crate) fn works_closed(message: &Message) -> bool {
    #[cfg(target_os = "linux")]
    if matches!(message, Message::CaptureSlow(_)) {
        return true; // the overlay isn't open yet
    }
    matches!(
        message,
        Message::Trigger(_)
            | Message::Captured(..)
            | Message::Grabbed(_)
            | Message::Chosen(..)
            | Message::CaptureTimedOut(_)
            | Message::Escape
            | Message::RecordEscape(_)
            | Message::EscapeTaken
            | Message::AiChat(..)
            | Message::ChatMoved(..)
            | Message::ChatFile(..)
            | Message::ChatSettle(_)
            | Message::ChatHandedOver
            | Message::ChatDocked(..)
            | Message::ChatResizedOn(..)
            | Message::ChatResizeEnd
            | Message::CardMovedOn(..)
            | Message::ChatFrame(_)
            | Message::Windows(_)
            | Message::SnipUndoKey
            | Message::SnipUndoGone(_)
            | Message::RecDiscardGone(_)
            | Message::RecStart
            | Message::RecRepaired(..)
            | Message::RecWave(..)
            | Message::StudioTranslate(..)
            | Message::ChatHome(_)
            | Message::StudioReader(..)
            | Message::Live(_)
            | Message::Drawn
            | Message::Resized(_)
            | Message::Confirm(..)
            | Message::Saved(..)
            | Message::SongKey
            | Message::UpdateTick
            | Message::TestShot(_)
            | Message::Snip(pick::Msg::Shoot(_) | pick::Msg::Done(_) | pick::Msg::Progress(_))
    )
}

/// The capture's "slow" mark comes while no overlay is open yet: it must not be
/// dropped as a late answer, or the overview never leaves for the desktop's dialog.
#[cfg(all(test, target_os = "linux"))]
#[test]
fn a_slow_capture_is_handled_before_the_overlay_opens() {
    assert!(works_closed(&Message::CaptureSlow(1)));
}
