//! What the bottom bar shows (the new design's search bar, solid), composed
//! from kit parts only: the grip, the AI field with its logo and "AI ↵"
//! slots, the compact pills, the round lab buttons; the note beside it, its
//! shape while it turns into the editing toolbar, and a QR code's chip.
use iced::widget::{container, opaque, space};
use iced::{Element, Point};

use super::geometry::{self as bar, Stop};
use crate::app::keys;
use crate::app::message::Message;
use crate::app::{ASK_INPUT, App, LIVE, Reader, ask_placeholders};
use crate::features::settings::labs::{self, BarButton};
use crate::features::song::screens::listen;
use crate::features::{
    circle::actions::{qr, search_in_browser},
    text_reading::text,
};
use crate::shared::app_language::{S, fmt, tr};
use crate::shared::kit::icon::Icon;
use crate::shared::kit::icon_button::{self, pill_icon, quiet_close};
use crate::shared::kit::scale::len;
use crate::shared::kit::surface::{Join, segment_row, tray};
use crate::shared::kit::text::error;
use crate::shared::kit::tokens::{Role, radius, size, widget_e};
use crate::shared::kit::tooltip::{Why, hint};
use crate::shared::kit::{button, chip, field, grip};
use crate::shared::widget::scale;
use crate::t;

