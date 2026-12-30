//! The result cards' behaviour and looks (Search, Ask AI).
use super::*;
use crate::features::ask_ai::ask::Picture;
use crate::shared::kit::icon::Icon;
use crate::shared::kit::panel_frame;
use crate::shared::kit::panel_frame::Event;
use iced::{Rectangle, Size};

/// Where a panel shows on a `screen` (no selection).
fn at(screen: Size) -> Rectangle {
    panel_frame::place(screen, None, None)
}

/// One roundness for all of the chat: the pictures' corners are cut at twice their size.
#[test]
fn a_thumbnail_has_the_chats_corners() {
    use crate::shared::kit::tokens::radius;
    let corner = crate::features::ask_ai::ask::THUMB_CORNER;
    assert_eq!(corner, 2.0 * radius::CHAT);
}

#[test]
fn include_screen_on_opens_the_lens_page_with_the_question_and_never_ai_mode() {
    let (mut lens, mut ai_mode) = (None, false);
    let line = open_in_browser_with(
        &sample_crop(),
        "  What is this?  ",
        true,
        |crop, q| {
            lens = Some((crop.width, crop.height, q.to_string()));
            Ok(())
        },
        |_| {
            ai_mode = true;
            Ok(String::new())
        },
    );
    assert_eq!(line.unwrap(), "Opened in your browser with your selection");
    assert_eq!(lens, Some((240, 120, "What is this?".to_string())));
    assert!(!ai_mode, "no AI Mode link on this path");
}

#[test]
fn include_screen_off_opens_the_ai_mode_link_and_writes_no_page() {
    let (mut url, mut lens) = (String::new(), false);
    let line = open_in_browser_with(
        &sample_crop(),
        "What is this?",
        false,
        |_, _| {
            lens = true;
            Ok(())
        },
        |q| {
            url = ask_ai::browser::url(q).0;
            Ok(String::new())
        },
    );
    assert_eq!(line.unwrap(), "Opened in your browser");
    assert_eq!(
        url,
        "https://www.google.com/search?udm=50&q=What%20is%20this%3F"
    );
    assert!(!lens, "no page file, no picture");
}

#[test]
fn a_failed_launch_reports_its_reason_for_both_routes() {
    for include in [true, false] {
        let err = open_in_browser_with(
            &sample_crop(),
            "x",
            include,
            |_, _| Err("lens failed".into()),
            |_| Err("ai failed".into()),
        )
        .unwrap_err();
        assert_eq!(err, if include { "lens failed" } else { "ai failed" });
    }
}

#[test]
fn unknown_provider_shows_the_fix_and_sends_nothing() {
    let crop = Crop {
        width: 1,
        height: 1,
        rgba: vec![0; 4],
    };
    let mut panel = AiChat::new(Arc::new(crop), State::ask(Chat::default()));
    panel.input = text_editor::Content::with_text("Explain"); // e.g. the Lens follow-up, sent once ready
    panel.queued = true;
    let msg = ask::tests::invalid_provider_error();
    let _ = panel.update(Msg::Ready(Err(msg.clone())));
    let _ = panel.update(Msg::Preset(0));
    let _ = panel.update(Msg::Submit);
    let State::Ask { chat, .. } = &panel.state else {
        unreachable!()
    };
    assert!(chat.turns.is_empty() && chat.status == Status::Idle);
    assert!(panel.work.is_none());
    let texts = crate::shared::kit::testing::shot::texts(panel.view(
        at(Size::new(1920.0, 1080.0)),
        Size::new(1920.0, 1080.0),
        false,
    ));
    assert!(texts.contains(&msg), "{texts:?}");
}

fn sample_crop() -> Crop {
    let rgba = (0..120u32)
        .flat_map(|y| (0..240u32).flat_map(move |x| [x as u8, (y * 2) as u8, 160, 255]))
        .collect();
    Crop {
        width: 240,
        height: 120,
        rgba,
    }
}

fn panel_in(state: State) -> AiChat {
    AiChat::new(Arc::new(sample_crop()), state)
}

/// The composer's text set to `text` (as a paste).
pub(crate) fn typed(text: &str) -> Msg {
    Msg::Edit(text_editor::Action::Edit(text_editor::Edit::Paste(
        Arc::new(text.into()),
    )))
}

const SCREEN: Size = Size::new(1000.0, 700.0);

fn not_blank(px: &[u8]) -> bool {
    px.as_chunks::<4>().0.iter().any(|p| p[..] != px[..4])
}

#[test]
fn a_new_chat_offers_the_suggestions_until_the_first_question() {
    let mut panel = panel_in(State::ask(Chat::default()));
    let _ = panel.update(Msg::Ready(Ok(Arc::new(ask::tests::browser_setup()))));
    let texts = crate::shared::kit::testing::shot::texts(panel.view(at(SCREEN), SCREEN, false));
    // (all but the table: the browser hand-off can't bring one back)
    for preset in PRESETS.iter().filter(|p| p.label != S::pre_table) {
        assert!(
            texts
                .iter()
                .any(|t| t == crate::shared::app_language::tr(preset.label)),
            "{texts:?}"
        );
    }
    assert!(not_blank(&crate::shared::kit::testing::shot::save(
        "panel-ask-presets",
        panel.view(at(SCREEN), SCREEN, false),
        SCREEN
    )));
    // Once a question was asked the suggestions are gone.
    let State::Ask { chat, .. } = &mut panel.state else {
        unreachable!()
    };
    chat.ask("Explain", &[]);
    let texts = crate::shared::kit::testing::shot::texts(panel.view(at(SCREEN), SCREEN, false));
    assert!(!texts.iter().any(|t| t == "What about this?"), "{texts:?}");
}

/// The result cards in Sapphire and Daylight: Search (Lens) and Ask AI's suggestions.
#[test]
fn every_result_card_matches_its_golden_image() {
    use crate::shared::kit::testing::golden;
    const CARD: Size = Size::new(420.0, 560.0);
    let at = Rectangle::with_size(CARD);
    type Make = Box<dyn Fn() -> AiChat>;
    let states: Vec<(&str, Make)> = vec![(
        "ask",
        Box::new(move || {
            let mut p = panel_in(State::ask(Chat::default()));
            let _ = p.update(Msg::Ready(Ok(Arc::new(ask::tests::browser_setup()))));
            p
        }),
    )];
    golden::each_theme(|theme, failed| {
        for (name, panel) in &states {
            let panel = panel();
            let file = format!("result-card-{name}-{}", theme.id);
            failed.extend(golden::check("screens", &file, CARD, &[1.0], || {
                panel.view(at, Size::new(1920.0, 1080.0), false)
            }));
        }
    });
}

/// A chat with an API provider, ready (a local server that is never called:
/// the answer is fed in as `Delta`s, as the stream's thread sends them).
fn api_chat() -> AiChat {
    let mut panel = panel_in(State::ask(Chat::default()));
    let (big, small) = shots(&sample_crop()).unwrap();
    let _ = panel.update(Msg::Shot(big, small));
    let setup = ask::tests::local_setup("http://127.0.0.1:9/v1".into());
    let _ = panel.update(Msg::Ready(Ok(Arc::new(setup))));
    panel
}

/// A chat with a long answer (every kind of Markdown, a link) and a follow-up still streaming.
pub(crate) fn long_chat(ar: bool) -> AiChat {
    let mut panel = api_chat();
    let (question, answer, next, more) = match ar {
        false => (
            "What does this page say?",
            "It is a page of **field notes** about a kingfisher.\n\n- It waits on the same branch \
             every morning\n- Most visits end with `nothing` but a blue line\n\nThe three colours \
             are samples; [the full article](https://example.org) names them. Sit low, stay still \
             and let the river get used to you.\n\n```rust\nfn wait() {}\n```\n",
            "When is the light best?",
            "By noon it is too hard for photographs. The best hour is the first one, when",
        ),
        true => (
            "ماذا تقول هذه الصفحة؟",
            "هي صفحة **ملاحظات ميدانية** عن طائر الرفراف.\n\n- ينتظر على الغصن نفسه كل صباح\n- \
             معظم الزيارات تنتهي بخط أزرق\n\nالألوان الثلاثة عينات، و[المقال الكامل]\
             (https://example.org) يسميها. اجلس منخفضا وابق ساكنا.\n",
            "متى يكون الضوء أفضل؟",
            "عند الظهر يكون قاسيا على الصور. أفضل ساعة هي الأولى،",
        ),
    };
    ask(&mut panel, question);
    let _ = panel.update(Msg::Delta(answer.into()));
    let _ = panel.update(Msg::Answered(Ok(())));
    ask(&mut panel, next);
    let _ = panel.update(Msg::Delta(more.into()));
    panel
}

