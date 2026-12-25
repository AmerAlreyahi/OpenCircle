//! Appearance (`settings-window.js` "APPEARANCE"): reduced animations, the
//! 12 theme cards (a card is a theme and its mode: owner, 2026-10-28, no OS
//! mode or logo colour rows; a config that never picked one follows the OS)
//! and the active look cards (the design's 10, or the user's own: its rows
//! under the cards); between them the glass switch, how solid it is and its button groups.
use crate::shared::app_language::{S, fmt, tr};
use crate::t;
use iced::Element;
use iced::widget::image::Handle;
use iced::widget::{column, container};

use super::super::state::{Message, State};
use super::custom;
use crate::shared::config::{ButtonGroups, GLASS_SOLID, Theme};
use crate::shared::config::{LookTheme, PRESETS};
use crate::shared::kit::card::{grid, grid_spaced, theme_card};
use crate::shared::kit::chip::{Tone, status};
use crate::shared::kit::glass::{self, Pieces};
use crate::shared::kit::looks::{LOOKS, Look};
use crate::shared::kit::section::section;
use crate::shared::kit::segmented::{boolean, segmented};
use crate::shared::kit::setting_row::{self, title};
use crate::shared::kit::slider::slider;
use crate::shared::kit::surface::{Join, segment_row, tray};
use crate::shared::kit::theme_preview::{look_mini_card, mode_card, theme_mini_card};
use crate::shared::kit::themes::THEMES;
use crate::shared::kit::tokens::{Role, radius, size, space};
use crate::shared::kit::{motion, text, themes};
use crate::shared::theme;

/// The theme cards' columns (`sm:grid-cols-3`), the look cards' (`grid-cols-2`).
const COLUMNS: usize = 3;
const MINI_COLUMNS: usize = 5;

const MOTION_DESC: S = if cfg!(windows) {
    S::a_reduce_win
} else {
    S::a_reduce_linux
};

pub fn view(state: &State) -> Element<'_, Message> {
    let d = &state.draft;
    let reduced = match motion::reduced() {
        true => (t!(c_on), Tone::Ok),
        false => (t!(a_reduce_off), Tone::Busy),
    };
    let theme = section(Some(t!(sec_theme)), None, || {
        vec![
            mode_row(state),
            setting_row::block(
                title(t!(ap_colour)),
                t!(ap_colour_d),
                column![
                    themes_group(state, true, t!(ap_when_light)),
                    themes_group(state, false, t!(ap_when_dark)),
                ]
                .spacing(crate::shared::kit::tokens::space::PAGE[1]),
            ),
        ]
    });
    let glass = section(Some(t!(gl_glass)), None, || glass_rows(state));
    let border = section(Some(t!(sec_border)), None, || {
        let mut rows = vec![setting_row::block(
            title(t!(a_looks)),
            t!(a_looks_desc),
            grid_spaced(
                MINI_COLUMNS,
                crate::shared::kit::tokens::settings::CARD_GAP,
                look_cards(state),
            ),
        )];
        if d.look.theme == LookTheme::Custom {
            rows.extend(custom::rows(state));
        }
        rows
    });
    let motion = section(Some(t!(sec_motion)), None, || {
        vec![setting_row::row(
            title(t!(a_reduce)),
            tr(MOTION_DESC),
            status(reduced.0, reduced.1),
        )]
    });
    column![theme, glass, border, motion]
        .spacing(crate::shared::kit::tokens::settings::SECTION_GAP)
        .into()
}

/// Glass (G-02): its switch, and how its button groups look while it is on.
fn glass_rows(state: &State) -> Vec<Element<'_, Message>> {
    let on = state.draft.glass_effect;
    let mut rows = vec![setting_row::row(
        title(t!(gl_glass)),
        t!(gl_glass_d),
        boolean(t!(gl_glass), [t!(c_off), t!(c_on)], on, Message::Glass),
    )];
    if on {
        rows.push(solid_row(state));
        rows.push(button_groups_row(state));
    }
    rows
}

/// How solid the glass is, on a sample that follows the slider at once.
fn solid_row(state: &State) -> Element<'_, Message> {
    let picks = &state.draft.appearance;
    let slider = slider(GLASS_SOLID, picks.glass_solid, " %", Message::GlassSolid);
    let sample = glass_sample(theme::pieces(picks), picks.glass_solid);
    setting_row::row(
        title(t!(gl_solid)),
        t!(gl_solid_d),
        column![slider, sample].spacing(space::PAGE[1]),
    )
}

/// The sample's size, logical px.
const SAMPLE: iced::Size = iced::Size::new(size::CONTROL_COLUMN, 84.0);

