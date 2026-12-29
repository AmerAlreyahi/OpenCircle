//! OpenCircle Studio's window (`features::snip::screens::studio`): one at a time;
//! opening again brings it forward and opens the picture in it. What its
//! state asks for (a file, the clipboard, Save / Copy, the config) runs here.
use iced::{Task, keyboard, window};

use super::{Kind, Msg, TOAST_MS, Windows, chrome};
use crate::app::background::background;
use crate::features::circle::actions::{Action, Run, copy, save};
use crate::features::snip::export;
use crate::features::snip::screens::steps::Step;
use crate::features::snip::screens::studio::{self, Outcome, Picture, Studio};
use crate::shared::app_language::{S, fmt};
use crate::shared::picture::Crop;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What a walkthrough's encoder tells the window.
#[derive(Debug, Clone)]
pub enum Walked {
    Progress(usize, usize),
    /// Done: what it wrote, or why not; `None`: cancelled.
    End(Option<Result<std::path::PathBuf, String>>),
}

impl Windows {
    /// A frame encoded, or the end: the sheet's progress, then the pill.
    pub(super) fn on_walked(&mut self, walked: Walked) -> Task<Msg> {
        match walked {
            Walked::Progress(done, total) => self.on_studio(studio::Msg::WalkProgress(done, total)),
            Walked::End(done) => {
                self.walk_cancel = None;
                let closes = matches!(done, Some(Ok(_)));
                let ended = self.on_studio(studio::Msg::WalkEnded(closes));
                match done {
                    Some(done) => Task::batch([ended, Task::done(Msg::StudioExported(done))]),
                    None => ended,
                }
            }
        }
    }

    /// Opens the Studio (empty, or on `picture`), or brings the open one forward
    /// and opens `picture` there (unsaved drawings ask first).
    pub fn open_studio(&mut self, picture: Option<Picture>) -> Task<Msg> {
        self.open_studio_with(picture, true)
    }

    /// Reads the `i`th step's picture into the Studio (a click on the sidebar's step).
    fn read_step(&self, i: usize) -> Task<Msg> {
        let Some(step) = self
            .steps
            .as_ref()
            .and_then(|(_, s)| s.steps().get(i).cloned())
        else {
            return Task::none();
        };
        background(move |tx| {
            let _ = tx.unbounded_send(step.crop().ok_or_else(|| crate::t!(st_unreadable).into()));
        })
        .map(Msg::StudioRead)
    }

    /// `first_step`: a Studio that opens empty beside waiting steps shows the first one.
    fn open_studio_with(&mut self, picture: Option<Picture>, first_step: bool) -> Task<Msg> {
        if let Some((id, s)) = &mut self.studio {
            let id = *id;
            let scroll = match picture {
                Some(picture) => {
                    s.open(picture);
                    s.take_scroll().map_or_else(Task::none, |to| {
                        iced::widget::operation::scroll_to(studio::CANVAS, to)
                    })
                }
                None => Task::none(),
            };
            return Task::batch([
                window::minimize(id, false).chain(window::gain_focus(id)),
                scroll,
            ]);
        }
        crate::log!("[opencircle] opening OpenCircle Studio");
        #[cfg(target_os = "linux")]
        crate::shared::platform::sys::shell::leave_overview();
        super::activate_next();
        let fit = super::studio_fit();
        let (id, open) = super::normal_at(Kind::Studio, fit);
        let mut s = Studio::new(crate::shared::config::current().snip.studio);
        if let Some(f) = &fit {
            s.set_window_size(f.fit.size);
        }
        s.set_browser(crate::features::ask_ai::app::ai_chat::hands_off());
        s.steps_at_open(
            self.steps
                .as_ref()
                .map_or(0, |(_, strip)| strip.steps().len()),
        );
        let n = self.steps.as_ref().map_or(0, |(_, s)| s.steps().len());
        let first = first_step_to_open(picture.is_some(), first_step, n);
        if let Some(i) = first {
            s.mark_step(i);
        }
        let first = first.map(|i| self.read_step(i));
        if let Some(picture) = picture {
            s.open(picture);
            let _ = s.take_scroll();
        }
        s.set_recordings(crate::shared::history::recent::has_recordings());
        self.studio = Some((id, s));
        let strip = self.strip_yields_to_studio();
        self.chrome.insert(id, Default::default());
        let to = |m: studio::Msg| Msg::Studio(m);
        let scale = window::scale_factor(id).map(move |f| to(studio::Msg::Scale(f)));
        let rescaled = window::scale_factor(id).map(move |f| Msg::Rescaled(id, f));
        let size = window::size(id).map(move |s| to(studio::Msg::Resized(s)));
        // the list and each file's size and age: read once, off the UI thread
        let recent = background(|tx| {
            let list = crate::shared::history::recent::load();
            let info: Vec<String> = list.iter().map(|(p, _)| studio::recent_line(p)).collect();
            let _ = tx.unbounded_send((list, info));
        })
        .map(move |(r, info)| to(studio::Msg::Recent(r, info)));
        // the exact physical spot (Windows / X11); Wayland: the compositor places it
        let placed = fit.and_then(|f| f.place).map_or_else(Task::none, |p| {
            crate::shared::platform::monitor::place_window(id, p)
        });
        Task::batch([
            open.discard()
                .chain(placed)
                .chain(window::gain_focus(id))
                .chain(scale)
                .chain(rescaled),
            size,
            recent,
            strip,
            first.unwrap_or_else(Task::none),
        ])
    }

    /// The tray's Studio or `opencircle studio [file]`: the Studio, then the file read into it.
    pub fn open_studio_file(&mut self, file: Option<std::path::PathBuf>) -> Task<Msg> {
        let open = self.open_studio_with(None, file.is_none());
        let Some(path) = file else {
            return open;
        };
        if let Some((_, s)) = &mut self.studio {
            s.next_name(&path);
        }
        let read = background(move |tx| {
            let _ = tx.unbounded_send(read_picture(&path));
        })
        .map(Msg::StudioRead);
        Task::batch([open, read])
    }

    /// Unsaved drawings in the Studio (an update or a quit must not drop them).
    pub fn studio_dirty(&self) -> bool {
        self.studio.as_ref().is_some_and(|(_, s)| s.dirty())
    }

    /// The app is quitting: with unsaved drawings the Studio comes forward and
    /// asks (the same question as its close); `None` = nothing to ask, go.
    pub fn quit_studio(&mut self) -> Option<Task<Msg>> {
        let (id, s) = self.studio.as_mut().filter(|(_, s)| s.dirty())?;
        let id = *id;
        s.quit_requested();
        Some(window::minimize(id, false).chain(window::gain_focus(id)))
    }

    /// Restart now with unsaved drawings: the Studio asks the same question as for a quit
    /// and the restart waits for the answer (`take_restart`); `None` = nothing to ask.
    pub fn restart_studio(&mut self) -> Option<Task<Msg>> {
        let ask = self.quit_studio()?;
        self.restart_after_asking = true;
        Some(ask)
    }

    /// The Studio's question is answered (it sent Quit): was it a Restart now's?
    pub fn take_restart(&mut self) -> bool {
        std::mem::take(&mut self.restart_after_asking)
    }

    /// The Studio's window (for asking its monitor).
    pub fn studio_id(&self) -> Option<window::Id> {
        self.studio_window()
    }

    pub fn studio(&self) -> Option<&Studio> {
        self.studio.as_ref().map(|(_, s)| s)
    }

    pub fn studio_mut(&mut self) -> Option<&mut Studio> {
        self.studio.as_mut().map(|(_, s)| s)
    }

    /// The Studio has the keyboard and a picture: the quick-action keys act on it.
    pub fn studio_takes_quick_keys(&self) -> bool {
        self.studio().is_some_and(Studio::takes_quick_keys)
    }

    /// Copy text's words, read: on the clipboard off the UI thread, then the pill.
    pub(super) fn studio_copy_text(
        &mut self,
        epoch: u32,
        read: Result<String, String>,
    ) -> Task<Msg> {
        // (an answer for a closed or replaced picture: no clipboard, no pill)
        match self.studio_mut() {
            Some(s) if s.epoch() == epoch => s.set_busy(None),
            _ => return Task::none(),
        }
        match read {
            Ok(text) => background(move |tx| {
                let _ = tx.unbounded_send(copy::text(text).map(|()| copy::COPIED_PILL.to_string()));
            })
            .map(Msg::StudioToast),
            Err(why) => self.say(&why, false),
        }
    }