impl App {
    /// The bottom bar, the one action hub, as the new design's search bar: a
    /// grip to drag it, the AI field ("Ask OpenCircle AI about your
    /// screen…": Enter, the logo or the "AI ↵" badge ask about the selection,
    /// else the whole screen; empty, they open Ask AI), the pills Search in
    /// browser (highlighted until another is pressed), Copy text and
    /// Translate, then the round icon buttons. Search in browser and Copy text
    /// are dimmed until something is selected; Translate without a selection
    /// takes the whole screen. Always the same size (`bar_size`). Its field
    /// takes the keys only once clicked: until then letters are the action
    /// shortcuts (L, A, T still search, ask and translate).
    pub(crate) fn bottom_bar(&self) -> Element<'_, Message> {
        scale::drawn(scale::sized(|| self.bottom_bar_sized()))
    }

    fn bottom_bar_sized(&self) -> Element<'_, Message> {
        // laid out for the screen it is on (its own logical px), as `bar_spot` sizes it
        let (.., room) = self.bar_spot();
        let (width, _) = self.bar_size_on(room);
        let kbd = |stop| self.o.bar_focus == Some(stop);
        let logo = field::logo(
            crate::shared::kit::logo::logo(16),
            kbd(Stop::Logo),
            Message::AskButton,
        );
        let badge = field::badge_ready(
            "AI",
            !self.o.ask.trim().is_empty(),
            kbd(Stop::Badge),
            Message::AskSubmit,
        );
        let top = iced::widget::tooltip::Position::Top;
        // Include screen: accent while on, dimmed while off (the chat's own switch)
        let on = self.o.include;
        let include = field::toggle(Icon::Screen, on, kbd(Stop::Include), Message::IncludeScreen);
        let named = match on {
            true => t!(bar_screen_in),
            false => t!(bar_question_only),
        };
        let slots = (
            hint(logo, t!(bar_open_chat), Why::Icon, top),
            field::pair(
                hint(include, named, Why::Icon, top),
                hint(badge, t!(nav_ai), Why::Keys("Enter"), top),
            ),
        );
        let field = field::slots(
            ASK_INPUT,
            ask_placeholder(width),
            &self.o.ask,
            Message::AskInput,
            Message::AskSubmit,
            width,
            kbd(Stop::Field),
            slots,
        );
        let field = keys::guard(field, Message::Field);
        let keys = &self.o.bar_keys;
        let selected = self.selected_for_bar();
        let shown = labs::bar(&self.o.labs);
        let icons = shown.iter().filter(|b| !b.is_pill()).count() as f32;
        let widths = bar::pill_widths(room, icons);
        let pills = [
            (
                BarButton::Search,
                search_in_browser::ACTION.icon,
                tr(search_in_browser::ACTION.label),
                &keys.search,
            ),
            (
                BarButton::CopyText,
                text::ACTION.icon,
                tr(text::ACTION.label),
                &keys.copy_text,
            ),
            (
                BarButton::Translate,
                crate::features::translate::action::ACTION.icon,
                tr(crate::features::translate::action::ACTION.label),
                &keys.translate,
            ),
        ]
        .into_iter()
        .zip(widths)
        .map(|((which, glyph, label, keys), width)| {
            let labelled = width > bar::icon_pill();
            let state = (self.o.pill == which, kbd(Stop::Button(which)));
            // Copy text while the screen's text is read: the spinner in its
            // glyph's place, how far in its tooltip (#169, sheet b1-b6)
            let reading = (which == BarButton::CopyText)
                .then(|| self.reading_text())
                .flatten();
            let pill = match reading {
                Some(_) => button::compact_spinning(
                    (self.text_turn(), crate::shared::kit::motion::reduced()),
                    labelled.then_some(label),
                    width,
                    state,
                    self.bar_message(which),
                ),
                None => button::compact(
                    glyph,
                    labelled.then_some(label),
                    width,
                    state,
                    self.bar_message(which),
                ),
            };
            let status = match reading {
                Some(Some((read, found))) => Some(fmt(S::reading_count, &[&read, &found])),
                Some(None) => Some(tr(S::bar_reading).to_string()),
                None if which == BarButton::CopyText && self.no_text() => {
                    Some(tr(S::no_text).to_string())
                }
                None => None,
            };
            if let Some(status) = status {
                return crate::shared::kit::tooltip::cut(pill, status);
            }
            // Its label is written on it, so a tooltip only adds its key (F3); an
            // icon-only pill (narrow screens) names itself and its key in one.
            if labelled {
                return match keys.is_empty() {
                    true => pill,
                    false => crate::shared::kit::tooltip::cut(pill, fmt(S::bar_press_key, &[keys])),
                };
            }
            let why = match keys.is_empty() {
                true => Why::Icon,
                false => Why::Keys(keys),
            };
            hint(pill, label, why, top)
        });
        let pills = segment_row(pills);
        let mut icons: Vec<_> = [
            (
                BarButton::Live,
                LIVE,
                t!(bar_live),
                &keys.live,
                self.live.is_some(),
            ),
            (
                BarButton::Song,
                listen::MUSIC,
                t!(bar_song),
                &keys.song,
                false,
            ),
            (
                BarButton::Edit,
                crate::features::snip::action::ACTION.icon,
                if selected {
                    t!(bar_snip_image)
                } else {
                    t!(bar_snip_screen)
                },
                &keys.edit,
                false,
            ),
        ]
        .into_iter()
        .filter(|(which, ..)| shown.contains(which))
        .map(|(which, glyph, label, keys, active)| {
            let state = icon_button::State {
                active,
                focused: kbd(Stop::Button(which)),
            };
            bar_button(glyph, label, keys, state, self.bar_message(which))
        })
        .collect();
        // the quiet x at the end: closes the overlay (Esc keeps working)
        icons.push(hint(
            quiet_close(kbd(Stop::Close), Some(Message::BarClose)),
            t!(sn_close),
            Why::Icon,
            top,
        ));
        let icons = segment_row(icons);
        let row = crate::dir_row![grip::grip(Message::BarGrab), field, pills, icons]
            .spacing(len(bar::SPACING))
            .align_y(iced::Center);
        let shape = tray(self.o.bar_drag.is_some(), radius::FULL, Join::None, row)
            .padding([
                crate::shared::kit::surface::centred_pad_y(
                    len(bar::HEIGHT),
                    len(widget_e::PILL_H) + 2.0 * len(widget_e::SEGMENT_PAD_Y),
                ),
                len(widget_e::TRAY_PAD_X),
            ])
            .height(len(bar::HEIGHT));
        // A press on the padding (not taken by the field or a button) drags
        // the bar too; opaque: a press on it never starts a selection.
        let bar = iced::widget::mouse_area(shape)
            .on_press(Message::BarGrab)
            .interaction(iced::mouse::Interaction::Grab);
        opaque(bar)
    }

    /// The text reader's download card (`model_download`) over the bar: its
    /// question with its size, its progress, a failure to try again.
    pub(crate) fn reader_note(&self) -> Option<Element<'_, Message>> {
        use crate::features::text_reading::screens::model_download::{self as download, On, Stage};
        let (bytes, stage) = match &self.o.reader {
            Reader::Idle => return None,
            Reader::Missing(bytes) => (*bytes, Stage::Ask),
            Reader::Downloading(done) => (
                crate::features::text_reading::models::full_size(),
                Stage::at(*done),
            ),
            Reader::Failed(e) => (
                crate::features::text_reading::models::full_size(),
                Stage::Failed(tr(*e)),
            ),
        };
        // the reader for the script found (sheet b7): named, its own size
        let (bytes, model) = match self.o.script_reader {
            Some(rec) => {
                let size = rec.model.size + rec.dict.size;
                let bytes = if matches!(stage, Stage::Ask) {
                    bytes
                } else {
                    size
                };
                let model = download::Model {
                    name: download::SCRIPTS.name,
                    does: download::Does::Said(match rec.id {
                        "arabic" => S::md_read_arabic,
                        "cyrillic" => S::md_read_cyrillic,
                        _ => S::md_read_cjk,
                    }),
                    ..download::SCRIPTS
                };
                (bytes, model)
            }
            None => (bytes, download::OCR),
        };
        // ponytail: a started download can't be stopped (it runs on unseen)
        let dismiss = match self.o.reader {
            Reader::Downloading(_) => None,
            _ => Some(Message::ReaderDismiss),
        };
        let on = On {
            download: Message::ReaderDownload,
            dismiss,
            provider: None,
            details: None,
        };
        Some(download::card(&model, bytes, stage, on))
    }

    /// `note` centred on the bar (`bar`, in the logical px of the window
    /// drawing it, `screen` px tall): above it, or below it when the bar is at
    /// the top, as tall as it is; opaque, so a press on it never starts a
    /// selection.
    pub(crate) fn beside_bar<'a>(
        &self,
        note: Element<'a, Message>,
        bar: iced::Rectangle,
        screen: f32,
    ) -> Element<'a, Message> {
        let (at, size) = (bar.position(), bar.size());
        let gap = scale::sized(|| len(bar::SPACING));
        let (y, room, align) = match at.y > screen / 2.0 {
            true => (0.0, at.y - gap, iced::Bottom),
            false => {
                let y = at.y + size.height + gap;
                (y, screen - y, iced::Top)
            }
        };
        let note = container(opaque(note))
            .center_x(size.width)
            .height(room.max(0.0))
            .align_y(align);
        iced::widget::pin(note).position(Point::new(at.x, y)).into()
    }

    /// The bar turning into the editing toolbar (or back) at `at`: its
    /// surface only, sized between the two (`dock_size`); opaque, so a press
    /// on it never starts a selection.
    // ponytail: a plain size morph; the full motion returns with the GPU renderer.
    pub(crate) fn morphing_bar(&self, at: Point) -> Element<'_, Message> {
        let mut size = self.dock_size();
        // (Snip's toolbar docks with the room of its options row under it)
        if let Some(edit) = self.o.edit.as_ref().filter(|e| e.annotator.movable) {
            size.height = edit.bar_size().height;
        }
        let shape = tray(false, radius::FULL, Join::None, space())
            .width(size.width)
            .height(size.height);
        iced::widget::pin(opaque(shape)).position(at).into()
    }
}