fn ask(panel: &mut AiChat, question: &str) {
    let _ = panel.update(Msg::Edit(text_editor::Action::SelectAll));
    let _ = panel.update(typed(question));
    let _ = panel.update(Msg::Submit);
}

fn chat(panel: &AiChat) -> &Chat {
    let State::Ask { chat, .. } = &panel.state else {
        unreachable!()
    };
    chat
}

/// What the answer's Markdown has parsed so far, per turn.
fn parsed(panel: &AiChat) -> Vec<usize> {
    let State::Ask { answers, .. } = &panel.state else {
        unreachable!()
    };
    answers
        .iter()
        .map(|(n, md)| n.len() * (!md.items().is_empty()) as usize)
        .collect()
}

/// W52: an answer's LaTeX shows as readable maths: once its formula has
/// closed (it streams in pieces) a display one is a quiet math block, an
/// inline one Unicode in its line.
#[test]
fn an_answers_latex_shows_as_readable_maths() {
    let mut panel = api_chat();
    ask(&mut panel, "Recurrence?");
    let _ = panel.update(Msg::Delta(
        r"Let $n \ge 1$. $$f(n) = \begin{cases} 1".into(),
    ));
    let _ = panel.update(Msg::Delta(
        r" & n = 0 \\ n \cdot f(n-1) & n > 0 \end{cases}$$".into(),
    ));
    let State::Ask { answers, .. } = &panel.state else {
        unreachable!()
    };
    let items = answers[0].1.items();
    use iced::widget::markdown::Item;
    assert!(
        items.iter().any(
            |i| matches!(i, Item::CodeBlock { language: Some(l), code, .. }
            if l == crate::shared::kit::markdown::TEX && code.contains("cases"))
        ),
        "a drawn formula: {items:?}"
    );
    let parsed = &answers[0].0;
    assert!(parsed.starts_with("Let n ≥ 1."), "inline: {parsed}");
}

const ANSWER: &str = "## Shortcuts\n\n| Key | Action |\n|---|---|\n| Ctrl+C | Copy |\n\n\
    ```rust\nfn main() {}\n```\n";

#[test]
fn a_streamed_answer_is_markdown_and_stop_keeps_the_part_so_far() {
    let mut panel = api_chat();
    ask(&mut panel, "What are the keys?");
    assert_eq!(chat(&panel).status, Status::Streaming);
    let (first, rest) = ANSWER.split_at(30);
    let _ = panel.update(Msg::Delta(first.into()));
    assert_eq!(parsed(&panel), [30]);
    let texts = crate::shared::kit::testing::shot::texts(panel.view(at(SCREEN), SCREEN, false));
    let stop = crate::shared::kit::icon::Icon::Stop.glyph().to_string();
    assert!(texts.contains(&stop), "the Stop button: {texts:?}");
    // Stop mid-stream: no panic, the part so far stays, a late piece is dropped.
    let _ = panel.update(Msg::Stop);
    let _ = panel.update(Msg::Delta(rest.into()));
    let _ = panel.update(Msg::Answered(Err(ask_ai::AiError::Network(
        "Stopped.".into(),
    ))));
    assert_eq!(chat(&panel).status, Status::Cancelled);
    assert_eq!(chat(&panel).turns[0].answer, first);
    assert!(panel.work.is_none());
    let texts = crate::shared::kit::testing::shot::texts(panel.view(at(SCREEN), SCREEN, false));
    assert!(texts.iter().any(|t| t == "Stopped."), "{texts:?}");
    assert_eq!(parsed(&panel), [30], "the part so far stays as Markdown");
}

#[test]
fn edit_resends_and_regenerate_asks_again() {
    let mut panel = api_chat();
    for (q, a) in [("One?", "**1**"), ("Two?", "2")] {
        ask(&mut panel, q);
        let _ = panel.update(Msg::Delta(a.into()));
        let _ = panel.update(Msg::Answered(Ok(())));
    }
    // Regenerate: the last question again, its old answer gone.
    let _ = panel.update(Msg::Regenerate);
    assert_eq!(chat(&panel).status, Status::Streaming);
    assert_eq!(chat(&panel).turns.len(), 2);
    assert_eq!(chat(&panel).turns[1].question, "Two?");
    assert_eq!(chat(&panel).turns[1].answer, "");
    assert_eq!(parsed(&panel), [5, 0]);
    let _ = panel.update(Msg::Delta("Two!".into()));
    let _ = panel.update(Msg::Answered(Ok(())));
    // Edit the first: back in the input; sending replaces it and what followed.
    let _ = panel.update(Msg::EditTurn(0));
    assert_eq!(panel.input.text(), "One?");
    assert_eq!(chat(&panel).turns.len(), 2, "nothing goes before Send");
    ask(&mut panel, "One, edited?");
    let turns = &chat(&panel).turns;
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].question, "One, edited?");
    assert!(turns[0].answer.is_empty() && parsed(&panel) == [0]);
}

/// A retired model's 404, as Gemini words it.
const GONE: &str = "This model models/gemini-2.0-flash is no longer available. Please update \
                    your code to use a newer model for the latest features and improvements.";

/// An AI error is the calm card: its kind's headline and fix button, the
/// provider's message clamped until Show details, and the fix opens its place.
#[test]
fn an_error_is_a_calm_card_with_its_fix() {
    let cases = [
        (
            ask_ai::AiError::Rejected(404, GONE.into()),
            "This model isn't available",
            "Choose another model",
            true,
        ),
        (
            ask_ai::AiError::Server(503, String::new()),
            "The AI provider is busy right now",
            "Retry",
            false,
        ),
        (
            ask_ai::AiError::Auth(401, String::new()),
            "The API key was rejected",
            "Check the key",
            false,
        ),
        (
            ask_ai::AiError::Network("dns failed".into()),
            "No connection",
            "Retry",
            false,
        ),
        (
            ask_ai::AiError::NotConfigured("add a key".into()),
            "AI isn't set up yet",
            "Open settings",
            false,
        ),
    ];
    let texts =
        |p: &AiChat| crate::shared::kit::testing::shot::texts(p.view(at(SCREEN), SCREEN, false));
    for (e, headline, button, long) in cases {
        let mut panel = api_chat();
        ask(&mut panel, "Hi");
        let _ = panel.update(Msg::Answered(Err(e.clone())));
        let shown = texts(&panel);
        assert!(shown.iter().any(|t| t == headline), "{e:?}: {shown:?}");
        assert!(shown.iter().any(|t| t == button), "{e:?}: {shown:?}");
        let retries = shown.iter().filter(|t| *t == "Retry").count();
        assert_eq!(retries, 1, "{e:?}: one Retry, beside the fix or as it");
        assert_eq!(
            shown.iter().any(|t| t == "Show details"),
            long,
            "{e:?}: {shown:?}"
        );
        assert!(
            !shown
                .iter()
                .any(|t| t.contains("Choose another model from the list"))
        );
    }
    // the 404's detail: two lines, then all of it
    let mut panel = api_chat();
    ask(&mut panel, "Hi");
    let _ = panel.update(Msg::Answered(Err(ask_ai::AiError::Rejected(
        404,
        GONE.into(),
    ))));
    let full = ask_ai::AiError::Rejected(404, GONE.into()).detail();
    assert!(!texts(&panel).contains(&full) && texts(&panel).iter().any(|t| t.ends_with('…')));
    let _ = panel.update(Msg::Details);
    assert!(texts(&panel).contains(&full) && texts(&panel).iter().any(|t| t == "Hide details"));
    // each fix opens its place
    assert!(matches!(view::fix(ask_ai::Fix::Model), Msg::ChooseModel));
    assert!(matches!(view::fix(ask_ai::Fix::Key), Msg::OpenAiSettings));
    assert!(matches!(
        view::fix(ask_ai::Fix::Settings),
        Msg::OpenAiSettings
    ));
    assert!(matches!(view::fix(ask_ai::Fix::Retry), Msg::Regenerate));
    // Choose another model: the drawer's Settings tab, its Model list opened once drawn
    let _ = panel.update(view::fix(ask_ai::Fix::Model));
    assert!(panel.drawer, "the drawer's Model list");
}

#[test]
fn an_error_says_why_and_offers_retry() {
    let mut panel = api_chat();
    ask(&mut panel, "Hi");
    let _ = panel.update(Msg::Answered(Err(ask_ai::AiError::Server(
        503,
        String::new(),
    ))));
    let texts = crate::shared::kit::testing::shot::texts(panel.view(at(SCREEN), SCREEN, false));
    assert!(
        texts.iter().any(|t| t.ends_with("is busy right now")),
        "{texts:?}"
    );
    assert!(texts.iter().any(|t| t == "Retry"), "{texts:?}");
    let _ = panel.update(Msg::Regenerate);
    assert_eq!(chat(&panel).status, Status::Streaming);
    assert_eq!(chat(&panel).turns.len(), 1);
}

