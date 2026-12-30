//! The kit's gallery: one sheet per component (`tests/fixtures/kit/<component>-
//! <theme>@1x.png`), its states and variants as rows, Latin and Arabic as
//! columns, in Sapphire and Daylight. Each cell is drawn on its own (one
//! cursor per cell: hover, press, a click that focuses), then laid into the
//! sheet. `OPENCIRCLE_UPDATE_GOLDEN=1` writes the sheets anew.
use iced::widget::{container, text};
use iced::{Element, Event, Fill, Point, Size, mouse};

use super::super::themes::{self, c};
use super::super::tokens::{Role, radius};
use super::super::{
    button, card, chat_sample, chip, choice_card, divider, error_card, field, floating_card, guide,
    header, height_of, nav_card, notice_panel, page_head, panel_frame, progress, scene, scroll,
    section, segmented, setting_row, surface, theme_preview, tip_hint, toast,
};
use super::{golden, shot};

/// The state names' column.
const LABEL: f32 = 112.0;

#[derive(Clone, Copy)]
enum Act {
    Rest,
    Hover,
    Press,
    /// Press and release: focuses a field.
    Click,
    /// Tab in a `focus::scope`: the first stop focused, its soft background shown.
    Tab,
}

struct Row {
    state: &'static str,
    act: Act,
    /// Where the cursor is across the cell (else its middle).
    x: Option<f32>,
    view: Box<dyn Fn(bool) -> Element<'static, ()>>,
}

fn row(
    state: &'static str,
    act: Act,
    view: impl Fn(bool) -> Element<'static, ()> + 'static,
) -> Row {
    Row {
        state,
        act,
        x: None,
        view: Box::new(view),
    }
}

/// Latin or Arabic.
fn s(arabic: bool, latin: &'static str, ar: &'static str) -> &'static str {
    if arabic { ar } else { latin }
}

fn on_bg(content: impl Into<Element<'static, ()>>) -> Element<'static, ()> {
    container(content)
        .width(Fill)
        .height(Fill)
        .style(|_| container::Style::default().background(c().bg))
        .into()
}

fn cell(r: &Row, arabic: bool, size: Size) -> Vec<u8> {
    let at = Point::new(r.x.unwrap_or(size.width / 2.0), size.height / 2.0);
    let moved = Event::Mouse(mouse::Event::CursorMoved { position: at });
    let down = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    let up = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
    let (cursor, events) = match r.act {
        Act::Rest => (None, vec![]),
        Act::Hover => (Some(at), vec![moved]),
        Act::Press => (Some(at), vec![moved, down]),
        Act::Click => (Some(at), vec![moved, down, up]),
        Act::Tab => (
            None,
            vec![shot::named(iced::keyboard::key::Named::Tab, false)[1].clone()],
        ),
    };
    let view = match r.act {
        Act::Tab => super::super::focus::scope((r.view)(arabic)),
        _ => (r.view)(arabic),
    };
    let view = on_bg(container(view).center(Fill).padding([0, 16]));
    shot::render_with(view, size, cursor, &events)
}

fn label(state: &'static str, height: f32) -> Vec<u8> {
    let view = on_bg(
        container(super::super::text::text(Role::ROW_DESC, state))
            .center_y(Fill)
            .padding([0, 12]),
    );
    shot::render_with(view, Size::new(LABEL, height), None, &[])
}

/// The sheet of `component` (cells of `size`) in Sapphire and Daylight
/// against its golden images.
fn sheet(component: &str, size: Size, rows: &[Row]) {
    if !golden::enabled() {
        return;
    }
    let (cw, ch, lw) = (size.width as usize, size.height as usize, LABEL as usize);
    let w = lw + 2 * cw;
    golden::each_theme(|theme, failed| {
        let mut pixels = vec![0; w * ch * rows.len() * 4];
        for (i, r) in rows.iter().enumerate() {
            let parts = [
                (0, lw, label(r.state, size.height)),
                (lw, cw, cell(r, false, size)),
                (lw + cw, cw, cell(r, true, size)),
            ];
            for (x, pw, part) in parts {
                for y in 0..ch {
                    let to = ((i * ch + y) * w + x) * 4;
                    pixels[to..to + pw * 4].copy_from_slice(&part[y * pw * 4..(y + 1) * pw * 4]);
                }
            }
        }
        let name = format!("{component}-{}@1x", theme.id);
        let (w, h) = (w as u32, (ch * rows.len()) as u32);
        if let Err(e) = golden::compare("kit", &name, w, h, &pixels) {
            failed.push(e);
        }
    });
}

#[test]
fn text_sheet() {
    use super::super::text::text;
    let roles = [
        ("page title", Role::PAGE_TITLE),
        ("row title", Role::ROW_TITLE),
        ("row desc", Role::ROW_DESC),
        ("nav", Role::NAV),
        ("control", Role::CONTROL),
        ("bar pill", Role::BAR_PILL),
        ("chat", Role::CHAT),
        ("card title", Role::CARD_TITLE),
        ("card desc", Role::CARD_DESC),
        ("badge", Role::BADGE),
        ("keycap", Role::KEYCAP),
        ("section", Role::SECTION),
        ("app name", Role::APP_NAME),
    ];
    let rows: Vec<_> = (roles.into_iter())
        .map(|(state, role)| {
            row(state, Act::Rest, move |ar| {
                text(role, s(ar, "Search in browser", "بحث في المتصفح")).into()
            })
        })
        .collect();
    sheet("text", Size::new(260.0, 36.0), &rows);
}

#[test]
fn icon_sheet() {
    use super::super::icon::{Icon, icon};
    let mut rows = Vec::new();
    for i in Icon::ALL {
        for px in [14.0, 16.0] {
            let state = match px == 14.0 {
                true => "14 px",
                false => "16 px",
            };
            rows.push(row(state, Act::Rest, move |_| {
                icon(i, px).color(c().text).into()
            }));
        }
    }
    sheet("icon", Size::new(80.0, 36.0), &rows);
}

#[test]
fn surface_sheet() {
    use surface::{Material, surface};
    let rows: Vec<_> = [
        ("window", Material::Window),
        ("recessed", Material::Recessed),
        ("widget", Material::Widget),
        ("tile", Material::Tile),
        ("tray", Material::Tray),
    ]
    .into_iter()
    .map(|(state, m)| {
        row(state, Act::Rest, move |ar| {
            let line =
                super::super::text::text(Role::ROW_DESC, s(ar, "Copying files", "جارٍ نسخ الملفات"));
            surface(m, radius::CARD, line)
                .padding(12)
                .width(Fill)
                .into()
        })
    })
    .collect();
    sheet("surface", Size::new(240.0, 72.0), &rows);
}

/// Trays over a picture of ours, their groups on veils and in one piece (`off`: the solid tray).
#[test]
fn glass_sheet() {
    use super::super::glass::{self, Pieces};
    use iced::widget::{image, stack};
    use surface::{Join, segment, tray};
    let size = Size::new(240.0, 96.0);
    let bars: Vec<u8> = (0..240 * 96)
        .flat_map(|i| match (i % 240) / 40 {
            0 => [250, 250, 250, 255],
            1 => [20, 20, 24, 255],
            2 => [230, 60, 80, 255],
            3 => [40, 160, 90, 255],
            4 => [250, 200, 40, 255],
            _ => [50, 90, 220, 255],
        })
        .collect();
    let picture = image::Handle::from_rgba(240, 96, bars);
    let rows: Vec<_> = [
        ("off", None),
        ("groups", Some(Pieces::Groups)),
        ("one piece", Some(Pieces::One)),
    ]
    .into_iter()
    .map(|(state, pieces)| {
        let picture = picture.clone();
        row(state, Act::Rest, move |ar| {
            glass::set(pieces);
            let word = |en, a| super::super::text::text(Role::CONTROL, s(ar, en, a));
            let bar = || {
                let words = [word("Copy text", "نسخ النص"), word("Save", "حفظ")];
                let groups = words.map(|w| segment(container(w).padding([6, 12])).into());
                let line = super::super::dir::row(groups).spacing(glass::gap(6.0));
                tray(false, radius::FULL, Join::None, line).padding(6)
            };
            let under = glass::Backdrop {
                window: iced::window::Id::unique(),
                pictures: vec![(picture.clone(), iced::Rectangle::with_size(size))],
                scale: 1.0,
                dim: 0.0,
                clear: None,
                glow: None,
            };
            // (the cell has a 16 px margin: over it, the picture starts where the cell does)
            let shown = image(picture.clone()).width(240).height(96);
            let shown = iced::widget::pin(shown).position(Point::new(-16.0, 0.0));
            let view = glass::build(|| stack![shown, container(bar()).center(Fill)]);
            glass::behind(under, view.width(Fill).height(Fill).into())
        })
    })
    .collect();
    sheet("glass", size, &rows);
    glass::set(None);
}

#[test]
fn button_sheet() {
    use button::{Kind, button, cta_label, label};
    fn content(kind: Kind, ar: bool) -> Element<'static, ()> {
        match kind {
            Kind::Accent => cta_label(s(ar, "Install", "تثبيت"), Some(" · 19 MB".into())),
            Kind::Success => cta_label(s(ar, "Launch", "تشغيل"), None),
            Kind::Danger => cta_label(s(ar, "Uninstall", "إزالة التثبيت"), None),
            Kind::Elevated => label(s(ar, "Browse…", "استعراض…")).into(),
            Kind::Quiet => text(s(ar, "Customize install ▾", "تخصيص التثبيت"))
                .size(11.5)
                .into(),
            Kind::Remove => label(s(ar, "Clear all", "مسح الكل")).into(),
        }
    }
    let mut rows = Vec::new();
    for kind in Kind::ALL {
        let name = match kind {
            Kind::Elevated => ["elevated", "  hover", "  pressed", "  disabled"],
            Kind::Accent => ["accent", "  hover", "  pressed", "  disabled"],
            Kind::Success => ["success", "  hover", "  pressed", "  disabled"],
            Kind::Danger => ["danger", "  hover", "  pressed", "  disabled"],
            Kind::Quiet => ["quiet", "  hover", "  pressed", "  disabled"],
            Kind::Remove => ["remove", "  hover", "  pressed", "  disabled"],
        };
        for (state, act, enabled) in [
            (name[0], Act::Rest, true),
            (name[1], Act::Hover, true),
            (name[2], Act::Press, true),
            (name[3], Act::Rest, false),
        ] {
            rows.push(row(state, act, move |ar| {
                button(content(kind, ar), kind, enabled.then_some(()))
            }));
        }
    }
    for (state, act, accent, enabled) in [
        ("regular", Act::Rest, false, true),
        ("  hover", Act::Hover, false, true),
        ("  disabled", Act::Rest, false, false),
        ("regular accent", Act::Rest, true, true),
        ("  hover", Act::Hover, true, true),
        ("  disabled", Act::Rest, true, false),
    ] {
        rows.push(row(state, act, move |ar| {
            button::regular(s(ar, "Download", "تنزيل"), accent, enabled.then_some(()))
        }));
    }
    sheet("button", Size::new(260.0, 60.0), &rows);
}

