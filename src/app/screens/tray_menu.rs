//! The tray menu (Windows; the design's widgets/tray-menu.js): `platform::tray::entries` as
//! `kit::option_list` rows with the user's shortcuts as hints, a separator above Settings, a ✓ on
//! Live translate while it runs. Arrows walk the rows, Enter picks, Esc closes (`Menu::key`); the
//! window (`app::windows`) closes it on focus loss, which an outside click is.
use iced::{Element, Size};

use crate::features::settings::labs::Labs;
use crate::shared::config::Config;
use crate::shared::kit::option_list::{
    ITEM_H, TOUCH_ITEM_H, item_of, menu_fit, menu_height_of, menu_width, separator,
};
use crate::shared::kit::tokens::radius;
use crate::shared::kit::tokens::widget_e::MENU_W;
use crate::shared::kit::tooltip::tip;
use crate::shared::platform::tray::{Entry, entries};

/// The corners the window is cut to (`platform::windows::floating`).
pub const RADIUS: f32 = radius::MENU;

/// The open menu: its rows and the keyboard's row.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    rows: Vec<(Entry, Option<String>)>,
    live_on: bool,
    focus: Option<usize>,
    /// The update row's text, while an update waits (`with_update`).
    update: Option<String>,
    /// The touch button's (`for_touch`).
    touch: bool,
    /// Its window has had the keyboard: losing it now closes it.
    pub focused: bool,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// A row was clicked.
    Pick(usize),
    Key(Key),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Enter,
    Escape,
}

/// What the window does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Run(Entry),
    Close,
}

impl Menu {
    /// The rows for `labs`, hints from `cfg`; `live_on` = live translate runs now (its ✓).
    pub fn new(labs: &Labs, cfg: &Config, live_on: bool) -> Menu {
        let rows = (entries(labs, false).into_iter())
            .map(|e| (e, e.shortcut(cfg)))
            .collect();
        Menu {
            rows,
            live_on,
            focus: None,
            update: None,
            touch: false,
            focused: false,
        }
    }

    /// With the waiting update's row first ("Restart to update (0.1.5)").
    pub fn with_update(mut self, label: String) -> Menu {
        self.rows.insert(0, (Entry::Update, None));
        self.update = Some(label);
        self
    }

    /// The touch button's menu: these rows without Quit (a finger's slip must not close
    /// the app) and without key hints (no keyboard there), "Hide this button" last, rows a
    /// finger hits.
    pub fn for_touch(mut self) -> Menu {
        self.rows.retain(|(e, _)| *e != Entry::Quit);
        self.rows.iter_mut().for_each(|(_, hint)| *hint = None);
        self.rows.push((Entry::HideButton, None));
        self.touch = true;
        self
    }

    pub fn is_touch(&self) -> bool {
        self.touch
    }

    fn row_height(&self) -> f32 {
        match self.touch {
            true => TOUCH_ITEM_H,
            false => ITEM_H,
        }
    }

    /// A row's text.
    fn label(&self, entry: Entry) -> &str {
        match (entry, &self.update) {
            (Entry::Update, Some(label)) => label,
            _ => entry.label(),
        }
    }

    /// A separator goes above row `i`.
    fn separated(&self, i: usize) -> bool {
        i > 0 && self.rows[i].0.separated()
    }

    /// With the "Make pins clickable" row (a live pin lets clicks pass through), above Settings.
    pub fn with_click_pins(mut self) -> Menu {
        let at = (self.rows.iter().position(|(e, _)| *e == Entry::Settings)).unwrap_or(0);
        self.rows.insert(at, (Entry::ClickPins, None));
        self
    }

    /// The window's size (logical px).
    pub fn size(&self) -> Size {
        let separators = (0..self.rows.len()).filter(|i| self.separated(*i)).count();
        let height = menu_height_of(self.row_height(), self.rows.len(), separators);
        Size::new(self.width(), height)
    }

    /// The design's width, wider when a row's words need it.
    fn width(&self) -> f32 {
        let rows = (self.rows.iter()).map(|(e, hint)| (self.label(*e), hint.as_deref()));
        menu_fit(MENU_W, rows, false)
    }

    /// The entries shown, in order.
    #[cfg(test)]
    pub fn entries(&self) -> Vec<Entry> {
        self.rows.iter().map(|(e, _)| *e).collect()
    }