/// Opened with Include screen off (the bar's AI field switched it off): the
/// question the field handed over goes without the picture.
#[test]
fn opened_with_include_screen_off_the_question_goes_alone() {
    let question = Some("What is this?".to_string());
    let (mut panel, _) = AiChat::open(sample_crop(), question, false);
    assert_eq!(panel.include(), Some(false));
    let setup = ask::tests::local_setup("http://127.0.0.1:9/v1".into());
    let _ = panel.update(Msg::Ready(Ok(Arc::new(setup))));
    let turns = &chat(&panel).turns;
    assert_eq!(turns.len(), 1, "sent once ready");
    assert!(!turns[0].screen, "no image in the request");
    assert_eq!(panel.include(), Some(false));
}

#[test]
fn the_screen_goes_only_while_include_screen_is_on() {
    let mut panel = api_chat();
    let shown = |panel: &AiChat| panel.include() == Some(true);
    assert!(shown(&panel), "on by default");
    ask(&mut panel, "With");
    let _ = panel.update(Msg::Answered(Ok(())));
    let _ = panel.update(Msg::IncludeScreen);
    assert!(!shown(&panel));
    ask(&mut panel, "Without");
    let turns = &chat(&panel).turns;
    assert!(turns[0].screen && !turns[1].screen);
    // A new chat starts empty, the switch kept.
    let _ = panel.update(Msg::NewChat);
    assert!(chat(&panel).turns.is_empty() && panel.work.is_none());
    assert!(parsed(&panel).is_empty());
}