#[test]
fn segmented_sheet() {
    use segmented::segmented;
    let three = |ar| {
        let options = [
            (0, s(ar, "System", "النظام")),
            (1, s(ar, "Light", "فاتح")),
            (2, s(ar, "Dark", "داكن")),
        ];
        segmented(&options, 0, |_| ())
    };
    let rows = vec![
        row("3, hover", Act::Hover, three),
        row("3, pressed", Act::Press, three),
    ];
    sheet("segmented", Size::new(320.0, 48.0), &rows);
}

#[test]
fn field_sheet() {
    use field::field;
    let value = |ar| {
        s(
            ar,
            r"C:\Program Files\OpenCircle\",
            r"C:\المستخدمون\OpenCircle\",
        )
    };
    let rows = vec![
        row("rest", Act::Rest, move |ar| {
            field(value(ar), Some(|_| ()), ())
        }),
        row("hover", Act::Hover, move |ar| {
            field(value(ar), Some(|_| ()), ())
        }),
        row("focused", Act::Click, move |ar| {
            field(value(ar), Some(|_| ()), ())
        }),
        row("read-only", Act::Rest, move |ar| {
            field(value(ar), None::<fn(String)>, ())
        }),
    ];
    sheet("field", Size::new(260.0, 44.0), &rows);
}

#[test]
fn chip_sheet() {
    use chip::Tone;
    let status =
        |tone| move |ar| chip::status(s(ar, "Auto-save active", "الحفظ التلقائي يعمل"), tone);
    let rows = vec![
        row("accent", Act::Rest, |ar| {
            chip::chip(s(ar, "v0.2.0", "الإصدار 0.2.0").to_string())
        }),
        row("tag", Act::Rest, |ar| {
            chip::tag(s(ar, "Experimental", "تجريبي"))
        }),
        row("badge", Act::Rest, |ar| chip::badge(s(ar, "Exp", "تجريبي"))),
        row("pill", Act::Rest, |ar| {
            chip::pill(s(ar, "Pure Rust · iced", "رست خالص"), false, None)
        }),
        row("pill, mono 155", Act::Rest, |ar| {
            chip::pill(s(ar, "Apache-2.0", "أباتشي 2.0"), true, Some(155.0))
        }),
        row("status ok", Act::Rest, status(Tone::Ok)),
        row("status busy", Act::Rest, status(Tone::Busy)),
        row("status error", Act::Rest, status(Tone::Error)),
        row("dot", Act::Rest, |_| {
            chip::dot(super::super::tokens::fixed::SUCCESS)
        }),
        row("done", Act::Rest, |_| chip::done()),
        row("emblem", Act::Rest, |_| {
            chip::emblem(super::super::icon::Icon::Translate)
        }),
    ];
    sheet("chip", Size::new(200.0, 48.0), &rows);
}

/// `chat`: the AI chat's mode pills, model button, suggestion, source chip,
/// thumbnail and History row.
#[test]
fn chat_sheet() {
    use super::super::chat::{self, Row};
    use super::super::icon::Icon;
    let mode = |on| move |ar| chat::mode(Icon::Monitor, s(ar, "Screen", "الشاشة"), on, ());
    let picture = || iced::widget::image::Handle::from_rgba(2, 2, vec![120; 16]);
    let history = |lit| {
        move |ar| {
            chat::history_row(Row {
                title: s(ar, "Which item costs the most?", "أي عنصر هو الأغلى؟"),
                meta: s(ar, "14:20, 2 questions", "14:20، سؤالان").into(),
                lit,
                ends: Vec::new(),
                open: (),
                enter: (),
                exit: (),
            })
        }
    };
    let rows = vec![
        row("mode on", Act::Rest, mode(true)),
        row("  hover", Act::Hover, mode(true)),
        row("mode off", Act::Rest, mode(false)),
        row("pill", Act::Rest, |ar| {
            chat::plain_pill(s(ar, "Clear all", "مسح الكل"), ())
        }),
        row("model", Act::Rest, |_| chat::model("Llama 3.3".into(), ())),
        row("suggestion", Act::Rest, |ar| {
            let line = s(ar, "What it is and what it means", "ما هو وما معناه");
            chat::suggestion(Icon::Info, s(ar, "Explain", "اشرح"), line.into(), ())
        }),
        row("source", Act::Rest, |ar| {
            let title = s(ar, "Lamp price guide", "دليل أسعار المصابيح");
            chat::source(1, title, "example.org".into(), ())
        }),
        row("picture", Act::Rest, move |_| {
            chat::picture(picture(), None)
        }),
        row("picture, remove", Act::Rest, move |ar| {
            chat::picture(
                picture(),
                Some(((), s(ar, "Remove picture", "إزالة الصورة"))),
            )
        }),
        row("drop zone", Act::Rest, |ar| {
            chat::drop_zone(super::super::text::text(
                Role::ROW_TITLE,
                s(ar, "Drop to add 1 picture", "أفلت لإضافة صورة واحدة"),
            ))
        }),
        row("table actions", Act::Rest, |ar| {
            chat::table_box(
                super::super::text::text(Role::ROW_TITLE, s(ar, "Desk lamp", "مصباح مكتب")),
                vec![
                    chat::accent_pill(Icon::Table, s(ar, "Open in Excel", "فتح في Excel"), ()),
                    chat::plain_pill(s(ar, "Copy table", "نسخ الجدول"), ()),
                ],
            )
        }),
        row("history", Act::Rest, history(false)),
        row("history lit", Act::Rest, history(true)),
    ];
    sheet("chat", Size::new(280.0, 110.0), &rows);
}

#[test]
fn card_sheet() {
    let rows = vec![row("info", Act::Rest, |ar| {
        card::card(super::super::text::text(
            Role::ROW_TITLE,
            s(ar, "Made by others", "صنعه آخرون"),
        ))
    })];
    let theme = |selected| {
        move |_| {
            card::theme_card(
                &super::super::themes::EMERALD,
                ("Emerald", "Deep forest jade"),
                selected,
                (),
            )
        }
    };
    let look = |selected, on: Option<()>| {
        move |ar| {
            let l = &super::super::looks::SPECTRUM;
            let name = s(ar, l.name, "طيف");
            super::super::theme_preview::look_mini_card(&l.glow, name, selected, on)
        }
    };
    let rows = rows
        .into_iter()
        .chain([
            row("theme", Act::Rest, theme(false)),
            row("theme hover", Act::Hover, theme(false)),
            row("theme selected", Act::Rest, theme(true)),
            row("look", Act::Rest, look(false, Some(()))),
            row("look hover", Act::Hover, look(false, Some(()))),
            row("look selected", Act::Rest, look(true, Some(()))),
            row("look not offered", Act::Rest, look(false, None)),
        ])
        .collect::<Vec<_>>();
    sheet("card", Size::new(260.0, 84.0), &rows);
}

/// `error_card`: a short cause with Retry, a long one clamped to two lines
/// (fix + Retry), and opened.
#[test]
fn error_card_sheet() {
    use error_card::{ErrorCard, error_card};
    const LONG: &str = "HTTP 404: This model models/old-model is no longer available. Please \
                        update your code to use a newer model for the latest features.";
    const LONG_AR: &str = "HTTP 404: هذا النموذج لم يعد متاحًا. يرجى تحديث التطبيق لاستخدام \
                           نموذج أحدث للحصول على أحدث الميزات والتحسينات المتاحة الآن.";
    let view = |long: bool, open: bool| {
        move |ar| {
            let (headline, detail) = match long {
                true => (
                    s(ar, "This model isn't available", "هذا النموذج غير متاح"),
                    s(ar, LONG, LONG_AR),
                ),
                false => (
                    s(ar, "Gemini is busy right now", "Gemini مشغول الآن"),
                    "HTTP 503",
                ),
            };
            let fix = match long {
                true => (s(ar, "Choose another model", "اختر نموذجًا آخر"), ()),
                false => ("Retry", ()),
            };
            error_card(ErrorCard {
                headline: headline.into(),
                hint: String::new(),
                detail: detail.into(),
                width: 388.0,
                open,
                on_details: (),
                fix: Some(fix),
                retry: long.then_some(()),
                words: crate::shared::kit::error_card::Words {
                    show: s(ar, "Show details", "إظهار التفاصيل"),
                    hide: s(ar, "Hide details", "إخفاء التفاصيل"),
                    retry: s(ar, "Retry", "إعادة المحاولة"),
                },
            })
        }
    };
    let rows = vec![
        row("short", Act::Rest, view(false, false)),
        row("clamped", Act::Rest, view(true, false)),
        row("open", Act::Rest, view(true, true)),
    ];
    sheet("error_card", Size::new(420.0, 170.0), &rows);
}

#[test]
fn scroll_sheet() {
    let lines = |ar| {
        let line = move |_| super::super::text::text(Role::ROW_DESC, s(ar, "A line", "سطر"));
        scroll::scroll(iced::widget::column((0..8).map(|i| line(i).into())))
            .height(Fill)
            .into()
    };
    let rows = vec![row("overflowing", Act::Rest, lines)];
    sheet("scroll", Size::new(160.0, 72.0), &rows);
}

#[test]
fn setting_row_sheet() {
    use segmented::boolean;
    let off_on = |ar| [s(ar, "Off", "إيقاف"), s(ar, "On", "تشغيل")];
    let rows = vec![row("row", Act::Rest, move |ar| {
        setting_row::row(
            setting_row::title(s(ar, "Start with Windows", "التشغيل مع ويندوز")),
            s(ar, "Waits in the tray", "ينتظر في شريط المهام"),
            boolean(
                s(ar, "Start with Windows", "التشغيل مع ويندوز"),
                off_on(ar),
                true,
                |_| (),
            ),
        )
    })];
    sheet("setting_row", Size::new(560.0, 120.0), &rows);
}

#[test]
fn divider_sheet() {
    let rows = vec![row("rest", Act::Rest, |_| divider::divider())];
    sheet("divider", Size::new(160.0, 24.0), &rows);
}

#[test]
fn progress_sheet() {
    let rows: Vec<_> = [("0 %", 0.0), ("46 %", 0.46), ("100 %", 1.0)]
        .into_iter()
        .map(|(state, share)| row(state, Act::Rest, move |_| progress::bar(share)))
        .collect();
    sheet("progress", Size::new(240.0, 36.0), &rows);
}

#[test]
fn header_sheet() {
    const SIZE: Size = Size::new(360.0, 52.0);
    let title = |ar| {
        s(
            ar,
            "OpenCircle-Setup-0.2.0-x64.exe",
            "إعداد-OpenCircle-0.2.0.exe",
        )
    };
    let view = move |ar| header::compact(title(ar), (), ());
    let close = SIZE.width - 16.0 - 23.0;
    let regular = move |ar| {
        let status = chip::status(s(ar, "Saved", "تم الحفظ"), chip::Tone::Ok);
        let logo = crate::shared::kit::logo::logo(16);
        header::regular(
            logo,
            s(ar, "Settings", "الإعدادات"),
            status,
            Some(false),
            |_| (),
        )
    };
    let rows = vec![
        row("regular", Act::Rest, regular),
        Row {
            x: Some(close),
            ..row("regular close hover", Act::Hover, regular)
        },
        Row {
            x: Some(close - 46.0),
            ..row("regular max hover", Act::Hover, regular)
        },
        row("compact", Act::Rest, view),
        Row {
            x: Some(close),
            ..row("close hover", Act::Hover, view)
        },
        Row {
            x: Some(close),
            ..row("close pressed", Act::Press, view)
        },
    ];
    sheet("header", SIZE, &rows);
}

