//! About v2 (design `.claude/artifacts/design/about-v2/`, owner 2026-12-16): the hero (logo, name,
//! tagline, chips, three links, the creator card) over the look's glow. Credits opens
//! docs/NOTICE.md on GitHub (owner, 2026-12-16: no in-app Credits page). A link opens only when it
//! is clicked (the page itself never touches the network: the avatar and the profile are bundled,
//! refreshed at each release by `scripts/refresh-about.sh`).
use crate::shared::app_language::{S, fmt};
use crate::t;
use std::sync::LazyLock;

use iced::widget::image::Handle;
use iced::widget::{Space, column, container, image};
use iced::{Center, Element, Fill};
use serde::Deserialize;

use super::super::state::{Message, State};
use crate::dir_row;
use crate::shared::kit::button::{Kind, button};
use crate::shared::kit::card::pill as pill_card;
use crate::shared::kit::chip::{avatar_ring, pill};
use crate::shared::kit::dir;
use crate::shared::kit::divider::vertical;
use crate::shared::kit::icon::{Icon, icon};
use crate::shared::kit::logo::logo;
use crate::shared::kit::logo::try_decode;
use crate::shared::kit::text::{accent, sub, text};
use crate::shared::kit::themes::c;
use crate::shared::kit::tokens::settings::{ABOUT_LOGO, ABOUT_TOP, ABOUT_W, CONTENT_PAD};
use crate::shared::kit::tokens::{Role, size};

pub const PROJECT: &str = "https://github.com/AmerAlreyahi/OpenCircle";
pub const LICENSE: &str = "https://github.com/AmerAlreyahi/OpenCircle/blob/main/LICENSE.md";
pub const NOTICE: &str = "https://github.com/AmerAlreyahi/OpenCircle/blob/main/docs/NOTICE.md";
pub const PROFILE_URL: &str = "https://github.com/AmerAlreyahi";

/// The links' gap, between two chips, a link's words and icon, and the creator card's parts.
const LINK_GAP: f32 = 36.0;
const BUTTON_GAP: f32 = 8.0;
const DIVIDER_H: f32 = 36.0;
const AVATAR_SIDE: f32 = 44.0;
const TILE_GAP: f32 = 16.0;
/// Between the creator's name and the line under it.
const NAME_GAP: f32 = 2.0;
/// The hero's gaps (the design's): under the logo, the name, the tagline, the chips, the links.
const AFTER_LOGO: f32 = 22.0;
const AFTER_NAME: f32 = 6.0;
const AFTER_TAG: f32 = 20.0;
const AFTER_CHIPS: f32 = 28.0;
const AFTER_LINKS: f32 = 36.0;

/// The build's short commit (the build stamp, `build.rs`); a fixed one in tests, so the golden
/// images do not change with each commit.
pub fn build() -> &'static str {
    match cfg!(test) {
        true => "a1b2c3d",
        false => env!("OPENCIRCLE_BUILD"),
    }
}

/// The developer card's data: assets/about/profile.toml.
#[derive(Debug, Deserialize)]
pub struct Profile {
    pub name: String,
    pub bio: String,
}

pub fn profile() -> &'static Profile {
    static PROFILE: LazyLock<Profile> = LazyLock::new(|| {
        toml::from_str(include_str!("../../../../assets/about/profile.toml")).unwrap_or_else(|e| {
            crate::log!("[opencircle] about: profile.toml unreadable: {e}");
            Profile {
                name: "Amer Alreyahi".into(),
                bio: "AI & PPM Solution Architect".into(),
            }
        })
    });
    &PROFILE
}