/// A small bar on glass over a photo (a quiet part of a bundled preview's still, decoded once).
fn glass_sample<'a>(pieces: Pieces, solid: u8) -> Option<Element<'a, Message>> {
    thread_local! {
        static PHOTO: Option<(iced::window::Id, Handle)> = photo();
    }
    fn photo() -> Option<(iced::window::Id, Handle)> {
        let still = super::super::previews::player::still("circle-2")?;
        let still = image::load_from_memory_with_format(still, image::ImageFormat::WebP).ok()?;
        let at = |share: f32| (still.width() as f32 * share) as u32;
        let wide = at(0.45);
        let high = (wide as f32 * SAMPLE.height / SAMPLE.width) as u32;
        let mut part = still.crop_imm(at(0.36), at(0.05), wide, high).into_rgba8();
        // round corners, in the picture itself (the renderer rounds only spread-out ones)
        let r = radius::CARD * wide as f32 / SAMPLE.width;
        for (x, y, pixel) in part.enumerate_pixels_mut() {
            let past = |v: u32, n: u32| {
                let v = v as f32 + 0.5;
                (r - v).max(v - (n as f32 - r)).max(0.0)
            };
            let out = past(x, wide).hypot(past(y, high)) - r;
            pixel[3] = ((0.5 - out).clamp(0.0, 1.0) * 255.0) as u8;
        }
        let photo = Handle::from_rgba(part.width(), part.height(), part.into_raw());
        Some((iced::window::Id::unique(), photo))
    }
    let (window, photo) = PHOTO.with(Clone::clone)?;
    Some(glass::sample(window, photo, (pieces, solid), || {
        let word = |word| {
            let word = text::text(Role::CONTROL, word).color(themes::c().text);
            container(word).padding(space::CARD).into()
        };
        let group = segment_row([word(t!(sn_mode_picture)), word(t!(sn_mode_video))]);
        container(tray(false, radius::FULL, Join::None, group).padding(space::BAR_PAD))
            .center(iced::Fill)
            .width(SAMPLE.width)
            .height(SAMPLE.height)
            .into()
    }))
}

fn button_groups_row(state: &State) -> Element<'_, Message> {
    let now = state.draft.appearance.button_groups;
    setting_row::row(
        title(t!(gl_groups)),
        t!(gl_groups_d),
        segmented(
            &[
                (ButtonGroups::Groups, t!(gl_in_groups)),
                (ButtonGroups::OnePiece, t!(gl_one_piece)),
            ],
            now,
            Message::ButtonGroups,
        ),
    )
}

/// Mode: Light / Dark / System as tiny-window cards (the mode is the config's `theme`).
fn mode_row(state: &State) -> Element<'_, Message> {
    let d = &state.draft;
    let light = theme::kit_theme(Theme::Light, false, &d.appearance);
    let dark = theme::kit_theme(Theme::Dark, true, &d.appearance);
    let cards = [
        (Theme::Light, (light, light), t!(ap_light), t!(ap_light_d)),
        (Theme::Dark, (dark, dark), t!(ap_dark), t!(ap_dark_d)),
        (Theme::System, (light, dark), t!(ap_system), t!(ap_system_d)),
    ]
    .into_iter()
    .map(|(mode, minis, name, desc)| {
        mode_card(minis, name, desc, d.theme == mode, Message::Theme(mode))
    });
    setting_row::block(
        title(t!(ap_mode)),
        t!(ap_mode_d),
        grid_spaced(3, crate::shared::kit::tokens::settings::CARD_GAP, cards),
    )
}

/// The colour themes of one mode (light, or dark) under its heading; the chosen one is the mode's pick.
fn themes_group<'a>(state: &'a State, light: bool, name: &'a str) -> Element<'a, Message> {
    let picks = &state.draft.appearance;
    let shown = if light { &picks.light } else { &picks.dark };
    let items: Vec<_> = THEMES.into_iter().filter(|t| t.light == light).collect();
    let count = fmt(S::ap_themes_n, &[&items.len()]);
    let cards = items.into_iter().map(|t| {
        let name = theme_words(t.id).map_or(t.name, |(n, _)| tr(n));
        theme_mini_card(t, name, t.id == shown, Message::ThemePick(t.id))
    });
    let head = crate::dir_row![
        title(name),
        crate::shared::kit::text::sub(crate::shared::kit::tokens::Role::ROW_DESC, count)
    ]
    .spacing(crate::shared::kit::tokens::space::ROW_Y)
    .align_y(iced::Alignment::End);
    column![
        head,
        grid_spaced(
            MINI_COLUMNS,
            crate::shared::kit::tokens::settings::CARD_GAP,
            cards
        )
    ]
    .spacing(crate::shared::kit::tokens::space::ROW_Y)
    .into()
}