#[test]
fn toast_sheet() {
    use toast::{Tone, toast};
    let rows: Vec<_> = [
        ("ok", Tone::Ok),
        ("error", Tone::Error),
        ("neutral", Tone::Neutral),
    ]
    .into_iter()
    .map(|(state, tone)| {
        row(state, Act::Rest, move |ar| {
            toast(s(ar, "Copied", "تم النسخ"), tone, radius::CARD)
        })
    })
    .collect();
    sheet("toast", Size::new(160.0, 48.0), &rows);
}

#[test]
fn panel_frame_sheet() {
    use super::super::icon::Icon;
    let view = |glyph, ar, long: bool| {
        let line =
            || super::super::text::text(Role::NOTE, s(ar, "A refreshed look.", "مظهر جديد."));
        let body: Element<'static, ()> = match long {
            true => iced::widget::column((0..12).map(|_| line().into())).into(),
            false => line().into(),
        };
        let later = button::label(s(ar, "Later", "لاحقاً"));
        let actions = button::button(later, button::Kind::Quiet, Some(()));
        panel_frame::frame(
            glyph,
            "OpenCircle 0.1.2",
            None,
            body,
            actions,
            radius::DRAWER,
            (),
        )
    };
    let rows = vec![
        row("download", Act::Rest, move |ar| {
            view(Icon::Download, ar, false)
        }),
        row("check, long", Act::Rest, move |ar| {
            view(Icon::Check, ar, true)
        }),
    ];
    sheet("panel_frame", Size::new(300.0, 200.0), &rows);
}

/// `panel_frame::chat_frame`, the result card on the overlay: at rest and with its
/// resize grip shown (`hover`), a model pill in the heading.
#[test]
fn panel_frame_card_sheet() {
    use super::super::icon::Icon;
    use iced::Rectangle;
    const CELL: Size = Size::new(300.0, 200.0);
    let view = |grip: bool| {
        move |ar| {
            let header = panel_frame::Header {
                glyph: Icon::Check.glyph(),
                title: s(ar, "Text", "النص"),
                chip: Some("model"),
                menu: false,
                held: false,
                edge: None,
                logo: None,
            };
            let body =
                super::super::text::text(Role::NOTE, s(ar, "A refreshed look.", "مظهر جديد."));
            let footer = button::button(
                button::label(s(ar, "Later", "لاحقاً")),
                button::Kind::Quiet,
                Some(()),
            );
            let at = Rectangle::new(Point::new(4.0, 4.0), Size::new(260.0, 190.0));
            panel_frame::chat_frame(
                header,
                None,
                body,
                Some(footer),
                at,
                Size::new(1920.0, 1080.0),
                grip,
                |_| (),
            )
        }
    };
    let rows = vec![
        row("rest", Act::Rest, view(false)),
        row("resize grip", Act::Rest, view(true)),
    ];
    sheet("panel_frame_card", CELL, &rows);
}

/// `option_list`: the opener (the source's look, the target's in the accent)
/// and an option at rest, under the cursor, current, with a badge; a menu
/// item at rest, under the cursor, keyboard-focused, checked.
#[test]
fn option_list_sheet() {
    use super::super::option_list::{Look, choice, item, opener, option};
    let menu_item = |focused, checked| {
        move |ar| {
            let hint = Some("Alt+Shift+L".to_string());
            item(
                s(ar, "Live translate", "ترجمة حية"),
                checked,
                hint,
                focused,
                (),
            )
        }
    };
    let open = |accent, open| {
        move |ar| {
            let label = s(ar, "English", "العربية").into();
            let _dir = super::super::dir::scope(ar);
            opener(label, accent, open, (140.0, 32.0), ())
        }
    };
    let lang = |look: Look, bold| {
        move |ar| {
            let (name, bold) = match ar {
                true => ("البرتغالية", None),
                false => ("Portuguese", bold),
            };
            let _dir = super::super::dir::scope(ar);
            choice((name, bold), look, 180.0, (), None)
        }
    };
    let (current, ringed, needs_ai) = (
        Look {
            current: true,
            ..Look::default()
        },
        Look {
            ringed: true,
            ..Look::default()
        },
        Look {
            needs_ai: true,
            ..Look::default()
        },
    );
    let pick = |active, badge: Option<&'static str>| {
        move |ar| {
            option(
                s(ar, "Japanese", "اليابانية").into(),
                badge.map(str::to_string),
                active,
                (160.0, 32.0),
                (),
            )
        }
    };
    let rows = vec![
        row("opener", Act::Rest, open(false, false)),
        row("opener hover", Act::Hover, open(false, false)),
        row("opener target", Act::Rest, open(true, false)),
        row("opener open", Act::Rest, open(false, true)),
        row("opener target open", Act::Rest, open(true, true)),
        row("choice", Act::Rest, lang(Look::default(), None)),
        row("choice current", Act::Rest, lang(current, None)),
        row("choice ringed", Act::Rest, lang(ringed, Some((0, 2)))),
        row("choice needs AI", Act::Hover, lang(needs_ai, None)),
        row("option", Act::Rest, pick(false, None)),
        row("option hover", Act::Hover, pick(false, None)),
        row("option current", Act::Rest, pick(true, None)),
        row("option badge", Act::Rest, pick(false, Some("AI"))),
        row("menu item", Act::Rest, menu_item(false, false)),
        row("menu item hover", Act::Hover, menu_item(false, false)),
        row("menu item focused", Act::Rest, menu_item(true, false)),
        row("menu item checked", Act::Rest, menu_item(false, true)),
    ];
    sheet("option_list", Size::new(200.0, 44.0), &rows);
}

/// `bubble`: the user's message in a chat.
#[test]
fn bubble_sheet() {
    use super::super::bubble::bubble;
    let view = |ar| bubble(s(ar, "What is this?", "ما هذا؟"));
    let rows = [row("rest", Act::Rest, view)];
    sheet("bubble", Size::new(220.0, 52.0), &rows);
}

/// `news_card`: what a version changed on a page.
#[test]
fn news_card_sheet() {
    let rows = [row("card", Act::Rest, |ar| {
        let (title, ok, lines) = match ar {
            true => (
                "الجديد هنا في 1.2.0",
                "حسنًا",
                ["توهّج ناعم يحدّد المنطقة", "سحب أسرع"],
            ),
            false => (
                "New here in 1.2.0",
                "Got it",
                ["A soft glow marks it", "Faster drags"],
            ),
        };
        let line = |text: &'static str, new| super::super::news_card::Line { text, new };
        let lines = [line(lines[0], true), line(lines[1], false)];
        super::super::news_card::news_card(title.into(), &lines, (ok, ()))
    })];
    sheet("news_card", Size::new(340.0, 130.0), &rows);
}

/// `formula`: a root in a fraction, a sum with its limits, a matrix.
#[test]
fn formula_sheet() {
    let rows = [
        ("root", r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}"),
        ("sum", r"\mu = \frac{1}{N} \sum_{i=1}^{N} x_i"),
        ("matrix", r"\begin{bmatrix} 1 & 2 \\ 3 & 4 \end{bmatrix}"),
    ]
    .map(|(state, tex)| {
        row(state, Act::Rest, move |_| {
            super::super::formula::formula(tex, 13.0).unwrap()
        })
    });
    sheet("formula", Size::new(240.0, 70.0), &rows);
}

/// `markdown`: an AI answer. Latin and Arabic: inline styles and a link,
/// a heading with lists, mixed directions, a table, a code block.
#[test]
fn markdown_sheet() {
    use super::super::markdown::markdown;
    use iced::widget::markdown::Content;
    fn md(latin: &str, arabic: &str) -> impl Fn(bool) -> Element<'static, ()> + 'static {
        let parse = |s: &str| -> &'static Content { Box::leak(Box::new(Content::parse(s))) };
        let (latin, arabic) = (parse(latin), parse(arabic));
        move |ar| markdown(if ar { arabic } else { latin }.items(), "Copy").map(|_| ())
    }
    let rows = vec![
        row(
            "inline",
            Act::Rest,
            md(
                "**Bold**, *italic*, `code` and a [link](https://example.com).",
                "**مرحبا** بك، هذا *نص* عربي مع [رابط](https://example.com).",
            ),
        ),
        row(
            "heading, lists",
            Act::Rest,
            md(
                "### Steps\n- Copy the text\n- Paste it\n\n1. One\n2. Two",
                "### الخطوات\n- انسخ النص\n- الصقه\n\n1. واحد\n2. اثنان",
            ),
        ),
        row(
            "mixed",
            Act::Rest,
            md(
                "The word «مرحبا» means hello; press `Ctrl+C` to copy.",
                "اضغط Ctrl+C لنسخ النص من OpenCircle.",
            ),
        ),
        row(
            "table",
            Act::Rest,
            md(
                "| Key | Action |\n|---|---|\n| Ctrl+C | Copy |\n| Esc | Close |",
                "| المفتاح | الإجراء |\n|---|---|\n| Ctrl+C | نسخ |\n| Esc | إغلاق |",
            ),
        ),
        row(
            "code",
            Act::Rest,
            md(
                "```rust\nfn main() {\n    println!(\"hi\");\n}\n```",
                "```python\n# طباعة تحية\nprint(\"مرحبا\")\n```",
            ),
        ),
    ];
    sheet("markdown", Size::new(340.0, 150.0), &rows);
}

/// `spinner`: the logo at 24 px at rest, an eighth and three eighths of a
/// turn, still (reduced motion), and the chat's thinking row.
#[test]
fn spinner_sheet() {
    use super::super::spinner::{spinner, thinking};
    let logo = || crate::shared::kit::logo::logo(24);
    let rows = vec![
        row("turn 0", Act::Rest, move |_| {
            spinner(logo(), 24.0, 0.0, false)
        }),
        row("turn 1/8", Act::Rest, move |_| {
            spinner(logo(), 24.0, 0.125, false)
        }),
        row("turn 3/8", Act::Rest, move |_| {
            spinner(logo(), 24.0, 0.375, false)
        }),
        row("still", Act::Rest, move |_| {
            spinner(logo(), 24.0, 0.375, true)
        }),
        row("thinking", Act::Rest, move |ar| {
            thinking(logo(), 0.125, false, s(ar, "Thinking…", "يفكر…"))
        }),
    ];
    sheet("spinner", Size::new(200.0, 44.0), &rows);
}

/// `logo`: the themed logo at 16, 24 and 64 px, and in Emerald and Rose
/// (a coloured theme: the cell builds its handle under that theme, then restores).
#[test]
fn logo_sheet() {
    use super::super::logo::logo;
    let under = |id: &'static str| {
        move |_| {
            let prev = themes::current();
            themes::set(themes::THEMES.into_iter().find(|t| t.id == id).unwrap());
            let handle = logo(40);
            themes::set(prev);
            iced::widget::image(handle).width(40).height(40).into()
        }
    };
    let rows = vec![
        row("16 px", Act::Rest, |_| {
            iced::widget::image(logo(16)).width(16).height(16).into()
        }),
        row("24 px", Act::Rest, |_| {
            iced::widget::image(logo(24)).width(24).height(24).into()
        }),
        row("64 px", Act::Rest, |_| {
            iced::widget::image(logo(64)).width(64).height(64).into()
        }),
        row("emerald", Act::Rest, under("emerald")),
        row("rose", Act::Rest, under("rose")),
    ];
    sheet("logo", Size::new(200.0, 72.0), &rows);
}