/// Center-crop to a square and apply a smooth circular alpha mask so the
/// avatar draws round even on renderers that ignore image::border_radius.
fn mask_circle(w: u32, h: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    let side = w.min(h);
    if side == 0 {
        return (w, h, rgba.to_vec());
    }
    let ox = (w - side) / 2;
    let oy = (h - side) / 2;
    let half = (side as f32) * 0.5;
    let mut out = vec![0u8; (side as usize) * (side as usize) * 4];
    for y in 0..side {
        let dy = (y as f32) + 0.5 - half;
        for x in 0..side {
            let dx = (x as f32) + 0.5 - half;
            let dist = (dx * dx + dy * dy).sqrt();
            let cov = (half - dist).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let si = (((y + oy) as usize) * (w as usize) + ((x + ox) as usize)) * 4;
            let di = ((y as usize) * (side as usize) + (x as usize)) * 4;
            out[di] = rgba[si];
            out[di + 1] = rgba[si + 1];
            out[di + 2] = rgba[si + 2];
            out[di + 3] = ((rgba[si + 3] as f32) * cov).round() as u8;
        }
    }
    (side, side, out)
}

/// The avatar is fetched at release time (scripts/refresh-about.sh), so it is not a trusted
/// asset: sniff the content (GitHub serves JPEG today), never trust the .png name.
fn decode_avatar(bytes: &[u8]) -> Option<Handle> {
    let (w, h, rgba) = if let Some(raw) = try_decode(bytes) {
        raw
    } else {
        let img = ::image::load_from_memory(bytes).ok()?.to_rgba8();
        (img.width(), img.height(), img.into_raw())
    };
    let (sw, sh, round) = mask_circle(w, h, &rgba);
    Some(Handle::from_rgba(sw, sh, round))
}

fn avatar() -> Handle {
    static AVATAR: LazyLock<Handle> = LazyLock::new(|| {
        decode_avatar(include_bytes!("../../../../assets/about/avatar.png")).unwrap_or_else(|| {
            crate::log!("[opencircle] about: the bundled avatar does not decode");
            logo(AVATAR_SIDE as u32)
        })
    });
    AVATAR.clone()
}

/// The look's glow behind the page (`window::page` stacks it under the scroll).
pub fn glow<'a>() -> Element<'a, Message> {
    let (from, to) = crate::shared::theme::accent_of(&crate::shared::config::look());
    crate::shared::kit::glow::glow(from, to)
}

/// A link in the look's accent, its icon in front of its words.
fn link<'a>(glyph: Icon, name: &'a str, url: &str) -> Element<'a, Message> {
    let words = dir_row![
        icon(glyph, size::ICON_LINK).color(c().accent),
        accent(Role::HERO_LINK, name)
    ]
    .spacing(BUTTON_GAP)
    .align_y(Center);
    button(words, Kind::Quiet, Some(Message::OpenLink(url.into())))
}

/// The hero: the logo, the name, the line under it and its chips, the links and the creator
/// (design About v2, owner 2026-12-16).
pub fn view(_: &State) -> Element<'_, Message> {
    // the search finds the hero's words
    let p = profile();
    crate::shared::kit::setting_row::indexed("OpenCircle", t!(ab_what));
    crate::shared::kit::setting_row::indexed(
        if dir::rtl() { t!(ab_dev_name) } else { &p.name },
        &fmt(S::ab_bio, &[&p.bio]),
    );
    let chips = dir_row![
        pill(
            fmt(S::ab_version, &[&env!("CARGO_PKG_VERSION")]),
            false,
            None
        ),
        pill(fmt(S::ab_build, &[&build()]), true, None),
        pill(t!(ab_mit), false, None),
    ]
    .spacing(BUTTON_GAP);
    let links = dir_row![
        link(Icon::Code, t!(ab_src), PROJECT),
        link(Icon::FileText, t!(ab_lic), LICENSE),
        link(Icon::Heart, t!(ab_cred), NOTICE),
    ]
    .spacing(LINK_GAP);
    let column = column![
        Space::new().height(ABOUT_TOP - CONTENT_PAD[0]),
        image(logo(ABOUT_LOGO as u32))
            .width(ABOUT_LOGO)
            .height(ABOUT_LOGO),
        Space::new().height(AFTER_LOGO),
        crate::shared::kit::setting_row::found(
            &["OpenCircle"],
            text(Role::HERO_NAME, "OpenCircle")
        ),
        Space::new().height(AFTER_NAME),
        sub(Role::HERO_TAG, t!(ab_what)).width(Fill).align_x(Center),
        Space::new().height(AFTER_TAG),
        chips,
        Space::new().height(AFTER_CHIPS),
        links,
        Space::new().height(AFTER_LINKS),
        crate::shared::kit::setting_row::found(
            &[if dir::rtl() { t!(ab_dev_name) } else { &p.name }],
            creator()
        ),
    ]
    .align_x(Center);
    container(container(column).max_width(ABOUT_W))
        .center_x(Fill)
        .into()
}