    /// A pill with `text` (a picture action's answer).
    pub fn say(&mut self, text: &str, ok: bool) -> Task<Msg> {
        self.toast(text, ok, None, TOAST_MS)
    }

    pub(super) fn studio_window(&self) -> Option<window::Id> {
        self.studio.as_ref().map(|(id, _)| *id)
    }

    pub(super) fn on_studio(&mut self, msg: studio::Msg) -> Task<Msg> {
        let Some((_, s)) = &mut self.studio else {
            return Task::none();
        };
        s.set_browser(crate::features::ask_ai::app::ai_chat::hands_off());
        let outcome = s.update(msg);
        self.studio_outcome(outcome)
    }

    /// The Studio asked to close (its x, Alt+F4, the taskbar): unsaved drawings ask first.
    pub(super) fn close_studio(&mut self) -> Task<Msg> {
        let Some((_, s)) = &mut self.studio else {
            return Task::none();
        };
        let outcome = s.close_requested();
        self.studio_outcome(outcome)
    }

    /// A picture read for the Studio (a file, a recent capture).
    pub(super) fn studio_read(&mut self, read: Result<Crop, String>) -> Task<Msg> {
        match (read, &mut self.studio) {
            (Ok(crop), Some((_, s))) => {
                s.open(Picture::Crop(crop));
                s.take_scroll().map_or_else(Task::none, |to| {
                    iced::widget::operation::scroll_to(studio::CANVAS, to)
                })
            }
            (Ok(_), None) => Task::none(),
            (Err(e), studio) => {
                if let Some((_, s)) = studio {
                    s.step_read_failed();
                }
                crate::log!("[opencircle] studio: {e}");
                self.toast(crate::t!(st_unreadable), false, None, TOAST_MS)
            }
        }
    }

    /// The kept copy's picture is decoded: Restore goes on.
    pub(super) fn studio_restored(&mut self, read: Result<Crop, String>) -> Task<Msg> {
        let Some((_, s)) = &mut self.studio else {
            return Task::none();
        };
        s.restore_decoded(read);
        s.take_scroll().map_or_else(Task::none, |to| {
            iced::widget::operation::scroll_to(studio::CANVAS, to)
        })
    }

    /// The clipboard read for Paste as step: a picture joins the Steps, else the pill
    /// says there is none.
    pub(super) fn studio_step_pasted(&mut self, image: Option<Crop>) -> Task<Msg> {
        match image {
            Some(crop) => self.studio_outcome(Outcome::AddStep(crop)),
            None => self.toast(crate::t!(st_no_picture), false, None, TOAST_MS),
        }
    }

    /// Pictures read for the Steps: each joins the strip as the next step.
    pub(super) fn studio_add_pictures(&mut self, crops: Vec<Crop>) -> Task<Msg> {
        if crops.is_empty() {
            return self.toast(crate::t!(st_unreadable), false, None, TOAST_MS);
        }
        let tasks: Vec<_> = crops
            .into_iter()
            .map(|crop| self.studio_outcome(Outcome::AddStep(crop)))
            .collect();
        Task::batch(tasks)
    }

    /// The clipboard was read for Ctrl+V: a picture opens; else the editor
    /// pastes its text at `at`; else the pill says there is none.
    pub(super) fn studio_pasted(
        &mut self,
        image: Option<Crop>,
        at: Option<iced::Point>,
    ) -> Task<Msg> {
        match (image, &mut self.studio) {
            // a picture is open: our own copied objects, or a movable pasted picture
            (Some(crop), Some((_, s))) if s.editor_open() => {
                let next = s.paste_objects(crop);
                self.studio_outcome(next)
            }
            (Some(crop), _) => self.studio_read(Ok(crop)),
            (None, Some((_, s))) if s.editor_open() => {
                let next = s.paste_text(at);
                self.studio_outcome(next)
            }
            (None, _) => self.toast(crate::t!(st_no_picture), false, None, TOAST_MS),
        }
    }

    /// A Save for the Studio landed: on success what is shown is saved, and
    /// (`then`) what waited on the question goes on.
    pub(super) fn studio_saved(
        &mut self,
        saved: Result<String, String>,
        mark: studio::Mark,
        then: bool,
    ) -> Task<Msg> {
        let ok = saved.is_ok();
        let text = saved.unwrap_or_else(|e| e);
        let toast = self.toast(&text, ok, None, TOAST_MS);
        let Some((_, s)) = &mut self.studio else {
            return toast;
        };
        if !ok {
            return toast;
        }
        if !s.saved(mark) {
            return toast; // (another picture's Save: the file is written, nothing here is saved)
        }
        let next = match then {
            true => s.proceed(),
            false => Outcome::None,
        };
        Task::batch([toast, self.studio_outcome(next)])
    }

    pub(super) fn studio_outcome(&mut self, outcome: Outcome) -> Task<Msg> {
        let scroll = self
            .studio_mut()
            .and_then(Studio::take_scroll)
            .map_or_else(Task::none, |to| {
                iced::widget::operation::scroll_to(studio::CANVAS, to)
            });
        // (a question answered with Cancel ends the restart that waited on it)
        if !matches!(outcome, Outcome::Quit) && !self.studio().is_some_and(Studio::asking) {
            self.restart_after_asking = false;
        }
        let task = self.studio_outcome_inner(outcome);
        Task::batch([task, scroll])
    }