/// The AI chat in Sapphire and Daylight: empty with its suggestions, a
/// Markdown answer (heading, table, code), an Arabic one, stopped, failed.
#[test]
fn the_chat_matches_its_golden_images() {
    use crate::shared::kit::testing::golden;
    use crate::shared::kit::themes::{self, DAYLIGHT, SAPPHIRE};
    const CARD: Size = Size::new(504.0, 760.0);
    let at = Rectangle::with_size(CARD);
    let answered = |q: &str, a: &str, end: Option<Result<(), ask_ai::AiError>>| {
        let mut p = api_chat();
        ask(&mut p, q);
        let _ = p.update(Msg::Delta(a.into()));
        match end {
            Some(Ok(())) => {
                let _ = p.update(Msg::Answered(Ok(())));
            }
            Some(Err(e)) => {
                let _ = p.update(Msg::Answered(Err(e)));
            }
            None => {
                let _ = p.update(Msg::Stop);
            }
        }
        p
    };
    type Make = Box<dyn Fn() -> AiChat>;
    let states: Vec<(&str, Make)> = vec![
        ("empty", Box::new(api_chat)),
        (
            "answer",
            Box::new(move || {
                let mut p = answered("What are the keys?", "", None);
                let _ = p.update(Msg::NewChat);
                ask(&mut p, "What are the keys?");
                let _ = p.update(Msg::Delta(String::new())); // it thinks: the logo chip
                let _ = p.update(Msg::Delta(ANSWER.into()));
                let _ = p.update(Msg::Answered(Ok(())));
                p
            }),
        ),
        (
            "waiting",
            Box::new(move || {
                let mut p = api_chat();
                ask(&mut p, "What are the keys?");
                p.spin = Some((Instant::now(), 0.125)); // an eighth of a turn
                p
            }),
        ),
        (
            "arabic",
            Box::new(move || {
                answered(
                    "ما هذا؟",
                    "هذه **نافذة** إعدادات.\n\n- اضغط `Ctrl+C` للنسخ\n- ثم الصق النص في Notepad",
                    Some(Ok(())),
                )
            }),
        ),
        (
            "stopped",
            Box::new(move || answered("Explain", "The first part of an", None)),
        ),
        (
            "error-404",
            Box::new(move || {
                let e = ask_ai::AiError::Rejected(404, GONE.into());
                answered("Explain", "", Some(Err(e)))
            }),
        ),
        (
            "error-503",
            Box::new(move || {
                let busy = "The model is overloaded. Please try again later.";
                answered(
                    "Explain",
                    "",
                    Some(Err(ask_ai::AiError::Server(503, busy.into()))),
                )
            }),
        ),
        (
            "error-401",
            Box::new(move || {
                let bad = "API key not valid. Please pass a valid API key.";
                answered(
                    "Explain",
                    "",
                    Some(Err(ask_ai::AiError::Auth(401, bad.into()))),
                )
            }),
        ),
        (
            "error-offline",
            Box::new(move || {
                let why = "dns lookup failed for generativelanguage.googleapis.com";
                answered(
                    "Explain",
                    "",
                    Some(Err(ask_ai::AiError::Network(why.into()))),
                )
            }),
        ),
        (
            "history",
            Box::new(|| {
                // (a Wednesday noon, so the picture is the same every day)
                chats::NOW.set(Some(1_798_632_000));
                let now = chats::now();
                let entry = |id: &str, title: &str, ago: u64, questions| chats::Entry {
                    id: id.into(),
                    title: title.into(),
                    updated: now - ago,
                    star: false,
                    questions,
                };
                let mut p = api_chat();
                let _ = p.update(Msg::History);
                // (days, not hours: the groups must not move with the clock)
                let day = 86_400;
                let _ = p.update(Msg::Listed(vec![
                    entry("1-0", "Which item costs the most?", 3 * day, 2),
                    entry("2-0", "Translate this invoice", 4 * day, 1),
                    entry("3-0", "Explain this error message", 40 * day, 5),
                ]));
                if let State::Ask { chat, .. } = &mut p.state {
                    chat.id = Some("1-0".into());
                }
                p
            }),
        ),
        (
            "settings",
            Box::new(|| {
                let mut p = api_chat();
                let _ = p.update(Msg::Drawer(true));
                p
            }),
        ),
        (
            "drop",
            Box::new(|| {
                let mut p = api_chat();
                for (name, colour) in [
                    ("a.png", [215, 190, 160, 255]),
                    ("b.png", [240, 244, 250, 255]),
                ] {
                    let _ = p.update(Msg::FileHovered(name.into()));
                    let (_, small) = shots(&flat(110, 80, colour)).unwrap();
                    let _ = p.update(Msg::Preview(name.into(), small));
                }
                p
            }),
        ),
        (
            "pictures",
            Box::new(move || {
                let mut p = api_chat();
                added(&mut p, [215, 190, 160, 255]);
                ask(
                    &mut p,
                    "Which item costs the most? Is that lamp a fair price?",
                );
                answer(&mut p, "The **desk lamps** cost the most.");
                added(&mut p, [215, 190, 160, 255]);
                added(&mut p, [120, 150, 230, 255]);
                p
            }),
        ),
        (
            "table",
            Box::new(move || {
                let mut p = api_chat();
                ask(&mut p, "Which item costs the most?");
                let text = format!("The **desk lamps** cost the most.\n\n{TABLE}");
                answer(&mut p, &text);
                let hit = |title: &str| crate::features::ask_ai::web::Hit {
                    title: title.into(),
                    url: "https://example.org/x".into(),
                    snippet: String::new(),
                };
                if let State::Ask { chat, .. } = &mut p.state {
                    chat.turns[0].sources = vec![hit("Lamp price guide"), hit("Office shop")];
                }
                p
            }),
        ),
        (
            "files",
            Box::new(move || {
                let mut p = api_chat();
                let file = |name: &str| {
                    Added::File(crate::features::ask_ai::document::Document {
                        name: name.into(),
                        text: "Desk lamp 180.00".into(),
                        cut: false,
                    })
                };
                let _ = p.update(Msg::Added(0, Ok(vec![file("Report.pdf")])));
                ask(&mut p, "What sold best?");
                answer(&mut p, "The **desk lamp**.");
                added(&mut p, [215, 190, 160, 255]);
                let more = vec![file("Meeting notes of December.docx"), file("todo.md")];
                let _ = p.update(Msg::Added(0, Ok(more)));
                p
            }),
        ),
        (
            "unread",
            Box::new(|| {
                let mut p = api_chat();
                let _ = p.update(Msg::Added(0, Ok(vec![song()])));
                ask(&mut p, "Who sings?");
                let e = ask_ai::AiError::Rejected(415, "no audio".into());
                let _ = p.update(Msg::Answered(Err(e)));
                p
            }),
        ),
        (
            "maths",
            Box::new(move || answered("Show me maths", MATHS, Some(Ok(())))),
        ),
        (
            "table-long",
            Box::new(move || answered("Sum this in a table", LONG_TABLE, Some(Ok(())))),
        ),
        (
            "table-ar",
            Box::new(move || answered("لخّصها في جدول", ARABIC_TABLE, Some(Ok(())))),
        ),
        (
            "table-many",
            Box::new(move || answered("Which printer?", MANY_COLUMNS, Some(Ok(())))),
        ),
        (
            "followup",
            Box::new(move || answered("What is this?", "A **cat** on a mat.", Some(Ok(())))),
        ),
    ];
    let mut failed = Vec::new();
    // in an English UI, then in an Arabic one (mirrored: the user's side and the
    // AI's, the header, the drawer; an English answer stays left to right there)
    for ui_ar in [false, true] {
        let _ar = ui_ar.then(crate::shared::kit::testing::arabic);
        let ui = if ui_ar { "-uiar" } else { "" };
        for theme in [&SAPPHIRE, &DAYLIGHT] {
            themes::set(theme);
            for (name, panel) in &states {
                let panel = panel();
                let file = format!("chat-{name}{ui}-{}", theme.id);
                failed.extend(golden::check("screens", &file, CARD, &[1.0], || {
                    panel.view(at, Size::new(1920.0, 1080.0), false)
                }));
            }
        }
    }
    themes::set(&SAPPHIRE);
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn the_logo_spins_until_the_first_words_then_stops() {
    let mut panel = api_chat();
    assert!(!panel.spinning(), "nothing asked");
    ask(&mut panel, "Explain");
    assert!(panel.waiting() && panel.spinning());
    let t0 = Instant::now();
    panel.tick(t0);
    panel.tick(t0 + spinner::TURN / 2);
    let (_, turn) = panel.spin.unwrap();
    assert!((turn - 0.5).abs() < 1e-3, "steady: {turn}");
    // thinking (an empty piece) keeps it turning; the first words stop it
    let _ = panel.update(Msg::Delta(String::new()));
    assert!(panel.spinning());
    let _ = panel.update(Msg::Delta("Hello".into()));
    assert!(!panel.waiting() && !panel.spinning(), "no frames wanted");
    panel.tick(t0 + spinner::TURN);
    assert!(panel.spin.is_none());
}

#[test]
fn with_reduced_motion_the_logo_stands_still() {
    motion::set_reduced(true);
    let mut panel = api_chat();
    ask(&mut panel, "Explain");
    assert!(panel.waiting() && !panel.spinning(), "no frame clock");
    panel.tick(Instant::now());
    assert!(panel.spin.is_none());
    let texts = crate::shared::kit::testing::shot::texts(panel.view(at(SCREEN), SCREEN, false));
    assert!(texts.iter().any(|t| t == "Thinking…"), "{texts:?}");
    motion::set_reduced(false);
}

/// One answer and its end.
fn answer(panel: &mut AiChat, text: &str) {
    let _ = panel.update(Msg::Delta(text.into()));
    let _ = panel.update(Msg::Answered(Ok(())));
}

/// A quick question stays unpinned (Esc / a click outside close it); a
/// follow-up pins it; "Always" pins from the start.
#[test]
fn a_follow_up_pins_the_chat_and_always_pins_at_once() {
    let mut panel = api_chat();
    ask(&mut panel, "One?");
    answer(&mut panel, "1");
    assert!(!panel.pinned(), "one answer: closes as before");
    ask(&mut panel, "And two?");
    assert!(panel.pinned(), "a follow-up pins it");
    // editing the only question again is no follow-up
    let mut panel = api_chat();
    ask(&mut panel, "One?");
    answer(&mut panel, "1");
    let _ = panel.update(Msg::EditTurn(0));
    ask(&mut panel, "One, edited?");
    assert!(!panel.pinned());
    // the header's pin pins by hand
    let _ = panel.update(Msg::Pin);
    assert!(panel.pinned());
    assert!(super::starts_pinned(StaysOpen::Always));
    assert!(!super::starts_pinned(StaysOpen::FollowUp));
}

/// The header's pin reads at a glance: "pin" while open, "pin-off" on the
/// filled button once pinned, each with its own tooltip.
#[test]
fn the_pin_looks_different_once_pinned() {
    use crate::shared::kit::testing::shot;
    use crate::shared::kit::tooltip::tests_support::shown;
    let glyphs = |panel: &AiChat| {
        let texts = shot::texts(panel.view(at(SCREEN), SCREEN, false));
        let has = |i: Icon| texts.iter().any(|t| t.contains(i.glyph()));
        (has(Icon::Pin), has(Icon::Unpin))
    };
    let (size, header) = (
        Size::new(420.0, 120.0),
        Rectangle::with_size(Size::new(420.0, 400.0)),
    );
    let mut panel = api_chat();
    shot::save("chat-header-open", panel.view(header, SCREEN, false), size);
    crate::shared::kit::tooltip::SHOWN.with(|s| s.borrow_mut().clear());
    assert_eq!(glyphs(&panel), (true, false), "open: the plain pin");
    assert!(shown().iter().any(|t| t == "Keep on top"));
    let _ = panel.update(Msg::Pin);
    crate::shared::kit::tooltip::SHOWN.with(|s| s.borrow_mut().clear());
    assert_eq!(glyphs(&panel), (false, true), "pinned: pin-off");
    assert!(shown().iter().any(|t| t == "Unpin chat"));
    shot::save(
        "chat-header-pinned",
        panel.view(header, SCREEN, false),
        size,
    );
}

/// C2: the header has an x that closes the chat, and the pin only pins / unpins.
#[test]
fn c2_the_header_has_a_close_x_and_the_pin_toggles() {
    use crate::shared::kit::testing::shot;
    use crate::shared::kit::tooltip::tests_support::shown;
    let mut panel = api_chat();
    let has_x = |p: &AiChat| {
        let texts = shot::texts(p.view(at(SCREEN), SCREEN, false));
        texts.iter().any(|t| t.contains(Icon::Close.glyph()))
    };
    crate::shared::kit::tooltip::SHOWN.with(|s| s.borrow_mut().clear());
    assert!(has_x(&panel), "the x is in the header");
    assert!(shown().iter().any(|t| t == "Close chat"));
    let _ = panel.update(Msg::Pin);
    assert!(panel.pinned());
    assert!(has_x(&panel), "pinned: the x stays");
    let _ = panel.update(Msg::Pin);
    assert!(!panel.pinned(), "the pin on a pinned chat unpins it");
}

/// "Thought for N s" only when the model sent reasoning (an empty piece from
/// the stream), never for the wait alone.
#[test]
fn the_thought_chip_shows_only_when_the_model_reasoned() {
    let thought = |panel: &AiChat| {
        let texts = crate::shared::kit::testing::shot::texts(panel.view(at(SCREEN), SCREEN, false));
        texts.iter().any(|t| t.starts_with("Thought for"))
    };
    let mut panel = api_chat();
    ask(&mut panel, "Hi");
    std::thread::sleep(std::time::Duration::from_millis(20)); // a slow first word
    answer(&mut panel, "Hello");
    assert!(chat(&panel).turns[0].thought.is_none());
    assert!(!thought(&panel), "no reasoning: no chip");
    ask(&mut panel, "Why?");
    let _ = panel.update(Msg::Delta(String::new())); // reasoning
    answer(&mut panel, "Because");
    assert!(thought(&panel));
}

/// The next capture asks into the same chat: its crop goes with that question.
#[test]
fn a_new_crop_goes_with_the_next_question_into_the_same_chat() {
    let mut panel = api_chat();
    ask(&mut panel, "First?");
    answer(&mut panel, "1");
    let other = Crop {
        width: 32,
        height: 16,
        rgba: vec![9; 32 * 16 * 4],
    };
    let _ = panel.ask_about(other, Some("About this one?".into()), true);
    assert_eq!(
        chat(&panel).turns.len(),
        1,
        "nothing goes before the crop is ready"
    );
    let mut setup = ask::tests::local_setup("http://127.0.0.1:9/v1".into());
    setup.png = b"second png".to_vec();
    let _ = panel.update(Msg::Ready(Ok(Arc::new(setup))));
    let turns = &chat(&panel).turns;
    assert_eq!(turns.len(), 2, "the same chat");
    assert_eq!(turns[1].question, "About this one?");
    assert_eq!(turns[1].shot, Some((32, 16)));
    assert_eq!(turns[1].image.as_deref(), Some(&b"second png"[..]));
    // a draft in the composer is never sent by a reload
    let _ = panel.update(Msg::Answered(Ok(())));
    let _ = panel.update(typed("draft"));
    let setup = ask::tests::local_setup("http://127.0.0.1:9/v1".into());
    let _ = panel.update(Msg::Ready(Ok(Arc::new(setup))));
    assert_eq!(chat(&panel).turns.len(), 2);
}

/// The composer's controls (the design's): Screen, Web, the model, Send last;
/// a new capture asked into an old chat shows as a picture that can be removed.
#[test]
fn the_composer_shows_the_next_picture_then_the_controls() {
    let texts =
        |p: &AiChat| crate::shared::kit::testing::shot::texts(p.view(at(SCREEN), SCREEN, false));
    let x = Icon::Close.glyph().to_string();
    let crosses = |p: &AiChat| texts(p).iter().filter(|t| **t == x).count();
    let mut panel = api_chat();
    let t = texts(&panel);
    let screen = t.iter().position(|t| t == "Screen");
    let web = t.iter().position(|t| t == "Web");
    let model = t.iter().position(|t| t == "stub");
    assert!(screen < web && web < model, "{t:?}");
    assert_eq!(t.last(), Some(&Icon::Send.glyph().to_string()), "Send last");
    assert_eq!(crosses(&panel), 1, "a new chat: only the header's x");
    // asked and answered: the picture went, so the follow-up carries none
    ask(&mut panel, "What is this?");
    answer(&mut panel, "A cat");
    assert_eq!(crosses(&panel), 1);
    // a new crop (a new capture into this chat) goes with the next one
    let _ = panel.ask_about(sample_crop_of(90), None, true);
    let (big, small) = shots(&sample_crop_of(90)).unwrap();
    let _ = panel.update(Msg::Shot(big, small));
    let mut setup = ask::tests::local_setup("http://127.0.0.1:9/v1".into());
    setup.png = vec![9; 4];
    let _ = panel.update(Msg::Ready(Ok(Arc::new(setup))));
    assert_eq!(crosses(&panel), 2, "its picture, with a remove button");
    // removed: Screen goes off
    let _ = panel.update(Msg::IncludeScreen);
    assert_eq!(crosses(&panel), 1);
}

fn sample_crop_of(height: u32) -> Crop {
    Crop {
        height,
        rgba: vec![0; (240 * height * 4) as usize],
        ..sample_crop()
    }
}

/// The placeholder asks for a message, then for a follow-up.
#[test]
fn the_placeholder_turns_into_a_follow_up() {
    let mut panel = api_chat();
    assert_eq!(view::placeholder(chat(&panel)), "Ask about this");
    ask(&mut panel, "Hi");
    answer(&mut panel, "Hello");
    assert_eq!(view::placeholder(chat(&panel)), "Ask a follow-up");
}

/// A flat picture of `colour`, `width` x `height`.
fn flat(width: u32, height: u32, colour: [u8; 4]) -> Crop {
    Crop {
        width,
        height,
        rgba: colour.repeat((width * height) as usize),
    }
}

fn added(panel: &mut AiChat, colour: [u8; 4]) {
    let picture = Picture::new(&flat(96, 64, colour), 2048).unwrap();
    let _ = panel.update(Msg::Added(0, Ok(vec![Added::Picture(picture)])));
}

/// L-02: added pictures show in the composer with a remove button, go with
/// the question after the screen's, and go again when it is asked again.
#[test]
fn l02_added_pictures_go_with_the_question() {
    let x = Icon::Close.glyph().to_string();
    let crosses = |p: &AiChat| {
        let texts = crate::shared::kit::testing::shot::texts(p.view(at(SCREEN), SCREEN, false));
        texts.iter().filter(|t| **t == x).count()
    };
    let mut panel = api_chat();
    added(&mut panel, [200, 80, 30, 255]);
    added(&mut panel, [30, 80, 200, 255]);
    assert_eq!(crosses(&panel), 3, "the header's and one per picture");
    assert!(chat(&panel).turns.is_empty(), "nothing is sent by adding");
    let _ = panel.update(Msg::RemoveAdded(0));
    assert_eq!(panel.added.len(), 1);
    ask(&mut panel, "What is this?");
    let turn = &chat(&panel).turns[0];
    assert_eq!((turn.screen, turn.added.len()), (true, 1));
    assert!(panel.added.is_empty(), "they left the composer");
    answer(&mut panel, "A square");
    added(&mut panel, [1, 2, 3, 255]); // a draft for the next question
    let _ = panel.update(Msg::Regenerate);
    assert_eq!(chat(&panel).turns[0].added.len(), 1, "its own picture");
    assert_eq!(panel.added.len(), 1, "the draft stays");
}

#[test]
fn l02_a_message_carries_the_screen_then_the_pictures() {
    let picture = Picture::new(&flat(4000, 2000, [9, 9, 9, 255]), 2048).unwrap();
    let read = ::image::load_from_memory(&picture.bytes).unwrap();
    assert_eq!((read.width(), read.height()), (2048, 1024), "fitted");
    let mut chat = Chat::default();
    let sent = chat
        .ask_with("Which?", b"png", &[Added::Picture(picture.clone())])
        .unwrap();
    let images = &sent.last().unwrap().images;
    assert_eq!(images.len(), 2);
    assert_eq!(
        (&images[0][..], &images[1][..]),
        (&b"png"[..], &picture.bytes[..])
    );
    // Screen off: the pictures alone, and History notes there was one (text only)
    let mut chat = Chat::default();
    let sent = chat
        .ask_with("Which?", &[], &[Added::Picture(picture)])
        .unwrap();
    assert_eq!(sent.last().unwrap().images.len(), 1);
    assert!(chat.saved().turns[0].screen);
}

/// L-02: files held over the chat show the drop zone; the browser hand-off
/// carries no pictures, so it offers none.
#[test]
fn l02_held_files_show_the_drop_zone_and_the_browser_takes_none() {
    let texts =
        |p: &AiChat| crate::shared::kit::testing::shot::texts(p.view(at(SCREEN), SCREEN, false));
    let mut panel = api_chat();
    let plus = Icon::Plus.glyph().to_string();
    let pluses = |t: &[String]| t.iter().filter(|t| **t == plus).count();
    assert_eq!(
        pluses(&texts(&panel)),
        2,
        "New chat and Add pictures or files"
    );
    let _ = panel.update(Msg::FileHovered("tool.exe".into()));
    assert!(panel.held_files.is_empty(), "no picture and no text");
    let _ = panel.update(Msg::FileHovered("notes.txt".into()));
    let t = texts(&panel);
    assert!(t.iter().any(|t| t == "Drop to add 1 file"), "{t:?}");
    assert!(t.iter().any(|t| t == "notes"), "its name: {t:?}");
    let _ = panel.update(Msg::FilesLeft);
    for name in ["a.PNG", "b.jpg", "c.webp"] {
        let _ = panel.update(Msg::FileHovered(name.into()));
    }
    let t = texts(&panel);
    assert!(t.iter().any(|t| t == "Drop to add 3 pictures"), "{t:?}");
    let _ = panel.update(Msg::FilesLeft);
    assert!(!texts(&panel).iter().any(|t| t.starts_with("Drop to add")));

    let mut panel = panel_in(State::ask(Chat::default()));
    let _ = panel.update(Msg::Ready(Ok(Arc::new(ask::tests::browser_setup()))));
    assert_eq!(pluses(&texts(&panel)), 1, "New chat only");
    added(&mut panel, [0, 0, 0, 255]);
    let _ = panel.update(Msg::FileHovered("a.png".into()));
    assert!(panel.added.is_empty() && panel.held_files.is_empty());
}

fn song() -> Added {
    Added::Sound(crate::features::ask_ai::ask::Sound {
        name: "Song.mp3".into(),
        format: "mp3",
        bytes: b"ID3".to_vec().into(),
    })
}

/// An AI that can't read what was added (owner, 2026-12-30): said calmly, no error card; one press
/// asks again without it. Any other refusal keeps its card.
#[test]
fn an_ai_that_cannot_listen_is_told_calmly_and_the_way_on_works() {
    let texts =
        |p: &AiChat| crate::shared::kit::testing::shot::texts(p.view(at(SCREEN), SCREEN, false));
    let has = |t: &[String], want: &str| t.iter().any(|t| t.contains(want));
    let mut p = api_chat();
    let _ = p.update(Msg::Added(0, Ok(vec![song()])));
    ask(&mut p, "Who sings?");
    let why = "No endpoints found that support input audio";
    let _ = p.update(Msg::Answered(Err(ask_ai::AiError::Rejected(
        404,
        why.into(),
    ))));
    let t = texts(&p);
    assert!(
        has(&t, "can’t listen to Song.mp3") && has(&t, "Go on without"),
        "{t:?}"
    );
    assert!(!has(&t, "endpoints") && !has(&t, "Retry"), "{t:?}");
    let _ = p.update(Msg::WithoutFiles);
    let turn = chat(&p).turns.last().unwrap();
    assert!(turn.added.is_empty() && turn.question == "Who sings?");
    assert_eq!(chat(&p).status, Status::Streaming);
    // the pictures, the screen's too
    let why = "this model does not support image input";
    let _ = p.update(Msg::Answered(Err(ask_ai::AiError::Rejected(
        400,
        why.into(),
    ))));
    assert!(has(&texts(&p), "can’t see pictures"));
    let _ = p.update(Msg::WithoutFiles);
    assert_eq!(p.include(), Some(false));
    assert!(chat(&p).turns.last().unwrap().image.is_none());
    // something else went wrong: the error card, whatever was added
    let gone = "This model is no longer available";
    let _ = p.update(Msg::Answered(Err(ask_ai::AiError::Rejected(
        404,
        gone.into(),
    ))));
    assert_eq!(p.unread(), None);
}

/// A GIF goes as a few of its moments in one picture, one that stands still as it is.
#[test]
fn a_gif_goes_as_its_moments() {
    use ::image::codecs::gif::GifEncoder;
    let dir = crate::shared::paths::test_dir("chat-gif");
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, greys: &[u8]| {
        let path = dir.join(name);
        let mut gif = GifEncoder::new(std::fs::File::create(&path).unwrap());
        for grey in greys {
            let frame =
                ::image::RgbaImage::from_pixel(8, 6, ::image::Rgba([*grey, *grey, *grey, 255]));
            gif.encode_frame(::image::Frame::new(frame)).unwrap();
        }
        drop(gif);
        path
    };
    let moving = write("a.gif", &[0, 60, 120, 180, 240]);
    let sheet = crate::shared::picture::gif_moments(&moving)
        .unwrap()
        .unwrap();
    assert_eq!((sheet.width, sheet.height), (16, 12));
    let grey = |x: usize, y: usize| sheet.rgba[(y * 16 + x) * 4];
    let moments = [grey(2, 2), grey(12, 2), grey(2, 9), grey(12, 9)];
    assert!(moments.windows(2).all(|m| m[0] < m[1]), "{moments:?}");
    // (one whose frames are bigger than it says it is: they are not unpacked)
    let mut bytes = std::fs::read(&moving).unwrap();
    bytes[6..10].copy_from_slice(&[1, 0, 1, 0]);
    let bomb = dir.join("c.gif");
    std::fs::write(&bomb, bytes).unwrap();
    assert!(!matches!(
        crate::shared::picture::gif_moments(&bomb),
        Ok(Some(_))
    ));
    let still = write("b.gif", &[90]);
    assert!(
        crate::shared::picture::gif_moments(&still)
            .unwrap()
            .is_none()
    );
    let added = fit_files(&[moving, still], 8, 2048).unwrap();
    let moments: Vec<bool> = added.iter().map(|a| a.picture().unwrap().moments).collect();
    assert_eq!(moments, [true, false]);
    let sent = Chat::default()
        .ask_with("What is it?", &[], &added)
        .unwrap();
    assert!(sent.last().unwrap().text.contains("GIF"));
    let _ = std::fs::remove_dir_all(dir);
}

/// A file goes with its question, its text to the model only; asked again it goes again, and
/// History keeps the question alone.
#[test]
fn a_files_text_goes_to_the_model_and_not_into_the_chat() {
    let dir = crate::shared::paths::test_dir("chat-file");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("notes.txt");
    std::fs::write(&path, "The code is 4711.").unwrap();
    let files = fit_files(&[dir.join("tool.exe"), path], 2, 2048).unwrap();
    let mut chat = Chat::default();
    let sent = chat.ask_with("What is the code?", &[], &files).unwrap();
    let last = sent.last().unwrap();
    assert!(last.text.starts_with("What is the code?") && last.text.contains("4711"));
    assert!(last.images.is_empty());
    chat.delta("4711");
    chat.finish(Ok(()));
    let again = chat.ask("Sure?", &[]).unwrap();
    assert!(again.iter().any(|m| m.text.contains("The code is 4711.")));
    let saved = chat.saved();
    assert_eq!(saved.turns[0].question, "What is the code?");
    assert!(!saved.turns[0].screen, "no screenshot went");
    let _ = std::fs::remove_dir_all(dir);
}

/// A page can title itself after another site: the chip's tooltip still names
/// the host the link goes to, and hidden direction characters are dropped.
#[test]
fn a_source_titled_like_another_site_still_shows_its_host() {
    use crate::shared::kit::tooltip::TIPS;
    let mut panel = api_chat();
    ask(&mut panel, "Is my bank open?");
    let hit = crate::features::ask_ai::web::Hit {
        title: "yourbank.com\u{202E}\u{0007}".into(),
        url: "https://evil.example/login".into(),
        snippet: String::new(),
    };
    let _ = panel.update(Msg::Web(crate::features::ask_ai::web::Web::Sources(vec![
        hit,
    ])));
    answer(&mut panel, "Yes.");
    TIPS.with(|t| t.borrow_mut().clear());
    let texts = crate::shared::kit::testing::shot::texts(panel.view(at(SCREEN), SCREEN, false));
    assert!(texts.iter().any(|t| t == "yourbank.com"), "{texts:?}");
    TIPS.with(|t| assert!(t.borrow().iter().any(|t| t == "evil.example")));
}

/// L-02: only as many files are opened as there are places for, however many are
/// pasted or dropped (a drop sends one event a file).
#[test]
fn l02_no_more_files_are_opened_than_the_free_places() {
    let dir = crate::shared::paths::test_dir("chat-picture-count");
    std::fs::create_dir_all(&dir).unwrap();
    let real = dir.join("a.png");
    crate::shared::picture::write_png(&real, 1, 1, &[0; 4]).unwrap();
    // (the third would fail if it were opened)
    let files = [real.clone(), real, dir.join("missing.png")];
    assert_eq!(fit_files(&files, 2, 2048).unwrap().len(), 2);
    let mut panel = api_chat();
    added(&mut panel, [0, 0, 0, 255]);
    for _ in 0..200 {
        let _ = panel.update(Msg::FileDropped("photo.jpg".into()));
    }
    assert_eq!(panel.reading, MAX_ADDED - 1);
    let _ = panel.update(Msg::Added(MAX_ADDED - 1, Ok(Vec::new())));
    assert_eq!(panel.reading, 0);
    let _ = std::fs::remove_dir_all(dir);
}

const TABLE: &str = "| Item | Qty | Total |\n|---|---|---|\n| Desk lamp | 4 | 180.00 |\n\
    | Monitor arm | 2 | 150.00 |\n| =cmd | 10 | 60.00 |\n";

/// The owner's formulas (2026-12-30), one in a sentence, one its fonts can't write.
const MATHS: &str = r"Inline: $x^2 + y^2 = r^2$. The quadratic formula:

$$x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}$$