#[test]
fn grip_sheet() {
    use super::super::grip::{grip, small};
    let rows = vec![
        row("rest", Act::Rest, |_| grip(())),
        row("hover", Act::Hover, |_| grip(())),
        row("small", Act::Rest, |_| small(())),
    ];
    sheet("grip", Size::new(80.0, 36.0), &rows);
}

/// `slices`: what a tap on the touch button opens (the half, on the right).
#[test]
fn slices_sheet() {
    use super::super::slices::{Fan, Span, slices};
    let fan = Fan {
        left: false,
        span: Span::Half,
    };
    let items = [
        ('\u{e3fe}', "Circle"),
        ('\u{e103}', "Translate"),
        ('\u{e044}', "Snip"),
        ('\u{e1a4}', "Video"),
        ('\u{e11b}', "Audio"),
        ('\u{e0f9}', "Studio"),
    ];
    let wheel = move |_| slices::<()>(fan, items, None, [1.0; 6], |_| (), ());
    let rows = vec![row("open", Act::Rest, wheel)];
    let (wide, high) = (fan.size().width + 40.0, fan.size().height + 20.0);
    sheet("slices", Size::new(wide, high), &rows);
}

/// `touch_disc`: the floating touch button at rest, under the pointer and held down.
#[test]
fn touch_disc_sheet() {
    use super::super::touch_disc::touch_disc;
    use iced::widget::button::Status;
    let disc = |status| move |_| touch_disc::<()>(52.0, status);
    let rows = vec![
        row("rest", Act::Rest, disc(Status::Active)),
        row("hover", Act::Rest, disc(Status::Hovered)),
        row("pressed", Act::Rest, disc(Status::Pressed)),
    ];
    sheet("touch_disc", Size::new(80.0, 64.0), &rows);
}

/// `thumb`: a step at rest, under the cursor (ring, x), lifted, focused
/// (right to left on the right), the small x at rest and under the cursor.
#[test]
fn thumb_sheet() {
    use super::super::thumb::{self, Look};
    use iced::widget::image::Handle;
    // a wide capture, letterboxed in the well
    let picture = || {
        let px = (0..40 * 12).flat_map(|i| match i % 40 < 20 {
            true => [56, 189, 248, 255],
            false => [240, 240, 245, 255],
        });
        Handle::from_rgba(40, 12, px.collect::<Vec<u8>>())
    };
    let step = move |look: Look| {
        move |ar: bool| thumb::step(picture(), 3, Look { rtl: ar, ..look }, Some(()))
    };
    let rows = vec![
        row("step", Act::Rest, step(Look::default())),
        row(
            "  hover",
            Act::Rest,
            step(Look {
                hover: true,
                ..Look::default()
            }),
        ),
        row(
            "  lifted",
            Act::Rest,
            step(Look {
                lifted: true,
                ..Look::default()
            }),
        ),
        row(
            "  focused",
            Act::Rest,
            step(Look {
                focused: true,
                ..Look::default()
            }),
        ),
        row("x", Act::Rest, |_| thumb::close(())),
        row("  hover", Act::Hover, |_| thumb::close(())),
    ];
    sheet("thumb", Size::new(110.0, 70.0), &rows);
}

#[test]
fn icon_button_sheet() {
    use super::super::icon_button::{State, icon_button};
    const LIVE: char = '\u{e145}';
    let view = |active, focused, live: bool| {
        move |_| icon_button(LIVE, State { active, focused }, live.then_some(()))
    };
    let rows = vec![
        row("rest", Act::Rest, view(false, false, true)),
        row("hover", Act::Hover, view(false, false, true)),
        row("pressed", Act::Press, view(false, false, true)),
        row("active", Act::Rest, view(true, false, true)),
        row("focused", Act::Rest, view(false, true, true)),
        row("disabled", Act::Rest, view(false, false, false)),
    ];
    sheet("icon_button", Size::new(80.0, 44.0), &rows);
}

/// The tile's states on a floating bar's group.
#[test]
fn tile_sheet() {
    use super::super::surface::segment_row;
    use super::super::tile::{State, plain};
    let view = |state: State| {
        move |_| {
            let tile = iced::widget::button(iced::widget::Space::new())
                .width(34)
                .height(34)
                .on_press(())
                .style(move |_, status| plain(state, 17.0, c().text_sub, status));
            segment_row([tile.into()])
        }
    };
    let none = State::default();
    let chosen = State {
        chosen: true,
        ..none
    };
    let on = State { on: true, ..none };
    let rows = vec![
        row("rest", Act::Rest, view(none)),
        row("hover", Act::Hover, view(none)),
        row("chosen", Act::Rest, view(chosen)),
        row("chosen hover", Act::Hover, view(chosen)),
        row("pressed", Act::Press, view(none)),
        row("on", Act::Rest, view(on)),
        row("on hover", Act::Hover, view(on)),
    ];
    sheet("tile", Size::new(80.0, 48.0), &rows);
}

/// `button::compact`, the bar's pills (a sheet of its own).
#[test]
fn button_compact_sheet() {
    use button::compact;
    const GLYPH: char = crate::features::translate::action::ACTION.icon;
    let view = |active, focused, live: bool| {
        move |ar| {
            let label = Some(s(ar, "Translate", "ترجمة"));
            compact(GLYPH, label, 104.0, (active, focused), live.then_some(()))
        }
    };
    let rows = vec![
        row("rest", Act::Rest, view(false, false, true)),
        row("hover", Act::Hover, view(false, false, true)),
        row("pressed", Act::Press, view(false, false, true)),
        row("active", Act::Rest, view(true, false, true)),
        row("focused", Act::Rest, view(false, true, true)),
        row("disabled", Act::Rest, view(false, false, false)),
        row("icon only", Act::Rest, |_| {
            compact(GLYPH, None, 36.0, (false, false), Some(()))
        }),
    ];
    sheet("button_compact", Size::new(160.0, 44.0), &rows);
}

/// `field::slots` with its logo, Include screen switch and badge (the bar's
/// AI field); typed: the switch off.
#[test]
fn field_slots_sheet() {
    use field::{badge_ready, logo, slots, toggle};
    let view = |typed: bool, focused| {
        move |ar| {
            let parts = (
                logo(crate::shared::kit::logo::logo(16), false, ()),
                field::pair(
                    toggle(super::super::icon::Icon::Screen, !typed, false, ()),
                    badge_ready("AI", false, false, ()),
                ),
            );
            let hint = s(ar, "Ask AI about your screen…", "اسأل عن شاشتك…");
            let value = match typed {
                true => s(ar, "What is this error?", "ما هذا الخطأ؟"),
                false => "",
            };
            slots("gallery", hint, value, |_| (), (), 244.0, focused, parts)
        }
    };
    let rows = vec![
        row("rest", Act::Rest, view(false, false)),
        row("hover", Act::Hover, view(false, false)),
        row("focused", Act::Rest, view(false, true)),
        row("typed", Act::Rest, view(true, true)),
    ];
    sheet("field_slots", Size::new(276.0, 44.0), &rows);
}

/// `chip::action`, a chip that acts (the QR code's).
#[test]
fn chip_action_sheet() {
    let view = |ar| chip::action(s(ar, "Open link · example.com", "افتح الرابط").into(), ());
    let rows = vec![row("rest", Act::Rest, view), row("hover", Act::Hover, view)];
    sheet("chip_action", Size::new(220.0, 44.0), &rows);
}

#[test]
fn keycap_sheet() {
    use super::super::keycap::keycap;
    use iced::widget::row as line;
    let rows = vec![row("keys", Act::Rest, |ar| {
        line![keycap("Ctrl"), keycap(s(ar, "Space", "مسافة"))]
            .spacing(5)
            .into()
    })];
    sheet("keycap", Size::new(200.0, 40.0), &rows);
}

#[test]
fn shortcut_field_sheet() {
    use super::super::shortcut_field::{State, shortcut_field};
    let view = |k: &'static [&'static str], state| {
        move |ar| {
            let hint = s(ar, "Press keys…", "اضغط المفاتيح…");
            let keys = k.iter().map(|k| k.to_string()).collect();
            shortcut_field(keys, state, hint, "Not set", ())
        }
    };
    let rows = vec![
        row(
            "three keys",
            Act::Rest,
            view(&["Ctrl", "Shift", "Space"], State::Rest),
        ),
        row("two keys", Act::Rest, view(&["Ctrl", "C"], State::Rest)),
        row("not set", Act::Rest, view(&[], State::Rest)),
        row("hover", Act::Hover, view(&["Alt", "A"], State::Rest)),
        row(
            "recording",
            Act::Rest,
            view(&["Ctrl", "T"], State::Recording),
        ),
        row(
            "conflict",
            Act::Rest,
            view(&["Ctrl", "Shift", "T"], State::Conflict),
        ),
        row(
            "four keys",
            Act::Rest,
            view(&["Ctrl", "Alt", "Shift", "K"], State::Rest),
        ),
    ];
    sheet("shortcut_field", Size::new(256.0, 48.0), &rows);
}

#[test]
fn dropdown_sheet() {
    use super::super::dropdown::dropdown;
    const LATIN: [&str; 2] = ["Arabic", "English"];
    const ARABIC: [&str; 2] = ["العربية", "الإنجليزية"];
    let view = |ar: bool| {
        let options: &'static [&'static str] = if ar { &ARABIC } else { &LATIN };
        dropdown(options, Some(options[0]), "", |_| ())
    };
    let rows = vec![
        row("rest", Act::Rest, view),
        row("hover", Act::Hover, view),
        row("nothing chosen", Act::Rest, |ar| {
            dropdown(&LATIN, None, s(ar, "Choose", "اختر"), |_| ())
        }),
    ];
    sheet("dropdown", Size::new(332.0, 48.0), &rows);
}

/// The keyboard's focus (`kit::focus`: a soft background) on each kind of
/// control: the same look everywhere, right to left too (the Arabic column is
/// mirrored).
#[test]
fn focus_sheet() {
    use super::super::{dir, dropdown::dropdown, segmented, setting_row, shortcut_field, slider};
    const LATIN: [&str; 2] = ["Arabic", "English"];
    const ARABIC: [&str; 2] = ["العربية", "الإنجليزية"];
    let rows = vec![
        row("button", Act::Tab, |ar| {
            let _d = dir::scope(ar);
            setting_row::action(
                s(ar, "Check now", "تحقق الآن"),
                button::Kind::Elevated,
                Some(()),
            )
        }),
        row("cta", Act::Tab, |ar| {
            let _d = dir::scope(ar);
            button::button(
                button::cta_label(s(ar, "Install", "تثبيت"), None),
                button::Kind::Accent,
                Some(()),
            )
        }),
        row("off / on", Act::Tab, |ar| {
            let _d = dir::scope(ar);
            segmented::boolean(
                s(ar, "Switch", "مفتاح"),
                [s(ar, "Off", "إيقاف"), s(ar, "On", "تشغيل")],
                true,
                |_| (),
            )
        }),
        row("dropdown", Act::Tab, |ar| {
            let _d = dir::scope(ar);
            let options: &'static [&'static str] = if ar { &ARABIC } else { &LATIN };
            dropdown(options, Some(options[0]), "", |_| ())
        }),
        row("shortcut", Act::Tab, |ar| {
            let _d = dir::scope(ar);
            let keys = vec!["Ctrl".to_string(), "Shift".to_string(), "Space".to_string()];
            shortcut_field::shortcut_field(keys, shortcut_field::State::Rest, "", "", ())
        }),
        row("slider", Act::Tab, |ar| {
            let _d = dir::scope(ar);
            slider::slider(0..=100, 40, " %", |_| ())
        }),
    ];
    sheet("focus", Size::new(340.0, 56.0), &rows);
}

