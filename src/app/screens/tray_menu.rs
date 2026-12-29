//! The tray menu (Windows; the design's widgets/tray-menu.js): `platform::tray::entries` as
//! `kit::option_list` rows with the user's shortcuts as hints, a separator above Settings, a ✓ on
//! Live translate while it runs. Arrows walk the rows, Enter picks, Esc closes (`Menu::key`); the
//! window (`app::windows`) closes it on focus loss, which an outside click is.
use iced::widget::mouse_area;
use iced::{Element, Size};

use crate::features::settings::labs::Labs;
use crate::shared::config::{Config, TouchButton, WidgetSize};
use crate::shared::kit::icon::Icon;
use crate::shared::kit::option_list::{
    TrayRow, floating_separator, tray_height, tray_row, tray_surface, tray_width,
};
use crate::shared::kit::slices::{self, Bloom, Fan};
use crate::shared::kit::tokens::radius;
use crate::shared::kit::tooltip::tip;
use crate::shared::platform::tray::{Entry, entries};
use crate::shared::widget::scale;
use crate::t;

/// The corners the window is cut to (`platform::windows::floating`).
pub const RADIUS: f32 = radius::DROPDOWN;

/// The open menu: its rows and the keyboard's row.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    rows: Vec<(Entry, Option<String>)>,
    live_on: bool,
    /// The touch button is on (read when the menu opens).
    touch_on: bool,
    /// The row under the pointer.
    over: Option<usize>,
    focus: Option<usize>,
    /// The update row's text, while an update waits (`with_update`).
    update: Option<String>,
    /// The touch button's (`touch`): drawn as slices around it.
    fan: Option<Fan>,
    /// The widget size it is drawn at where the chosen one is too tall for the screen.
    fit: Option<WidgetSize>,
    /// Still too tall at S: the tools' rows are as low as the others.
    short: bool,
    bloom: Bloom,
    /// The frames of this run of the slices, for the log.
    pub frames: std::cell::RefCell<Vec<std::time::Instant>>,
    /// What runs once the slices are back in the button.
    leaving: Option<Entry>,
    /// Its window has had the keyboard: losing it now closes it.
    pub focused: bool,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// A row was clicked.
    Pick(usize),
    /// A tap in the slices' window but on no slice.
    Outside,
    /// The pointer came onto a row, or left it (`None`).
    Hover(usize, bool),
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
    /// The touch button's switch was turned (the menu stays).
    TouchButton(bool),
}

impl Menu {
    /// The rows for `labs`, hints from `cfg`; `live_on` = live translate runs now (its ✓).
    pub fn new(labs: &Labs, cfg: &Config, live_on: bool) -> Menu {
        // (our own menu is Windows' only: there can always be a button)
        let rows = (entries(labs, false, true).into_iter())
            .map(|e| (e, e.shortcut(cfg)))
            .collect();
        Menu {
            rows,
            live_on,
            touch_on: cfg.general.touch_button == TouchButton::On,
            over: None,
            focus: None,
            update: None,
            fan: None,
            fit: None,
            short: false,
            bloom: Bloom::default(),
            frames: Default::default(),
            leaving: None,
            focused: false,
        }
    }

    /// With the waiting update's row first ("Restart to update (0.1.5)").
    pub fn with_update(mut self, label: String) -> Menu {
        self.rows.insert(0, (Entry::Update, None));
        self.update = Some(label);
        self
    }

    /// The touch button's (owner's design C2): six tools as slices around it.
    pub fn touch(fan: Fan) -> Menu {
        Menu {
            rows: SLICES.map(|e| (e, None)).to_vec(),
            live_on: false,
            touch_on: true,
            over: None,
            focus: None,
            update: None,
            fan: Some(fan),
            fit: None,
            short: false,
            bloom: Bloom::default(),
            frames: Default::default(),
            leaving: None,
            focused: false,
        }
    }