    fn studio_outcome_inner(&mut self, outcome: Outcome) -> Task<Msg> {
        let Some(id) = self.studio_window() else {
            return Task::none();
        };
        match outcome {
            Outcome::None => Task::none(),
            Outcome::Close => window::close(id),
            // answered: the quit goes on (the app asks the Studio again, now clean)
            Outcome::Quit => Task::done(Msg::Run(crate::Trigger::Quit)),
            Outcome::Caption(c) => self.on_chrome(id, chrome::Event::from(c)),
            Outcome::PickFile => background(|tx| {
                let picked = rfd::FileDialog::new()
                    .set_title(crate::t!(st_open_title))
                    .add_filter(
                        crate::t!(st_pictures),
                        &["png", "jpg", "jpeg", "webp", "bmp", "gif"],
                    )
                    .pick_file();
                if let Some(path) = picked {
                    let _ = tx.unbounded_send(path);
                }
            })
            .map(|path| Msg::Studio(studio::Msg::Picked(path))),
            Outcome::PickFiles => background(|tx| {
                let picked = rfd::FileDialog::new()
                    .set_title(crate::t!(st_open_title))
                    .add_filter(
                        crate::t!(st_pictures),
                        &["png", "jpg", "jpeg", "webp", "bmp", "gif"],
                    )
                    .pick_files();
                if let Some(paths) = picked {
                    let _ = tx.unbounded_send(paths);
                }
            })
            .map(|paths| Msg::Studio(studio::Msg::AddFiles(paths))),
            Outcome::AddPictures(paths) => background(move |tx| {
                let crops: Vec<Crop> =
                    crate::shared::picture::par_filter_map(&paths, |p| match read_picture(p) {
                        Ok(crop) => Some(crop),
                        Err(e) => {
                            crate::log!("[opencircle] studio: {e}");
                            None
                        }
                    });
                let _ = tx.unbounded_send(crops);
            })
            .map(Msg::StudioAddPictures),
            Outcome::PasteStep => background(move |tx| {
                let _ = tx.unbounded_send(copy::read_image());
            })
            .map(Msg::StudioStepPasted),
            Outcome::SettleDrop(n) => background(move |tx| {
                std::thread::sleep(studio::DROP_SETTLE);
                let _ = tx.unbounded_send(n);
            })
            .map(|n| Msg::Studio(studio::Msg::DropSettle(n))),
            Outcome::Place(path) => background(move |tx| {
                let _ = tx.unbounded_send(read_picture(&path));
            })
            .map(|read| match read {
                Ok(crop) => Msg::StudioPasted(Some(crop), None),
                Err(e) => Msg::StudioRead(Err(e)),
            }),
            // every file decoded once, over the cores; the first one opens in the canvas and is also
            // step 1 (its pixels copied, not decoded again)
            Outcome::OpenAndAdd(paths) => background(move |tx| {
                let early = tx.clone();
                let Some(crops) = read_and_add(&paths, |first| {
                    let _ = early.unbounded_send(Msg::StudioRead(first.clone()));
                }) else {
                    return;
                };
                let _ = tx.unbounded_send(Msg::StudioAddPictures(crops));
            }),
            // the unsaved recordings' folder, in the file manager (off the UI thread)
            Outcome::ShowFolder => {
                if let Some(dir) = crate::shared::history::recent::recordings_dir() {
                    std::thread::spawn(move || {
                        let _ = crate::shared::platform::sys::open::open_file(&dir);
                    });
                }
                Task::none()
            }
            Outcome::Restore(png) => background(move |tx| {
                let _ = tx.unbounded_send(studio::decode_copy(&png));
            })
            .map(Msg::StudioRestored),
            Outcome::Read(path) => background(move |tx| {
                let _ = tx.unbounded_send(read_picture(&path));
            })
            .map(Msg::StudioRead),
            Outcome::Paste(at) => background(move |tx| {
                let _ = tx.unbounded_send(copy::read_image());
            })
            .map(move |image| Msg::StudioPasted(image, at)),
            Outcome::Copy(crop) => background(move |tx| {
                let _ = tx.unbounded_send(run(&copy::ACTION, crop));
            })
            .map(Msg::StudioToast),
            Outcome::Save(crop, mark) => studio_save(crop, mark, false),
            Outcome::SaveThen(crop, mark) => studio_save(crop, mark, true),
            Outcome::Pin(crop) => self.pin(crop, None, 1.0),
            Outcome::ScrollTo(to) => iced::widget::operation::scroll_to(studio::CANVAS, to),
            Outcome::Act(row) => Task::done(Msg::StudioAct(row)),
            Outcome::ReadLines => Task::done(Msg::StudioEditText),
            Outcome::Text(work) => Task::done(Msg::StudioSelect(work)),
            Outcome::FocusField => iced::widget::operation::focus(studio::FIELD),
            Outcome::CutOut => Task::done(Msg::StudioCutOut),
            Outcome::Say(text) => self.say(&text, false),
            Outcome::Download => Task::done(Msg::StudioDownload),
            Outcome::Dismissed => Task::done(Msg::StudioDismiss),
            Outcome::Provider => Task::batch([
                Task::done(Msg::StudioDismiss),
                self.open(super::Kind::Settings),
            ]),
            Outcome::Steps(m) => self.on_steps(m),
            Outcome::OpenStep(i) => self.read_step(i),
            Outcome::ExportSteps(how) => {
                let steps: Vec<_> =
                    (self.steps.as_ref()).map_or(Vec::new(), |(_, s)| s.steps().to_vec());
                if steps.is_empty() {
                    return Task::none();
                }
                background(move |tx| {
                    if let Some(done) = export_steps(&steps, how) {
                        let _ = tx.unbounded_send(done);
                    }
                })
                .map(Msg::StudioExported)
            }
            Outcome::ExportWalkthrough(how, frames) => {
                // one encode at a time: a second one never takes the first's stop flag
                if self.walk_cancel.is_some() {
                    return Task::none();
                }
                let steps: Vec<_> =
                    (self.steps.as_ref()).map_or(Vec::new(), |(_, s)| s.steps().to_vec());
                let cancel = std::sync::Arc::new(AtomicBool::new(false));
                self.walk_cancel = Some(cancel.clone());
                background(move |tx| {
                    // where to put it first: the frames are drawn only for a file that is wanted
                    let done = export_walkthrough(frames, steps, how, &cancel, tx);
                    let _ = tx.unbounded_send(Walked::End(done));
                })
                .map(Msg::StudioWalk)
            }
            Outcome::CancelWalkthrough => {
                if let Some(c) = &self.walk_cancel {
                    c.store(true, Ordering::Relaxed);
                }
                Task::none()
            }
            Outcome::ExportPicture(crop, how) => background(move |tx| {
                if let Some(done) = export_picture(crop, how) {
                    let _ = tx.unbounded_send(done);
                }
            })
            .map(Msg::StudioExported),
            Outcome::NewSnip => Task::done(super::start_snip()),
            Outcome::ApplyPrefs => {
                if let Some((_, s)) = &mut self.studio {
                    if let Err(e) = crate::shared::config::update(|c| s.apply_prefs(c)) {
                        crate::log!("[opencircle] config: {e}");
                    }
                    s.prefs_applied();
                }
                // Settings > Studio shows the same store: read it again
                if let Some((_, state)) = &mut self.settings {
                    crate::features::settings::update(
                        state,
                        crate::features::settings::Message::StudioRefresh,
                    );
                }
                Task::none()
            }
            Outcome::PrefsOpenCapture => Task::batch([
                self.open(Kind::Settings),
                Task::done(Msg::Settings(
                    crate::features::settings::Message::OpenCaptureSaving,
                )),
            ]),
            Outcome::DragOut(doc, jpeg) => crate::app::background::drag_file(doc, jpeg)
                .map(|m| Msg::Studio(studio::Msg::Editor(m))),
            Outcome::AddStepDoc(doc) => {
                // (the strip opens on the first screen when there is none yet)
                match crate::shared::platform::monitor::places()
                    .into_iter()
                    .next()
                {
                    Some(place) => self.add_step_of(super::StepSource::Doc(doc), None, place),
                    None => Task::none(),
                }
            }
            Outcome::AddStep(crop) => {
                // the strip opens on the first screen when there is none yet
                let place = crate::shared::platform::monitor::places()
                    .into_iter()
                    .next();
                match place {
                    Some(place) => self.add_step(crop, None, place),
                    None => Task::none(),
                }
            }
            Outcome::KeepCopy(job) => {
                // encode and write off the UI thread; a discard in between voids it
                std::thread::spawn(move || {
                    let png = crate::shared::picture::encode_png_with(
                        job.width,
                        job.height,
                        &job.rgba,
                        png::Compression::Fast,
                    );
                    if let Ok(png) = png {
                        let _ =
                            studio::recovery::write_if_current(job.ticket, true, &png, &job.notes);
                    }
                });
                Task::none()
            }
            Outcome::ClearRecent => {
                std::thread::spawn(crate::shared::history::recent::clear);
                Task::none()
            }
            Outcome::Prefs(p) => {
                std::thread::spawn(move || {
                    if let Err(e) = crate::shared::config::update(|c| c.studio = p) {
                        crate::log!("[opencircle] config: {e}");
                    }
                });
                Task::none()
            }
            // (written here, in order, and only the keys that changed: a stale copy of the
            // whole section would undo what Snip or the dialog wrote meanwhile)
            Outcome::Panels(old, new) => {
                if let Err(e) = crate::shared::config::update(|c| {
                    c.snip.studio.apply_changes(&old, &new);
                }) {
                    crate::log!("[opencircle] config: {e}");
                }
                Task::none()
            }
        }
    }
}

/// Settings > Studio > Saving with the dialog the user has (Save as, "Ask where
/// to save"). Blocking; `None`: the dialog was cancelled. Ok / Err = the pill.
fn save_file(crop: Crop) -> Option<Result<String, String>> {
    let config = crate::shared::config::current();
    // F11: the one Save folder is General's
    let prefs = crate::shared::config::StudioPrefs {
        folder: config.general.save_folder.clone(),
        ..config.studio.clone()
    };
    save_to(crop, &prefs, config.snip.max_edge, |folder, name, how| {
        rfd::FileDialog::new()
            .set_title(crate::t!(st_export_where))
            .set_directory(folder)
            .set_file_name(name)
            .add_filter(how.format.name(), &[how.format.ext()])
            .save_file()
    })
}