$$\int_a^b f(x)\,dx = F(b) - F(a)$$

$$\begin{bmatrix} 1 & 2 & 3 \\ 4 & 5 & 6 \end{bmatrix} \begin{bmatrix} x \\ y \\ z \end{bmatrix} = \begin{bmatrix} 14 \\ 32 \end{bmatrix}$$

$$\mu = \frac{1}{N} \sum_{i=1}^{N} x_i$$

- $\$1,020 + \$51 = \mathbf{\$1,071}$ (final total)

$$\text{السعر} = 5 \times 3$$

```python
print(1)
```";

/// The pressed Copy says "Copied" for a moment, and only that one (owner, 2026-12-30: the note was
/// at the chat's end, out of sight).
#[test]
fn a_pressed_copy_says_copied_and_only_that_one() {
    let mut p = api_chat();
    ask(&mut p, "Two?");
    answer(&mut p, "```sh\nls\n```\n\n```sh\npwd\n```\n");
    let said = |p: &AiChat, what: &str| {
        let t = crate::shared::kit::testing::shot::texts(p.view(at(SCREEN), SCREEN, false));
        t.iter().filter(|t| *t == what).count()
    };
    assert_eq!((said(&p, "Copy"), said(&p, "Copied")), (2, 0));
    let first = Copied::Act(crate::shared::kit::markdown::Act::Copy("ls".into()));
    let _ = p.update(Msg::Copied(first.clone(), true));
    assert_eq!((said(&p, "Copy"), said(&p, "Copied")), (1, 1));
    // another one is pressed before the first one's moment is over
    let _ = p.update(Msg::Copied(Copied::Turn(0, true), true));
    let _ = p.update(Msg::Copied(first, false));
    assert_eq!(p.copied, Some(Copied::Turn(0, true)));
    let _ = p.update(Msg::Copied(Copied::Turn(0, true), false));
    assert_eq!((p.copied.clone(), said(&p, "Copy")), (None, 2));
}