    /// The slices drawn at `size` (A-02: the touch button's own, not the Widget size).
    pub fn at(mut self, size: WidgetSize) -> Menu {
        self.fit = Some(size);
        self
    }

    /// How the menu's window comes and goes: the slices bloom by themselves.
    pub fn motion(&self) -> crate::shared::platform::windows::Motion {
        use crate::shared::platform::windows::{INSTANT, POPUP};
        if self.is_touch() { INSTANT } else { POPUP }
    }

    pub fn is_touch(&self) -> bool {
        self.fan.is_some()
    }

    /// The slices go back into the button before `entry` runs; `false`: nothing to play (the
    /// tray's menu, reduced motion, or they are back already), so it leaves now.
    pub fn play_out(&mut self, entry: Option<Entry>) -> bool {
        if self.fan.is_none() || crate::shared::kit::motion::reduced() {
            return false;
        }
        if !self.bloom.closing() {
            self.bloom.turn(true);
        }
        // (the focus lost on the way out keeps the pick)
        self.leaving = self.leaving.or(entry);
        self.bloom.moving()
    }

    /// The name of the slice the keyboard is on.
    pub fn focused_name(&self) -> Option<&'static str> {
        let i = self.focus.filter(|_| self.is_touch())?;
        Some(face(SLICES[i]).1)
    }

    /// How far out the first slice is (0 in the button, 1 in place).
    #[cfg(test)]
    pub fn first_out(&self) -> f32 {
        self.bloom.q()[0]
    }

    /// Frames are wanted.
    pub fn moving(&self) -> bool {
        self.fan.is_some() && self.bloom.moving()
    }

    /// The window is opening: its first frame already shows the slices coming out.
    pub fn start(&mut self) {
        self.bloom.start();
    }

    /// A frame: `Some` once the slices are back, with what runs then.
    pub fn tick(&mut self, now: std::time::Instant) -> Option<Option<Entry>> {
        self.bloom.tick(now);
        self.frames.borrow_mut().push(now);
        (self.bloom.closing() && !self.bloom.moving()).then_some(self.leaving)
    }

    /// The slices are on their way back.
    pub fn closing(&self) -> bool {
        self.fan.is_some() && self.bloom.closing()
    }

    /// Opens again from where they are.
    pub fn reopen(&mut self) {
        self.leaving = None;
        self.bloom.turn(false);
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

    /// No taller than `room` (the work area, logical px), so Settings and Quit are always on
    /// the screen: the largest widget size up to `chosen` that fits, then lower tool rows.
    pub fn fit(&mut self, chosen: WidgetSize, room: f32) {
        use WidgetSize::{L, M, S, Xl};
        for size in [Xl, L, M, S] {
            if scale::percent(size) <= scale::percent(chosen) {
                self.fit = Some(size);
                if self.size().height <= room {
                    return;
                }
            }
        }
        self.short = true;
    }

    /// The window's size (logical px, at the Widget size in force).
    pub fn size(&self) -> Size {
        if let Some(fan) = self.fan {
            return fan.size();
        }
        match self.fit {
            Some(size) => scale::with(size, || self.measure()),
            None => self.measure(),
        }
    }

    fn measure(&self) -> Size {
        let rows = self.tray_rows();
        let separators = (0..self.rows.len()).filter(|i| self.separated(*i)).count();
        Size::new(tray_width(&rows), tray_height(&rows, separators))
    }

    /// The tray's rows as the kit draws them.
    fn tray_rows(&self) -> Vec<TrayRow<'_>> {
        (self.rows.iter())
            .map(|(entry, hint)| {
                let (lead, tool) = lead(*entry);
                TrayRow {
                    lead: lead.glyph(),
                    label: self.label(*entry),
                    tool,
                    short: self.short,
                    checked: *entry == Entry::Live && self.live_on,
                    hint: hint.clone(),
                    switch: (*entry == Entry::TouchButton).then_some(self.touch_on),
                }
            })
            .collect()
    }

    /// The row `i` was chosen: the switch turns here, every other entry runs.
    fn choose(&mut self, i: usize) -> Option<Outcome> {
        match self.rows.get(i)?.0 {
            Entry::TouchButton => {
                self.touch_on = !self.touch_on;
                Some(Outcome::TouchButton(self.touch_on))
            }
            entry => Some(Outcome::Run(entry)),
        }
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
            Msg::Pick(i) => self.choose(i),
            Msg::Hover(i, on) => {
                if on {
                    self.over = Some(i);
                } else if self.over == Some(i) {
                    self.over = None;
                }
                None
            }
            Msg::Outside if self.closing() => {
                self.reopen();
                None
            }
            Msg::Outside | Msg::Key(Key::Escape) => Some(Outcome::Close),
            Msg::Key(Key::Enter) => self.focus.and_then(|i| self.choose(i)),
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

/// The touch button's tools, from the top.
const SLICES: [Entry; slices::COUNT] = [
    Entry::Circle,
    Entry::Translate,
    Entry::Snip,
    Entry::RecordVideo,
    Entry::RecordAudio,
    Entry::Studio,
];

/// A slice's icon and short name.
fn face(entry: Entry) -> (char, &'static str) {
    match entry {
        Entry::Circle => ('\u{e3fe}', t!(cu_circle)),
        Entry::Translate => ('\u{e103}', t!(act_translate)),
        Entry::Snip => ('\u{e044}', t!(nav_snip)),
        Entry::RecordVideo => ('\u{e1a4}', t!(sn_mode_video)),
        Entry::RecordAudio => ('\u{e11b}', t!(sn_mode_audio)),
        _ => ('\u{e0f9}', t!(l_slice_studio)),
    }
}

pub fn view(m: &Menu) -> Element<'_, Msg> {
    if let Some(fan) = m.fan {
        let items = SLICES.map(face);
        let wheel = || slices::slices(fan, items, m.focus, m.bloom.q(), Msg::Pick, Msg::Outside);
        return match m.fit {
            Some(size) => scale::always(size, wheel),
            None => wheel(),
        };
    }
    match m.fit {
        Some(size) => scale::always(size, || rows_of(m)),
        None => rows_of(m),
    }
}