/// The creator: one pill card, the avatar in a thin accent ring, the name over "Creator · @handle",
/// a thin divider and GitHub as an accent link.
fn creator<'a>() -> Element<'a, Message> {
    let p = profile();
    let name = if dir::rtl() { t!(ab_dev_name) } else { &p.name };
    let who = column![
        text(Role::CREATOR_NAME, name),
        sub(Role::PAGE_SUB, t!(ab_role)),
    ]
    .spacing(NAME_GAP)
    .align_x(dir::start());
    let github = button(
        accent(Role::HERO_LINK, t!(ab_github)),
        Kind::Quiet,
        Some(Message::OpenLink(PROFILE_URL.into())),
    );
    pill_card(
        dir_row![
            avatar_ring(avatar(), AVATAR_SIDE),
            who,
            vertical(DIVIDER_H),
            github
        ]
        .spacing(TILE_GAP)
        .align_y(Center),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the Credits link opens: docs/NOTICE.md must hold each row (what, made by, licence).
    const MADE_BY: [(&str, &str, &str); 13] = [
        (
            "Text recognition",
            "PaddleOCR PP-OCRv5, Baidu",
            "Apache-2.0",
        ),
        ("OCR ONNX export", "oar-ocr, GreatV", "Apache-2.0"),
        ("ONNX Runtime", "Microsoft", "MIT"),
        (
            "Local translation",
            "OPUS-MT, Helsinki-NLP; ONNX by Xenova; lighter decoders: OptimaMT",
            "CC BY 4.0 / Apache-2.0",
        ),
        ("iced", "The iced contributors", "MIT"),
        ("tiny-skia", "Yevhenii Reizner", "BSD-3-Clause"),
        ("cosmic-text", "System76", "MIT / Apache-2.0"),
        ("Lucide icons", "Lucide contributors", "ISC"),
        ("Inter font", "Rasmus Andersson", "OFL-1.1"),
        ("Noto Sans Arabic", "Google", "OFL-1.1"),
        ("JetBrains Mono", "JetBrains", "OFL-1.1"),
        ("Screen capture (Windows)", "xcap, nashaofu", "Apache-2.0"),
        (
            "HDR screen capture code",
            "Piik, TNTcraft and Piik contributors",
            "MIT",
        ),
    ];

    /// One preview clip's credit: the clips it covers, its one line (what, who,
    /// licence and the changes made) and its section in docs/NOTICE.md (the
    /// heading's GitHub anchor), which holds the full text and every source link.
    /// It shows only while one of its clips is bundled (owner's source list,
    /// 2026-11-03). English in every language: legal attribution.
    struct Credit {
        clips: &'static [&'static str],
        line: &'static str,
        anchor: &'static str,
    }

    const CLIP_CREDITS: [Credit; 8] = [
        Credit {
            clips: &["circle-1"],
            line: "Succulent photo \u{b7} Jos\u{e9} Gabriel Jara Porras, WordPress Photo Directory \
                   \u{b7} CC0 1.0",
            anchor: "succulent-photograph-circle-1",
        },
        Credit {
            clips: &["circle-2"],
            line: "Lotus photo \u{b7} Shubham Patil, WordPress Photo Directory \u{b7} CC0 1.0",
            anchor: "lotus-photograph-circle-2",
        },
        Credit {
            clips: &["circle-3"],
            line: "Kingfisher photo \u{b7} sebascordero15, WordPress Photo Directory \u{b7} CC0 1.0",
            anchor: "kingfisher-photograph-circle-3",
        },
        Credit {
            clips: &["text"],
            line: "COFFEE photo \u{b7} Tim Mossholder on Unsplash \u{b7} Unsplash License",
            anchor: "coffee-photograph-text",
        },
        Credit {
            clips: &["translate-page"],
            line: "\u{201c}Plante d\u{2019}int\u{e9}rieur\u{201d} \u{b7} Wikipedia contributors; photo \
                   \u{201c}Her, IFA 2018, Berlin\u{201d} \u{a9} Matti Blume \u{b7} CC BY-SA 4.0 \u{b7} \
                   machine-translated and edited; this clip is CC BY-SA 4.0",
            anchor: "wikipedia-translation-translate-page",
        },
        Credit {
            clips: &["translate-2", "translate-3"],
            line: "Game screens \u{b7} original images made for OpenCircle (no real game)",
            anchor: "game-screens-translate-2-translate-3",
        },
        Credit {
            clips: &["ai-chat", "ai-browser"],
            line: "\u{201c}Solar photovoltaic panel prices\u{201d} \u{b7} Our World in Data, IRENA \
                   (2025) and other sources \u{b7} CC BY 4.0 \u{b7} cropped and edited",
            anchor: "solar-photovoltaic-panel-prices-ai-chat-ai-browser",
        },
        Credit {
            clips: &["snip-long"],
            line: "\u{201c}Tourism\u{201d} \u{b7} Bastian Herre and Veronika Samborska, Our World in \
                   Data \u{b7} CC BY 4.0 \u{b7} cropped and edited",
            anchor: "tourism-snip-long",
        },
    ];

    /// The non-affiliation line, verbatim.
    const NOT_AFFILIATED: &str = "OpenCircle is an independent project and is not affiliated \
         with, sponsored by, or endorsed by Google. Google and its product names and logos are \
         trademarks of their respective owners. Depicted third-party services and content are \
         shown for demonstration only.";

    /// The credits caveat, verbatim.
    const CAVEAT: &str = "Credits are for source identification; they do not clear unrelated \
         search-result thumbnails, third-party interfaces or data-provider terms shown in the clips.";

    fn https(url: &str) -> bool {
        url.starts_with("https://") && crate::shared::platform::sys::open::web_host(url).is_some()
    }

    #[test]
    fn profile_parses_and_every_link_is_https() {
        let p = profile();
        assert!(!p.name.is_empty() && !p.bio.is_empty());
        for url in [PROJECT, LICENSE, NOTICE, PROFILE_URL] {
            assert!(https(url), "{url}");
        }
    }

    #[test]
    fn the_avatar_decodes_whatever_format_the_release_fetched() {
        let bundled = include_bytes!("../../../../assets/about/avatar.png");
        assert!(decode_avatar(bundled).is_some(), "the bundled file");
        let mut jpeg = Vec::new();
        ::image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode(&[200u8; 8 * 8 * 3], 8, 8, ::image::ExtendedColorType::Rgb8)
            .unwrap();
        assert!(decode_avatar(&jpeg).is_some(), "a JPEG named avatar.png");
        assert!(decode_avatar(b"not an image at all").is_none());
        assert!(decode_avatar(&bundled[..40]).is_none(), "truncated");
    }

    /// The credits are on GitHub (the Credits link opens docs/NOTICE.md): it holds the MIT line,
    /// every "Made by others" row and the caveat and the Google line verbatim.
    #[test]
    fn notice_md_holds_the_mit_line_the_rows_the_caveat_and_the_google_line() {
        let notice = include_str!("../../../../docs/NOTICE.md").replace("\r\n", "\n");
        let flat = notice.split_whitespace().collect::<Vec<_>>().join(" ");
        let has = |w: &str| flat.contains(&w.split_whitespace().collect::<Vec<_>>().join(" "));
        assert!(has(
            "OpenCircle is MIT licensed. Copyright (c) Amer Alreyahi."
        ));
        assert!(has("## Made by others"));
        for (what, by, licence) in MADE_BY {
            assert!(has(&format!("| {what} | {by} | {licence} |")), "{what}");
        }
        assert!(has(CAVEAT) && has(NOT_AFFILIATED));
        for c in &CLIP_CREDITS {
            assert!(has(c.line), "{}", c.anchor);
        }
    }

    /// GitHub's anchor of a Markdown heading: lower case, letters, digits,
    /// `-` and `_` kept, spaces to `-`, the rest dropped.
    fn anchor(heading: &str) -> String {
        (heading.to_lowercase().chars())
            .filter_map(|c| match c {
                ' ' => Some('-'),
                c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
                _ => None,
            })
            .collect()
    }

    /// Each clip's line links to its own section of docs/NOTICE.md, and that
    /// section keeps the full credit with every source link the page showed
    /// before the one-line credits (planning #177: nothing a licence asks
    /// for is lost).
    #[test]
    fn every_clip_credit_links_to_its_full_section_in_notice() {
        let notice = include_str!("../../../../docs/NOTICE.md").replace("\r\n", "\n");
        let sections: Vec<(String, &str)> = (notice.split("\n### ").skip(1))
            .map(|s| {
                let (head, body) = s.split_once('\n').unwrap();
                (anchor(head), body.split("\n## ").next().unwrap())
            })
            .collect();
        let section = |a: &str| {
            (sections.iter().find(|(h, _)| h == a))
                .unwrap_or_else(|| panic!("no NOTICE heading for #{a}"))
                .1
        };
        let sources: [(&str, &[&str]); 8] = [
            (
                "succulent-photograph-circle-1",
                &[
                    "https://wordpress.org/photos/photo/4569e13887/",
                    "https://creativecommons.org/publicdomain/zero/1.0/",
                ],
            ),
            (
                "lotus-photograph-circle-2",
                &["https://wordpress.org/photos/photo/4766ac73e9/"],
            ),
            (
                "kingfisher-photograph-circle-3",
                &["https://wordpress.org/photos/photo/11669e53a4/"],
            ),
            (
                "coffee-photograph-text",
                &[
                    "https://unsplash.com/photos/a-sign-on-a-brick-wall-that-says-coffee-jozE5L60Aj4",
                    "https://unsplash.com/license",
                    "No endorsement implied",
                ],
            ),
            (
                "wikipedia-translation-translate-page",
                &[
                    "https://fr.wikipedia.org/wiki/Plante_d%27int%C3%A9rieur",
                    "https://fr.wikipedia.org/w/index.php?title=Plante_d%27int%C3%A9rieur&action=history",
                    "https://creativecommons.org/licenses/by-sa/4.0/",
                    "https://fr.wikipedia.org/wiki/Fichier:Her,_IFA_2018,_Berlin_(P1070094).jpg",
                    "https://commons.wikimedia.org/wiki/File:Blomsterf%C3%B6nstret_av_Carl_Larsson_1894.jpg",
                    "https://github.com/AmerAlreyahi/OpenCircle/blob/main/LICENSES/CC-BY-SA-4.0.txt",
                ],
            ),
            ("game-screens-translate-2-translate-3", &["no real game"]),
            (
                "solar-photovoltaic-panel-prices-ai-chat-ai-browser",
                &[
                    "https://ourworldindata.org/grapher/solar-pv-prices",
                    "https://creativecommons.org/licenses/by/4.0/",
                ],
            ),
            (
                "tourism-snip-long",
                &[
                    "https://ourworldindata.org/tourism",
                    "https://ourworldindata.org/grapher/international-tourist-trips",
                    "https://ourworldindata.org/faqs",
                    "https://creativecommons.org/licenses/by/4.0/",
                ],
            ),
        ];
        assert_eq!(sources.len(), CLIP_CREDITS.len());
        for (credit, (a, wants)) in CLIP_CREDITS.iter().zip(sources) {
            assert_eq!(credit.anchor, a);
            let body = section(a).replace('\n', " ");
            for want in wants {
                assert!(body.contains(want), "#{a}: {want}");
            }
            // the clips' names are in the heading the anchor is made of
            assert!(credit.clips.iter().all(|c| a.contains(c)), "#{a}");
        }
        // the non-affiliation line, verbatim, and the caveat
        let flat = notice.replace('\n', " ");
        assert!(flat.contains(NOT_AFFILIATED), "{NOT_AFFILIATED}");
        assert!(flat.contains("do not clear unrelated search-result thumbnails"));
        assert!(section("not-affiliated-with-google").contains("not affiliated"));
    }

    /// A licence that asks for attribution gets it in the line itself: CC BY
    /// and CC BY-SA name the work, its author, the licence and that it was
    /// changed (the link icon opens the rest); the others name theirs.
    #[test]
    fn each_credit_line_names_what_its_licence_asks_for() {
        for c in &CLIP_CREDITS {
            let l = c.line;
            assert!(!l.contains('\n') && !l.contains("  "), "{l}");
            if l.contains("CC BY") {
                assert!(l.contains('\u{201c}'), "a title: {l}");
                assert!(l.contains("edited"), "the changes: {l}");
            }
        }
        let line = |a: &str| CLIP_CREDITS.iter().find(|c| c.anchor == a).unwrap().line;
        let page = line("wikipedia-translation-translate-page");
        for want in [
            "Plante d",
            "Wikipedia contributors",
            "Matti Blume",
            "CC BY-SA 4.0",
        ] {
            assert!(page.contains(want), "{want}: {page}");
        }
        assert!(line("coffee-photograph-text").contains("Unsplash License"));
        let tourism = line("tourism-snip-long");
        assert!(tourism.contains("Bastian Herre") && tourism.contains("Veronika Samborska"));
        assert!(line("solar-photovoltaic-panel-prices-ai-chat-ai-browser").contains("IRENA"));
    }

    /// A-01: the avatar is pre-masked round so its corner pixel draws as the
    /// card background even on the CPU renderer.
    #[test]
    fn a01_avatar_draws_round_with_card_background_corners() {
        use crate::shared::kit::testing::shot;
        use crate::shared::kit::themes::{self, SAPPHIRE};
        // Direct mask check: solid red 60x60 -> corner alpha 0, center alpha 255.
        let mut red = vec![0u8; 60 * 60 * 4];
        for px in red.as_chunks_mut::<4>().0 {
            *px = [220, 30, 30, 255];
        }
        let (w, h, round) = mask_circle(60, 60, &red);
        assert_eq!((w, h), (60, 60));
        assert_eq!(round[3], 0, "top-left corner must be transparent");
        assert_eq!(
            round[((30 * 60 + 30) * 4) + 3],
            255,
            "center must be opaque"
        );

        // Rendered check on the CPU renderer: corner inside card matches card bg.
        themes::set(&SAPPHIRE);
        let img = shot::render::<()>(
            crate::shared::kit::card::card(image(avatar()).width(AVATAR_SIDE).height(AVATAR_SIDE)),
            96,
            96,
        );
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y as usize) * 96 + (x as usize)) * 4;
            [img[i], img[i + 1], img[i + 2], img[i + 3]]
        };
        let bg = px(8, 8);
        let corner = px(17, 17);
        let center = px(40, 40);
        assert_eq!(
            corner, bg,
            "avatar corner should be card background, not square photo"
        );
        assert_ne!(center, bg, "avatar center should show the photo");
    }
}