/// The Studio's Save: the folder, the name pattern (`{date}` `{time}`), the format
/// and quality, "Ask where to save" (`ask` is the dialog: the folder, the name with
/// its extension, the format; `None` = cancelled) and "Copy the file path". It
/// never writes over a file the user did not confirm: a taken name gets `-2`, `-3`
/// (created exclusively, so a file made meanwhile is safe too).
fn save_to(
    crop: Crop,
    prefs: &crate::shared::config::StudioPrefs,
    max_edge: u32,
    ask: impl FnOnce(&std::path::Path, &str, export::Picture) -> Option<std::path::PathBuf>,
) -> Option<Result<String, String>> {
    use crate::shared::config::Format;
    let not_saved = || crate::t!(pill_not_saved).to_string();
    let how = export::Picture {
        format: match prefs.format {
            Format::Png => export::Format::Png,
            Format::Jpeg => export::Format::Jpg,
        },
        quality: prefs.quality,
        max_edge,
    };
    let ext = how.format.ext();
    let stem = studio_stem(&prefs.file_name);
    let Some(folder) = save::start_folder(&prefs.folder) else {
        return Some(Err(not_saved()));
    };
    let bytes = match export::encode(crop, how) {
        Ok(b) => b,
        Err(e) => {
            crate::log!("[opencircle] save failed: {e}");
            return Some(Err(not_saved()));
        }
    };
    // the name the dialog starts with has its extension already; what the user
    // confirms there is what may be overwritten, nothing else
    let (path, confirmed) = match prefs.ask_where {
        true => {
            let picked = ask(&folder, &format!("{stem}.{ext}"), how)?;
            picked_as(picked, |p| export::with_ext(p, how.format))
        }
        false => (folder.join(format!("{stem}.{ext}")), false),
    };
    let written = match write_file(&path, &bytes, confirmed) {
        Ok(p) => p,
        Err(e) => {
            crate::log!("[opencircle] save failed: {e}");
            return Some(Err(not_saved()));
        }
    };
    if prefs.copy_path {
        let _ = copy::text(written.display().to_string());
    }
    crate::shared::notices::saved(written.clone());
    let shown = written.parent().unwrap_or(&written);
    Some(Ok(fmt(S::pill_saved, &[&save::short_path(shown)])))
}

/// What the user picked in a save dialog, named as the format needs it (`named`: the
/// extension added or changed), and whether that is the very file the dialog's overwrite
/// question was about. Only then may it be written over (`write_file`'s `confirmed`): a
/// file the user did not confirm is never replaced, it gets `-2`, `-3` (every Save and Export).
fn picked_as(
    picked: std::path::PathBuf,
    named: impl FnOnce(std::path::PathBuf) -> std::path::PathBuf,
) -> (std::path::PathBuf, bool) {
    let path = named(picked.clone());
    let confirmed = path == picked;
    (path, confirmed)
}

/// The file name (no extension) Studio preferences' pattern gives now.
fn studio_stem(pattern: &str) -> String {
    let (date, time) = save::date_time();
    let stem = pattern.replace("{date}", &date).replace("{time}", &time);
    match stem.trim().is_empty() {
        true => save::stamped_name(""),
        false => stem,
    }
}

/// `bytes` into `path`, or into `<name>-2.<ext>`, `-3` ... when it is taken: created
/// exclusively. `confirmed`: the user was asked about this very file (the dialog's
/// overwrite question): it is written over. Returns where it went.
fn write_file(
    path: &std::path::Path,
    bytes: &[u8],
    confirmed: bool,
) -> std::io::Result<std::path::PathBuf> {
    write_file_with(path, confirmed, |file| {
        use std::io::Write;
        file.write_all(bytes)
    })
}