#[test]
fn slider_sheet() {
    use super::super::slider::slider;
    let rows = vec![
        row("rest", Act::Rest, |_| slider(0..=100, 40, " %", |_| ())),
        row("hover", Act::Hover, |_| slider(0..=100, 40, " %", |_| ())),
        row("full", Act::Rest, |_| slider(0..=100, 100, " %", |_| ())),
    ];
    sheet("slider", Size::new(252.0, 40.0), &rows);
}

#[test]
fn colour_sheet() {
    use super::super::colour::{recent, swatch};
    use iced::Color;
    const RED: Color = Color::from_rgb(0.94, 0.27, 0.27);
    let rows = vec![
        row("swatch", Act::Rest, |_| swatch(RED, false, Some(()))),
        row("hover", Act::Hover, |_| swatch(RED, false, Some(()))),
        row("open", Act::Rest, |_| swatch(RED, true, Some(()))),
        row("recent", Act::Rest, |_| {
            recent(&[[59, 130, 246], [239, 68, 68], [255; 3], [0; 3]], |_| ())
        }),
    ];
    sheet("colour", Size::new(220.0, 110.0), &rows);
}

#[test]
fn colour_picker_sheet() {
    use super::super::colour_picker::{Hsv, Picker, view};
    use iced::Color;
    use std::rc::Rc;
    static PRESETS: [Color; 6] = [
        Color::from_rgb8(0xff, 0x3b, 0x30),
        Color::from_rgb8(0xff, 0x95, 0x00),
        Color::from_rgb8(0xff, 0xd6, 0x0a),
        Color::from_rgb8(0x34, 0xc7, 0x59),
        Color::from_rgb8(0x0a, 0x84, 0xff),
        Color::from_rgb8(0x1c, 0x1c, 0x1e),
    ];
    let picker = |recent: Vec<[u8; 3]>| -> Element<'static, ()> {
        view(Picker {
            hsv: Hsv {
                h: 212.0,
                s: 0.82,
                v: 0.96,
            },
            old: Color::from_rgb8(0xff, 0x95, 0x00),
            hex: "#2C8AF5",
            presets: &PRESETS,
            recent,
            eyedropper: None,
            recent_label: "Recent",
            on_hsv: Rc::new(|_| ()),
            done: (),
            on_set: Rc::new(|_| ()),
            on_rgb: Rc::new(|_| ()),
            on_hex: Rc::new(|_| ()),
        })
    };
    let rows = vec![
        row("recent", Act::Rest, move |_| {
            picker(vec![[59, 130, 246], [239, 68, 68], [255; 3]])
        }),
        row("none yet", Act::Rest, move |_| picker(vec![])),
    ];
    sheet("colour_picker", Size::new(264.0, 330.0), &rows);
}

/// `field::input`, the design's `.oc-input` (Settings' URL, model and key).
#[test]
fn field_input_sheet() {
    use field::input;
    let value = |ar| s(ar, "https://api.openai.com/v1", "نموذج محلي");
    let rows = vec![
        row("rest", Act::Rest, move |ar| {
            input("", value(ar), true, false).on_input(|_| ()).into()
        }),
        row("placeholder", Act::Rest, move |ar| {
            let hint = s(ar, "Paste your API key", "الصق مفتاحك");
            input(hint, "", false, false).on_input(|_| ()).into()
        }),
        row("focused", Act::Click, move |ar| {
            input("", value(ar), true, false).on_input(|_| ()).into()
        }),
        row("invalid", Act::Rest, move |ar| {
            input("", value(ar), true, true).on_input(|_| ()).into()
        }),
        row("read-only", Act::Rest, |ar| {
            input("", s(ar, "Saved in your keyring", "محفوظ"), false, false).into()
        }),
    ];
    sheet("field_input", Size::new(260.0, 44.0), &rows);
}

#[test]
fn hero_sheet() {
    use super::super::hero::{Hero, hero};
    use iced::widget::image::Handle;
    // a frame of a clip: a soft two-tone picture
    let frame = || {
        let (w, h) = (120, 68);
        let pixels = (0..w * h)
            .flat_map(|i| match (i % w) < w / 2 {
                true => [70, 110, 200, 255],
                false => [40, 160, 140, 255],
            })
            .collect::<Vec<u8>>();
        Handle::from_rgba(w, h, pixels)
    };
    // play: 0 = playing (no button), 1 = Play preview, 2 = downloading, 3 = failed
    let view =
        move |ar: bool, clip: bool, shown: bool, button: bool, play: u8| -> Element<'static, ()> {
            hero(Hero {
                title: s(ar, "Circle to Search", "دائرة للبحث"),
                desc: s(
                    ar,
                    "Circle anything and search.",
                    "ضع دائرة حول أي شيء وابحث.",
                ),
                lab: ar,
                keys: vec!["Ctrl".into(), "Shift".into(), "Space".into()],
                shown,
                toggle: button.then_some(()),
                play: match play {
                    1 | 3 => Some((s(ar, "Play preview", "تشغيل المعاينة"), Some(()))),
                    2 => Some((s(ar, "Downloading…", "جارٍ التنزيل…"), None)),
                    _ => None,
                },
                bigger: None,
                beside: false,
                note: (play == 3)
                    .then(|| s(ar, "Couldn't download the preview.", "تعذّر تنزيل المعاينة.")),
                frame: clip.then(frame),
                width: (Default::default(), 1.0, 720.0),
                pager: None,
                words: Default::default(),
            })
        };
    let rows = vec![
        row("clip", Act::Rest, move |ar| view(ar, true, true, true, 0)),
        row("still", Act::Rest, move |ar| view(ar, true, true, true, 1)),
        row("downloading", Act::Rest, move |ar| {
            view(ar, true, true, true, 2)
        }),
        row("failed", Act::Rest, move |ar| view(ar, true, true, true, 3)),
        row("not decoded yet", Act::Rest, move |ar| {
            view(ar, false, true, true, 0)
        }),
        row("hidden", Act::Rest, move |ar| {
            view(ar, false, false, true, 0)
        }),
        row("no clip", Act::Rest, move |ar| {
            view(ar, false, true, false, 0)
        }),
    ];
    sheet("hero", Size::new(420.0, 400.0), &rows);
}

/// `text_area`, the AI chat's composer box: empty with its controls row, one
/// line, focused, and seven lines (it stops growing at five and scrolls).
#[test]
fn text_area_sheet() {
    use super::super::text_area::text_area;
    use iced::widget::text_editor::Content;
    // the rows draw again per theme: the text lives as long as the test
    fn content(text: String) -> &'static Content {
        Box::leak(Box::new(Content::with_text(&text)))
    }
    fn line(ar: bool) -> &'static str {
        s(ar, "What does this error mean?", "ماذا يعني هذا الخطأ؟")
    }
    let many = |ar: bool| {
        (1..=7)
            .map(|i| format!("{} {i}", line(ar)))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let controls = |ar: bool| -> Element<'static, ()> {
        iced::widget::row![
            super::super::chat::mode(
                super::super::icon::Icon::Monitor,
                s(ar, "Screen", "الشاشة"),
                true,
                (),
            ),
            iced::widget::space::horizontal(),
            button::compact(
                '\u{e04e}',
                None,
                button::COMPACT_H,
                (false, false),
                Some(())
            ),
        ]
        .align_y(iced::Center)
        .into()
    };
    let rows = vec![
        row("placeholder", Act::Rest, move |ar| {
            let hint = s(ar, "Ask about this", "اسأل عن هذا");
            text_area(
                "t",
                hint,
                content(String::new()),
                |_| (),
                (),
                None,
                controls(ar),
                (),
            )
        }),
        row("one line", Act::Rest, move |ar| {
            let text = content(line(ar).into());
            text_area("t", "", text, |_| (), (), None, controls(ar), ())
        }),
        row("focused", Act::Click, move |ar| {
            let text = content(line(ar).into());
            text_area("t", "", text, |_| (), (), None, controls(ar), ())
        }),
        row("seven lines", Act::Rest, move |ar| {
            text_area(
                "t",
                "",
                content(many(ar)),
                |_| (),
                (),
                None,
                controls(ar),
                (),
            )
        }),
    ];
    sheet("text_area", Size::new(340.0, 230.0), &rows);
}

/// `tooltip::hint`: the hint pill under an icon button, shown while hovered.
#[test]
fn tooltip_sheet() {
    use super::super::icon_button::{State, icon_button};
    use super::super::tooltip::{Why, hint};
    use iced::widget::tooltip::Position;
    const COPY: char = '\u{e0a2}';
    let view = |ar| {
        let button = icon_button(COPY, State::default(), Some(()));
        let label = s(ar, "Copy", "نسخ");
        let hinted = hint(button, label, Why::Keys("Ctrl+C"), Position::Bottom);
        // the cursor sits mid-cell: the button there, its pill below
        let top = iced::Padding::ZERO.top(48);
        container(hinted)
            .center_x(Fill)
            .height(Fill)
            .padding(top)
            .into()
    };
    let rows = vec![row("rest", Act::Rest, view), row("hover", Act::Hover, view)];
    sheet("tooltip", Size::new(180.0, 130.0), &rows);
}

/// `button::dot`: a control minimised to a dot (the live controller).
#[test]
fn button_dot_sheet() {
    let rows = vec![
        row("rest", Act::Rest, |_| button::dot(28.0, ())),
        row("hover", Act::Hover, |_| button::dot(28.0, ())),
        row("pressed", Act::Press, |_| button::dot(28.0, ())),
    ];
    sheet("button_dot", Size::new(80.0, 44.0), &rows);
}

