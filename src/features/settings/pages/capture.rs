//! Capture (design d07 a11; was Snip, with OpenCircle Studio's page folded in): four tool tabs
//! (Snip / Video / Audio / Studio: a view switch), each its own rows, and Saving always below.
//! Snip: its shortcuts, a calm note when Windows keeps Print Screen, where a picture opens, the
//! timer, the pointer, whether a pick is copied, the size and file, how tall a long capture may
//! grow, Recent captures. Video and Audio: what a recording starts with; Sound devices shared.
//! Studio: the Studio's own preferences rows (opening, saving, editing). Saving: the Pictures,
//! Videos and Audio folders and "Save recordings when they stop".
use crate::shared::kit::icon::Icon;
use crate::t;
use iced::Element;
use iced::widget::column;

use super::super::state::{CaptureTab, Message, MicChoice, RecFolder, Slot, State};
use super::{general, history, shortcuts};
use crate::shared::config::{
    FPS_CHOICES, Format, LONG_MAX, RecordingQuality, RecordingResolution, SnipAfter, SnipConfig,
    StudioOpenIn,
};
use crate::shared::kit::button::Kind;
use crate::shared::kit::choice_card::{Choice, Mark, choice_tabs};
use crate::shared::kit::section::section;
use crate::shared::kit::segmented::{boolean, segmented};
use crate::shared::kit::setting_row::{self, title};
use crate::shared::kit::text::muted;
use crate::shared::kit::tokens::Role;

fn off_on() -> [&'static str; 2] {
    [t!(c_off), t!(c_on)]
}

pub fn view(state: &State) -> Element<'_, Message> {
    column![
        tabs(state),
        tab(state, state.capture_tab),
        saving(state, state.capture_tab)
    ]
    .spacing(crate::shared::kit::tokens::settings::SECTION_GAP)
    .into()
}

/// Every tab's rows (the Settings search indexes each, whichever tab is showing).
pub(in crate::features::settings) fn tab(state: &State, tab: CaptureTab) -> Element<'_, Message> {
    match tab {
        CaptureTab::Snip => snip(state),
        CaptureTab::Video => video(state),
        CaptureTab::Audio => audio(state),
        CaptureTab::Studio => studio(state),
    }
}

fn tabs(state: &State) -> Element<'_, Message> {
    let cards = [
        Choice {
            mark: Mark::Glyph(Icon::Scissors.glyph()),
            title: t!(nav_snip),
            desc: t!(cap_snip_d),
        },
        Choice {
            mark: Mark::Glyph(Icon::Video.glyph()),
            title: t!(sn_mode_video),
            desc: t!(cap_video_d),
        },
        Choice {
            mark: Mark::Glyph(Icon::AudioLines.glyph()),
            title: t!(sn_mode_audio),
            desc: t!(cap_audio_d),
        },
        Choice {
            mark: Mark::Glyph(Icon::Sparkles.glyph()),
            title: t!(cap_studio),
            desc: t!(cap_studio_d),
        },
    ];
    let at = CaptureTab::ALL.iter().position(|t| *t == state.capture_tab);
    choice_tabs(&cards, at.unwrap_or(0), |i| {
        Message::CaptureTab(CaptureTab::ALL[i])
    })
}

/// The draft's snip config with one recording setting changed, as the message that applies it.
fn rec_msg(
    base: &SnipConfig,
    change: impl FnOnce(&mut crate::shared::config::RecordingConfig),
) -> Message {
    let mut next = base.clone();
    change(&mut next.recording);
    Message::Snip(next)
}

fn countdown(state: &State) -> Element<'_, Message> {
    let base = state.draft.snip.clone();
    let now = base.recording.countdown;
    setting_row::row(
        title(t!(rec_countdown)),
        t!(cap_countdown_d),
        segmented(
            &[
                (0, t!(c_off)),
                (3, t!(s_t3)),
                (5, t!(s_t5)),
                (10, t!(s_t10)),
            ],
            now,
            now,
            1.0,
            move |secs| rec_msg(&base, |c| c.countdown = secs),
        ),
    )
}