/// `write_file` with the writing given: a file made new that then fails to be written
/// (a full disk) is removed, never left cut off; one written over keeps its original.
fn write_file_with(
    path: &std::path::Path,
    confirmed: bool,
    put: impl Fn(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<std::path::PathBuf> {
    if confirmed {
        // Beside the target, then renamed over it: a write that fails leaves the original alone.
        crate::shared::replace::replace_file(path, put)?;
        return Ok(path.to_path_buf());
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned());
    for n in 1.. {
        let sfx = save::suffix(n);
        let name = match (n, &ext) {
            (1, _) => path.to_path_buf(),
            (_, Some(ext)) => path.with_file_name(format!("{stem}{sfx}.{ext}")),
            (_, None) => path.with_file_name(format!("{stem}{sfx}")),
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&name)
        {
            Ok(mut file) => {
                if let Err(e) = put(&mut file) {
                    drop(file);
                    let _ = std::fs::remove_file(&name);
                    return Err(e);
                }
                return Ok(name);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// Save off the UI thread (encoding a big picture takes a while): `Msg::StudioSaved`.
fn studio_save(crop: Crop, mark: studio::Mark, then: bool) -> Task<Msg> {
    background(move |tx| {
        // (a cancelled Save dialog says nothing)
        if let Some(saved) = save_file(crop) {
            let _ = tx.unbounded_send(saved);
        }
    })
    .map(move |saved| Msg::StudioSaved(saved, mark, then))
}

/// Blocking: where to put the exported picture (the save dialog, in Save's
/// folder), then the file; `None`: the dialog was cancelled. Ok / Err = the pill.
fn export_picture(crop: Crop, how: export::Picture) -> Option<Result<std::path::PathBuf, String>> {
    let ext = how.format.ext();
    // a size the format can't hold: say so before asking where, never a bare "Not saved"
    match export::problem(crop.width, crop.height, how) {
        Some(export::Problem::WebpTooBig) => {
            return Some(Err(crate::t!(st_export_webp_big).into()));
        }
        Some(export::Problem::PdfTooWide) => {
            return Some(Err(crate::t!(st_export_pdf_wide).into()));
        }
        None => {}
    }
    let mut dialog = rfd::FileDialog::new()
        .set_title(crate::t!(st_export_where))
        .set_file_name(format!(
            "{}.{ext}",
            studio_stem(&crate::shared::config::current().studio.file_name)
        ))
        .add_filter(how.format.name(), &[ext]);
    // F11: the one Save folder (General)
    if let Some(folder) = save::start_folder(&crate::shared::config::current().general.save_folder)
    {
        dialog = dialog.set_directory(folder);
    }
    let (path, confirmed) = picked_as(dialog.save_file()?, |p| export::with_ext(p, how.format));
    let written = export::encode(crop, how)
        .and_then(|bytes| write_file(&path, &bytes, confirmed).map_err(|e| e.to_string()));
    Some(match written {
        Ok(went) => Ok(went),
        Err(e) => {
            crate::log!("[opencircle] export failed: {e}");
            Err(crate::t!(pill_not_saved).to_string())
        }
    })
}

/// Blocking: where to put the walkthrough (the save dialog, in Save's
/// folder), then the file, encoded with a `Walked::Progress` after each frame.
/// `None`: cancelled (the dialog or the encoder). Ok / Err = the pill.
fn export_walkthrough(
    frames: studio::Frames,
    steps: Vec<Arc<Step>>,
    how: export::Walkthrough,
    cancel: &AtomicBool,
    tx: &iced::futures::channel::mpsc::UnboundedSender<Walked>,
) -> Option<Result<std::path::PathBuf, String>> {
    let ext = how.movie.ext();
    let mut dialog = rfd::FileDialog::new()
        .set_title(crate::t!(st_walk_where))
        .set_file_name(format!("{}.{ext}", save::stamped_name("steps-")))
        .add_filter(how.movie.name(), &[ext]);
    let config = crate::shared::config::current();
    if let Some(folder) = save::start_folder(&config.general.save_folder) {
        dialog = dialog.set_directory(folder);
    }
    let (path, confirmed) = picked_as(dialog.save_file()?, |p| p.with_extension(ext));
    let frames: Vec<Crop> = match frames {
        studio::Frames::Steps => steps.iter().filter_map(|s| s.crop()).collect(),
        studio::Frames::Edits(mut doc) => export::edit_frames(&mut doc, how),
    };
    let encoded = export::encode_walkthrough(frames, how, &mut |done, total| {
        let _ = tx.unbounded_send(Walked::Progress(done, total));
        !cancel.load(Ordering::Relaxed)
    });
    // stopped (the Cancel, or the Studio closed) while it ran: no file
    let written = match encoded {
        Ok(Some(bytes)) if !cancel.load(Ordering::Relaxed) => {
            write_file(&path, &bytes, confirmed).map_err(|e| e.to_string())
        }
        Ok(_) => return None,
        Err(e) => Err(e),
    };
    Some(match written {
        Ok(went) => Ok(went),
        Err(e) => {
            crate::log!("[opencircle] walkthrough export failed: {e}");
            Err(crate::t!(pill_not_saved).to_string())
        }
    })
}

/// Blocking: a folder for the steps (the folder dialog, from Save's folder),
/// then a new folder in it with the steps; `None`: cancelled.
fn export_steps(
    steps: &[Arc<Step>],
    how: export::Steps,
) -> Option<Result<std::path::PathBuf, String>> {
    let mut dialog = rfd::FileDialog::new().set_title(crate::t!(st_export_folder));
    let config = crate::shared::config::current();
    if let Some(folder) = save::start_folder(&config.general.save_folder) {
        dialog = dialog.set_directory(folder);
    }
    let parent = dialog.pick_folder()?;
    // the steps are kept as fast PNGs; the files in the folder are the compact ones (over the
    // cores, at most a few full pictures at a time); one that failed fails the export
    let packed = crate::shared::picture::par_filter_map(steps, |s| s.balanced_png());
    if packed.len() != steps.len() {
        return Some(Err(crate::t!(pill_not_saved).to_string()));
    }
    let pngs: Vec<&[u8]> = packed.iter().map(Vec::as_slice).collect();
    let words = export::Words {
        title: crate::t!(st_steps),
        step: crate::t!(st_step),
        rtl: crate::shared::app_language::rtl(),
    };
    let name = save::stamped_name("steps-");
    Some(
        match export::write_steps(&parent, &name, &pngs, how, &words) {
            Ok(folder) => Ok(folder),
            Err(e) => {
                crate::log!("[opencircle] steps export failed: {e}");
                Err(crate::t!(pill_not_saved).to_string())
            }
        },
    )
}

/// A finishing action of the registry (Copy, Save): its pill's text or error.
fn run(action: &Action, crop: Crop) -> Result<String, String> {
    match action.run {
        Run::Finish(run) => run(crop),
        _ => Err(String::new()),
    }
}

/// Tests: every path `read_picture` was asked for.
#[cfg(test)]
static READS: std::sync::Mutex<Vec<std::path::PathBuf>> = std::sync::Mutex::new(Vec::new());

/// `paths` decoded ONCE each, over the cores; `first_ready` gets the first one's result the moment
/// it is decoded (it opens in the canvas while the others still decode), and the result is every
/// readable picture (the steps; the first is a copy of the first result). `None`: no paths.
fn read_and_add(
    paths: &[std::path::PathBuf],
    first_ready: impl Fn(&Result<Crop, String>) + Sync,
) -> Option<Vec<Crop>> {
    let first = paths.first()?;
    let read = crate::shared::picture::par_filter_map(paths, |p| {
        let read = read_picture(p);
        if std::ptr::eq(p, first) {
            first_ready(&read);
        }
        Some(read)
    });
    Some(
        (read.into_iter())
            .filter_map(|r| r.map_err(|e| crate::log!("[opencircle] studio: {e}")).ok())
            .collect(),
    )
}

/// The image crate's own default `max_alloc` (512 MiB): a picture whose RGBA is bigger than this
/// fails to decode anyway, so it is refused up front from its header, cheaply.
const MAX_PICTURE_BYTES: u64 = 512 << 20;

/// Blocking: a picture file, any format the image crate reads here.
fn read_picture(path: &std::path::Path) -> Result<Crop, String> {
    #[cfg(test)]
    READS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(path.into());
    let open = || {
        image::ImageReader::open(path)
            .and_then(|r| r.with_guessed_format())
            .map_err(|e| e.to_string())
    };
    // A header can claim any size: a 600-byte JPEG saying 12000 x 12000 decodes to ~1 GB.
    // ponytail: no cap on how many pictures open at once; add one if several big files hurt.
    if let Ok((w, h)) = open()?.into_dimensions()
        && u64::from(w) * u64::from(h) * 4 > MAX_PICTURE_BYTES
    {
        // the decoder's own refusal, shown like any other unreadable picture
        return Err(
            image::ImageError::Limits(image::error::LimitError::from_kind(
                image::error::LimitErrorKind::DimensionError,
            ))
            .to_string(),
        );
    }
    let picture = open()?.decode().map_err(|e| e.to_string())?.into_rgba8();
    Ok(Crop {
        width: picture.width(),
        height: picture.height(),
        rgba: picture.into_raw(),
    })
}

/// One key the editor left alone: Esc answers the unsaved question with Cancel (a no-op
/// when none is open); the Ctrl keys are the Studio's own.
fn key_msg(
    key: &keyboard::Key,
    physical_key: keyboard::key::Physical,
    modifiers: keyboard::Modifiers,
) -> Option<studio::Msg> {
    use keyboard::key::Named;
    if *key == keyboard::Key::Named(Named::Escape) && modifiers.is_empty() {
        return Some(studio::Msg::Cancel);
    }
    // F10 enters menu mode as Alt does (and leaves it)
    if *key == keyboard::Key::Named(Named::F10) && modifiers.is_empty() {
        return Some(studio::Msg::MenuKey(studio::Nav::Alt));
    }
    // the menu bar: Alt opens it on its release (the Alt key itself is the
    // closure's), the arrows walk it (ignored while it is closed)
    if modifiers.is_empty() || modifiers == keyboard::Modifiers::ALT {
        let nav = match key {
            keyboard::Key::Named(Named::ArrowLeft) => Some(studio::Nav::Prev),
            keyboard::Key::Named(Named::ArrowRight) => Some(studio::Nav::Next),
            keyboard::Key::Named(Named::ArrowUp) => Some(studio::Nav::Up),
            keyboard::Key::Named(Named::ArrowDown) => Some(studio::Nav::Down),
            keyboard::Key::Named(Named::Enter) => Some(studio::Nav::Enter),
            _ => None,
        };
        if let Some(n) = nav {
            return Some(studio::Msg::MenuKey(n));
        }
    }
    if *key == keyboard::Key::Named(Named::Space) && modifiers.is_empty() {
        return Some(studio::Msg::Space(true));
    }
    // the Studio's own commands: the user's keys or the defaults (`studio::keys`)
    if let Some(chord) = studio::keys::chord_text(modifiers, key, physical_key)
        && let Some(cmd) = studio::keys::command_for(&chord)
    {
        return Some(cmd.msg());
    }
    if !modifiers.command() {
        return None;
    }
    Some(match (physical_key, key.to_latin(physical_key)) {
        (_, Some('v')) => studio::Msg::Paste,
        (_, Some('w')) => studio::Msg::Caption(crate::shared::kit::header::Caption::Close),
        _ => return None,
    })
}

/// The Studio's own keys (those its editor's canvas didn't take): Ctrl+O, Ctrl+V,
/// the panels (Ctrl+B / Ctrl+Alt+B / Ctrl+\, by physical key), the zoom
/// (Ctrl+= / Ctrl+- zoom the picture, Ctrl+0 fits, Ctrl+1 is 100 %); and files dragged over or dropped on it.
pub(super) fn studio_events(waiting: bool, recording: bool) -> iced::Subscription<Msg> {
    // the unsaved copy's debounce runs on a clock, only while an edit waits for its copy
    let tick = match waiting {
        true => iced::Subscription::run(recovery_ticks).map(|()| Msg::Studio(studio::Msg::Tick)),
        false => iced::Subscription::none(),
    };
    // while Studio preferences wait for a new key, every chord is that key (Esc stops)
    let keys = match recording {
        true => recording_keys(),
        false => keys(),
    };
    iced::Subscription::batch([tick, keys])
}

/// One message a second while the unsaved copy is kept (a thread on a sleep; a
/// tick the app is busy with is dropped).
fn recovery_ticks() -> impl iced::futures::Stream<Item = ()> {
    iced::stream::channel(1, async |mut out| {
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                if out.try_send(()).is_err_and(|e| e.is_disconnected()) {
                    return;
                }
            }
        });
        std::future::pending::<()>().await;
    })
}

/// Window-level mouse events the Studio needs wherever the pointer is: the middle
/// button's release ends a pan even when it happens outside the stage.
fn mouse_msg(event: &iced::Event) -> Option<studio::Msg> {
    match event {
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Middle)) => {
            Some(studio::Msg::Middle(false))
        }
        _ => None,
    }
}

/// The keys while a new shortcut is recorded: a chord is the answer, Esc stops, nothing acts.
fn recording_keys() -> iced::Subscription<Msg> {
    iced::event::listen_with(|event, _, id| {
        let iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            ..
        }) = event
        else {
            return None;
        };
        let m = match key == keyboard::Key::Named(keyboard::key::Named::Escape) {
            true => studio::Msg::Cancel,
            false => studio::Msg::Prefs(studio::preferences::Msg::Recorded(
                studio::keys::chord_text(modifiers, &key, physical_key)?,
            )),
        };
        Some(Msg::StudioEvent(id, m))
    })
}