/// `loupe::Loupe` over a small striped frame: the cells, the crosshair, its
/// line (swatch, hex, position); with an outline; kept off a dragged area.
#[test]
fn loupe_sheet() {
    use super::super::loupe::Loupe;
    use iced::widget::canvas;
    let pixels: &'static [u8] = Box::leak(
        (0..32u32)
            .flat_map(|y| (0..32u32).flat_map(move |x| [(x * 8) as u8, (y * 8) as u8, 160, 255]))
            .collect::<Vec<u8>>()
            .into_boxed_slice(),
    );
    let look = (
        iced::Color::from_rgb8(0x38, 0xbd, 0xf8),
        iced::Color::from_rgb8(0xa7, 0x8b, 0xfa),
    );
    let view = move |outline: bool, away: bool| {
        move |_| {
            let outline =
                outline.then(|| iced::Rectangle::new(Point::new(8.0, 34.0), Size::new(70.0, 40.0)));
            // dragged from the top-left to the pointer: the loupe goes on
            // down-right of the area's corner, never over it
            let away =
                away.then(|| iced::Rectangle::new(Point::new(20.0, 20.0), Size::new(80.0, 60.0)));
            let (at, scale) = match away {
                Some(_) => (Point::new(100.0, 80.0), 0.2),
                None => (Point::new(16.0, 16.0), 1.0),
            };
            let loupe = Loupe {
                pixels,
                width: 32,
                height: 32,
                scale,
                at,
                outline,
                look,
                away,
            };
            canvas(loupe).width(Fill).height(Fill).into()
        }
    };
    let rows = vec![
        row("loupe", Act::Rest, view(false, false)),
        row("outline", Act::Rest, view(true, false)),
        row("off a drag", Act::Rest, view(false, true)),
    ];
    sheet("loupe", Size::new(300.0, 300.0), &rows);
}

/// `area`: Snip's soft outline and handles in a look's pair, over a light and
/// a dark half: at rest, a handle under the pointer, one held, scaling in.
#[test]
fn area_sheet() {
    use super::super::area::{self, Handle};
    use iced::widget::canvas::{self, Frame, Geometry};
    // (hot handle, grown, dashed: long capture's outline, no handles;
    // grown -2: the ruler's spans instead)
    struct Area(Option<((i8, i8), Handle)>, f32, bool);
    impl canvas::Program<()> for Area {
        type State = ();
        fn draw(
            &self,
            _: &(),
            renderer: &iced::Renderer,
            _: &iced::Theme,
            bounds: iced::Rectangle,
            _: iced::mouse::Cursor,
        ) -> Vec<Geometry> {
            let mut frame = Frame::new(renderer, bounds.size());
            let half = Size::new(bounds.width / 2.0, bounds.height);
            frame.fill_rectangle(Point::ORIGIN, half, iced::Color::from_rgb8(246, 247, 250));
            frame.fill_rectangle(
                Point::new(half.width, 0.0),
                half,
                iced::Color::from_rgb8(24, 28, 38),
            );
            let r = iced::Rectangle::new(Point::new(24.0, 16.0), Size::new(196.0, 52.0));
            let look = (
                iced::Color::from_rgb8(0x38, 0xbd, 0xf8),
                iced::Color::from_rgb8(0xa7, 0x8b, 0xfa),
            );
            if self.1 < -1.5 {
                area::span(
                    &mut frame,
                    Point::new(24.0, 42.0),
                    Point::new(256.0, 42.0),
                    look,
                );
                area::span(
                    &mut frame,
                    Point::new(40.0, 70.0),
                    Point::new(110.0, 14.0),
                    look,
                );
            } else if self.2 {
                area::dashed(&mut frame, r, look);
            } else {
                area::outline(&mut frame, r, look);
                area::handles(&mut frame, r, look, self.0, self.1);
            }
            vec![frame.into_geometry()]
        }
    }
    let at = |hot, grown| {
        move |_| {
            canvas::Canvas::new(Area(hot, grown, grown < 0.0))
                .width(Fill)
                .height(Fill)
                .into()
        }
    };
    let rows = vec![
        row("rest", Act::Rest, at(None, 1.0)),
        row(
            "handle hover",
            Act::Rest,
            at(Some(((1, 1), Handle::Hot)), 1.0),
        ),
        row(
            "handle held",
            Act::Rest,
            at(Some(((1, 0), Handle::Held)), 1.0),
        ),
        row("scaling in", Act::Rest, at(None, 0.4)),
        row("long capture", Act::Rest, at(None, -1.0)),
        row("ruler", Act::Rest, at(None, -2.0)),
    ];
    sheet("area", Size::new(280.0, 84.0), &rows);
}

/// `key_hint`: Snip's freeze hint and its keyboard hint, Latin and Arabic (RTL).
#[test]
fn key_hint_sheet() {
    use super::super::key_hint::key_hint;
    let rows = vec![
        row("freeze", Act::Rest, |ar| {
            let groups = [
                (None, s(ar, "Click a window", "انقر على نافذة")),
                (None, s(ar, "Drag an area", "اسحب لتحديد منطقة")),
                (Some("Enter"), s(ar, "Full screen", "ملء الشاشة")),
                (Some("Esc"), s(ar, "Cancel", "إلغاء")),
            ];
            let _d = super::super::dir::scope(ar);
            key_hint(&groups)
        }),
        row("keyboard", Act::Rest, |ar| {
            let groups = [
                (Some("← ↑ → ↓"), s(ar, "1 px", "1 بكسل")),
                (Some("Shift"), s(ar, "10 px", "10 بكسل")),
                (Some("Ctrl"), s(ar, "Resize", "تغيير الحجم")),
                (Some("Enter"), s(ar, "Copy", "نسخ")),
            ];
            let _d = super::super::dir::scope(ar);
            key_hint(&groups)
        }),
    ];
    sheet("key_hint", Size::new(520.0, 52.0), &rows);
}

/// Snip's chips: the size readout (at rest, live, snapped) and the hover
/// info chip (a window, an element).
#[test]
fn chip_snip_sheet() {
    const LADDER: [&str; 3] = ["Element", "Window", "Screen"];
    let rows = vec![
        row("readout", Act::Rest, |_| {
            chip::readout("688 × 360".into(), false, None)
        }),
        row("  live", Act::Rest, |_| {
            chip::readout("748 × 400".into(), true, None)
        }),
        row("  snapped", Act::Rest, |ar| {
            chip::readout("520 × 300".into(), false, Some(s(ar, "Snapped", "ملتصق")))
        }),
        row("info window", Act::Rest, |ar| {
            let title = s(ar, "Field Notes — Night skies", "ملاحظات ميدانية");
            chip::info("Window", Some(title.into()), "700 × 520".into(), &LADDER, 1)
        }),
        row("info element", Act::Rest, |_| {
            chip::info("Element", None, "330 × 180".into(), &LADDER, 0)
        }),
    ];
    sheet("chip_snip", Size::new(500.0, 46.0), &rows);
}

/// `button::tool`: Snip's Copy (Accent) and Save (Elevated), icon-only:
/// rest, hover, pressed, Tab's focus.
#[test]
fn button_tool_sheet() {
    use button::Kind;
    let mut rows = Vec::new();
    for (name, kind, glyph) in [
        ("copy", Kind::Accent, '\u{e0a2}'),
        ("save", Kind::Elevated, '\u{e0b6}'),
    ] {
        for (state, act, focused) in [
            (name, Act::Rest, false),
            ("  hover", Act::Hover, false),
            ("  pressed", Act::Press, false),
            ("  focused", Act::Rest, true),
        ] {
            rows.push(row(state, act, move |_| {
                button::tool(glyph, kind, focused, Some(()))
            }));
        }
    }
    // labelled (the Steps strip's Copy all, Snip's Add step N): rest, hover, dimmed
    for (state, act, on) in [
        ("labelled", Act::Rest, true),
        ("  hover", Act::Hover, true),
        ("  dimmed", Act::Rest, false),
    ] {
        rows.push(row(state, act, move |ar| {
            let label = s(ar, "Add step 2", "أضف الخطوة 2");
            button::labelled(
                '\u{e23e}',
                label,
                112.0,
                Kind::Accent,
                false,
                on.then_some(()),
            )
        }));
    }
    sheet("button_tool", Size::new(120.0, 48.0), &rows);
}

/// `button::toggle`: on, off, under the cursor, dimmed (does not apply).
#[test]
fn button_toggle_sheet() {
    let rows = vec![
        row("on", Act::Rest, |_| button::toggle(true, Some(()))),
        row("off", Act::Rest, |_| button::toggle(false, Some(()))),
        row("  hover", Act::Hover, |_| button::toggle(false, Some(()))),
        row("  focus", Act::Tab, |_| button::toggle(false, Some(()))),
        row("dimmed", Act::Rest, |_| button::toggle(false, None::<()>)),
    ];
    sheet("button_toggle", Size::new(120.0, 40.0), &rows);
}

/// Snip's toolbar parts: the size chip (drag the picture out: rest, under
/// the cursor, live), the presets (dots, letters, dimmed), the bare slider,
/// More's rows (rest, keyboard row, dimmed) and the panel surface.
#[test]
fn snip_toolbar_parts_sheet() {
    use super::super::{option_list, slider};
    let rows = vec![
        row("size chip", Act::Rest, |_| {
            chip::size_pill("688 × 330".into(), false, iced::Length::Shrink, ())
        }),
        row("  hover", Act::Hover, |_| {
            chip::size_pill("688 × 330".into(), false, iced::Length::Shrink, ())
        }),
        row("  live", Act::Rest, |_| {
            chip::size_pill("748 × 400".into(), true, iced::Length::Shrink, ())
        }),
        row("presets", Act::Rest, |_| {
            segmented::presets(Some(1), None, false, |_| ())
        }),
        row("  letters", Act::Rest, |_| {
            segmented::presets(Some(0), Some("A"), false, |_| ())
        }),
        row("  dimmed", Act::Rest, |_| {
            segmented::presets(None, None, true, |_| ())
        }),
        row("slider", Act::Rest, |_| {
            slider::bare(1..=32, 5, 110.0, false, |_| ())
        }),
        row("  dimmed", Act::Rest, |_| {
            slider::bare(1..=32, 5, 110.0, true, |_| ())
        }),
        row("menu row", Act::Rest, |ar| {
            menu_row(ar, "Pin to screen", "تثبيت", &["Ctrl", "P"], Look::Rest)
        }),
        row("  keyboard", Act::Rest, |ar| {
            menu_row(ar, "Pin to screen", "تثبيت", &["Ctrl", "P"], Look::Keyboard)
        }),
        row("  dimmed", Act::Rest, |ar| {
            menu_row(ar, "Long capture", "لقطة طويلة", &[], Look::Dimmed)
        }),
        row("  reading", Act::Rest, |ar| {
            menu_row(ar, "Copy text", "نسخ النص", &[], Look::Reading)
        }),
        row("  external mark", Act::Rest, |ar| {
            menu_row(
                ar,
                "Ask AI",
                "اسأل",
                &["Ctrl", "Shift", "E"],
                Look::External,
            )
        }),
        row("  three keys, dimmed", Act::Rest, |ar| {
            menu_row(
                ar,
                "Translate",
                "ترجمة",
                &["Ctrl", "Shift", "T"],
                Look::Dimmed,
            )
        }),
        row("menu foot", Act::Rest, |ar| {
            let _d = super::super::dir::scope(ar);
            option_list::action_menu(
                268.0,
                vec![menu_row(
                    ar,
                    "Copy text",
                    "نسخ النص",
                    &["Ctrl", "Shift", "X"],
                    Look::Dimmed,
                )],
                Some(option_list::foot(s(
                    ar,
                    "No text found in this area",
                    "لا يوجد نص في هذه المنطقة",
                ))),
            )
        }),
        row("panel", Act::Rest, |ar| {
            surface::panel(super::super::text::text(Role::NOTE, s(ar, "Panel", "لوحة"))).into()
        }),
    ];
    sheet("snip_toolbar_parts", Size::new(300.0, 80.0), &rows);
}