fn mic_row(state: &State) -> Element<'_, Message> {
    let base = state.draft.snip.clone();
    setting_row::row(
        title(t!(cap_mic)),
        t!(cap_mic_d),
        boolean(
            t!(cap_mic),
            off_on(),
            state.draft.snip.recording.mic_on,
            move |on| rec_msg(&base, |c| c.mic_on = on),
        ),
    )
}

fn sound_row(state: &State) -> Element<'_, Message> {
    let base = state.draft.snip.clone();
    setting_row::row(
        title(t!(cap_pc)),
        t!(cap_pc_d),
        boolean(
            t!(cap_pc),
            off_on(),
            state.draft.snip.recording.sound_on,
            move |on| rec_msg(&base, |c| c.sound_on = on),
        ),
    )
}

fn video(state: &State) -> Element<'_, Message> {
    let res_base = state.draft.snip.clone();
    let fps_base = state.draft.snip.clone();
    let quality_base = state.draft.snip.clone();
    let ptr_base = state.draft.snip.clone();
    let r = &state.draft.snip.recording;
    let video = section(Some(t!(sn_mode_video)), None, || {
        vec![
            countdown(state),
            mic_row(state),
            sound_row(state),
            setting_row::row(
                title(t!(cap_ptr)),
                t!(cap_ptr_d),
                boolean(t!(cap_ptr), off_on(), r.show_cursor, move |on| {
                    rec_msg(&ptr_base, |c| c.show_cursor = on)
                }),
            ),
            setting_row::row(
                title(t!(cap_res)),
                t!(cap_res_d),
                segmented(
                    &[
                        (RecordingResolution::Original, t!(cap_res_orig)),
                        (RecordingResolution::P1080, t!(cap_res_1080)),
                        (RecordingResolution::P720, t!(cap_res_720)),
                    ],
                    r.resolution,
                    r.resolution,
                    1.0,
                    move |resolution| rec_msg(&res_base, |c| c.resolution = resolution),
                ),
            ),
            setting_row::row(
                title(t!(cap_fps)),
                t!(cap_fps_d),
                segmented(
                    &FPS_CHOICES.map(|n| match n {
                        15 => (n, t!(cap_fps_15)),
                        30 => (n, t!(cap_fps_30)),
                        _ => (n, t!(cap_fps_60)),
                    }),
                    r.fps,
                    r.fps,
                    1.0,
                    move |fps| rec_msg(&fps_base, |c| c.fps = fps),
                ),
            ),
            setting_row::row(
                title(t!(cap_quality)),
                t!(cap_quality_d),
                segmented(
                    &[
                        (RecordingQuality::Standard, t!(cap_quality_std)),
                        (RecordingQuality::High, t!(cap_quality_high)),
                        (RecordingQuality::Small, t!(cap_quality_small)),
                    ],
                    r.quality,
                    r.quality,
                    1.0,
                    move |quality| rec_msg(&quality_base, |c| c.quality = quality),
                ),
            ),
        ]
    });
    let mut page = column![video].spacing(crate::shared::kit::tokens::settings::SECTION_GAP);
    if state.no_border {
        page = page.push(muted(Role::META, t!(cap_border_gnome)));
    }
    page.push(devices(state)).into()
}

fn audio(state: &State) -> Element<'_, Message> {
    // (no countdown: audio starts at once)
    let audio = section(Some(t!(sn_mode_audio)), None, || {
        vec![mic_row(state), sound_row(state)]
    });
    column![audio, devices(state)]
        .spacing(crate::shared::kit::tokens::settings::SECTION_GAP)
        .into()
}