/// The 12 theme cards (Settings, and onboarding's Look step).
pub fn themes_row(state: &State) -> Element<'_, Message> {
    let d = &state.draft;
    // the chosen card: the theme showing now
    let shown = theme::kit_theme(d.theme, theme::os_dark(), &d.appearance).id;
    let cards = THEMES.into_iter().map(|t| {
        let words = theme_words(t.id).map_or((t.name, t.desc), |(n, d)| (tr(n), tr(d)));
        theme_card(t, words, t.id == shown, Message::ThemeCard(t.id))
    });
    setting_row::block(title(t!(a_themes)), t!(a_themes_desc), grid(COLUMNS, cards))
}

/// What each design look's card writes (by look id): the stored value of the
/// look shown, kept as it is when its card is picked again ("calm" too), else
/// the first preset showing it (Prism is written "aurora", Frost "mono", as
/// before schema 4). `None`: the config has no value for that look yet.
pub fn picks(state: &State) -> Vec<(&'static str, Option<LookTheme>)> {
    let now = state.draft.look.theme;
    let shows = |t: LookTheme, look: &Look| theme::kit_look(t).is_some_and(|l| l.id == look.id);
    LOOKS
        .into_iter()
        .filter(|l| l.card())
        .map(|look| {
            let pick = match shows(now, look) {
                true => Some(now),
                false => (PRESETS.iter()).map(|&(t, _)| t).find(|&t| shows(t, look)),
            };
            (look.id, pick)
        })
        .collect()
}

/// The design's looks, then the user's own.
fn look_cards(state: &State) -> Vec<Element<'_, Message>> {
    let now = state.draft.look.theme;
    let mut cards: Vec<_> = (LOOKS.into_iter().filter(|l| l.card()).zip(picks(state)))
        .map(|(look, (_, pick))| {
            let chosen = pick == Some(now);
            let on = pick.map(Message::Look);
            let name = look_words(look.id).map_or(look.name, |(n, _, _)| tr(n));
            look_mini_card(look.preview, name, chosen, on)
        })
        .collect();
    let (a, b) = theme::accent_of(&state.look(LookTheme::Custom));
    cards.push(look_mini_card(
        &[a, b],
        t!(lk_custom),
        now == LookTheme::Custom,
        Some(Message::Look(LookTheme::Custom)),
    ));
    cards
}

/// A theme card's name and line in the app's language (`None`: a theme the
/// table doesn't have keeps its English words).
fn theme_words(id: &str) -> Option<(S, S)> {
    Some(match id {
        "sapphire" => (S::th_sapphire, S::th_sapphire_d),
        "obsidian" => (S::th_obsidian, S::th_obsidian_d),
        "mica" => (S::th_mica, S::th_mica_d),
        "titanium" => (S::th_titanium, S::th_titanium_d),
        "amethyst" => (S::th_amethyst, S::th_amethyst_d),
        "emerald" => (S::th_emerald, S::th_emerald_d),
        "rose" => (S::th_rose, S::th_rose_d),
        "graphite" => (S::th_graphite, S::th_graphite_d),
        "midnight" => (S::th_midnight, S::th_midnight_d),
        "frost" => (S::th_frost, S::th_frost_d),
        "daylight" => (S::th_daylight, S::th_daylight_d),
        "sandstone" => (S::th_sandstone, S::th_sandstone_d),
        _ => return None,
    })
}

/// A look card's name, badge and line in the app's language (the hidden
/// looks a config may still have keep their English words).
fn look_words(id: &str) -> Option<(S, S, S)> {
    Some(match id {
        "sapphire_glow" => (S::lk_glow, S::lk_glow_b, S::lk_glow_d),
        "spectrum" => (S::lk_spectrum, S::lk_spectrum_b, S::lk_spectrum_d),
        "aurora" => (S::lk_aurora, S::lk_aurora_b, S::lk_aurora_d),
        "horizon" => (S::lk_horizon, S::lk_horizon_b, S::lk_horizon_d),
        "sunset" => (S::lk_sunset, S::lk_sunset_b, S::lk_sunset_d),
        "ocean" => (S::lk_ocean, S::lk_ocean_b, S::lk_ocean_d),
        "neon" => (S::lk_neon, S::lk_neon_b, S::lk_neon_d),
        "solar" => (S::lk_solar, S::lk_solar_b, S::lk_solar_d),
        "hud" => (S::lk_hud, S::lk_hud_b, S::lk_hud_d),
        _ => return None,
    })
}