/// The placeholder that fits a field `width` wide, in the UI font.
pub(crate) fn ask_placeholder(width: f32) -> &'static str {
    crate::shared::kit::text::fitting(
        &ask_placeholders(),
        scale::sized(|| crate::shared::kit::scale::half(field::SLOTS_TEXT)),
        bar::text_room(width),
    )
}

/// A round button of the bottom bar, named `label` (its tooltip adds `keys`);
/// `on_press: None` = dimmed (nothing to act on yet).
pub(crate) fn bar_button<'a>(
    glyph: char,
    label: &'a str,
    keys: &'a str,
    state: icon_button::State,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let why = match keys.is_empty() {
        true => Why::Icon,
        false => Why::Keys(keys),
    };
    let button = pill_icon(glyph, state, on_press);
    hint(button, label, why, iced::widget::tooltip::Position::Top)
}

/// The chip for a QR code found in the selection: its text (made safe to show, see
/// [`qr::shown`]) copies it, and "Open link · host" (the link's whole host)
/// (only offered for an http(s) link) opens it. Neither happens by itself.
pub fn qr_chip<'a, Message: Clone + 'a>(
    text: &str,
    copy: Message,
    open: Option<Message>,
) -> Element<'a, Message> {
    use crate::shared::kit::icon::FONT;
    let shown = qr::shown(text, bar::QR_SHOWN);
    let glyph = crate::shared::kit::text::text(
        Role::NOTE,
        crate::features::circle::actions::copy::ACTION.icon,
    )
    .font(FONT)
    .size(size::ICON);
    let mut chips = crate::dir_row![glyph, chip::action(fmt(S::bar_qr, &[&shown.text]), copy),]
        .spacing(bar::QR_GAP)
        .align_y(iced::Center);
    if shown.warn {
        chips = chips.push(error(Role::NOTE, t!(bar_qr_marks)));
    }
    let host = qr::web_url(text).and_then(crate::shared::platform::sys::open::web_host);
    if let (Some(open), Some(host)) = (open, host) {
        // The whole host on the button (like the selection's link chips): the
        // site it really opens, never cut.
        chips = chips.push(chip::action(fmt(S::bar_open_link, &[&host]), open));
    }
    tray(
        false,
        radius::FULL,
        Join::None,
        container(chips).center_y(iced::Fill),
    )
    .height(bar::HEIGHT)
    .padding([0.0, bar::QR_PAD])
    .into()
}

