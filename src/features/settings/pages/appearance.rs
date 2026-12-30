//! Appearance (`settings-window.js` "APPEARANCE"): reduced animations, the
//! 15 theme cards (a card is a theme and its mode: owner, 2026-10-28, no OS
//! mode or logo colour rows; a config that never picked one follows the OS)
//! and the active look cards (the design's 10, or the user's own: its rows
//! under the cards), and the floating widgets with the motion: one tab each (owner, 2026-12-28).
use crate::shared::app_language::{S, fmt, tr};
use crate::t;
use iced::Element;
use iced::widget::image::Handle;
use iced::widget::{column, container};

use super::super::state::{LookTab, Message, State};
use super::custom;
use crate::shared::config::{ButtonGroups, GLASS_SOLID, Theme};
use crate::shared::config::{LookTheme, PRESETS};
use crate::shared::kit::card::{grid, grid_spaced, theme_card};
use crate::shared::kit::chip::{Tone, status};
use crate::shared::kit::choice_card::{Choice, Mark, choice_tabs};
use crate::shared::kit::glass::{self, Pieces};
use crate::shared::kit::icon::Icon;
use crate::shared::kit::icon_button::{State as State_, icon_button};
use crate::shared::kit::looks::{LOOKS, Look};
use crate::shared::kit::section::section;
use crate::shared::kit::segmented::{boolean, segmented};
use crate::shared::kit::setting_row::{self, title};
use crate::shared::kit::slider::slider;
use crate::shared::kit::surface::{Join, segment_row, tray};
use crate::shared::kit::theme_preview::{look_mini_card, mode_card, theme_mini_card};
use crate::shared::kit::themes::THEMES;
use crate::shared::kit::tokens::{radius, space};
use crate::shared::kit::{motion, themes};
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
    let marks = [
        (Icon::Palette, t!(sec_theme), t!(ap_t_theme_d)),
        (Icon::Monitor, t!(sec_border), t!(ap_t_border_d)),
        (Icon::List, t!(ap_t_widgets), t!(ap_t_widgets_d)),
    ];
    let cards = marks.map(|(icon, title, desc)| Choice {
        mark: Mark::Glyph(icon.glyph()),
        title,
        desc,
    });
    let at = LookTab::ALL.iter().position(|t| *t == state.look_tab);
    let tabs = choice_tabs(&cards, at.unwrap_or(0), super::names_only(state, 3), |i| {
        Message::LookTab(LookTab::ALL[i])
    });
    column![tabs, super::under_tabs(state, tab(state, state.look_tab))]
        .spacing(crate::shared::kit::tokens::settings::SECTION_GAP)
        .into()
}

/// One tab's rows (the search reads each, whichever shows).
pub(in crate::features::settings) fn tab(state: &State, tab: LookTab) -> Element<'_, Message> {
    match tab {
        LookTab::Theme => section(Some(t!(sec_theme)), None, || {
            vec![
                mode_row(state),
                setting_row::block(
                    title(t!(ap_colour)),
                    t!(ap_colour_d),
                    column![
                        themes_group(state, true, t!(ap_when_light)),
                        themes_group(state, false, t!(ap_when_dark)),
                    ]
                    .spacing(space::PAGE[1]),
                ),
            ]
        }),
        LookTab::Border => section(Some(t!(sec_border)), None, || {
            let mut rows = vec![setting_row::block(
                title(t!(a_looks)),
                t!(a_looks_desc),
                grid_spaced(
                    MINI_COLUMNS,
                    crate::shared::kit::tokens::settings::CARD_GAP,
                    look_cards(state),
                ),
            )];
            if state.draft.look.theme == LookTheme::Custom {
                rows.extend(custom::rows(state));
            }
            rows
        }),
        LookTab::Widgets => widgets(state),
    }
}