fn keys() -> iced::Subscription<Msg> {
    iced::event::listen_with(|event, status, id| {
        if let Some(m) = mouse_msg(&event) {
            return Some(Msg::StudioEvent(id, m));
        }
        let m = match event {
            iced::Event::Window(window::Event::Focused) => studio::Msg::Focus(true),
            iced::Event::Window(window::Event::FileHovered(_)) => studio::Msg::Hovered(true),
            iced::Event::Window(window::Event::FilesHoveredLeft) => studio::Msg::Hovered(false),
            iced::Event::Window(window::Event::FileDropped(path)) => studio::Msg::Dropped(path),
            iced::Event::Keyboard(keyboard::Event::KeyReleased {
                key: keyboard::Key::Named(keyboard::key::Named::Space),
                ..
            }) => studio::Msg::Space(false),
            iced::Event::Keyboard(keyboard::Event::KeyReleased {
                key: keyboard::Key::Named(keyboard::key::Named::Alt),
                ..
            }) => studio::Msg::AltUp,
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Alt),
                repeat,
                ..
            }) => match repeat {
                true => return None,
                false => studio::Msg::AltDown,
            },
            iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                studio::Msg::Mods(m.command(), m.shift())
            }
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                ..
            }) => match (status, key_msg(&key, physical_key, modifiers)) {
                (iced::event::Status::Ignored, Some(m)) => m,
                // (any other key ends an Alt press: its release opens nothing)
                _ => studio::Msg::AltBreak,
            },
            _ => return None,
        };
        Some(Msg::StudioEvent(id, m))
    })
}
#[cfg(test)]
mod key_tests {
    use super::*;
    use keyboard::key::{Code, Named, Physical};

    /// A middle-button pan ends on the window-level release (outside the stage too).
    #[test]
    fn the_middle_button_release_ends_a_pan_anywhere() {
        let up = iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
            iced::mouse::Button::Middle,
        ));
        assert!(matches!(mouse_msg(&up), Some(studio::Msg::Middle(false))));
        let left = iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
            iced::mouse::Button::Left,
        ));
        assert!(mouse_msg(&left).is_none());
    }

    /// Esc on the unsaved question = Cancel; Ctrl+Esc and other keys are not.
    #[test]
    fn esc_is_cancel() {
        let esc = keyboard::Key::Named(Named::Escape);
        let p = Physical::Code(Code::Escape);
        assert!(matches!(
            key_msg(&esc, p, keyboard::Modifiers::empty()),
            Some(studio::Msg::Cancel)
        ));
        assert!(key_msg(&esc, p, keyboard::Modifiers::CTRL).is_none());
        let f = keyboard::Key::Character("f".into());
        assert!(key_msg(&f, Physical::Code(Code::KeyF), keyboard::Modifiers::empty()).is_none());
    }

    /// STUDIO_V3 §7: Ctrl+B / Ctrl+Alt+B / Ctrl+\ are the panels, Ctrl+/ the
    /// shortcuts, Alt the menu bar; Ctrl+[ and Ctrl+] are z-order, not panels.
    #[test]
    fn v3_panel_and_menu_keys() {
        let ctrl = keyboard::Modifiers::CTRL;
        let key = |c: &str, code, m| {
            key_msg(&keyboard::Key::Character(c.into()), Physical::Code(code), m)
        };
        assert!(matches!(
            key("b", Code::KeyB, ctrl),
            Some(studio::Msg::Library)
        ));
        // v3.1: one sidebar; Ctrl+\ is no key any more
        assert!(key("\\", Code::Backslash, ctrl).is_none());
        assert!(matches!(
            key("/", Code::Slash, ctrl),
            Some(studio::Msg::Shortcuts(true))
        ));
        assert!(key("[", Code::BracketLeft, ctrl).is_none());
        // Alt is the subscription's own (down / up); here it is no key
        let alt = keyboard::Key::Named(Named::Alt);
        let any = Physical::Code(Code::AltLeft);
        assert!(key_msg(&alt, any, keyboard::Modifiers::ALT).is_none());
    }

    /// The key names the menus, the sheet and the tooltips show (`studio::keys`)
    /// are the keys that act: each window-level chord maps to its message.
    #[test]
    fn v3_the_labelled_keys_are_the_keys_that_act() {
        use studio::keys as k;
        let chord = |name: &str| {
            let mut m = keyboard::Modifiers::empty();
            let mut last = "";
            for part in name.split('+') {
                match part {
                    "Ctrl" => m |= keyboard::Modifiers::CTRL,
                    "Shift" => m |= keyboard::Modifiers::SHIFT,
                    "Alt" => m |= keyboard::Modifiers::ALT,
                    other => last = other,
                }
            }
            let (c, code) = match last {
                "O" | "o" => ("o", Code::KeyO),
                "S" => ("s", Code::KeyS),
                "V" => ("v", Code::KeyV),
                "W" => ("w", Code::KeyW),
                "B" => ("b", Code::KeyB),
                "," => (",", Code::Comma),
                "/" => ("/", Code::Slash),
                "\\" => ("\\", Code::Backslash),
                "=" => ("=", Code::Equal),
                "-" => ("-", Code::Minus),
                "0" => ("0", Code::Digit0),
                "1" => ("1", Code::Digit1),
                other => panic!("{other}"),
            };
            key_msg(&keyboard::Key::Character(c.into()), Physical::Code(code), m)
        };
        let is = |name: &str, ok: fn(&studio::Msg) -> bool| {
            let got = chord(name);
            assert!(got.as_ref().is_some_and(ok), "{:?}", (name, &got));
        };
        is(k::OPEN, |m| matches!(m, studio::Msg::Open));
        is(k::SAVE_AS, |m| matches!(m, studio::Msg::Export));
        is(k::PASTE, |m| matches!(m, studio::Msg::Paste));
        is(k::CLOSE, |m| matches!(m, studio::Msg::Caption(_)));
        is(k::STEPS_SIDEBAR, |m| matches!(m, studio::Msg::Library));
        is(k::PREFERENCES, |m| matches!(m, studio::Msg::OpenPrefs));
        is(k::SHORTCUTS, |m| matches!(m, studio::Msg::Shortcuts(true)));
        is(k::ZOOM_IN, |m| matches!(m, studio::Msg::ZoomIn));
        // C3: Ctrl++ where "+" needs Shift
        is("Ctrl+Shift+=", |m| matches!(m, studio::Msg::ZoomIn));
        is(k::ZOOM_OUT, |m| matches!(m, studio::Msg::ZoomOut));
        is(k::FIT, |m| matches!(m, studio::Msg::Fit));
        is(k::ACTUAL, |m| matches!(m, studio::Msg::Actual));
    }
}

