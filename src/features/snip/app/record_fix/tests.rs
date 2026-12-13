//! The v0.6.3 recording fixes (bug hunt, 13 findings): one test per finding, named by its number.
use super::*;

fn config(videos: &Path, music: &Path) -> crate::shared::config::Config {
    let mut c = crate::shared::config::Config::default();
    c.snip.recording.video_folder = videos.display().to_string();
    c.snip.recording.audio_folder = music.display().to_string();
    c
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// An app that is recording `rec-1.mp4` (with content) in `dir`, the session's note in place.
fn recording_in(dir: &Path, audio_only: bool) -> (App, PathBuf) {
    let path = dir.join("rec-1.mp4");
    std::fs::write(&path, b"a real recording").unwrap();
    files::mark_live(&path);
    let mut app = App::idle(iced::window::Id::unique());
    app.rec.real = Some(Real::with_fault_at(Fault::Cancelled, "", path.clone()));
    app.rec.state = State::Recording { audio_only };
    app.rec.bar.audio_only = audio_only;
    (app, path)
}

/// What the next start offers from `dir`.
fn offered(dir: &Path) -> Option<PathBuf> {
    let mut next = App::idle(iced::window::Id::unique());
    let _ = next.record_offer_leftovers_in(dir, None, false);
    next.rec.file.clone()
}

/// H1: Quit (or Restart-to-update) while recording does what a Stop does: with the default
/// "Save recordings when they stop" the file is in the save folder, not in the hidden temp one.
#[test]
fn h1_quit_while_recording_saves_like_a_stop() {
    let dir = crate::shared::paths::test_dir("h1-save");
    let videos = dir.join("Videos");
    let (mut app, path) = recording_in(&dir, false);
    let c = config(&videos, &dir.join("Music"));
    assert!(
        c.snip.recording.save_on_stop && !c.snip.history,
        "the defaults"
    );
    crate::shared::config::with_test_config(c, || app.record_shutdown());
    assert_eq!(names(&videos).len(), 1, "saved into the save folder");
    assert!(!path.exists(), "moved out of temp");
    assert!(
        app.rec
            .file
            .as_ref()
            .is_some_and(|f| f.starts_with(&videos))
    );
    assert_eq!(
        offered(&dir),
        None,
        "a saved recording is not offered again"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// H1: with Save on Stop off, or when the save cannot finish, the file is offered ONCE at the
/// next start like a crash leftover (and kept, never deleted).
#[test]
fn h1_quit_without_a_save_offers_the_file_once() {
    for save_on_stop in [false, true] {
        let dir = crate::shared::paths::test_dir("h1-offer");
        let (mut app, path) = recording_in(&dir, false);
        let mut c = config(&dir.join("Videos"), &dir.join("Music"));
        c.snip.recording.save_on_stop = save_on_stop;
        if save_on_stop {
            // a save folder that cannot be made: a file stands where the folder should be
            std::fs::write(dir.join("blocked"), b"x").unwrap();
            c.snip.recording.video_folder =
                dir.join("blocked").join("Videos").display().to_string();
        }
        crate::shared::config::with_test_config(c, || app.record_shutdown());
        assert!(path.exists(), "kept (save on stop: {save_on_stop})");
        assert_eq!(
            offered(&dir),
            Some(path.clone()),
            "offered at the next start"
        );
        assert_eq!(offered(&dir), None, "once only");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// An app whose write failed ("What was recorded before is kept"): the card is up on `file`.
fn write_failed_in(dir: &Path) -> (App, PathBuf) {
    let file = dir.join("rec-1.mp4");
    std::fs::write(&file, b"twenty minutes of film").unwrap();
    files::mark_live(&file);
    files::end_live(&file); // `finish` ends the note whatever the error
    let mut app = App::idle(iced::window::Id::unique());
    app.rec.state = State::Stopping { audio_only: false };
    let done = Flushed {
        poster: None,
        wave: Vec::new(),
        file: Some(file.clone()),
        error: Some("disk".into()),
        nothing: false,
    };
    let _ = app.record_flushed(done, Instant::now());
    assert_eq!(app.rec.state, State::Error(Fault::WriteFailed));
    (app, file)
}

/// H2: the write-failed card's "Save what was recorded" moves the kept part into the save folder.
#[test]
fn h2_the_write_failed_card_saves_what_was_kept() {
    let dir = crate::shared::paths::test_dir("h2-keep");
    let videos = dir.join("Videos");
    let (mut app, file) = write_failed_in(&dir);
    crate::shared::config::with_test_config(config(&videos, &dir.join("Music")), || {
        let _ = app.on_record_bar(record_bar::Msg::Keep);
    });
    assert_eq!(names(&videos).len(), 1, "saved");
    assert!(
        !file.exists() && !files::awaiting_offer(&file),
        "moved, and no leftover note"
    );
    assert_eq!(app.rec.state, State::Idle, "the card goes");
    assert_eq!(offered(&dir), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// H2: a card that is just closed leaves the file to be offered once at the next start.
#[test]
fn h2_a_closed_write_failed_card_is_offered_once() {
    let dir = crate::shared::paths::test_dir("h2-dismiss");
    let (mut app, file) = write_failed_in(&dir);
    let _ = app.record_event(Event::Dismiss, Instant::now());
    assert_eq!(app.rec.state, State::Idle);
    assert!(file.exists(), "kept");
    assert_eq!(offered(&dir), Some(file), "offered at the next start");
    assert_eq!(offered(&dir), None, "once only");
    let _ = std::fs::remove_dir_all(&dir);
}

/// H2: the tray's menu for the card has the same way to the kept file.
#[test]
fn h2_the_tray_card_has_save_what_was_kept() {
    use crate::features::snip::record::placement::tray_rows;
    assert!(tray_rows(State::Error(Fault::WriteFailed)).contains(&Row::Keep));
}

/// An offered crash leftover whose length nobody can read (a `.webm`): the widget shows 0:00.
fn unknown_length_in(dir: &Path) -> (App, PathBuf) {
    let file = dir.join("rec-1.webm");
    std::fs::write(&file, vec![7u8; 4096]).unwrap();
    files::mark_live(&file);
    let mut app = App::idle(iced::window::Id::unique());
    let _ = app.record_offer_leftovers_in(dir, None, false);
    assert_eq!(app.rec.file.as_ref(), Some(&file));
    assert_eq!(app.windows.record_thumb().unwrap().duration, Duration::ZERO);
    (app, file)
}

/// M3: an export of a recording of unknown length covers the whole file, not its first second;
/// a GIF follows its own length rule.
#[test]
fn m3_an_unknown_length_is_never_cut_to_one_second() {
    for (item, want) in [
        (Item::NoSound, length::OPEN_END),
        (Item::SoundOnly, length::OPEN_END),
        (Item::Gif, platform::encode::gif_clip::MAX_LEN),
    ] {
        let dir = crate::shared::paths::test_dir("m3-export");
        let (mut app, _) = unknown_length_in(&dir);
        let c = config(&dir.join("Videos"), &dir.join("Music"));
        crate::shared::config::with_test_config(c, || {
            let _ = app.export_from_result(item);
        });
        let job = app.rec.trim_job.take().expect("the export runs");
        job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(job.kept_duration, want, "{item:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// M3: the trim view of such a file opens on the whole file (its handles at the ends), and the
/// length read later by the worker reaches the widget.
#[test]
fn m3_the_trim_view_and_the_widget_use_the_length_once_it_is_read() {
    let dir = crate::shared::paths::test_dir("m3-trim");
    let (mut app, file) = unknown_length_in(&dir);
    let _ = app.open_trim_player();
    // (the handles and Exact stay off until the length is known)
    let tp = app.windows.trim_player_mut().unwrap();
    assert!(!tp.known);
    assert_eq!(
        tp.update(trim_player::Msg::DragStart(
            crate::shared::kit::recording::TrimTarget::End,
            0.5
        )),
        trim_player::Action::None
    );
    assert_eq!(
        tp.update(trim_player::Msg::Key(trim_player::TrimKey::Left {
            coarse: false
        })),
        trim_player::Action::None
    );
    assert!(!tp.changed());
    let (tx, rx) = std::sync::mpsc::channel();
    app.rec.length_probe = Some((file, rx));
    tx.send(Some(Duration::from_secs(95))).unwrap();
    app.tick_length_probe();
    // ... and the probe's answer reaches the OPEN view
    let tp = app.windows.trim_player_mut().unwrap();
    assert!(tp.known);
    assert_eq!(tp.range.duration, Duration::from_secs(95));
    assert_ne!(
        tp.update(trim_player::Msg::DragStart(
            crate::shared::kit::recording::TrimTarget::End,
            0.5
        )),
        trim_player::Action::None
    );
    assert_eq!(app.rec.kept, Some(Duration::from_secs(95)));
    assert_eq!(
        app.windows.record_thumb().unwrap().duration,
        Duration::from_secs(95)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A result card over `file` that shows `shown` as its length, and a save job whose answer is
/// already waiting: `res`.
fn card_with_a_finished_job(
    file: &Path,
    shown: Duration,
    res: Result<PathBuf, String>,
    replace_original: bool,
    export: Option<ExportInfo>,
) -> App {
    let mut app = App::idle(iced::window::Id::unique());
    app.rec.file = Some(file.to_path_buf());
    app.rec.state = State::Result { audio_only: false };
    app.rec.kept = Some(shown);
    let _ = app.record_show(Instant::now());
    let (_ptx, progress) = std::sync::mpsc::channel();
    let (dtx, done) = std::sync::mpsc::channel();
    dtx.send(res).unwrap();
    app.rec.trim_job = Some(TrimJob {
        cancel: Default::default(),
        progress,
        done,
        replace_original,
        kept_duration: Duration::from_secs(3),
        export,
    });
    app
}

/// M4: after an in-place keyframe cut the widget (and the next trim) use the new file's real
/// length, not `end - start` of the cut.
#[test]
fn m4_a_cut_in_place_reads_the_files_real_length() {
    let dir = crate::shared::paths::test_dir("m4");
    let file = dir.join("rec-1.mp4");
    std::fs::write(&file, length::tests::mp4_with(0)).unwrap(); // 5.5 s
    let mut app =
        card_with_a_finished_job(&file, Duration::from_secs(30), Ok(file.clone()), true, None);
    let _ = app.tick_trim_player();
    assert!(app.rec.trim_job.is_none());
    assert_eq!(app.rec.kept, Some(Duration::from_millis(5500)));
    assert_eq!(
        app.windows.record_thumb().unwrap().duration,
        Duration::from_millis(5500),
        "not the 3 s the cut asked for"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// M5: Stop pressed after the commit reports the finished save: the job stays until the beat
/// reads its answer (the commit and the Stop can cross), and the widget says where it was
/// saved. Nothing is dropped silently, from the widget's Stop and from the trim view's.
#[test]
fn m5_stop_after_the_commit_reports_the_result() {
    let dir = crate::shared::paths::test_dir("m5");
    let file = dir.join("rec-1.mp4");
    std::fs::write(&file, b"film").unwrap();
    let saved = dir.join("export.mp4");
    std::fs::write(&saved, b"cut").unwrap();
    let info = ExportInfo {
        folder: "Videos/OpenCircle".into(),
        widget: true,
        copy: false,
    };
    let mut app = card_with_a_finished_job(
        &file,
        Duration::from_secs(30),
        Ok(saved.clone()),
        false,
        Some(info),
    );
    let _ = app.on_record_result(thumb::Msg::StopExport);
    assert!(app.rec.trim_job.is_some(), "the beat reads its answer");
    let _ = app.tick_trim_player();
    assert!(app.rec.trim_job.is_none());
    let words = t!(rec_saved_in).replace("{}", "Videos/OpenCircle");
    assert!(
        app.windows.toasts().iter().any(|(w, _)| *w == words),
        "{:?}",
        app.windows.toasts()
    );
    // a job that had not committed answers "stopped": quiet, the widget is back
    let (_ptx, progress) = std::sync::mpsc::channel();
    let (dtx, done) = std::sync::mpsc::channel();
    let cancel: std::sync::Arc<std::sync::atomic::AtomicBool> = Default::default();
    app.rec.trim_job = Some(TrimJob {
        cancel: cancel.clone(),
        progress,
        done,
        replace_original: false,
        kept_duration: Duration::from_secs(3),
        export: None,
    });
    let _ = app.on_record_result(thumb::Msg::StopExport);
    assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
    dtx.send(Err(trim::CANCELLED.into())).unwrap();
    let _ = app.tick_trim_player();
    assert!(app.rec.trim_job.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// M5: the same from the trim view's Stop (StopSaving): a commit that crossed the Stop is
/// reported ("Saved"), not dropped.
#[test]
fn m5_the_trim_views_stop_after_the_commit_reports_the_result() {
    let dir = crate::shared::paths::test_dir("m5-view");
    let (mut app, file) = unknown_length_in(&dir);
    let _ = app.open_trim_player();
    let (_ptx, progress) = std::sync::mpsc::channel();
    let (dtx, done) = std::sync::mpsc::channel();
    dtx.send(Ok(file)).unwrap();
    app.rec.trim_job = Some(TrimJob {
        cancel: Default::default(),
        progress,
        done,
        replace_original: false,
        kept_duration: Duration::from_secs(3),
        export: None,
    });
    let _ = app.on_trim_player(trim_player::Msg::StopSaving);
    assert!(app.rec.trim_job.is_some(), "the beat reads its answer");
    let _ = app.tick_trim_player();
    assert!(app.rec.trim_job.is_none());
    assert!(
        app.windows
            .toasts()
            .iter()
            .any(|(w, _)| *w == t!(trim_saved)),
        "{:?}",
        app.windows.toasts()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// M6: a start refused for low disk or an unusable folder ends in a card of its own (and the
/// tray's menu of it), not the desktop's refusal.
#[test]
fn m6_a_low_disk_start_ends_in_its_own_card() {
    use crate::features::snip::record::placement::tray_rows;
    for (fault, note) in [
        (Fault::DiskLow, Row::ErrDisk),
        (Fault::TempFolder, Row::ErrFolder),
    ] {
        let mut app = App::idle(iced::window::Id::unique());
        app.rec.state = State::Recording { audio_only: false };
        let _ = app.record_event(Event::StartFailed(fault), Instant::now());
        assert_eq!(app.rec.state, State::Error(fault));
        assert!(tray_rows(app.rec.state).contains(&note), "{fault:?}");
    }
}

/// Polls `app`'s beat until `done` holds (or a deadline): tests never sleep a fixed time.
fn beat_until(app: &mut App, done: impl Fn(&App) -> bool) {
    let mut at = app.rec.last_beat;
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(app) && Instant::now() < deadline {
        at += Duration::from_millis(50);
        let _ = app.on_record_tick(at);
        std::thread::yield_now();
    }
    assert!(done(app), "the beat never got there");
}

/// A result card over `temp`, a save into `res` on a worker already answered.
fn card_with_a_move(temp: &Path, kind: MoveKind, res: std::io::Result<PathBuf>) -> App {
    let mut app = App::idle(iced::window::Id::unique());
    app.rec.file = Some(temp.to_path_buf());
    app.rec.in_use = true;
    app.rec.state = State::Result { audio_only: false };
    let _ = app.record_show(Instant::now());
    let (tx, done) = std::sync::mpsc::channel();
    tx.send(res).unwrap();
    app.rec.moving = Some(Moving {
        from: temp.to_path_buf(),
        done,
        cancel: Default::default(),
        kind,
    });
    if let Some(t) = app.windows.record_thumb_mut() {
        t.moving = true;
    }
    app
}

/// M7: a move that cannot be a rename (another drive) runs on a worker: `move_away` answers at
/// once with the receiver, and a failed copy leaves the original.
#[test]
fn m7_a_copy_across_drives_runs_off_the_ui_thread() {
    let dir = crate::shared::paths::test_dir("m7-away");
    let from = dir.join("rec-1.mp4");
    std::fs::write(&from, b"film").unwrap();
    // a folder that is not there: no rename, no copy (what a vanished drive does)
    let Moved::Later(done, _) = move_away(from.clone(), dir.join("gone").join("a.mp4")) else {
        panic!("a rename that fails is a worker's job");
    };
    assert!(done.recv_timeout(Duration::from_secs(20)).unwrap().is_err());
    assert_eq!(std::fs::read(&from).unwrap(), b"film", "the original stays");
    // one drive: done at once, nothing to wait for
    let Moved::Now(Ok(to)) = move_away(from.clone(), dir.join("b.mp4")) else {
        panic!("a rename is instant");
    };
    assert!(to.exists() && !from.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// M7: the answer of the worker is applied on the beat: the card says where the file went (Save
/// on Stop), or that it is kept (a failure); the Save button's move closes the card.
#[test]
fn m7_the_beat_applies_the_workers_answer() {
    let dir = crate::shared::paths::test_dir("m7-tick");
    let (temp, saved) = (dir.join("rec-1.mp4"), dir.join("saved.mp4"));
    std::fs::write(&temp, b"film").unwrap();
    std::fs::write(&saved, b"film").unwrap();
    // Save on Stop: the answer is Ok
    let mut app = card_with_a_move(&temp, MoveKind::OnStop, Ok(saved.clone()));
    let _ = app.tick_move();
    assert_eq!(app.rec.file.as_ref(), Some(&saved));
    assert!(app.rec.saved_label.is_some() && app.rec.moving.is_none());
    let t = app.windows.record_thumb().unwrap();
    assert!(!t.moving && t.saved_label.is_some());
    // ... and an error: kept, "Not saved . Save", with the error's words
    let mut app = card_with_a_move(&temp, MoveKind::OnStop, Err(std::io::Error::other("full")));
    let _ = app.tick_move();
    assert_eq!(app.rec.file.as_ref(), Some(&temp), "kept");
    assert!(
        app.windows
            .record_thumb()
            .is_some_and(|t| !t.moving && t.saved_label.is_none())
    );
    assert!(
        app.windows
            .toasts()
            .iter()
            .any(|(w, _)| w == t!(rec_save_failed))
    );
    // the card's Save: the card goes
    let mut app = card_with_a_move(&temp, MoveKind::Save, Ok(saved));
    let _ = app.tick_move();
    assert_eq!(app.rec.state, State::Idle);
    assert!(app.rec.file.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// M7: Save into a folder on another drive (/dev/shm is one on Linux) ends on the beat with the
/// file in place, whether the OS renamed it or the worker copied it.
#[test]
fn m7_save_into_another_drive_ends_on_the_beat() {
    let dir = crate::shared::paths::test_dir("m7-save");
    let temp = dir.join("rec-1.mp4");
    std::fs::write(&temp, b"film").unwrap();
    let other = Path::new("/dev/shm").join(format!("oc-m7-{}", std::process::id()));
    let target = match other.parent().is_some_and(Path::exists) {
        true => other.clone(),
        false => dir.join("Videos"),
    };
    let mut app = App::idle(iced::window::Id::unique());
    app.rec.file = Some(temp.clone());
    app.rec.state = State::Result { audio_only: false };
    let _ = app.record_show(Instant::now());
    let _ = app.record_save(Some(target.clone()));
    beat_until(&mut app, |a| a.rec.moving.is_none());
    assert_eq!(app.rec.state, State::Idle, "the card closed");
    assert_eq!(names(&target).len(), 1);
    assert!(!temp.exists(), "moved");
    let _ = std::fs::remove_dir_all(&target);
    let _ = std::fs::remove_dir_all(&dir);
}

/// L10 (and M7): Save, Delete and Close while a save runs say so and change nothing; the save
/// is neither cancelled nor left without its file.
#[test]
fn l10_save_delete_and_close_wait_for_a_running_save() {
    let dir = crate::shared::paths::test_dir("l10");
    let file = dir.join("rec-1.mp4");
    std::fs::write(&file, b"film").unwrap();
    let saved = dir.join("export.mp4");
    for how in 0..2 {
        let mut app = match how {
            // an export on a worker
            0 => {
                let mut a = card_with_a_finished_job(
                    &file,
                    Duration::from_secs(30),
                    Ok(saved.clone()),
                    false,
                    None,
                );
                // (running: its answer has not come)
                let (_ptx, progress) = std::sync::mpsc::channel();
                let (_dtx, done) = std::sync::mpsc::channel();
                a.rec.trim_job = Some(TrimJob {
                    cancel: Default::default(),
                    progress,
                    done,
                    replace_original: false,
                    kept_duration: Duration::from_secs(3),
                    export: None,
                });
                a
            }
            // a copy across drives
            _ => {
                let (tx, done) = std::sync::mpsc::channel::<std::io::Result<PathBuf>>();
                std::mem::forget(tx); // (never answers)
                let mut a = card_with_a_move(&file, MoveKind::Save, Ok(saved.clone()));
                a.rec.moving = Some(Moving {
                    from: file.clone(),
                    done,
                    cancel: Default::default(),
                    kind: MoveKind::Save,
                });
                a
            }
        };
        let busy = match how {
            0 => t!(export_busy),
            _ => t!(rec_move_busy),
        };
        for press in [thumb::Msg::Save, thumb::Msg::Delete, thumb::Msg::Close] {
            let before = app.windows.toasts().len();
            let _ = app.on_record_result(press);
            assert!(
                app.windows
                    .toasts()
                    .iter()
                    .skip(before)
                    .any(|(w, _)| w == busy),
                "{press:?} says a save is running ({how})"
            );
            assert_eq!(
                app.rec.state,
                State::Result { audio_only: false },
                "{press:?}"
            );
            assert_eq!(app.rec.file.as_ref(), Some(&file), "{press:?}");
            assert!(
                app.rec.trim_job.is_some() || app.rec.moving.is_some(),
                "{press:?}"
            );
        }
        assert!(file.exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// M8: Quit during an export stops it and deletes its partial `.trim-` file; the save folder is
/// left with what it had.
#[test]
fn m8_quit_stops_a_running_export_and_leaves_no_partial_file() {
    let dir = crate::shared::paths::test_dir("m8");
    let (videos, music) = (dir.join("Videos"), dir.join("Music"));
    let src = dir.join("rec-1.mp4");
    std::fs::File::create(&src)
        .unwrap()
        .set_len(400 << 20)
        .unwrap(); // a long recording
    let mut app = App::idle(iced::window::Id::unique());
    app.rec.file = Some(src);
    app.rec.state = State::Result { audio_only: false };
    crate::shared::config::with_test_config(config(&videos, &music), || {
        let _ = app.start_trim_save(
            false,
            trim::TrimRange::full(Duration::from_secs(60)),
            false,
            Cut::Copy,
        );
        assert!(app.rec.trim_job.is_some(), "the copy runs");
        app.record_shutdown();
    });
    assert!(app.rec.trim_job.is_none(), "stopped");
    let left: Vec<String> = names(&videos)
        .into_iter()
        .filter(|n| n.starts_with(".trim-"))
        .collect();
    assert!(left.is_empty(), "no partial file: {left:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// L9: an audio recording's Save as copy (and every other write of it) goes to the sound's save
/// folder, not the video's.
#[test]
fn l9_audio_goes_to_the_music_folder() {
    let dir = crate::shared::paths::test_dir("l9");
    let (videos, music) = (dir.join("Videos"), dir.join("Music"));
    let src = dir.join("rec-1.ogg");
    std::fs::write(&src, b"OggS sound").unwrap();
    crate::shared::config::with_test_config(config(&videos, &music), || {
        let (a, v) = (
            copy_target(&src, true).unwrap(),
            copy_target(&src, false).unwrap(),
        );
        assert!(
            a.starts_with(&music) && v.starts_with(&videos),
            "{a:?} {v:?}"
        );
        let sound = export_target(&src, Item::SoundOnly, true).unwrap();
        assert!(sound.starts_with(&music), "{sound:?}");
        // F8: "Save sound only" of a VIDEO recording writes a sound file: Music too
        let from_video = export_target(&dir.join("rec-2.mp4"), Item::SoundOnly, false).unwrap();
        assert!(from_video.starts_with(&music), "{from_video:?}");
        let no_sound = export_target(&dir.join("rec-2.mp4"), Item::NoSound, false).unwrap();
        assert!(no_sound.starts_with(&videos), "{no_sound:?}");
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// L11: the audio countdown counts what Settings > Capture says (3, 5, 10 s), like the video's.
#[test]
fn l11_the_audio_countdown_follows_the_setting() {
    for (secs, want) in [(3, 3), (5, 5), (10, 10)] {
        let mut c = crate::shared::config::Config::default();
        c.snip.recording.countdown = secs;
        let mut app = App::idle(iced::window::Id::unique());
        crate::shared::config::with_test_config(c, || {
            let _ = app.record_audio_counted(Instant::now());
        });
        // (0 = off is the state machine's own test: one step, skipped at once)
        assert_eq!(app.rec.state, State::AudioCountdown(want), "{secs} s");
        assert_eq!(app.rec.bar.countdown, secs);
    }
}

/// L12: a pick under the smallest recordable size is refused at the pick (it stays open, with
/// its hint) and never reaches the recorder; a normal one goes on to the Ready bar.
#[test]
fn l12_a_tiny_pick_is_refused_at_the_pick() {
    let at = |w: f32, h: f32| Rectangle::new(Point::new(100.0, 100.0), Size::new(w, h));
    let mut app = crate::app::tests::snipping_on(1280, 720, at(300.0, 200.0));
    let _ = app.record_picked(at(1.0, 400.0));
    assert!(!app.o.is_none(), "the pick stays open");
    assert_eq!(app.rec.state, State::Idle, "nothing reached the recorder");
    assert!(matches!(&app.o.purpose, crate::app::message::Purpose::Snip(s) if s.hinting));
    let _ = app.record_picked(at(10.0, 10.0));
    assert_eq!(app.rec.state, State::Idle);
    let _ = app.record_picked(at(300.0, 200.0));
    assert_eq!(
        app.rec.state,
        State::Picking,
        "a real area opens the Ready bar"
    );
}

/// L13: an area that is not wholly on the screen it is recorded on is said so.
#[test]
fn l13_an_area_across_screens_is_noticed() {
    let screen = Rectangle::new(Point::new(0.0, 0.0), Size::new(1920.0, 1080.0));
    let r = |x, y, w, h| Rectangle::new(Point::new(x, y), Size::new(w, h));
    assert!(!crosses(r(100.0, 100.0, 500.0, 400.0), screen), "inside");
    assert!(!crosses(screen, screen), "the whole screen");
    assert!(
        crosses(r(1700.0, 100.0, 500.0, 400.0), screen),
        "over the right edge"
    );
    assert!(
        crosses(r(3000.0, 100.0, 500.0, 400.0), screen),
        "wholly on another screen"
    );
}

/// H1 (round 2): a flush that never answers (a long finalize, a stuck encoder) still leaves the
/// session's file with its `.live` note: it is offered once at the next start, never lost.
#[test]
fn h1_a_flush_that_never_answers_is_offered_once() {
    let dir = crate::shared::paths::test_dir("h1-slow");
    let (mut app, path) = recording_in(&dir, false);
    // (the flush the stop began: it never answers; tx is held)
    let _ = app.rec.real.as_mut().unwrap().flush_async();
    let (_tx, rx) = std::sync::mpsc::channel();
    app.rec.flushing = Some(rx);
    crate::shared::config::with_test_config(
        config(&dir.join("Videos"), &dir.join("Music")),
        || app.record_shutdown_within(Duration::from_millis(100)),
    );
    assert!(
        path.exists() && files::awaiting_offer(&path),
        "kept, still live"
    );
    assert_eq!(offered(&dir), Some(path), "offered at the next start");
    assert_eq!(offered(&dir), None, "once only");
    let _ = std::fs::remove_dir_all(&dir);
}

/// H1/M7 (round 2): a save on a worker is waited for at quit in ANY state; one that does not end
/// in time is stopped and the file is offered once (never lost to temp); one that ends is done.
#[test]
fn h1_a_pending_move_at_quit_is_finished_or_offered_once() {
    // times out: the worker is told to stop, the original is marked
    let dir = crate::shared::paths::test_dir("h1-move-slow");
    let temp = dir.join("rec-1.mp4");
    std::fs::write(&temp, b"film").unwrap();
    let (tx, done) = std::sync::mpsc::channel::<std::io::Result<PathBuf>>();
    let cancel: std::sync::Arc<std::sync::atomic::AtomicBool> = Default::default();
    let mut app = card_with_a_move(&temp, MoveKind::Save, Ok(temp.clone()));
    app.rec.moving = Some(Moving {
        from: temp.clone(),
        done,
        cancel: cancel.clone(),
        kind: MoveKind::Save,
    });
    crate::shared::config::with_test_config(
        config(&dir.join("Videos"), &dir.join("Music")),
        || app.record_shutdown_within(Duration::from_millis(100)),
    );
    assert!(
        cancel.load(std::sync::atomic::Ordering::Relaxed),
        "told to stop"
    );
    assert!(app.rec.moving.is_none());
    assert!(temp.exists(), "the original stays");
    assert_eq!(offered(&dir), Some(temp), "offered once at the next start");
    drop(tx);
    let _ = std::fs::remove_dir_all(&dir);
    // answers in time: saved, nothing to offer
    let dir = crate::shared::paths::test_dir("h1-move-ok");
    let (temp, saved) = (dir.join("rec-1.mp4"), dir.join("saved.mp4"));
    std::fs::write(&saved, b"film").unwrap();
    let mut app = card_with_a_move(&temp, MoveKind::Save, Ok(saved));
    crate::shared::config::with_test_config(
        config(&dir.join("Videos"), &dir.join("Music")),
        || app.record_shutdown_within(Duration::from_secs(5)),
    );
    assert!(app.rec.moving.is_none());
    assert_eq!(offered(&dir), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// M7 (round 2): while a save runs nothing starts another recording over the file, nothing
/// closes the card, and a second press of Save what was recorded starts no second copy.
#[test]
fn m7_while_a_save_runs_nothing_starts_closes_or_repeats() {
    let dir = crate::shared::paths::test_dir("m7-guards");
    let (mut app, file) = write_failed_in(&dir);
    let (_tx, done) = std::sync::mpsc::channel();
    app.rec.moving = Some(Moving {
        from: file.clone(),
        done,
        cancel: Default::default(),
        kind: MoveKind::Save,
    });
    let before = app.rec.moving.is_some();
    for ev in [
        Event::Dismiss,
        Event::Esc,
        Event::Discard,
        Event::StartVideo,
        Event::Key,
    ] {
        let _ = app.record_event(ev, Instant::now());
        assert_eq!(app.rec.state, State::Error(Fault::WriteFailed), "{ev:?}");
    }
    let _ = app.record_key(false, Instant::now());
    let _ = app.record_key(true, Instant::now());
    let _ = app.record_audio_counted(Instant::now());
    let _ = app.on_record_bar(record_bar::Msg::Retry);
    let _ = app.on_record_bar(record_bar::Msg::Keep);
    assert_eq!(app.rec.state, State::Error(Fault::WriteFailed));
    assert!(before && app.rec.moving.is_some(), "the one copy goes on");
    assert_eq!(app.rec.file.as_ref(), Some(&file));
    assert!(app.record_beating(), "the beat runs while it copies");
    // the words say to wait (a copy has no Stop)
    assert!(
        app.windows
            .toasts()
            .iter()
            .any(|(w, _)| *w == t!(rec_move_busy))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// M7 (round 2): the trim view, the exports and Copy wait for a copy across drives too.
#[test]
fn m7_the_trim_view_exports_and_copy_wait_for_a_move() {
    let dir = crate::shared::paths::test_dir("m7-wait");
    let file = dir.join("rec-1.mp4");
    std::fs::write(&file, b"film").unwrap();
    let mut app = card_with_a_move(&file, MoveKind::Save, Ok(file.clone()));
    let _ = app.open_trim_player();
    assert!(app.windows.trim_player().is_none(), "no trim view");
    let _ = app.export_from_result(Item::NoSound);
    assert!(app.rec.trim_job.is_none(), "no export");
    let before = app.windows.toasts().len();
    let _ = app.record_action(Act::Copy);
    assert!(app.windows.toasts().len() > before, "Copy says to wait");
    let _ = std::fs::remove_dir_all(&dir);
}

/// M4 (round 2): a `.webm` after an in-place cut has no header length: the real one is read by
/// the probe (the planned length stands until then).
#[test]
fn m4_a_cut_webm_starts_the_length_probe() {
    let dir = crate::shared::paths::test_dir("m4-webm");
    let file = dir.join("rec-1.webm");
    std::fs::write(&file, vec![7u8; 4096]).unwrap();
    let mut app =
        card_with_a_finished_job(&file, Duration::from_secs(30), Ok(file.clone()), true, None);
    let _ = app.tick_trim_player();
    assert!(
        app.rec.length_probe.is_some(),
        "the probe reads the real length"
    );
    assert_eq!(app.rec.kept, Some(Duration::from_secs(3)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// M8 (round 2): the start-up sweep of stale `.trim-` files is wired into the start, in the
/// temp folder and the save folders, on a worker (polled).
#[test]
fn m8_the_start_sweeps_stale_save_temps_in_the_save_folders() {
    let dir = crate::shared::paths::test_dir("m8-boot");
    let (videos, music) = (dir.join("Videos"), dir.join("Music"));
    std::fs::create_dir_all(&videos).unwrap();
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    let stale = videos.join(".trim-4242-1.mp4");
    let mine = videos.join("holiday.mp4");
    for f in [&stale, &mine] {
        std::fs::write(f, b"x").unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(f)
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    let mut app = App::idle(iced::window::Id::unique());
    crate::shared::config::with_test_config(config(&videos, &music), || {
        let _ = app.record_offer_leftovers();
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    while stale.exists() && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert!(!stale.exists(), "swept");
    assert!(mine.exists(), "the user's own file is never touched");
    let _ = std::fs::remove_dir_all(&dir);
}

/// H2 (round 3): quitting from the write-failed card WITH a real session (its path is the kept
/// file) keeps the note `record_flushed` set: the file is offered once at the next start.
#[test]
fn h2_quit_from_the_write_failed_card_still_offers_the_file_once() {
    let dir = crate::shared::paths::test_dir("h2-quit");
    let (mut app, file) = write_failed_in(&dir);
    app.rec.real = Some(Real::with_fault_at(Fault::Cancelled, "", file.clone()));
    app.record_shutdown_within(Duration::from_millis(100));
    assert!(
        file.exists() && files::awaiting_offer(&file),
        "kept, still live"
    );
    assert_eq!(offered(&dir), Some(file), "offered at the next start");
    assert_eq!(offered(&dir), None, "once only");
    let _ = std::fs::remove_dir_all(&dir);
}

/// F9 (v0.6.3 RC pass): Save (and "Save as MP4") on a recording that already sits in the save
/// folder leaves it as it is: no new time-stamped name.
#[test]
fn f9_saving_a_file_that_is_already_in_the_save_folder_changes_nothing() {
    let dir = crate::shared::paths::test_dir("f9");
    let folder = dir.join("Videos");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("OpenCircle-2026-12-12_19-48-53.mp4");
    std::fs::write(&file, b"film").unwrap();
    let mut app = App::idle(iced::window::Id::unique());
    app.rec.file = Some(file.clone());
    app.rec.state = State::Result { audio_only: false };
    let _ = app.record_show(Instant::now());
    let _ = app.record_save(Some(folder.clone()));
    assert_eq!(names(&folder), ["OpenCircle-2026-12-12_19-48-53.mp4"]);
    assert_eq!(std::fs::read(&file).unwrap(), b"film");
    assert_eq!(app.rec.state, State::Idle, "the card closed");
    let _ = std::fs::remove_dir_all(&dir);
}

/// F10: a leftover that is saved takes its `.offered` note with it.
#[test]
fn f10_a_saved_leftover_leaves_no_offered_note() {
    let dir = crate::shared::paths::test_dir("f10");
    let (tmp, folder) = (dir.join("tmp"), dir.join("Videos"));
    std::fs::create_dir_all(&tmp).unwrap();
    let file = tmp.join("rec-1.mp4");
    std::fs::write(&file, b"film").unwrap();
    files::mark_offered(&file);
    let mut app = App::idle(iced::window::Id::unique());
    app.rec.file = Some(file.clone());
    app.rec.state = State::Result { audio_only: false };
    let _ = app.record_show(Instant::now());
    let _ = app.record_save(Some(folder.clone()));
    beat_until(&mut app, |a| a.rec.moving.is_none());
    assert_eq!(names(&folder).len(), 1, "saved");
    assert_eq!(names(&tmp), Vec::<String>::new(), "no file, no note");
    let _ = std::fs::remove_dir_all(&dir);
}