    /// A message from the window: what to do, if anything (the arrows only move the focus, round
    /// the ends; Enter without a focused row does nothing).
    pub fn update(&mut self, msg: Msg) -> Option<Outcome> {
        let last = self.rows.len().checked_sub(1)?;
        match msg {
            Msg::Pick(i) => self.rows.get(i).map(|(e, _)| Outcome::Run(*e)),
            Msg::Key(Key::Escape) => Some(Outcome::Close),
            Msg::Key(Key::Enter) => self.focus.map(|i| Outcome::Run(self.rows[i].0)),
            Msg::Key(Key::Down) => {
                self.focus = Some(self.focus.map_or(0, |i| if i == last { 0 } else { i + 1 }));
                None
            }
            Msg::Key(Key::Up) => {
                self.focus = Some(
                    self.focus
                        .map_or(last, |i| i.checked_sub(1).unwrap_or(last)),
                );
                None
            }
        }
    }
}

pub fn view(m: &Menu) -> Element<'_, Msg> {
    let mut rows = Vec::new();
    for (i, (entry, hint)) in m.rows.iter().enumerate() {
        if m.separated(i) {
            rows.push(separator());
        }
        let checked = *entry == Entry::Live && m.live_on;
        let label = m.label(*entry);
        let row = item_of(
            m.row_height(),
            label,
            checked,
            hint.clone(),
            m.focus == Some(i),
            Msg::Pick(i),
        );
        rows.push(tip(row, label, iced::widget::tooltip::Position::Left));
    }
    menu_width(m.width(), rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::settings::labs::Feature;
    use crate::shared::kit::testing::golden;

    fn all_on() -> Labs {
        let mut labs = Labs::default();
        for f in [Feature::Live, Feature::Song] {
            labs.set(f, true);
        }
        labs
    }

    /// Down from nothing is the first row, Up the last; both wrap; Enter runs the focused row (none:
    /// nothing), Esc closes, a click runs its row.
    #[test]
    fn the_keyboard_walks_the_rows() {
        let mut m = Menu::new(&Labs::default(), &Config::default(), false);
        assert_eq!(m.update(Msg::Key(Key::Enter)), None, "no row focused yet");
        assert_eq!(m.update(Msg::Key(Key::Down)), None);
        assert_eq!(
            m.update(Msg::Key(Key::Enter)),
            Some(Outcome::Run(Entry::Circle))
        );
        m.update(Msg::Key(Key::Down));
        assert_eq!(
            m.update(Msg::Key(Key::Enter)),
            Some(Outcome::Run(Entry::Translate))
        );
        // Snip, Record video, Record audio, Studio, What can I do?, Settings, Quit
        for _ in 0..7 {
            m.update(Msg::Key(Key::Down));
        }
        assert_eq!(
            m.update(Msg::Key(Key::Enter)),
            Some(Outcome::Run(Entry::Quit))
        );
        m.update(Msg::Key(Key::Down)); // round to the top
        assert_eq!(
            m.update(Msg::Key(Key::Enter)),
            Some(Outcome::Run(Entry::Circle))
        );
        m.update(Msg::Key(Key::Up)); // and back to the end
        assert_eq!(
            m.update(Msg::Key(Key::Enter)),
            Some(Outcome::Run(Entry::Quit))
        );
        let mut m = Menu::new(&Labs::default(), &Config::default(), false);
        m.update(Msg::Key(Key::Up));
        assert_eq!(
            m.update(Msg::Key(Key::Enter)),
            Some(Outcome::Run(Entry::Quit))
        );
        assert_eq!(m.update(Msg::Key(Key::Escape)), Some(Outcome::Close));
        assert_eq!(m.update(Msg::Pick(1)), Some(Outcome::Run(Entry::Translate)));
        assert_eq!(m.update(Msg::Pick(9)), None);
    }

    /// The window is as tall as its rows and the separators: 9 rows (Labs off) or 11; "What can I do?"
    /// and Quit are separated (R-17, the design).
    #[test]
    fn the_window_fits_the_rows() {
        let off = Menu::new(&Labs::default(), &Config::default(), false);
        assert_eq!(off.entries().len(), 9);
        assert_eq!(off.entries()[6], Entry::WhatCanIDo);
        assert_eq!(
            off.size(),
            Size::new(
                crate::shared::kit::tokens::widget_e::MENU_W,
                10.0 + 9.0 * 32.0 + 2.0 * 9.0
            )
        );
        let on = Menu::new(&all_on(), &Config::default(), false);
        assert_eq!(on.size().height, 10.0 + 11.0 * 32.0 + 2.0 * 9.0);
    }

    /// Arabic: the same rows from the table, mirrored (✓ and hints at the left).
    #[test]
    fn the_arabic_tray_menu_matches_its_golden_image() {
        golden::each_theme(|theme, failed| {
            let _ar = crate::shared::kit::testing::arabic();
            let cfg = Config::default();
            let mut m = Menu::new(&all_on(), &cfg, true);
            m.update(Msg::Key(Key::Down));
            let m = m.with_update(crate::t!(tray_update).to_string());
            let file = format!("tray-menu-ar-{}", theme.id);
            failed.extend(golden::check("screens", &file, m.size(), &[1.0], || {
                view(&m)
            }));
        });
    }

    /// Labs off and on (live translate running: its ✓), Sapphire and Daylight, at 1x and 2x.
    #[test]
    fn the_tray_menu_matches_its_golden_image() {
        golden::each_theme(|theme, failed| {
            for (name, labs, live) in [("off", Labs::default(), false), ("on", all_on(), true)] {
                let mut m = Menu::new(&labs, &Config::default(), live);
                m.update(Msg::Key(Key::Down)); // the first row focused
                let file = format!("tray-menu-labs-{name}-{}", theme.id);
                failed.extend(golden::check(
                    "screens",
                    &file,
                    m.size(),
                    &[1.0, 2.0],
                    || view(&m),
                ));
            }
            // an update waits: its row first, a separator under it
            let m = Menu::new(&Labs::default(), &Config::default(), false)
                .with_update("Restart to update (0.1.5)".into());
            assert_eq!(m.size().height, 10.0 + 10.0 * 32.0 + 3.0 * 9.0);
            let file = format!("tray-menu-update-{}", theme.id);
            failed.extend(golden::check(
                "screens",
                &file,
                m.size(),
                &[1.0, 2.0],
                || view(&m),
            ));
        });
    }

    /// L-01: the menu fits its longest row and hint.
    #[test]
    fn l01_the_tray_menu_is_readable_in_every_language() {
        let bad = crate::shared::kit::testing::every_language(|| {
            let label = crate::shared::app_language::fmt(
                crate::shared::app_language::S::tray_get_v,
                &[&"0.1.5"],
            );
            let m = Menu::new(&all_on(), &Config::default(), true)
                .with_update(label)
                .with_click_pins();
            crate::shared::kit::testing::shot::unreadable(|| view(&m), m.size())
        });
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// L-01: the menu as drawn in each new language.
    #[test]
    fn l01_the_tray_menu_matches_its_golden_images_in_the_new_languages() {
        use crate::shared::app_language::{self, Lang};
        use crate::shared::kit::testing::golden;
        let mut failed = Vec::new();
        for lang in [Lang::Es, Lang::Fr, Lang::De, Lang::Pt] {
            app_language::set(lang);
            let m = Menu::new(&all_on(), &Config::default(), true).with_click_pins();
            let file = format!("tray-menu-{}", lang.code());
            failed.extend(golden::check("screens", &file, m.size(), &[1.0], || {
                view(&m)
            }));
        }
        app_language::set(Lang::En);
        assert!(failed.is_empty(), "{failed:#?}");
    }

    /// A-01: the touch button's menu is the tray's rows without Quit, "Hide this button"
    /// last, with no key hints and rows 44 px tall.
    #[test]
    fn a01_the_touch_menu_is_the_trays_rows_without_quit() {
        for labs in [Labs::default(), all_on()] {
            let cfg = Config::default();
            let tray = Menu::new(&labs, &cfg, false);
            let touch = tray.clone().for_touch();
            let mut want = tray.entries();
            want.retain(|e| *e != Entry::Quit);
            want.push(Entry::HideButton);
            assert_eq!(touch.entries(), want);
            assert!(touch.rows.iter().all(|(_, hint)| hint.is_none()));
            let rows = want.len() as f32;
            assert_eq!(touch.size().height, 10.0 + rows * 44.0 + 2.0 * 9.0);
        }
    }

    /// A-01: the touch menu, Sapphire and Daylight, in English, German and Arabic (mirrored).
    #[test]
    fn a01_the_touch_menu_matches_its_golden_images() {
        use crate::shared::app_language::{self, Lang};
        golden::each_theme(|theme, failed| {
            for lang in [Lang::En, Lang::De, Lang::Ar] {
                let _ar = (lang == Lang::Ar).then(crate::shared::kit::testing::arabic);
                if lang != Lang::Ar {
                    app_language::set(lang);
                }
                let m = Menu::new(&Labs::default(), &Config::default(), false).for_touch();
                let file = format!("touch-menu-{}-{}", lang.code(), theme.id);
                failed.extend(golden::check("screens", &file, m.size(), &[1.0], || {
                    view(&m)
                }));
                app_language::set(Lang::En);
            }
        });
    }
}