#[cfg(test)]
mod tests {
    /// P4 item 4: a multi-file open decodes every file once (the first too), in order.
    #[test]
    fn p4_4_open_and_add_decodes_each_file_once() {
        let dir = std::env::temp_dir().join(format!("oc-p4-4-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let paths: Vec<_> = (0..4u8)
            .map(|i| {
                let path = dir.join(format!("p{i}.png"));
                let rgba = [i * 40, 9, 9, 255].repeat(6 * 4);
                crate::shared::picture::write_png(&path, 6, 4, &rgba).unwrap();
                path
            })
            .collect();
        let seen = std::sync::Mutex::new(Vec::new());
        let crops =
            super::read_and_add(&paths, |first| seen.lock().unwrap().push(first.clone())).unwrap();
        assert_eq!(crops.len(), 4);
        let seen = seen.into_inner().unwrap();
        assert_eq!(
            seen.len(),
            1,
            "the first picture is handed over once, as soon as it is read"
        );
        assert_eq!(seen[0].as_ref().unwrap().rgba, crops[0].rgba);
        assert_eq!(crops[3].rgba[0], 120, "in the order given");
        let reads = super::READS.lock().unwrap();
        for p in &paths {
            assert_eq!(reads.iter().filter(|r| *r == p).count(), 1, "{p:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// M6: an Export that changes the typed name's extension never writes over a file the
    /// user did not confirm (the dialog asked about "shot", not "shot.png"): `-2`, like Save.
    #[test]
    fn an_export_never_overwrites_a_file_the_dialog_did_not_ask_about() {
        let dir = crate::shared::paths::test_dir("m6-export-names");
        use crate::features::snip::export::{Format, with_ext};
        let png = |p: std::path::PathBuf| with_ext(p, Format::Png);
        std::fs::write(dir.join("shot.png"), b"the first").unwrap();
        // typed "shot": the dialog saw no file of that name; shot.png is not confirmed
        let (path, confirmed) = super::picked_as(dir.join("shot"), png);
        assert_eq!(
            (path.file_name().unwrap(), confirmed),
            ("shot.png".as_ref(), false)
        );
        let went = super::write_file(&path, b"new", confirmed).unwrap();
        assert_eq!(went.file_name().unwrap(), "shot-2.png");
        assert_eq!(std::fs::read(dir.join("shot.png")).unwrap(), b"the first");
        // typed "shot.png": the dialog asked about exactly that file; the user said yes
        let (path, confirmed) = super::picked_as(dir.join("shot.png"), png);
        assert!(confirmed);
        super::write_file(&path, b"replaced", confirmed).unwrap();
        assert_eq!(std::fs::read(dir.join("shot.png")).unwrap(), b"replaced");
        // a walkthrough's name too: "demo.final" is written as demo.mp4, not confirmed
        let (path, confirmed) =
            super::picked_as(dir.join("demo.final"), |p| p.with_extension("mp4"));
        assert_eq!(
            (path.file_name().unwrap(), confirmed),
            ("demo.mp4".as_ref(), false)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn picture() -> crate::shared::picture::Crop {
        crate::shared::picture::Crop {
            width: 8,
            height: 6,
            rgba: vec![255; 8 * 6 * 4],
        }
    }

    fn prefs(folder: &std::path::Path) -> crate::shared::config::StudioPrefs {
        crate::shared::config::StudioPrefs {
            folder: folder.display().to_string(),
            file_name: "shot {date} {time}".into(),
            ..Default::default()
        }
    }

    /// Settings > Studio > Saving: the folder and the name pattern are used; a second
    /// save never overwrites the first (`-2`); the path goes on the clipboard when
    /// asked for.
    #[test]
    fn save_uses_the_folder_and_pattern_and_never_overwrites() {
        let dir = crate::shared::paths::test_dir("w87-save-plain");
        let mut p = prefs(&dir);
        p.copy_path = true;
        let say = |p: &crate::shared::config::StudioPrefs| {
            super::save_to(picture(), p, 0, |_, _, _| panic!("no dialog"))
                .unwrap()
                .unwrap()
        };
        let _ = say(&p);
        let _ = say(&p);
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(
            names
                .iter()
                .all(|n| n.starts_with("shot 20") && n.ends_with(".png")),
            "{names:?}"
        );
        assert!(
            names.iter().any(|n| n.contains("-2.")),
            "the second got its own name: {names:?}"
        );
        let copied = crate::features::circle::actions::copy::copied::text().unwrap();
        assert!(copied.starts_with(&dir.display().to_string()), "{copied}");
        p.copy_path = false;
        p.format = crate::shared::config::Format::Jpeg;
        let _ = say(&p);
        assert!(
            std::fs::read_dir(&dir).unwrap().any(|e| e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".jpg"))
        );
    }

    /// "Ask where to save": the dialog starts in the folder with the extension on
    /// its name; what it returns is written (and may be overwritten: the dialog asked);
    /// cancelled = nothing written; a name typed without the extension is never written
    /// over an existing file the dialog did not ask about.
    #[test]
    fn save_as_asks_where_and_overwrites_only_what_was_confirmed() {
        let dir = crate::shared::paths::test_dir("w87-save-ask");
        let mut p = prefs(&dir);
        p.ask_where = true;
        p.file_name = "mine".into();
        let target = dir.join("chosen.png");
        std::fs::write(&target, b"old").unwrap();
        let seen = std::cell::RefCell::new(None);
        let out = super::save_to(picture(), &p, 0, |folder, name, _| {
            *seen.borrow_mut() = Some((folder.to_path_buf(), name.to_string()));
            Some(target.clone())
        });
        assert!(out.unwrap().is_ok());
        assert_eq!(
            seen.into_inner().unwrap(),
            (dir.clone(), "mine.png".to_string())
        );
        assert_ne!(
            std::fs::read(&target).unwrap(),
            b"old",
            "confirmed: overwritten"
        );
        // cancelled: nothing
        assert!(super::save_to(picture(), &p, 0, |_, _, _| None).is_none());
        // typed without the extension, and that file exists: not overwritten
        std::fs::write(dir.join("typed.png"), b"keep").unwrap();
        let out = super::save_to(picture(), &p, 0, |_, _, _| Some(dir.join("typed")));
        assert!(out.unwrap().is_ok());
        assert_eq!(std::fs::read(dir.join("typed.png")).unwrap(), b"keep");
        assert!(dir.join("typed-2.png").exists());
    }

    /// A write that fails after the file was made leaves no cut-off file.
    #[test]
    fn a_failed_write_leaves_no_file() {
        let dir = crate::shared::paths::test_dir("w87-write-fail");
        let path = dir.join("a.png");
        let fail = |_: &mut std::fs::File| Err(std::io::Error::other("disk full"));
        assert!(super::write_file_with(&path, false, fail).is_err());
        assert!(!path.exists(), "no cut-off file");
        std::fs::write(&path, b"old").unwrap();
        assert!(super::write_file_with(&path, true, fail).is_err());
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"old",
            "a confirmed overwrite that fails keeps the original"
        );
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "no temp file is left: {left:?}");
    }

    /// Exclusive creation: a name that appears meanwhile is never written over.
    #[test]
    fn write_file_takes_the_next_free_name() {
        let dir = crate::shared::paths::test_dir("w87-write-new");
        let path = dir.join("a.png");
        std::fs::write(&path, b"1").unwrap();
        std::fs::write(dir.join("a-2.png"), b"2").unwrap();
        let got = super::write_file(&path, b"new", false).unwrap();
        assert_eq!(got, dir.join("a-3.png"));
        assert_eq!(std::fs::read(&path).unwrap(), b"1");
    }
}

/// `page` drawn under `theme`: kit styles read the theme at DRAW time and iced builds
/// every window before it draws any, so a window with a theme of its own sets it
/// around its own draw (and puts the other back).
pub(super) fn themed<'a>(
    page: iced::Element<'a, Msg>,
    theme: &'static crate::shared::kit::themes::Theme,
) -> iced::Element<'a, Msg> {
    crate::shared::kit::wrap::wrap(page, Themed(theme))
}

struct Themed(&'static crate::shared::kit::themes::Theme);

impl<M> crate::shared::kit::wrap::Hook<M> for Themed {
    fn draw(
        &self,
        content: &iced::Element<'_, M>,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::layout::Layout<'_>,
        cursor: iced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        use crate::shared::kit::themes;
        let before = themes::current();
        themes::set(self.0);
        (content.as_widget()).draw(tree, renderer, theme, style, layout, cursor, viewport);
        themes::set(before);
    }

    fn overlay<'b>(
        &self,
        overlay: iced::advanced::overlay::Element<'b, M, iced::Theme, iced::Renderer>,
    ) -> iced::advanced::overlay::Element<'b, M, iced::Theme, iced::Renderer>
    where
        M: 'b,
    {
        iced::advanced::overlay::Element::new(Box::new(ThemedOverlay(self.0, overlay)))
    }
}

/// An overlay (a tooltip, a list) drawn under the window's own theme: iced draws overlays
/// apart from their widget, after the window's draw put the app's theme back.
struct ThemedOverlay<'b, M>(
    &'static crate::shared::kit::themes::Theme,
    iced::advanced::overlay::Element<'b, M, iced::Theme, iced::Renderer>,
);

impl<'b, M: 'b> iced::advanced::Overlay<M, iced::Theme, iced::Renderer> for ThemedOverlay<'b, M> {
    fn layout(
        &mut self,
        renderer: &iced::Renderer,
        bounds: iced::Size,
    ) -> iced::advanced::layout::Node {
        self.1.as_overlay_mut().layout(renderer, bounds)
    }
    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::layout::Layout<'_>,
        cursor: iced::mouse::Cursor,
    ) {
        use crate::shared::kit::themes;
        let before = themes::current();
        themes::set(self.0);
        self.1
            .as_overlay()
            .draw(renderer, theme, style, layout, cursor);
        themes::set(before);
    }
    fn operate(
        &mut self,
        layout: iced::advanced::layout::Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.1.as_overlay_mut().operate(layout, renderer, operation);
    }
    fn update(
        &mut self,
        event: &iced::Event,
        layout: iced::advanced::layout::Layout<'_>,
        cursor: iced::mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, M>,
    ) {
        self.1
            .as_overlay_mut()
            .update(event, layout, cursor, renderer, clipboard, shell);
    }
    fn mouse_interaction(
        &self,
        layout: iced::advanced::layout::Layout<'_>,
        cursor: iced::mouse::Cursor,
        renderer: &iced::Renderer,
    ) -> iced::mouse::Interaction {
        self.1
            .as_overlay()
            .mouse_interaction(layout, cursor, renderer)
    }
    fn overlay<'a>(
        &'a mut self,
        layout: iced::advanced::layout::Layout<'a>,
        renderer: &iced::Renderer,
    ) -> Option<iced::advanced::overlay::Element<'a, M, iced::Theme, iced::Renderer>> {
        let theme = self.0;
        let nested = self.1.as_overlay_mut().overlay(layout, renderer)?;
        Some(iced::advanced::overlay::Element::new(Box::new(
            ThemedOverlay(theme, nested),
        )))
    }
    fn index(&self) -> f32 {
        self.1.as_overlay().index()
    }
}