fn rows_of(m: &Menu) -> Element<'_, Msg> {
    let mut rows = Vec::new();
    for (i, row) in m.tray_rows().into_iter().enumerate() {
        if m.separated(i) {
            rows.push(floating_separator());
        }
        let label = row.label;
        let drawn = tray_row(row, m.over == Some(i), m.focus == Some(i), Msg::Pick(i));
        let drawn = mouse_area(drawn)
            .on_enter(Msg::Hover(i, true))
            .on_exit(Msg::Hover(i, false));
        rows.push(tip(drawn, label, iced::widget::tooltip::Position::Left));
    }
    tray_surface(tray_width(&m.tray_rows()), rows)
}

/// An entry's icon, and whether it is a tool (the tall row with the round icon).
fn lead(entry: Entry) -> (Icon, bool) {
    match entry {
        Entry::Update => (Icon::Download, true),
        Entry::Circle => (Icon::CircleArrowOut, true),
        Entry::Translate => (Icon::Translate, true),
        Entry::Snip => (Icon::Aperture, true),
        Entry::RecordVideo => (Icon::Video, true),
        Entry::RecordAudio => (Icon::Mic, true),
        Entry::Studio => (Icon::Picture, true),
        Entry::Live => (Icon::AudioLines, true),
        Entry::Song => (Icon::Music, true),
        Entry::TouchButton => (Icon::Focus, true),
        Entry::Help => (Icon::Help, false),
        Entry::ClickPins => (Icon::Pin, false),
        Entry::Settings => (Icon::Settings, false),
        Entry::Quit => (Icon::Close, false),
    }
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
        // Snip, Record video, Record audio, Studio, Touch button, What can I do?, Settings, Quit
        for _ in 0..8 {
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
        assert_eq!(m.update(Msg::Pick(19)), None);
    }

    /// A-01 (design 2 "Round icons"): the tools, the Touch button switch, What can I do?,
    /// Settings and Quit, in that order; tools are tall rows with the round icon, the last
    /// three small ones; separators above the switch and above What can I do?.
    #[test]
    fn a01_the_tray_menu_has_round_tool_rows_and_the_switch() {
        use Entry::*;
        let off = Menu::new(&Labs::default(), &Config::default(), false);
        let order = [
            Circle,
            Translate,
            Snip,
            RecordVideo,
            RecordAudio,
            Studio,
            TouchButton,
            Help,
            Settings,
            Quit,
        ];
        assert_eq!(off.entries(), order);
        let rows = off.tray_rows();
        let heights: Vec<_> = rows.iter().map(|r| r.height()).collect();
        assert_eq!(heights, [[42.0; 7].as_slice(), &[34.0; 3]].concat());
        assert_eq!(rows[6].switch, Some(false), "off by default");
        assert!(
            rows.iter()
                .enumerate()
                .all(|(i, r)| i == 6 || r.switch.is_none())
        );
        let seps: Vec<_> = (0..order.len()).filter(|i| off.separated(*i)).collect();
        assert_eq!(seps, [6, 7]);
        assert_eq!(
            off.size(),
            Size::new(290.0, 2.0 * 7.0 + 7.0 * 42.0 + 3.0 * 34.0 + 2.0 * 11.0)
        );
        let mut cfg = Config::default();
        cfg.general.touch_button = crate::shared::config::TouchButton::On;
        let on = Menu::new(&all_on(), &cfg, false);
        assert_eq!(on.entries()[6..9], [Live, Song, TouchButton]);
        assert_eq!(on.tray_rows()[8].switch, Some(true));
    }

    /// A-01: a click, Enter or Space on the switch turns it and the menu stays.
    #[test]
    fn a01_the_switch_turns_and_the_menu_stays() {
        let mut m = Menu::new(&Labs::default(), &Config::default(), false);
        let at = m
            .entries()
            .iter()
            .position(|e| *e == Entry::TouchButton)
            .unwrap();
        assert_eq!(m.update(Msg::Pick(at)), Some(Outcome::TouchButton(true)));
        assert_eq!(m.tray_rows()[at].switch, Some(true));
        for _ in 0..=at {
            m.update(Msg::Key(Key::Down));
        }
        assert_eq!(
            m.update(Msg::Key(Key::Enter)),
            Some(Outcome::TouchButton(false))
        );
        assert_eq!(m.tray_rows()[at].switch, Some(false));
    }

    /// A-01: the menu takes the Widget size like the other widgets.
    /// A-01: never taller than the screen: a smaller widget size, then lower tool rows.
    #[test]
    fn a01_the_tray_menu_fits_the_work_area() {
        use crate::shared::config::WidgetSize::{S, Xl};
        let menu = || {
            Menu::new(&all_on(), &Config::default(), false)
                .with_update("Restart to update (1.0.1)".into())
                .with_click_pins()
        };
        let mut m = menu();
        m.fit(Xl, 2000.0);
        assert_eq!((m.fit, m.short), (Some(Xl), false));
        // 1080p at 200 %, under the taskbar
        let mut m = menu();
        m.fit(Xl, 484.0);
        assert!(
            m.size().height <= 484.0,
            "{:?} {:?}",
            m.size(),
            (m.fit, m.short)
        );
        assert_eq!(m.fit, Some(S));
        assert!(m.entries().ends_with(&[Entry::Settings, Entry::Quit]));
        drop(view(&m));
    }

    #[test]
    fn a01_the_tray_menu_grows_with_the_widget_size() {
        use crate::shared::config::WidgetSize;
        use crate::shared::widget::scale;
        let m = Menu::new(&Labs::default(), &Config::default(), false);
        let at = |size| scale::with(size, || m.size());
        assert!(at(WidgetSize::S).width < at(WidgetSize::M).width);
        assert!(at(WidgetSize::M).height < at(WidgetSize::Xl).height);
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
            assert_eq!(
                m.size().height,
                2.0 * 7.0 + 8.0 * 42.0 + 3.0 * 34.0 + 3.0 * 11.0
            );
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

    /// L-01, L-14: the menu as drawn in each new language.
    #[test]
    fn l01_the_tray_menu_matches_its_golden_images_in_the_new_languages() {
        use crate::shared::app_language::{self, Lang};
        use crate::shared::kit::testing::golden;
        let mut failed = Vec::new();
        for lang in [Lang::Es, Lang::Fr, Lang::De, Lang::Pt, Lang::Ko, Lang::Bn] {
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

    /// A-01: a tap opens the six tools, top to bottom; the arrows walk them, Enter runs one,
    /// Esc closes.
    #[test]
    fn a01_the_touch_menu_is_six_slices() {
        let fan = Fan {
            left: false,
            span: slices::Span::Half,
        };
        let mut m = Menu::touch(fan);
        assert_eq!(m.entries(), SLICES);
        assert_eq!(m.size(), fan.size());
        m.update(Msg::Key(Key::Up));
        assert_eq!(
            m.update(Msg::Key(Key::Enter)),
            Some(Outcome::Run(Entry::Studio))
        );
        m.update(Msg::Key(Key::Down));
        assert_eq!(
            m.update(Msg::Key(Key::Enter)),
            Some(Outcome::Run(Entry::Circle))
        );
        assert_eq!(m.update(Msg::Key(Key::Escape)), Some(Outcome::Close));
    }

    /// A-01: the slices' names in German and Arabic (mirrored screen: the button on the left).
    #[test]
    fn a01_the_touch_menu_matches_its_golden_images() {
        use crate::shared::app_language::{self, Lang};
        golden::each_theme(|theme, failed| {
            use slices::Span::{Half, Up};
            for (lang, span) in [
                (Lang::En, Half),
                (Lang::De, Half),
                (Lang::Ar, Half),
                (Lang::En, Up),
                (Lang::De, Up),
                (Lang::Ar, Up),
            ] {
                let _ar = (lang == Lang::Ar).then(crate::shared::kit::testing::arabic);
                if lang != Lang::Ar {
                    app_language::set(lang);
                }
                let mut m = Menu::touch(Fan {
                    left: lang == Lang::Ar,
                    span,
                });
                let t0 = std::time::Instant::now();
                m.tick(t0);
                m.tick(t0 + slices::OPEN);
                let corner = if span == Up { "corner-" } else { "" };
                let file = format!("touch-menu-{corner}{}-{}", lang.code(), theme.id);
                failed.extend(golden::check("screens", &file, m.size(), &[1.0], || {
                    view(&m)
                }));
                app_language::set(Lang::En);
            }
        });
    }

    /// A-01: a pick stays when the focus goes on the slices' way back.
    #[test]
    fn a01_a_pick_survives_losing_the_focus_while_closing() {
        let mut m = Menu::touch(Fan {
            left: false,
            span: crate::shared::kit::slices::Span::Half,
        });
        let t = std::time::Instant::now();
        m.tick(t);
        m.tick(t + std::time::Duration::from_secs(1));
        assert!(m.play_out(Some(Entry::Snip)));
        assert!(m.play_out(None), "the focus goes");
        m.tick(t + std::time::Duration::from_secs(2));
        let done = m.tick(t + std::time::Duration::from_secs(3));
        assert_eq!(done, Some(Some(Entry::Snip)));
    }
}