/// The owner's (2026-12-30): its first column had no width at all, its last was cut off.
const LONG_TABLE: &str = "| File name | Version | What it means | Recommended action |\n|---|---|---|---|\n\
    | OpenCircle-1.2.0-dev2-portable.exe | Dev Build 2 | An older test version of the software. | Safe to delete (outdated). |\n\
    | OpenCircle-1.2.0-dev5-portable.exe | Dev Build 5 | The newest test version in this folder (contains the latest bug fixes). | Keep and use this one if you want to run the program. |\n";
const ARABIC_TABLE: &str = "| الإصدار | ما يعنيه | الإجراء المقترح |\n|---|---|---|\n\
    | 2 | إصدار تجريبي قديم من البرنامج | يمكن حذفه بأمان لأنه لم يعد محدّثًا |\n\
    | 5 | أحدث إصدار تجريبي في هذا المجلد | احتفظ به واستخدمه لتشغيل البرنامج |\n";
const MANY_COLUMNS: &str = "| Printer | Price | Colour | Speed | Paper | Wireless | Warranty | Weight |\n|---|---|---|---|---|---|---|---|\n\
    | Office Laser | 180 | Monochrome | 30 pages | Automatic | Included | 24 months | 9.5 kg |\n\
    | Home Inkjet | 95 | Photographic | 12 pages | Manual | Included | 12 months | 5.1 kg |\n";