#[cfg(test)]
mod theme_tests {
    use super::*;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
    use iced::widget::container;

    /// A square that reads its colour from the theme when it is DRAWN.
    fn lazy<'a>() -> iced::Element<'a, Msg> {
        container(iced::widget::Space::new())
            .width(iced::Fill)
            .height(iced::Fill)
            .style(|_| container::Style {
                background: Some(themes::c().bg.into()),
                ..container::Style::default()
            })
            .into()
    }

    fn corner(view: iced::Element<'_, Msg>) -> [u8; 4] {
        let size = iced::Size::new(16.0, 16.0);
        let mut view = Some(view);
        let (pixels, _) = crate::shared::kit::testing::shot::redrawn(
            |i| (i == 0).then(|| view.take()).flatten(),
            size,
            1.0,
        );
        [pixels[0], pixels[1], pixels[2], pixels[3]]
    }

    fn rgb(c: iced::Color) -> [u8; 3] {
        [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8)
    }

    /// Two windows with different themes each draw their own (the Studio's own theme
    /// never leaks into another window, and the other window's never into the Studio).
    #[test]
    fn a_window_with_its_own_theme_draws_it_and_puts_the_other_back() {
        themes::set(&SAPPHIRE);
        // both built under the app's theme (as iced builds every window first)
        let studio = themed(lazy(), &DAYLIGHT);
        let other = lazy();
        let got = corner(studio);
        assert_eq!(got[..3], rgb(DAYLIGHT.c.bg), "the Studio draws Daylight");
        assert_eq!(
            themes::current().id,
            SAPPHIRE.id,
            "and puts the app's theme back"
        );
        let got = corner(other);
        assert_eq!(
            got[..3],
            rgb(SAPPHIRE.c.bg),
            "the other window draws the app's theme"
        );
    }

    /// W90c item 3: a tooltip (an overlay iced draws apart from its widget) of the
    /// Studio's window is drawn under the Studio's theme, and the app's comes back.
    #[test]
    fn w90c_an_overlay_of_the_studio_window_draws_in_its_theme() {
        use iced::advanced::{Overlay, layout, overlay};
        struct Probe(std::rc::Rc<std::cell::Cell<&'static str>>);
        impl Overlay<Msg, iced::Theme, iced::Renderer> for Probe {
            fn layout(&mut self, _: &iced::Renderer, _: iced::Size) -> layout::Node {
                layout::Node::new(iced::Size::ZERO)
            }
            fn draw(
                &self,
                _: &mut iced::Renderer,
                _: &iced::Theme,
                _: &iced::advanced::renderer::Style,
                _: layout::Layout<'_>,
                _: iced::mouse::Cursor,
            ) {
                self.0.set(themes::current().id);
            }
        }
        themes::set(&SAPPHIRE);
        let seen = std::rc::Rc::new(std::cell::Cell::new(""));
        let plain: overlay::Element<'_, Msg, iced::Theme, iced::Renderer> =
            overlay::Element::new(Box::new(Probe(seen.clone())));
        let wrapped = crate::shared::kit::wrap::Hook::<Msg>::overlay(&Themed(&DAYLIGHT), plain);
        let node = layout::Node::new(iced::Size::ZERO);
        wrapped.as_overlay().draw(
            &mut crate::shared::kit::testing::shot::renderer(),
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style::default(),
            layout::Layout::new(&node),
            iced::mouse::Cursor::Unavailable,
        );
        assert_eq!(
            seen.get(),
            DAYLIGHT.id,
            "the overlay draws the Studio's theme"
        );
        assert_eq!(
            themes::current().id,
            SAPPHIRE.id,
            "the app's theme comes back"
        );
        // another window's overlay (no hook) draws the app's
        let other: overlay::Element<'_, Msg, iced::Theme, iced::Renderer> =
            overlay::Element::new(Box::new(Probe(seen.clone())));
        other.as_overlay().draw(
            &mut crate::shared::kit::testing::shot::renderer(),
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style::default(),
            layout::Layout::new(&node),
            iced::mouse::Cursor::Unavailable,
        );
        assert_eq!(seen.get(), SAPPHIRE.id);
    }
}

/// A Studio that opens with no picture but steps waiting shows step 1 on its canvas
/// (never "No picture open" beside a full Steps panel).
fn first_step_to_open(has_picture: bool, wanted: bool, steps: usize) -> Option<usize> {
    (!has_picture && wanted && steps > 0).then_some(0)
}

#[cfg(test)]
mod first_step_tests {
    use super::first_step_to_open as f;

    /// AC B2: opened with steps and no picture -> step 1; otherwise nothing is opened.
    #[test]
    fn b2_opens_step_one_only_when_there_is_no_picture() {
        assert_eq!(f(false, true, 2), Some(0));
        assert_eq!(f(true, true, 2), None, "a picture was given");
        assert_eq!(f(false, false, 2), None, "a file is coming");
        assert_eq!(f(false, true, 0), None, "no steps");
    }
}

/// hunt064 (stability pass, 0.6.4): regression proof for H-01 (the fix is `shared::replace::replace_file`).
#[cfg(test)]
mod hunt064 {
    /// H-01: the user confirmed "Replace" in the Save dialog; the write then fails (a full disk).
    /// The ORIGINAL file must survive (it was once truncated first, and the failure path deleted
    /// it: the user lost both the old and the new picture).
    #[test]
    fn h01_a_failed_confirmed_overwrite_keeps_the_original() {
        let dir = crate::shared::paths::test_dir("hunt064-h01");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("holiday.png");
        std::fs::write(&path, b"the user's original picture").unwrap();
        let fail = |_: &mut std::fs::File| Err(std::io::Error::other("disk full"));
        assert!(super::write_file_with(&path, true, fail).is_err());
        assert_eq!(
            std::fs::read(&path).ok().as_deref(),
            Some(&b"the user's original picture"[..]),
            "a failed overwrite destroyed the original"
        );
    }
}

/// fuzz064 F5: Studio's Open picture decodes whatever size a file's header claims.
#[cfg(test)]
mod fuzz064 {
    /// A 631-byte JPEG (one 8x8 block of data) whose header says 12000 x 12000 px is decoded
    /// in full: ~1 GB peak and ~1 s in a release build per file (several files open at once,
    /// up to 8 in parallel). The picture's claimed pixels are not weighed against the file.
    /// Fails today (slowly in a debug build: ~20 s).
    #[test]
    fn fuzz064_a_tiny_jpeg_claiming_a_huge_size_is_refused() {
        let img = image::RgbImage::from_pixel(8, 8, image::Rgb([200, 10, 10]));
        let mut jpg = Vec::new();
        img.write_to(
            &mut std::io::Cursor::new(&mut jpg),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
        // SOF0: FF C0, length (2), precision (1), height (2), width (2)
        let sof = jpg.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        jpg[sof + 5..sof + 7].copy_from_slice(&12000u16.to_be_bytes());
        jpg[sof + 7..sof + 9].copy_from_slice(&12000u16.to_be_bytes());
        let dir = std::env::temp_dir().join(format!("oc-fuzz064-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bomb.jpg");
        std::fs::write(&path, &jpg).unwrap();
        let read = super::read_picture(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            read.is_err(),
            "a {} byte file became a {:?} px picture",
            jpg.len(),
            read.map(|c| (c.width, c.height)).ok()
        );
    }

    /// A big but ordinary picture (a flat 10000 x 6000 diagram, tiny on disk) still opens.
    #[test]
    fn a_big_flat_png_opens() {
        let img = image::GrayImage::from_pixel(10_000, 6_000, image::Luma([255]));
        let dir = std::env::temp_dir().join(format!("oc-fuzz064-flat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("flat.png");
        img.save(&path).unwrap();
        let read = super::read_picture(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read.map(|c| (c.width, c.height)), Ok((10_000, 6_000)));
    }
}