/// The chip for a link or email read in the selected words: "Open <host>" /
/// "Write <address>". It opens only on its click (`open`).
pub fn link_chip<'a, Message: Clone + 'a>(
    entity: &crate::features::circle::actions::entities::Entity,
    open: Message,
) -> Element<'a, Message> {
    use crate::features::circle::actions::entities::Kind;
    let key = match entity.kind {
        Kind::Email => S::bar_write_to,
        _ => S::bar_open_host,
    };
    action_chip(fmt(key, &[&entity.shown()]), open)
}

/// One acting chip floating beside a selection (a link's Open, Select text):
/// one `chip::floating` pill, the bar's height.
pub fn action_chip<'a, Message: Clone + 'a>(
    label: String,
    on_press: Message,
) -> Element<'a, Message> {
    chip::floating(label, on_press, bar::HEIGHT, bar::QR_PAD)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{drag, open_app};
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
    use iced::Size;

    /// The bar at rest, with a selection made, with its field focused, and
    /// with Arabic typed in it, in Sapphire and Daylight, at 1x and 2x (all
    /// Labs on: every button there).
    #[test]
    fn every_bar_state_matches_its_golden_image() {
        let mut app = open_app(1280, 800, 1.0);
        app.o.labs = crate::features::settings::labs::Labs::all_on();
        let size = app.bar_size().1;
        let mut failed = Vec::new();
        let mut shoot = |app: &App, state: &str| {
            for theme in [&SAPPHIRE, &DAYLIGHT] {
                themes::set(theme);
                let name = format!("bar-{state}-{}", theme.id);
                failed.extend(golden::check("screens", &name, size, &[1.0, 2.0], || {
                    app.bottom_bar()
                }));
            }
        };
        shoot(&app, "rest");
        let (a, b) = (
            iced::Point::new(200.0, 150.0),
            iced::Point::new(500.0, 350.0),
        );
        drag(&mut app, a, b, false);
        app.o.ai_chat = None; // an auto-search's card
        assert!(app.selected_for_bar());
        shoot(&app, "selected");
        app.o.bar_focus = Some(Stop::Field);
        shoot(&app, "focused");
        app.o.ask = "ما هذا الخطأ؟ what is it".into();
        shoot(&app, "arabic");
        // Include screen off (dimmed), Tab on it
        app.o.include = false;
        app.o.bar_focus = Some(Stop::Include);
        shoot(&app, "question-only");
        themes::set(&SAPPHIRE);
        assert!(failed.is_empty(), "{failed:#?}");
    }

    /// W02-17: the main bar follows the Widget size: 48 / 56 / 64 / 73 high, the width with it
    /// (the field and the pills through the one factor), a click on its buttons at XL lands on
    /// the same buttons, in the same order, as at M, and the bar at S and XL matches its golden
    /// images (light, English and Arabic).
    #[test]
    fn w02_17_the_main_bar_follows_the_widget_size() {
        use crate::shared::config::WidgetSize::{L, M, S, Xl};
        let mut app = open_app(1920, 1080, 1.0);
        app.o.labs = crate::features::settings::labs::Labs::all_on();
        let at = |app: &App, size| scale::with(size, || app.bar_size().1);
        for (size, h) in [(S, 48.0), (M, 56.0), (L, 64.0), (Xl, 73.0)] {
            assert_eq!(at(&app, size).height, h, "{size:?}");
        }
        let widths = [S, M, L, Xl].map(|s| at(&app, s).width);
        assert!(widths.windows(2).all(|w| w[0] < w[1]), "{widths:?}");
        // every button is hit where it is drawn: the order of what a sweep along the bar
        // presses is the same at every size
        let sweep = |size| {
            let bar = at(&app, size);
            let mut seen: Vec<String> = Vec::new();
            for x in (0..bar.width as u32).step_by(2) {
                let hit = crate::shared::kit::testing::shot::click(
                    scale::with(size, || app.bottom_bar()),
                    bar,
                    iced::Point::new(x as f32, bar.height / 2.0),
                );
                for m in hit {
                    let m = format!("{m:?}");
                    if !m.contains("Field") && seen.last() != Some(&m) {
                        seen.push(m);
                    }
                }
            }
            seen
        };
        let m = sweep(M);
        assert!(m.len() >= 6, "the buttons: {m:?}");
        for size in [S, L, Xl] {
            assert_eq!(sweep(size), m, "{size:?}");
        }
        themes::set(&DAYLIGHT);
        let mut failed = Vec::new();
        for rtl in [false, true] {
            let _ar = rtl.then(crate::shared::kit::testing::arabic);
            for (size, tag) in [(S, "s"), (Xl, "xl")] {
                let name = format!(
                    "w02-bar-rest-{tag}{}-daylight",
                    if rtl { "-ar" } else { "" }
                );
                let bar = at(&app, size);
                failed.extend(golden::check("screens", &name, bar, &[1.0], || {
                    scale::with(size, || app.bottom_bar())
                }));
            }
        }
        themes::set(&SAPPHIRE);
        assert!(failed.is_empty(), "{failed:#?}");
    }

    /// The bar in Arabic: the same parts mirrored (the pills' words in order
    /// from the right), both themes, 1x and 2x; the grip, the logo and the
    /// key caps keep their shapes.
    #[test]
    fn every_arabic_bar_state_matches_its_golden_image() {
        let _ar = crate::shared::kit::testing::arabic();
        let mut app = open_app(1280, 800, 1.0);
        app.o.labs = crate::features::settings::labs::Labs::all_on();
        let size = app.bar_size().1;
        let mut failed = Vec::new();
        let mut shoot = |app: &App, state: &str| {
            for theme in [&SAPPHIRE, &DAYLIGHT] {
                themes::set(theme);
                let name = format!("bar-{state}-ar-{}", theme.id);
                failed.extend(golden::check("screens", &name, size, &[1.0, 2.0], || {
                    app.bottom_bar()
                }));
            }
        };
        shoot(&app, "rest");
        let (a, b) = (
            iced::Point::new(200.0, 150.0),
            iced::Point::new(500.0, 350.0),
        );
        drag(&mut app, a, b, false);
        app.o.ai_chat = None;
        shoot(&app, "selected");
        app.o.bar_focus = Some(Stop::Field);
        app.o.ask = "ما هذا الخطأ؟ what is it".into();
        shoot(&app, "typed");
        themes::set(&SAPPHIRE);
        assert!(failed.is_empty(), "{failed:#?}");
    }

    /// A measurement, not a check: the bar's build + layout + draw, English and
    /// Arabic (`cargo test bar_frame_cost -- --ignored --nocapture`).
    #[test]
    #[ignore = "a measurement"]
    fn bar_frame_cost() {
        let cost = |ar: bool| {
            let _dir = ar.then(crate::shared::kit::testing::arabic);
            let mut app = open_app(1280, 800, 1.0);
            app.o.labs = crate::features::settings::labs::Labs::all_on();
            let size = app.bar_size().1;
            let (w, h) = (size.width as u32, size.height as u32);
            let _ = crate::shared::kit::testing::shot::render(app.bottom_bar(), w, h); // warm
            let t = std::time::Instant::now();
            for _ in 0..40 {
                let _ = crate::shared::kit::testing::shot::render(app.bottom_bar(), w, h);
            }
            t.elapsed().as_secs_f64() * 1000.0 / 40.0
        };
        let (en, ar) = (cost(false), cost(true));
        println!("bar frame (build+layout+draw): English {en:.2} ms, Arabic {ar:.2} ms");
    }

    /// The pills read Search in browser, Copy text, Translate from the left
    /// in English and from the right in Arabic.
    #[test]
    fn the_bar_reads_from_the_right_in_arabic() {
        let order = |ar: bool| {
            let _dir = ar.then(crate::shared::kit::testing::arabic);
            let mut app = open_app(1280, 800, 1.0);
            app.o.labs = crate::features::settings::labs::Labs::all_on();
            let size = app.bar_size().1;
            let pills = [
                tr(search_in_browser::ACTION.label),
                tr(text::ACTION.label),
                tr(crate::features::translate::action::ACTION.label),
            ];
            let at = crate::shared::kit::testing::shot::texts_at(app.bottom_bar(), size);
            let x = |label: &str| {
                at.iter()
                    .find(|(_, t)| t == label)
                    .map_or(f32::NAN, |(b, _)| b.center_x())
            };
            pills.map(x)
        };
        let [a, b, c] = order(false);
        assert!(a < b && b < c, "English from the left: {a} {b} {c}");
        let [a, b, c] = order(true);
        assert!(a > b && b > c, "Arabic from the right: {a} {b} {c}");
    }

    /// The hint over the screen, the protected-window note and the Select
    /// text chip, in English and Arabic.
    #[test]
    fn the_hint_chips_match_their_golden_images() {
        use crate::shared::kit::surface::hint;
        let mut failed = Vec::new();
        for ar in [false, true] {
            let _ar = ar.then(crate::shared::kit::testing::arabic);
            let lang = if ar { "ar" } else { "en" };
            for theme in [&SAPPHIRE, &DAYLIGHT] {
                themes::set(theme);
                type Chip = fn() -> Element<'static, ()>;
                let chips: [(&str, Chip); 3] = [
                    ("hint", || hint(crate::app::hint()).into()),
                    ("protected", || hint(crate::app::protected()).into()),
                    ("select", || action_chip(t!(bar_select_text).into(), ())),
                ];
                for (name, chip) in chips {
                    let file = format!("chip-{name}-{lang}-{}", theme.id);
                    let size = Size::new(520.0, bar::HEIGHT + 8.0);
                    failed.extend(golden::check("screens", &file, size, &[1.0], || {
                        container(chip()).center(iced::Fill).into()
                    }));
                }
            }
        }
        themes::set(&SAPPHIRE);
        assert!(failed.is_empty(), "{failed:#?}");
    }

    #[test]
    fn qr_chip_offers_copy_and_open_only_for_links() {
        let screen = Size::new(1200.0, 420.0);
        let link = "https://example.com/a-long-link/that/goes/on/and/on/forever";
        let with_link = || qr_chip(link, (), Some(()));
        let texts = crate::shared::kit::testing::shot::texts(with_link());
        assert!(
            texts.contains(
                &"QR code: https://example.com/a-long-link/that… (copies 59 chars)".to_string()
            ),
            "{texts:?}"
        );
        // The whole host, never cut, on the button that opens it.
        assert!(
            texts.contains(&"Open link · example.com".to_string()),
            "{texts:?}"
        );
        let px = crate::shared::kit::testing::shot::save("bar-qr-chip", with_link(), screen);
        assert!(px.as_chunks::<4>().0.iter().any(|p| p[..] != px[..4]));

        let wifi = qr_chip("WIFI:S:cafe;T:WPA;P:secret;;", (), None);
        let texts = crate::shared::kit::testing::shot::texts(wifi);
        assert!(texts.iter().any(|t| t.starts_with("QR code: WIFI:S:cafe")));
        assert!(!texts.iter().any(|t| t.starts_with("Open link")));
        // Text-direction controls: dropped from the chip, and a warning beside it.
        let rlo = qr_chip("https://evil.com/\u{202e}moc.elgoog", (), None);
        let texts = crate::shared::kit::testing::shot::texts(rlo);
        assert!(
            texts.contains(&"QR code: https://evil.com/moc.elgoog… (copies 28 chars)".to_string()),
            "{texts:?}"
        );
        assert!(texts.contains(&"Hidden text-direction marks".to_string()));
        assert!(!texts.iter().any(|t| t.contains('\u{202e}')));
    }

    /// The link and email chips beside a selection, in both themes.
    /// A floating chip is ONE pill: down its middle from the top, one edge
    /// and then its fill (a pill inside a frame crosses two edges).
    #[test]
    fn a_floating_chip_draws_one_outline() {
        let (w, h) = (200u32, bar::HEIGHT as u32);
        let chip = container(action_chip(t!(bar_select_text).into(), ())).center(iced::Fill);
        let px = crate::shared::kit::testing::shot::render(chip.into(), w, h);
        let at = |y: u32| &px[((y * w + w / 2) * 4) as usize..][..3];
        let mut edges = 0;
        for y in 1..h / 2 - 6 {
            if at(y).iter().zip(at(y - 1)).any(|(a, b)| a.abs_diff(*b) > 8) {
                edges += 1;
            }
        }
        assert_eq!(edges, 1, "{edges} changes: a frame around the pill");
    }

    #[test]
    fn link_chips_match_their_golden_images() {
        use crate::features::circle::actions::entities::{Entity, Kind};
        golden::each_theme(|theme, failed| {
            for (name, kind, text) in [
                ("link", Kind::Link, "https://shop.example/track/4412"),
                ("email", Kind::Email, "help@shop.example"),
            ] {
                let entity = Entity {
                    kind,
                    text: text.into(),
                };
                let file = format!("chip-{name}-{}", theme.id);
                failed.extend(golden::check(
                    "screens",
                    &file,
                    Size::new(300.0, bar::HEIGHT),
                    &[1.0],
                    || link_chip(&entity, ()),
                ));
            }
        });
    }

    #[test]
    fn style_e_bar_renders_recessed_tray_and_raised_segments() {
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            themes::set(theme);
            for ar in [false, true] {
                let _dir = ar.then(crate::shared::kit::testing::arabic);
                let mut app = open_app(1280, 800, 1.0);
                app.o.labs = crate::features::settings::labs::Labs::all_on();
                let size = app.bar_size().1;
                let px = crate::shared::kit::testing::shot::render(
                    app.bottom_bar(),
                    size.width as u32,
                    size.height as u32,
                );
                // AC: the tray's `track` ring, then the raised segment's edge, then
                // its `widget` fill, TRAY_PAD_Y further in (main drew a `widget` pill)
                assert!(
                    crate::shared::kit::testing::shot::two_tone_column(
                        &px,
                        size.width as u32,
                        size.height as u32,
                        theme,
                        crate::shared::kit::tokens::widget_e::TRAY_PAD_Y,
                    ),
                    "{} ar={ar}: no track ring round a raised widget segment",
                    theme.id
                );
            }
        }
        themes::set(&SAPPHIRE);
    }

    /// L-01: the bottom bar with every button.
    #[test]
    fn l01_the_bar_is_readable_in_every_language() {
        let bad = crate::shared::kit::testing::every_language(|| {
            let mut app = open_app(1280, 800, 1.0);
            app.o.labs = crate::features::settings::labs::Labs::all_on();
            let size = app.bar_size().1;
            crate::shared::kit::testing::shot::unreadable(|| app.bottom_bar(), size)
        });
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