/// Sound devices, shared by Video and Audio.
fn devices(state: &State) -> Element<'_, Message> {
    let base = state.draft.snip.clone();
    let chosen = state
        .mics
        .iter()
        .find(|m| m.id == state.draft.snip.recording.mic_device)
        .or_else(|| state.mics.first())
        .cloned();
    section(Some(t!(cap_devices)), None, || {
        vec![setting_row::row(
            title(t!(cap_mic_device)),
            t!(cap_mic_device_d),
            crate::shared::kit::dropdown::dropdown(&state.mics, chosen, "", move |m: MicChoice| {
                rec_msg(&base, |c| c.mic_device = m.id)
            }),
        )]
    })
}

/// The Studio's own preferences rows: opening and editing (its saving rows join Saving below).
fn studio(state: &State) -> Element<'_, Message> {
    let opening = section(Some(t!(st_opening)), None, || {
        state.studio_rows(&[t!(ss_reopen), t!(ss_ask_unsaved), t!(ss_keep)])
    });
    let editing = section(Some(t!(pf_tab_editing)), None, || {
        let mut rows =
            state.studio_rows(&[t!(ss_snap), t!(ss_zoom), t!(ss_wheel), t!(ss_tool_styles)]);
        rows.push(setting_row::row(
            title(t!(ss_prefs)),
            t!(ss_prefs_d),
            setting_row::action(
                t!(ss_prefs_open),
                Kind::Elevated,
                Some(Message::OpenStudioPreferences),
            ),
        ));
        rows
    });
    column![opening, editing]
        .spacing(crate::shared::kit::tokens::settings::SECTION_GAP)
        .into()
}

/// Saving, always below the tabs: the three folders and "Save recordings when they stop".
pub(in crate::features::settings) fn saving(
    state: &State,
    tab: CaptureTab,
) -> Element<'_, Message> {
    let rc = &state.draft.snip.recording;
    let folder = |name: &'static str, desc, kind: RecFolder, default| {
        setting_row::row(
            title(name),
            desc,
            general::folder_control(
                state,
                name,
                kind.get(rc),
                default,
                "",
                Message::BrowseRec(kind),
                Message::ClearRec(kind),
            ),
        )
    };
    section(Some(t!(gp_saving)), None, || {
        let mut rows = vec![general::folder_row(state)];
        if tab == CaptureTab::Studio {
            // (the Studio's own folder is the Pictures folder above: one folder, set once)
            rows.extend(state.studio_rows(&[t!(ss_name), t!(ss_format), t!(ss_copy_path)]));
        }
        rows.extend([
            folder(
                t!(cap_videos),
                t!(cap_videos_d),
                RecFolder::Videos,
                crate::shared::paths::recordings_folder(false),
            ),
            folder(
                t!(cap_audios),
                t!(cap_audios_d),
                RecFolder::Audio,
                crate::shared::paths::recordings_folder(true),
            ),
            setting_row::row(
                title(t!(g_rec_save_on_stop)),
                t!(g_rec_save_on_stop_d),
                boolean(
                    t!(g_rec_save_on_stop),
                    off_on(),
                    rc.save_on_stop,
                    Message::RecSaveOnStop,
                ),
            ),
        ]);
        if !state.draft.general.folder_note.is_empty() {
            rows.push(general::folder_note_row(state));
        }
        rows
    })
}