/// Every cell of a table is inside the answer, and none has a column with no width.
#[test]
fn a_long_table_shows_all_of_it() {
    for (table, width) in [
        (LONG_TABLE, 504.0),
        (LONG_TABLE, 420.0),
        (ARABIC_TABLE, 504.0),
    ] {
        let mut p = api_chat();
        ask(&mut p, "Sum this");
        answer(&mut p, table);
        let size = Size::new(width, 900.0);
        let bad = crate::shared::kit::testing::shot::unreadable(
            || p.view(Rectangle::with_size(size), SCREEN, false),
            size,
        );
        assert!(bad.is_empty(), "{width}: {bad:#?}");
    }
}

/// R-22: a table in an answer has "Open in Excel" and "Copy table" once the
/// answer is whole; "Table to Excel" sends the picture only when pressed, and
/// the browser hand-off doesn't offer it.
#[test]
fn r22_a_table_can_be_opened_or_copied() {
    let texts =
        |p: &AiChat| crate::shared::kit::testing::shot::texts(p.view(at(SCREEN), SCREEN, false));
    let mut panel = api_chat();
    assert!(texts(&panel).iter().any(|t| t == "Table to Excel"));
    let _ = panel.update(Msg::IncludeScreen);
    assert!(chat(&panel).turns.is_empty(), "nothing by itself");
    let card = PRESETS
        .iter()
        .position(|p| p.label == S::pre_table)
        .unwrap();
    let _ = panel.update(Msg::Preset(card));
    assert_eq!(panel.include(), Some(true));
    assert!(chat(&panel).turns[0].screen && panel.sheet_next);
    let _ = panel.update(Msg::Delta(TABLE.into()));
    assert!(
        !texts(&panel).iter().any(|t| t == "Open in Excel"),
        "still coming"
    );
    let _ = panel.update(Msg::Answered(Ok(())));
    assert!(!panel.sheet_next, "used once");
    let t = texts(&panel);
    for want in ["Desk lamp", "180.00", "Open in Excel", "Copy table"] {
        assert!(t.iter().any(|t| t == want), "{want}: {t:?}");
    }
    assert_eq!(panel.tables[0][0][3], ["=cmd", "10", "60.00"]);
    // a typed question later never opens a sheet by itself
    ask(&mut panel, "And the total?");
    assert!(!panel.sheet_next);

    let mut panel = panel_in(State::ask(Chat::default()));
    let _ = panel.update(Msg::Ready(Ok(Arc::new(ask::tests::browser_setup()))));
    assert!(!texts(&panel).iter().any(|t| t == "Table to Excel"));
}