/// How a gallery menu row shows (`menu_row`).
#[derive(Clone, Copy)]
enum Look {
    Rest,
    Keyboard,
    Dimmed,
    Reading,
    External,
}

/// A More-menu row for the gallery sheet.
fn menu_row(
    ar: bool,
    latin: &'static str,
    arabic: &'static str,
    keys: &[&str],
    look: Look,
) -> Element<'static, ()> {
    use super::super::option_list;
    let _d = super::super::dir::scope(ar);
    option_list::action(option_list::ActionRow {
        lead: match look {
            Look::External => option_list::logo_mark(16),
            _ => option_list::glyph('\u{e258}', false),
        },
        label: s(ar, latin, arabic),
        external: matches!(look, Look::External),
        caps: keys.iter().map(|k| k.to_string()).collect(),
        reading: matches!(look, Look::Reading),
        focused: matches!(look, Look::Keyboard),
        press: (!matches!(look, Look::Dimmed)).then_some(()),
    })
}

#[test]
fn dotted_sheet() {
    use crate::shared::kit::dotted::dotted;
    let rows = vec![row("a name", Act::Rest, |_| {
        iced::widget::row![
            crate::shared::kit::text::sub(Role::NOTE, "We must reach "),
            dotted(crate::shared::kit::text::text(Role::NOTE, "Vyrnhold")),
            crate::shared::kit::text::sub(Role::NOTE, " now"),
        ]
        .into()
    })];
    sheet("dotted", Size::new(240.0, 36.0), &rows);
}

#[test]
fn table_sheet() {
    use crate::shared::kit::table;
    let rows = vec![row("hot / rest", Act::Rest, |_| {
        let cell = |hot| {
            table::row(
                iced::widget::row![
                    crate::shared::kit::text::text(Role::NOTE, "Vyrnhold"),
                    iced::widget::space::horizontal(),
                    table::cross(hot, ())
                ]
                .align_y(iced::Center),
                hot,
            )
        };
        table::table(
            crate::shared::kit::text::muted(Role::NOTE, "On screen").into(),
            vec![cell(true), cell(false)],
        )
    })];
    sheet("table", Size::new(240.0, 150.0), &rows);
}