/// Widgets and motion: the floating widgets on a sample, this window's sidebar, the motion.
fn widgets(state: &State) -> Element<'_, Message> {
    let picks = &state.draft.appearance;
    let floating = section(Some(t!(sec_floating)), None, || {
        let mut rows: Vec<Element<'_, Message>> = Vec::new();
        rows.extend(sample(theme::pieces(picks), picks.glass_solid, state));
        rows.push(super::general::widget_size_row(state));
        rows.extend(glass_rows(state));
        rows
    });
    let window = section(Some(t!(sec_window)), None, || {
        vec![setting_row::row(
            title(t!(ap_side)),
            t!(ap_side_d),
            segmented(
                &[(false, t!(ap_open)), (true, t!(ap_names))],
                picks.sidebar_names,
                Message::SidebarNames,
            ),
        )]
    });
    let reduced = match motion::reduced() {
        true => (t!(c_on), Tone::Ok),
        false => (t!(a_reduce_off), Tone::Busy),
    };
    let motion = section(Some(t!(sec_motion)), None, || {
        vec![setting_row::row(
            title(t!(a_reduce)),
            tr(MOTION_DESC),
            status(reduced.0, reduced.1),
        )]
    });
    column![floating, window, motion]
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

/// How solid the glass is (the sample over the rows follows the slider at once).
fn solid_row(state: &State) -> Element<'_, Message> {
    let solid = state.draft.appearance.glass_solid;
    setting_row::row(
        title(t!(gl_solid)),
        t!(gl_solid_d),
        slider(GLASS_SOLID, solid, " %", Message::GlassSolid),
    )
}

/// The sample's height, logical px (as wide as the section), and the pictures' drawn width.
const SAMPLE_H: f32 = 136.0;
const SAMPLE_W: f32 = 768.0;

/// The widgets as they are set, live: a bar in the chosen size, glass and style over a scene in the
/// theme's own colours (owner, 2026-12-28: never loud ones).
fn sample<'a>(pieces: Pieces, solid: u8, state: &State) -> Option<Element<'a, Message>> {
    let glass = state.draft.glass_effect;
    let percent = crate::shared::widget::scale::percent(state.draft.general.widget_size);
    let (window, scene) = scene()?;
    let bar = move || -> Element<'a, Message> {
        let mark = |icon: Icon| icon_button(icon.glyph(), State_::default(), None::<Message>);
        let one = segment_row([
            mark(Icon::CircleArrowOut),
            mark(Icon::Text),
            mark(Icon::Translate),
        ]);
        let two = segment_row([mark(Icon::Chat), mark(Icon::Aperture)]);
        let groups = iced::widget::row![one, two].spacing(space::GAP);
        container(tray(false, radius::FULL, Join::None, groups).padding(space::BAR_PAD))
            .center_x(iced::Fill)
            .center_y(SAMPLE_H)
            .into()
    };
    let drawn = crate::shared::kit::scale::scoped(percent, || match glass {
        true => glass::sample(window, scene.clone(), (pieces, solid), bar),
        false => iced::widget::stack![
            iced::widget::image(scene.clone())
                .width(iced::Fill)
                .height(SAMPLE_H),
            bar()
        ]
        .into(),
    });
    Some(container(drawn).height(SAMPLE_H).width(iced::Fill).into())
}

/// The scene: soft discs and lines in the theme's surface and accent colours, drawn once a theme.
fn scene() -> Option<(iced::window::Id, Handle)> {
    type Drawn = (&'static str, iced::window::Id, Handle);
    thread_local!(static SCENE: std::cell::RefCell<Option<Drawn>> = const { std::cell::RefCell::new(None) });
    let id = themes::current().id;
    if let Some((_, window, h)) = SCENE.with_borrow(|s| s.clone().filter(|s| s.0 == id)) {
        return Some((window, h));
    }
    let picture = crate::shared::kit::scene::picture(
        SAMPLE_W as u32 * 2,
        SAMPLE_H as u32 * 2,
        radius::CARD * 2.0,
    );
    let window = iced::window::Id::unique();
    SCENE.with_borrow_mut(|s| *s = Some((id, window, picture.clone())));
    Some((window, picture))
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

/// The 15 theme cards (Settings, and onboarding's Look step).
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
        "lavender" => (S::th_lavender, S::th_lavender_d),
        "sage" => (S::th_sage, S::th_sage_d),
        "mocha" => (S::th_mocha, S::th_mocha_d),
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