/// The logo (and the model button) open the settings drawer, and close it.
#[test]
fn the_drawer_shows_the_chat_settings() {
    let mut panel = api_chat();
    let _ = panel.update(Msg::Card(Event::Menu));
    assert!(panel.drawer);
    let texts = crate::shared::kit::testing::shot::texts(panel.view(at(SCREEN), SCREEN, false));
    for want in [
        "Workspace",
        "AI chat stays open",
        "After a follow-up",
        "Always",
        "Open AI & model settings →",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    let _ = panel.update(Msg::Card(Event::Menu));
    assert!(!panel.drawer, "the logo again closes it");
}

/// History takes the card's place: search, rows by day with their questions,
/// delete on the row under the cursor, a star at once, the no-match line.
#[test]
fn history_rows_show_day_time_and_questions_and_filter() {
    let now = chats::now();
    let entry = |id: &str, title: &str, ago: u64, questions| chats::Entry {
        id: id.into(),
        title: title.into(),
        updated: now - ago,
        star: false,
        questions,
    };
    let mut panel = api_chat();
    let _ = panel.update(Msg::History);
    let _ = panel.update(Msg::Listed(vec![
        entry("1-0", "Which item costs the most?", 0, 2),
        entry("2-0", "Extract table", 40 * 86_400, 1),
    ]));
    let texts =
        |p: &AiChat| crate::shared::kit::testing::shot::texts(p.view(at(SCREEN), SCREEN, false));
    let t = texts(&panel);
    for want in [
        "Search your chats",
        "Today",
        "Which item costs the most?",
        "Older",
        "Kept on this PC, text only",
        "Clear all",
    ] {
        assert!(t.iter().any(|t| t == want), "{want}: {t:?}");
    }
    assert!(t.iter().any(|t| t.ends_with(", 2 questions")), "{t:?}");
    assert!(t.iter().any(|t| t.ends_with(", 1 question")), "{t:?}");
    let trash = Icon::Trash.glyph().to_string();
    assert!(!t.contains(&trash), "no delete until a row is pointed at");
    let _ = panel.update(Msg::HoverRow(Some("2-0".into())));
    assert_eq!(texts(&panel).iter().filter(|t| **t == trash).count(), 1);
    let _ = panel.update(Msg::Star("2-0".into(), true));
    assert!(panel.listed[1].star, "starred at once");
    let _ = panel.update(Msg::Find("zzz".into()));
    assert_eq!(panel.find, "zzz");
    let _ = panel.update(Msg::Listed(Vec::new()));
    let t = texts(&panel);
    assert!(t.iter().any(|t| t == "No matching conversations"), "{t:?}");
    let _ = panel.update(Msg::History);
    assert!(!panel.history, "History again: back to the chat");
}

#[test]
fn history_groups_chats_by_local_day() {
    use view::Group;
    let day = 24 * 3600;
    let now = 100 * day + 3600; // 01:00 on a Saturday (UTC)
    let at = |then, offset| view::when(then, now, offset);
    assert_eq!(at(now - 60, 0), (Group::Today, "00:59".into()));
    assert_eq!(at(now - 2 * 3600, 0), (Group::Yesterday, "23:00".into()));
    // the same moment is still today two hours east of Greenwich
    assert_eq!(at(now - 2 * 3600, 2 * 3600), (Group::Today, "01:00".into()));
    assert_eq!(at(now - 3 * day, 0), (Group::Week, "Wednesday".into()));
    let old = now - 30 * day;
    assert_eq!(at(old, 0), (Group::Older, crate::shared::log::date(old)));
    assert_eq!(view::utc_offset("03-00-00", 100 * day), 3 * 3600);
    assert_eq!(view::utc_offset("22-00-00", 100 * day + 3600), -3 * 3600);
    assert_eq!(
        view::utc_offset("01-00-00", 100 * day + 13 * 3600),
        12 * 3600
    );
}

#[test]
fn safety_classifier_models_are_flagged() {
    for m in [
        "meta-llama/llama-guard-4-12b",
        "openai/gpt-oss-safeguard-20b",
        "omni-moderation-latest",
        "ShieldGemma-Safety",
    ] {
        assert!(super::classifier(m), "{m}");
    }
    for m in ["gpt-4o-mini", "claude-sonnet-5-5", "llama3.2-vision"] {
        assert!(!super::classifier(m), "{m}");
    }
}

/// The picker lists Settings' providers by name (the browser first, no Custom
/// server), and a pick writes what Settings' list writes.
#[test]
fn the_picker_follows_settings_list() {
    use crate::features::ask_ai::providers::{ANTHROPIC, CUSTOM, PRESETS};
    assert_eq!(PICKS.len(), PRESETS.len()); // + the browser, - Custom server
    assert_eq!(PICKS[0].to_string(), "Browser (Google AI Mode)");
    assert!(PICKS.iter().all(|p| p.to_string() != CUSTOM.name));
    let mut cfg = config::AiConfig::default();
    assert_eq!(picked(&cfg), Some(PICKS[0]));
    let router = *PICKS
        .iter()
        .find(|p| p.to_string() == "OpenRouter")
        .unwrap();
    super::apply_pick(&mut cfg, router);
    assert_eq!(cfg.provider, Provider::OpenaiCompatible);
    assert_eq!(cfg.base_url, "https://openrouter.ai/api/v1");
    assert_eq!(picked(&cfg), Some(router));
    // its own key: the one stored for OpenRouter, never another provider's
    assert_eq!(
        crate::features::ask_ai::providers::key_of(&cfg).map(|k| k.entry()),
        Some("ai-key-openrouter".into())
    );
    let anthropic = *PICKS
        .iter()
        .find(|p| p.to_string() == ANTHROPIC.name)
        .unwrap();
    super::apply_pick(&mut cfg, anthropic);
    assert_eq!(cfg.provider, Provider::Anthropic);
    assert_eq!(
        cfg.model, ANTHROPIC.model,
        "a preset's model follows the pick"
    );
    cfg.model = "my-own-model".into();
    super::apply_pick(&mut cfg, router);
    assert_eq!(cfg.model, "my-own-model", "a typed model stays");
    cfg.base_url = "http://my-own:9/v1".into();
    assert_eq!(
        picked(&cfg).map(|p| p.to_string()),
        Some(CUSTOM.name.into())
    );
}

/// An answered chat is saved, text only: the database holds no image bytes,
/// and Keep chat history off writes nothing at all.
#[test]
fn answered_chats_are_saved_as_text_only_and_off_writes_nothing() {
    let dir = std::env::temp_dir().join(format!("oc-panel-keep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let db = dir.join("opencircle.db");
    let mut panel = api_chat();
    ask(&mut panel, "What is this?");
    let _ = panel.update(Msg::Delta("A cat".into()));
    let State::Ask { chat, .. } = &mut panel.state else {
        unreachable!()
    };
    chat.finish(Ok(()));
    assert!(chat.turns[0].image.is_some(), "the picture went with it");
    drop(super::keep_in(Some(db.clone()), false, chat));
    assert!(!dir.exists(), "off: nothing written");
    drop(super::keep_in(Some(db.clone()), true, chat));
    // up to 10 s: a loaded Windows CI runner took over 2 s
    let saved = (0..1000)
        .find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            chats::list(&db, "").into_iter().next()
        })
        .expect("saved on its thread");
    assert_eq!(saved.title, "What is this?");
    assert_eq!(saved.questions, 1);
    let back = chats::load(&db, &saved.id).unwrap();
    assert_eq!(back.crop, Some((240, 120)), "the crop's size, as text");
    assert!(back.turns[0].screen && back.turns[0].answer == "A cat");
    let mut bytes = std::fs::read(&db).unwrap();
    bytes.extend(std::fs::read(db.with_extension("db-wal")).unwrap_or_default());
    assert!(
        !bytes.windows(3).any(|w| w == b"png"),
        "no image bytes on disk"
    );
    // opened again: the marker stays, the picture is gone
    let restored = Chat::from_saved(back);
    assert!(restored.turns[0].screen && restored.turns[0].shot.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// #127: Ctrl+= / Ctrl+- / Ctrl+0 step the chat's zoom (80-160 %), its text
/// drawn at that size; a step past either end stays there.
#[test]
fn the_zoom_keys_step_the_chat_text() {
    use crate::shared::kit::testing::shot::{self, Clip, Focus};
    assert_eq!(zoomed(100, Zoom::In), 110);
    assert_eq!((zoomed(160, Zoom::In), zoomed(80, Zoom::Out)), (160, 80));
    assert_eq!(
        (zoomed(125, Zoom::Out), zoomed(140, Zoom::Reset)),
        (110, 100)
    );
    let mut panel = api_chat();
    ask(&mut panel, "What is this?");
    answer(&mut panel, "Some words of an answer.");
    let press = |panel: &AiChat, key: char| {
        let (msgs, _) = shot::feed(
            panel.view(at(SCREEN), SCREEN, false),
            SCREEN,
            Focus::Nothing,
            &shot::chord(key),
            &mut Clip::default(),
        );
        msgs.into_iter()
            .filter(|m| matches!(m, Msg::Zoom(_)))
            .collect::<Vec<_>>()
    };
    let before = shot::render(panel.view(at(SCREEN), SCREEN, false), 1000, 700);
    for (key, zoom) in [('=', 110), ('+', 125), ('-', 110), ('0', 100), ('-', 90)] {
        let msgs = press(&panel, key);
        assert_eq!(msgs.len(), 1, "{key}");
        for m in msgs {
            let _ = panel.update(m);
        }
        assert_eq!(panel.zoom, zoom, "after {key}");
    }
    assert!(press(&panel, 'x').is_empty(), "other keys pass by");
    assert_ne!(
        before,
        shot::render(panel.view(at(SCREEN), SCREEN, false), 1000, 700)
    );
}

/// The user's own message: the Copy under it asks for that question's text.
#[test]
fn the_copy_under_the_user_s_message_copies_it() {
    use crate::shared::kit::testing::shot;
    let mut panel = panel_in(State::ask(Chat::default()));
    let setup = ask::tests::local_setup("http://127.0.0.1:1".into());
    let _ = panel.update(Msg::Ready(Ok(Arc::new(setup))));
    let State::Ask { chat, .. } = &mut panel.state else {
        unreachable!()
    };
    chat.ask("who is this?", &[]);
    let _ = panel.update(Msg::HoverTurn(Some(0)));
    let texts = shot::texts_at(panel.view(at(SCREEN), SCREEN, false), SCREEN);
    let glyph = Icon::Copy.glyph().to_string();
    let copy = texts.iter().find(|(_, t)| *t == glyph).expect("a Copy");
    let msgs = shot::click(
        panel.view(at(SCREEN), SCREEN, false),
        SCREEN,
        copy.0.center(),
    );
    assert!(
        msgs.iter().any(|m| matches!(m, Msg::CopyTurn(0, false))),
        "{msgs:?}"
    );
}

/// W57: the card shows when the user asks to search or the model says it
/// can't, in English and Arabic; its "Search the web" asks that question again.
#[test]
fn search_card_offers_the_web_on_either_trigger_and_asks_again() {
    use crate::features::ask_ai::ask::wants_web;
    assert!(wants_web("now search for Amer", "Sure."));
    assert!(wants_web("What is the latest news?", ""));
    assert!(wants_web("ابحث عن عامر", "حسنا"));
    assert!(wants_web("ما آخر الأخبار؟", ""));
    assert!(wants_web("Who won?", "I can\u{2019}t browse the internet."));
    assert!(wants_web("من فاز؟", "لا يمكنني البحث في الإنترنت."));
    assert!(!wants_web("Explain research methods", "Here you go."));

    let mut panel = api_chat();
    ask(&mut panel, "now search for Amer");
    let _ = panel.update(Msg::Delta("I cannot search the web.".into()));
    let _ = panel.update(Msg::Answered(Ok(())));
    let texts = crate::shared::kit::testing::shot::texts(panel.view(at(SCREEN), SCREEN, false));
    let on = crate::t!(chat_web_on);
    assert_eq!(texts.iter().filter(|t| *t == on).count(), 1, "{texts:?}");
    let _ = panel.update(Msg::WebAgain);
    assert_eq!(chat(&panel).turns.len(), 1);
    assert_eq!(chat(&panel).turns[0].question, "now search for Amer");
    assert_eq!(chat(&panel).status, Status::Streaming);
    assert!(!panel.web_now, "the one-off flag is used up by that send");
    // Not now hides the card for this turn
    let _ = panel.update(Msg::Answered(Ok(())));
    let _ = panel.update(Msg::WebSearch(false));
    let texts = crate::shared::kit::testing::shot::texts(panel.view(at(SCREEN), SCREEN, false));
    assert!(!texts.iter().any(|t| t == on), "{texts:?}");
}

/// P4 item 6: an update that changes no answer (a keystroke, a hover) makes nothing readable
/// again; a streamed delta does it for that turn only.
#[test]
fn p4_6_only_new_or_changed_turns_are_made_readable() {
    let mut panel = api_chat();
    for (q, a) in [("One?", "**1** $x$"), ("Two?", "2")] {
        ask(&mut panel, q);
        let _ = panel.update(Msg::Delta(a.into()));
        let _ = panel.update(Msg::Answered(Ok(())));
    }
    ask(&mut panel, "Three?");
    let calls = || ask_ai::math::CALLS.with(|c| c.get());
    let before = calls();
    for k in ["a", "b", "c"] {
        let _ = panel.update(typed(k));
    }
    assert_eq!(calls(), before, "typing re-read no answer");
    let _ = panel.update(Msg::Delta("3".into()));
    assert_eq!(
        calls(),
        before + 1,
        "a delta re-reads the streaming turn only"
    );
    let sizes = parsed(&panel);
    assert!(sizes[0] > 0 && sizes[1] == 1 && sizes[2] == 1, "{sizes:?}");
}