/// `option_bar`: Studio's options bar: groups of 28 px cells in one 32 px
/// control, split by a hairline; a picked colour and size dot, a dimmed cell,
/// the accent Done group.
#[test]
fn option_bar_sheet() {
    use super::super::option_bar::{
        accent_cell, caption, dot, glyph_cell, group, hairline, swatch, text_cell, value,
    };
    use iced::widget::row as line;
    let bar = |ar: bool| {
        let colours = group(
            vec![
                swatch(iced::Color::from_rgb8(239, 68, 68), true, Some(())),
                swatch(iced::Color::from_rgb8(10, 132, 255), false, Some(())),
                swatch(iced::Color::from_rgb8(34, 197, 94), false, Some(())),
            ],
            false,
        );
        let size = group(
            vec![
                caption(s(ar, "Size", "الحجم")),
                dot(0, false, Some(())),
                dot(1, true, Some(())),
                dot(2, false, Some(())),
                value("5 px".into()),
            ],
            false,
        );
        let toggles = group(
            vec![
                text_cell(s(ar, "Outline", "حدود"), true, Some(())),
                text_cell(s(ar, "Fill", "تعبئة"), false, None),
                glyph_cell('\u{e140}', false, Some(())),
            ],
            false,
        );
        let done = group(vec![accent_cell(s(ar, "Done", "تم"), Some(()))], true);
        line![
            colours,
            hairline(),
            size,
            hairline(),
            toggles,
            hairline(),
            done
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into()
    };
    let rows = vec![row("rest", Act::Rest, bar), row("hover", Act::Hover, bar)];
    sheet("option_bar", Size::new(560.0, 56.0), &rows);
}

/// `side_panel`: the menu bar's openers (rest, open).
#[test]
fn side_panel_sheet() {
    use super::super::side_panel::menu_opener;
    let rows = vec![
        row("opener", Act::Rest, |ar| {
            menu_opener(s(ar, "File", "ملف"), false, (), None)
        }),
        row("opener open", Act::Rest, |ar| {
            menu_opener(s(ar, "File", "ملف"), true, (), None)
        }),
    ];
    sheet("side_panel", Size::new(240.0, 40.0), &rows);
}

/// `popover`: a card hung from a corner of its base.
#[test]
fn popover_sheet() {
    use super::super::popover::{Corner, over};
    let base = || container(text("")).width(Fill).height(Fill);
    let rows = vec![
        row("top end", Act::Rest, move |ar| {
            let body = super::super::text::text(Role::CONTROL, s(ar, "Position", "الموضع"));
            over(
                base().into(),
                body.into(),
                Corner::TopEnd,
                iced::Padding::new(6.0),
                (),
            )
        }),
        row("bottom start", Act::Rest, move |_ar| {
            let body = super::super::text::text(Role::CONTROL, "640 × 400");
            over(
                base().into(),
                body.into(),
                Corner::BottomStart,
                iced::Padding::new(6.0),
                (),
            )
        }),
    ];
    sheet("popover", Size::new(200.0, 90.0), &rows);
}

/// `slide_over`: the end-edge panel, with and without its scrim.
#[test]
fn slide_over_sheet() {
    use super::super::slide_over::{Scrim, over};
    let rows: Vec<_> = [("no scrim", Scrim::None), ("scrim", Scrim::Closes)]
        .into_iter()
        .map(|(state, scrim)| {
            row(state, Act::Rest, move |ar| {
                let base = container(text("")).width(Fill).height(Fill);
                let body = super::super::text::text(Role::CONTROL, s(ar, "Cut out", "قص الخلفية"));
                over(
                    base.into(),
                    s(ar, "Cut out", "قص الخلفية"),
                    body.into(),
                    (),
                    scrim,
                    0.0,
                )
            })
        })
        .collect();
    sheet("slide_over", Size::new(200.0, 120.0), &rows);
}

/// `slide_pages`: two pages of one panel, at rest on each and halfway (a slide).
#[test]
fn slide_pages_sheet() {
    use super::super::slide_pages::pages;
    let rows: Vec<_> = [("first", 0.0), ("halfway", 0.5), ("second", 1.0)]
        .into_iter()
        .map(|(state, t)| {
            row(state, Act::Rest, move |ar| {
                let page = |en: &'static str, a: &'static str| {
                    super::super::text::text(Role::CONTROL, s(ar, en, a))
                };
                pages(
                    page("Steps", "الخطوات").into(),
                    page("Export", "تصدير").into(),
                    120.0,
                    t,
                    ar,
                )
            })
        })
        .collect();
    sheet("slide_pages", Size::new(160.0, 90.0), &rows);
}

/// `glow`: About's glow in the Sapphire look (the pair is its own; the theme sets the strength).
#[test]
fn glow_sheet() {
    use iced::Color;
    let rows = vec![row("sapphire look", Act::Rest, |_| {
        iced::widget::container(super::super::glow::glow(
            Color::from_rgb8(10, 132, 255),
            Color::from_rgb8(94, 92, 230),
        ))
        .clip(true)
        .into()
    })];
    sheet("glow", Size::new(360.0, 240.0), &rows);
}

/// `edge_slide`: a panel coming in over its window (out, halfway, in) and the closed panel's
/// handle (with and without a count).
#[test]
fn edge_slide_sheet() {
    use super::super::edge_slide::{handle, slide_in};
    let mut rows: Vec<_> = [("out", 0.0), ("halfway", 0.5), ("in", 1.0)]
        .into_iter()
        .map(|(state, t)| {
            row(state, Act::Rest, move |ar| {
                let page = super::super::text::text(Role::CONTROL, s(ar, "Steps", "الخطوات"));
                slide_in(page.into(), 90.0, t, !ar)
            })
        })
        .collect();
    for (state, count) in [("handle", 0), ("handle, 4", 4)] {
        rows.push(row(state, Act::Rest, move |ar| handle(count, ar, ())));
    }
    sheet("edge_slide", Size::new(130.0, 90.0), &rows);
}

/// `modal`: the dialog card over a dimmed window, with its header and X.
#[test]
fn modal_sheet() {
    use super::super::modal::{header, over, pad};
    let rows = vec![row("question", Act::Rest, move |ar| {
        let base = container(text("")).width(Fill).height(Fill);
        let body = pad(vec![
            header(s(ar, "Save the changes?", "حفظ التغييرات؟"), None, ()),
            super::super::text::text(Role::CONTROL, s(ar, "Your drawings", "رسوماتك")).into(),
        ]);
        over(base.into(), body, 160.0, ())
    })];
    sheet("modal", Size::new(200.0, 140.0), &rows);
}

/// Settings round 2: the floating card, the sidebar card (open and collapsed), a page's header, a
/// section, the choice cards and the search card.
#[test]
fn floating_card_sheet() {
    let rows = vec![row("rest", Act::Rest, |ar| {
        floating_card::floating_card(
            iced::widget::container(super::super::text::text(
                Role::ROW_TITLE,
                s(ar, "A card on the pane", "بطاقة على اللوح"),
            ))
            .padding(16),
        )
        .into()
    })];
    sheet("floating_card", Size::new(260.0, 90.0), &rows);
}

#[test]
fn nav_card_sheet() {
    let view = |active: usize, named: bool| {
        move |ar| {
            let items = [
                nav_card::Entry {
                    label: s(ar, "General", "عام"),
                    glyph: '\u{e157}',
                    tail: None,
                    dot: false,
                    group: 0,
                },
                nav_card::Entry {
                    label: s(ar, "Snip", "لقطة الشاشة"),
                    glyph: '\u{e151}',
                    tail: None,
                    dot: true,
                    group: 1,
                },
                nav_card::Entry {
                    label: s(ar, "Labs", "ميزات تجريبية"),
                    glyph: '\u{e0da}',
                    tail: Some(s(ar, "Exp", "تجريبي")),
                    dot: false,
                    group: 2,
                },
            ];
            let foot = nav_card::Foot {
                label: s(ar, "Help", "المساعدة"),
                glyph: '\u{e082}',
                keys: &["F1"],
                dot: false,
                active: false,
                on_press: (),
            };
            let between = match named {
                true => nav_card::Between::Names([
                    s(ar, "App", "التطبيق"),
                    s(ar, "Tools", "الأدوات"),
                    s(ar, "You", "أنت"),
                ]),
                false => nav_card::Between::Gap,
            };
            nav_card::nav_card(&items, Some(active), between, |_| (), foot)
        }
    };
    let rows = vec![
        row("first", Act::Rest, view(0, false)),
        row("second", Act::Rest, view(1, false)),
        row("named groups", Act::Rest, view(1, true)),
    ];
    sheet("nav_card", Size::new(280.0, 300.0), &rows);
}

#[test]
fn height_of_sheet() {
    // a bar starting as far down as the heading is tall (the heading itself is not drawn)
    let rows = vec![row("rest", Act::Rest, |ar| {
        iced::widget::column![
            height_of::height_of(
                page_head::page_head(
                    '\u{e157}',
                    s(ar, "General", "عام"),
                    s(ar, "Language and startup.", "اللغة والتشغيل."),
                    None,
                ),
                300.0,
            ),
            container(iced::widget::Space::new().width(Fill).height(8)).style(|_| {
                container::Style {
                    background: Some(c().accent.into()),
                    ..container::Style::default()
                }
            }),
        ]
        .into()
    })];
    sheet("height_of", Size::new(420.0, 90.0), &rows);
}

#[test]
fn page_head_sheet() {
    let rows = vec![row("rest", Act::Rest, |ar| {
        page_head::page_head(
            '\u{e157}',
            s(ar, "General", "عام"),
            s(
                ar,
                "Language, startup, saving and updates.",
                "اللغة والتشغيل والحفظ والتحديثات.",
            ),
            None,
        )
    })];
    sheet("page_head", Size::new(420.0, 70.0), &rows);
}

#[test]
fn section_sheet() {
    let rows = vec![row("rest", Act::Rest, |ar| {
        section::section(Some(s(ar, "Basics", "الأساسيات")), None, || {
            vec![
                setting_row::row(
                    setting_row::title(s(ar, "App language", "لغة التطبيق")),
                    s(ar, "The language of the windows", "لغة النوافذ"),
                    super::super::text::text(Role::CONTROL, "English"),
                ),
                setting_row::row(
                    setting_row::title(s(ar, "Welcome tour", "جولة الترحيب")),
                    "",
                    super::super::text::text(Role::CONTROL, "..."),
                ),
            ]
        })
    })];
    sheet("section", Size::new(460.0, 190.0), &rows);
}

#[test]
fn guide_sheet() {
    let task = |chosen: bool| {
        move |ar| {
            let line = s(ar, "The words change in place", "تتغيّر الكلمات في مكانها");
            guide::task('\u{e103}', s(ar, "Translate", "الترجمة"), line, chosen, ())
        }
    };
    let question = |open: bool| {
        move |ar| {
            let answer = s(ar, "Look in Capture.", "انظر في الالتقاط.");
            guide::question(s(ar, "Where is it?", "أين هو؟"), answer, open, ())
        }
    };
    let rows = vec![
        row("task", Act::Rest, task(false)),
        row("task hover", Act::Hover, task(false)),
        row("task chosen", Act::Rest, task(true)),
        row("step", Act::Rest, |ar| {
            guide::step(2, s(ar, "Press Enter.", "اضغط Enter.").to_string())
        }),
        row("question", Act::Rest, question(false)),
        row("answered", Act::Rest, question(true)),
        row("heading", Act::Rest, |ar| {
            guide::panel(guide::heading(
                s(ar, "Snip", "لقطة"),
                vec!["Alt".into(), "A".into()],
            ))
        }),
    ];
    sheet("guide", Size::new(300.0, 84.0), &rows);
}

#[test]
fn notice_panel_sheet() {
    use super::super::icon::Icon;
    use notice_panel::{Notice, Words, bell, panel};
    let of = |full: bool| {
        move |ar| {
            let words = Words {
                title: s(ar, "Notifications", "الإشعارات"),
                clear: s(ar, "Clear all", "مسح الكل"),
                none: s(ar, "All caught up", "لا جديد"),
                none_d: s(ar, "Updates show here", "تظهر التحديثات هنا"),
            };
            let notice = |title: &str, share, actions, main| Notice {
                glyph: Icon::Send,
                title: title.to_string(),
                line: s(ar, "just now", "الآن").to_string(),
                share,
                actions,
                main,
            };
            let all = match full {
                true => vec![
                    notice(
                        s(ar, "Ready", "جاهز"),
                        None,
                        vec![(s(ar, "Restart now", "أعد التشغيل"), ())],
                        true,
                    ),
                    notice(
                        s(ar, "Downloading", "جارٍ التنزيل"),
                        Some(0.4),
                        vec![],
                        false,
                    ),
                ],
                false => Vec::new(),
            };
            panel(all, words, full.then_some(()), 400.0)
        }
    };
    let rows = vec![
        row("bell", Act::Rest, |_| bell(0, false, ())),
        row("bell, new", Act::Rest, |_| bell(3, false, ())),
        row("panel", Act::Rest, of(true)),
        row("empty", Act::Rest, of(false)),
    ];
    sheet("notice_panel", Size::new(400.0, 260.0), &rows);
}

#[test]
fn chat_sample_sheet() {
    let line = |zoom: f32| {
        move |ar| chat_sample::line(s(ar, "Your answers look so.", "هكذا تبدو الإجابات."), zoom)
    };
    let rows = vec![
        row("100 %", Act::Rest, line(1.0)),
        row("150 %", Act::Rest, line(1.5)),
    ];
    sheet("chat_sample", Size::new(320.0, 70.0), &rows);
}

#[test]
fn scene_sheet() {
    let rows = vec![row("rest", Act::Rest, |_| {
        iced::widget::image(scene::picture(300, 80, 10.0)).into()
    })];
    sheet("scene", Size::new(300.0, 80.0), &rows);
}

#[test]
fn choice_card_sheet() {
    use choice_card::{Choice, Mark, choice_cards};
    let wide = |chosen: usize| {
        move |ar| {
            let options = [
                Choice {
                    mark: Mark::Glyph('\u{e154}'),
                    title: s(ar, "Quick widget", "أداة سريعة"),
                    desc: s(
                        ar,
                        "Mark it up in the small toolbar",
                        "دوّن في الشريط الصغير",
                    ),
                },
                Choice {
                    mark: Mark::Logo,
                    title: s(ar, "Studio", "الاستوديو"),
                    desc: s(
                        ar,
                        "Opens the full editor window",
                        "يفتح نافذة المحرر الكاملة",
                    ),
                },
            ];
            choice_cards(&options, chosen, |_| ())
        }
    };
    let tall = move |ar| {
        let options = [
            Choice {
                mark: Mark::Glyph('\u{e154}'),
                title: s(ar, "Search", "بحث"),
                desc: s(ar, "Opens results", "يفتح النتائج"),
            },
            Choice {
                mark: Mark::Glyph('\u{e197}'),
                title: s(ar, "Copy text", "نسخ النص"),
                desc: s(ar, "Copies the text", "ينسخ النص"),
            },
            Choice {
                mark: Mark::Glyph('\u{e0f9}'),
                title: s(ar, "Copy image", "نسخ الصورة"),
                desc: s(ar, "Copies the picture", "ينسخ الصورة"),
            },
        ];
        choice_cards(&options, 0, |_| ())
    };
    let rows = vec![
        row("two", Act::Rest, wide(0)),
        row("two, second", Act::Rest, wide(1)),
        row("three", Act::Rest, tall),
    ];
    sheet("choice_card", Size::new(520.0, 150.0), &rows);
}

#[test]
fn theme_preview_sheet() {
    use crate::shared::kit::themes::{DAYLIGHT, SAPPHIRE};
    use theme_preview::{mode_card, theme_mini_card};
    let rows = vec![
        row("modes", Act::Rest, |ar| {
            iced::widget::row![
                mode_card(
                    (&DAYLIGHT, &DAYLIGHT),
                    s(ar, "Light", "فاتح"),
                    s(ar, "Always light", "فاتح دائمًا"),
                    false,
                    ()
                ),
                mode_card(
                    (&SAPPHIRE, &SAPPHIRE),
                    s(ar, "Dark", "داكن"),
                    s(ar, "Always dark", "داكن دائمًا"),
                    false,
                    ()
                ),
                mode_card(
                    (&DAYLIGHT, &SAPPHIRE),
                    s(ar, "System", "النظام"),
                    s(ar, "Follows your system", "يتبع نظامك"),
                    true,
                    ()
                ),
            ]
            .spacing(10)
            .into()
        }),
        row("themes", Act::Rest, |ar| {
            iced::widget::row![
                theme_mini_card(&DAYLIGHT, s(ar, "Daylight", "ضوء النهار"), true, ()),
                theme_mini_card(&SAPPHIRE, s(ar, "Sapphire", "ياقوتي"), false, ()),
            ]
            .spacing(10)
            .into()
        }),
    ];
    sheet("theme_preview", Size::new(600.0, 260.0), &rows);
}

/// `recording`: the bar's pieces (dot, timer, Stop, the device button muted and
/// not, the paused tag), a thumbnail's actions, the duration chip, the levels.
#[test]
fn recording_sheet() {
    use super::super::icon::Icon;
    use super::super::recording as r;
    let rows = vec![
        row("bar", Act::Rest, |_| {
            iced::widget::row![r::dot(false), r::timer("00:12"), r::stop(Some(()))]
                .align_y(iced::Center)
                .into()
        }),
        row("paused", Act::Rest, |ar| {
            iced::widget::row![r::dot(true), r::paused_tag(s(ar, "Paused", "متوقف مؤقتًا"))]
                .spacing(6)
                .align_y(iced::Center)
                .into()
        }),
        row("device", Act::Rest, |ar| {
            r::device(false, s(ar, "Microphone", "الميكروفون"), false, ())
        }),
        row("muted", Act::Rest, |ar| {
            r::device(true, s(ar, "Mic muted", "الميكروفون مكتوم"), false, ())
        }),
        row("hover", Act::Hover, |_| r::stop(Some(()))),
        row("meta", Act::Rest, |_| r::meta(1920, 1080, "30 fps".into())),
        row("levels", Act::Rest, |_| {
            r::levels(&[0.3, 0.6, 0.9, 0.5, 0.7, 0.4, 0.2])
        }),
        row("chip", Act::Rest, |_| r::duration(Icon::Video, "0:12")),
        row("action", Act::Rest, |_| {
            iced::widget::row![
                r::action('\u{e0a2}', false, ()),
                r::action('\u{e0f9}', true, ())
            ]
            .spacing(6)
            .into()
        }),
    ];
    sheet("recording", Size::new(200.0, 52.0), &rows);
}

#[test]
fn tip_hint_sheet() {
    use tip_hint::{Run, Words, view};
    let tip = |ar: bool| {
        let _dir = super::super::dir::scope(ar);
        let runs = [
            Run::Plain(s(ar, "Hold", "اضغط")),
            Run::Key("Ctrl"),
            Run::Plain(s(ar, "and drag to move a shape", "واسحب لتحريك شكل")),
        ];
        let words = Words {
            got_it: s(ar, "Got it", "حسنًا"),
            dont_show: s(ar, "Don\u{2019}t show tips", "عدم إظهار النصائح"),
        };
        view(&runs, words, (), (), ())
    };
    let lead = |ar: bool| {
        let _dir = super::super::dir::scope(ar);
        let runs = [
            Run::Strong(s(ar, "Original", "الأصلي")),
            Run::Plain(s(ar, "shows the source text.", "يعرض النص المصدر.")),
        ];
        let words = Words {
            got_it: s(ar, "Got it", "حسنًا"),
            dont_show: s(ar, "Don\u{2019}t show tips", "عدم إظهار النصائح"),
        };
        view(&runs, words, (), (), ())
    };
    let rows = vec![
        row("with a key", Act::Rest, tip),
        row("bold lead", Act::Rest, lead),
    ];
    sheet("tip_hint", Size::new(620.0, 60.0), &rows);
}