fn snip(state: &State) -> Element<'_, Message> {
    let d = &state.draft.snip;
    // The draft's snip choices with one changed.
    let edit = move |change: &dyn Fn(&mut SnipConfig)| {
        let mut next = d.clone();
        change(&mut next);
        Message::Snip(next)
    };
    let copies = crate::features::snip::screens::pick::copies(d.after);
    let pick = |name, desc, control| setting_row::row(title(name), desc, control);
    let snips = state.slots().filter(|slot| match slot {
        Slot::Quick(i) => state.draft.quick_actions[*i].action == "snip",
        Slot::Capture => false,
    });
    let snips: Vec<_> = snips.collect();
    // The note is for a user whose Snip key is Print Screen (Alt+A is the default).
    let on_print_screen = (snips.iter()).any(|&slot| {
        crate::shared::config::parse_shortcut(state.shortcut(slot)).ok()
            == super::super::state::print_screen()
    });
    let mut capture: Vec<Element<'_, Message>> = snips
        .into_iter()
        .map(|slot| shortcuts::row(state, slot))
        .collect();
    if state.print_screen_taken && on_print_screen {
        capture.push(pick(
            t!(s_prtsc),
            t!(s_prtsc_desc),
            crate::shared::kit::setting_row::action(
                t!(s_prtsc_settings),
                Kind::Elevated,
                Some(Message::OpenKeyboardSettings),
            ),
        ));
    }
    // Open pictures in (the frozen `studio.open_in`)
    capture.push(pick(
        t!(ss_open_in),
        t!(ss_after_d),
        segmented(
            &[
                (StudioOpenIn::Quick, t!(ss_quick)),
                (StudioOpenIn::Studio, t!(cap_studio)),
            ],
            state.draft.studio.open_in,
            state.draft.studio.open_in,
            1.0,
            Message::StudioOpenIn,
        ),
    ));
    let recent = match d.history {
        true => t!(s_recent_on),
        false => t!(s_recent_off),
    };
    capture.extend([
        pick(
            t!(s_timer),
            t!(s_timer_desc),
            segmented(
                &[
                    (0, t!(c_off)),
                    (3, t!(s_t3)),
                    (5, t!(s_t5)),
                    (10, t!(s_t10)),
                ],
                d.delay,
                d.delay,
                1.0,
                move |delay| edit(&|s| s.delay = delay),
            ),
        ),
        pick(
            t!(s_pointer),
            t!(s_pointer_desc),
            boolean(t!(s_pointer), off_on(), d.cursor, move |cursor| {
                edit(&|s| s.cursor = cursor)
            }),
        ),
        pick(
            t!(s_copy),
            t!(s_copy_desc),
            boolean(t!(s_copy), off_on(), copies, move |copy| {
                let after = if copy {
                    SnipAfter::Both
                } else {
                    SnipAfter::Editor
                };
                edit(&|s| s.after = after)
            }),
        ),
    ]);
    let picture = vec![
        pick(
            t!(s_size),
            t!(s_size_desc),
            segmented(
                &crate::shared::config::size_choices(),
                d.max_edge,
                d.max_edge,
                1.0,
                move |max_edge| edit(&|s| s.max_edge = max_edge),
            ),
        ),
        pick(
            t!(s_as),
            t!(s_as_desc),
            segmented(
                &[(Format::Png, t!(s_png)), (Format::Jpeg, t!(s_jpeg))],
                d.format,
                d.format,
                1.0,
                move |format| edit(&|s| s.format = format),
            ),
        ),
        pick(
            t!(s_long),
            t!(s_long_desc),
            segmented(
                &LONG_MAX.map(|px| (px, px_label(px))),
                d.long_max,
                d.long_max,
                1.0,
                move |px| edit(&|s| s.long_max = px),
            ),
        ),
        history::link(t!(s_recent), recent),
    ];
    column![
        section(Some(t!(nav_snip)), None, || capture),
        section(Some(t!(sn_picture)), None, || picture),
    ]
    .spacing(crate::shared::kit::tokens::settings::SECTION_GAP)
    .into()
}

/// A long-capture limit as the page shows it.
fn px_label(px: u32) -> &'static str {
    match px {
        5_000 => t!(s_px5),
        10_000 => t!(s_px10),
        _ => t!(s_px20),
    }
}

/// Windows' keyboard settings, where its Print Screen switch is (never
/// changed by us).
pub fn open_keyboard_settings() {
    #[cfg(windows)]
    {
        let run = crate::shared::platform::sys::open::open_system_settings(
            "ms-settings:easeofaccess-keyboard",
        );
        if let Err(e) = run {
            crate::log!("[opencircle] could not open Windows' keyboard settings: {e}");
        }
    }
}
