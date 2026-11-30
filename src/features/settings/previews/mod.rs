//! Each feature's preview at the top of its Settings page (`settings-window.js`
//! `featurePreviews`; owner, 2026-10-27: only features that ship today, a Labs
//! one only while its switch is on). One list, `HEROES`; a new preview = one
//! entry here + its clip (owner, 2026-10-28: a real recording, made by the
//! owner; docs/previews.md). The app bundles a still per clip
//! (`assets/previews/stills/<clip>.webp`); "Play preview" downloads the page's
//! 1080p clips once (`online`, owner 2026-11-04), then they play in turn and
//! loop while the page is open (`player`), also at later visits, from disk.
//! No still yet (owner, 2026-10-30): only the heading, no Hide / Show preview
//! and no stage; the still's file appearing shows both.
use crate::shared::app_language::{S, tr};
use crate::t;
use iced::widget::column;
use iced::{Element, Padding};

use super::state::{Message, Section, State, key_labels};
use crate::features::settings::labs::Feature;
use crate::shared::config::{Config, Provider};
use crate::shared::kit::hero::{self, hero};
use crate::shared::platform::hotkey::QuickId;

pub(crate) mod av1;
pub mod online;
pub mod player;

/// Under each preview (`margin-bottom: 12px`).
const BELOW: f32 = 12.0;

pub struct Hero {
    pub page: Section,
    /// Its name in `[appearance].hidden_previews`.
    pub key: &'static str,
    pub title: S,
    pub desc: S,
    /// Shown only while this Labs feature is on.
    pub lab: Option<Feature>,
    /// The feature's shortcut in `config` ("" = not set).
    pub shortcut: fn(&Config) -> &str,
    /// Its clips' names for this config, in play order (all in turn, in a
    /// loop); a name with no still is absent.
    pub clips: fn(&Config) -> &'static [&'static str],
}

/// The AI page: the in-app chat's clip with an AI provider, the browser's
/// without one (it switches with the setting).
fn ai_clips(c: &Config) -> &'static [&'static str] {
    match c.ai.provider {
        Provider::Anthropic | Provider::OpenaiCompatible => &["ai-chat"],
        _ => &["ai-browser"],
    }
}

/// In the design's order.
pub const HEROES: [Hero; 6] = [
    Hero {
        page: Section::Look,
        key: "look",
        title: S::l_hero,
        desc: S::l_hero_desc,
        lab: None,
        shortcut: capture,
        clips: |_| &["circle-1", "circle-2", "circle-3"],
    },
    Hero {
        page: Section::TextReading,
        key: "text_reading",
        title: S::nav_text,
        desc: S::t_hero_desc,
        lab: None,
        shortcut: copy_text,
        clips: |_| &["text"],
    },
    Hero {
        page: Section::Translate,
        key: "translate",
        title: S::nav_translate,
        desc: S::tr_hero_desc,
        lab: None,
        shortcut: translate,
        clips: |_| &["translate-page", "translate-2", "translate-3"],
    },
    Hero {
        page: Section::Ai,
        key: "ai",
        title: S::nav_ai,
        desc: S::ai_hero_desc,
        lab: None,
        shortcut: ask,
        clips: ai_clips,
    },
    Hero {
        page: Section::Capture,
        key: "snip",
        title: S::sn_capture,
        desc: S::s_hero_desc,
        lab: None,
        shortcut: snip,
        clips: |_| &["snip-blur", "snip-comment", "snip-long"],
    },
    Hero {
        page: Section::Song,
        key: "song",
        title: S::lb_song,
        desc: S::lb_song_hero,
        lab: Some(Feature::Song),
        shortcut: song,
        clips: |_| &["song"],
    },
];

fn capture(c: &Config) -> &str {
    &c.shortcut
}

/// The first quick action `id` (`live`: live translate's) has.
fn quick(c: &Config, id: QuickId, live: bool) -> &str {
    (c.quick_actions.iter())
        .find(|q| q.action == id && q.live == live)
        .map_or("", |q| &q.shortcut)
}

fn copy_text(c: &Config) -> &str {
    quick(c, QuickId::CopyText, false)
}

fn translate(c: &Config) -> &str {
    quick(c, QuickId::Translate, false)
}

fn ask(c: &Config) -> &str {
    quick(c, QuickId::AiExplain, false)
}

/// The region snip (the first of the three).
fn snip(c: &Config) -> &str {
    quick(c, QuickId::Snip, false)
}

fn song(c: &Config) -> &str {
    quick(c, QuickId::SongSearch, false)
}

/// The previews on `page` (a Labs one only while its switch is on).
pub fn on(state: &State, page: Section) -> impl Iterator<Item = &'static Hero> {
    let labs = state.draft.labs;
    (HEROES.iter()).filter(move |h| h.page == page && h.lab.is_none_or(|f| labs.has(f)))
}

/// Folded: not opened with "Play preview" this session (C7: the default for every preview).
fn hidden(state: &State, h: &Hero) -> bool {
    !state.opened.contains(&h.key)
}

/// The clips `h` plays now, in play order: those with a still (empty = none,
/// so no preview).
pub fn chosen(h: &Hero, config: &Config) -> Vec<&'static str> {
    chosen_from(h, config, |n| player::still(n).is_some())
}

fn chosen_from(h: &Hero, config: &Config, has: impl Fn(&str) -> bool) -> Vec<&'static str> {
    (h.clips)(config)
        .iter()
        .copied()
        .filter(|n| has(n))
        .collect()
}

/// The page's shown previews that have a clip: (its `hidden_previews` name,
/// its clips).
pub fn clips(
    state: &State,
    page: Section,
) -> impl Iterator<Item = (&'static str, Vec<&'static str>)> {
    (on(state, page).filter(|h| !hidden(state, h)))
        .map(|h| (h.key, chosen(h, &state.draft)))
        .filter(|(_, c)| !c.is_empty())
}

/// The calm line under a stage whose download failed.
pub const FAILED: S = S::c_preview_failed;

/// Settings round 2 (A3+): the page's "See how it works" link: the first preview with a clip, its
/// name and whether it is open now. `None`: the page has no clip (no link).
pub fn opener(state: &State) -> Option<(&'static str, bool)> {
    on(state, state.section)
        .find(|h| {
            state.players.iter().any(|(k, _)| *k == h.key) || !chosen(h, &state.draft).is_empty()
        })
        .map(|h| (h.key, !hidden(state, h)))
}

/// The page's previews, `None` when it has none. `column` (A5+, a wide window): the clip stands in
/// its own column and keeps its "Play preview" row; otherwise a folded preview is only the head's
/// "See how it works" link (A3+), the stage drops in under the head once opened.
pub fn view(state: &State, beside: bool) -> Option<Element<'_, Message>> {
    let heroes: Vec<_> = on(state, state.section)
        .filter(|h| {
            beside
                || !hidden(state, h)
                || (chosen(h, &state.draft).is_empty()
                    && !state.players.iter().any(|(k, _)| *k == h.key))
        })
        .map(|h| {
            let shown = !hidden(state, h);
            let player = (state.players.iter()).find(|(k, _)| *k == h.key);
            let has_clip = player.is_some() || !chosen(h, &state.draft).is_empty();
            let on_disk = player.is_some_and(|(_, p)| p.on_disk());
            // Once on disk, Replay restarts it; while not yet on disk (including under reduced
            // motion where autoplay is off), offer "Play preview".
            let play = match () {
                _ if !has_clip => None,
                _ if state.fetching.contains(&h.key) => Some((t!(c_downloading), None)),
                _ if !shown => Some((t!(c_play_preview), Some(Message::Preview(h.key, true)))),
                _ if !on_disk => Some((t!(c_play_preview), Some(Message::Fetch(h.key)))),
                _ => Some((t!(c_replay), Some(Message::Preview(h.key, true)))),
            };
            hero(hero::Hero {
                title: tr(h.title),
                desc: tr(h.desc),
                lab: h.lab.is_some(),
                keys: key_labels((h.shortcut)(&state.draft)),
                shown,
                toggle: has_clip.then_some(Message::Preview(h.key, !shown)),
                play,
                bigger: has_clip.then_some(Message::PreviewMax(Some(h.key))),
                beside,
                note: state.failed.contains(&h.key).then_some(tr(FAILED)),
                frame: player.and_then(|(_, p)| p.frame().cloned()),
                width: (state.stage.clone(), state.scale, state.win_h),
                pager: player.and_then(|(_, p)| {
                    let (at, n) = p.position();
                    (n > 1).then_some((
                        at,
                        n,
                        Message::Step(h.key, -1),
                        Message::Step(h.key, 1),
                        crate::shared::app_language::fmt(S::c_clip_of, &[&(at + 1), &n]),
                    ))
                }),
                words: hero::Words {
                    eyebrow: t!(c_how_it_works),
                    labs: t!(nav_labs),
                    no_shortcut: t!(c_no_shortcut),
                    previous: t!(c_prev_preview),
                    next: t!(c_next_preview),
                    default_note: t!(c_demo_note),
                    bigger: t!(c_bigger),
                },
            })
        })
        .collect();
    (!heroes.is_empty()).then(|| {
        column(heroes)
            .spacing(BELOW)
            .padding(Padding::ZERO.bottom(BELOW))
            .into()
    })
}

/// Variant A maximised preview panel over the content card when `state.preview_max` is open.
pub fn maximised(state: &State) -> Option<Element<'_, Message>> {
    let key = state.preview_max?;
    let h = on(state, state.section).find(|h| h.key == key)?;
    let player = state.players.iter().find(|(k, _)| *k == h.key);
    let reduced = crate::shared::kit::motion::reduced();
    let on_disk = player.is_some_and(|(_, p)| p.on_disk());
    let playing = !reduced && !state.preview_paused && player.is_some_and(|(_, p)| p.playing());
    let total_secs = player.map_or(0, |(_, p)| p.total_secs());
    // held on the bar: the bar and the time are where the pointer is
    let (elapsed_secs, share) = match state.preview_scrub {
        Some(pm) => (
            (f32::from(pm) / 1000.0 * total_secs as f32).round() as u32,
            f32::from(pm) / 1000.0,
        ),
        None => (
            player.map_or(0, |(_, p)| p.elapsed_secs()),
            player.map_or(0.0, |(_, p)| p.share()),
        ),
    };
    let on_play_pause = if state.fetching.contains(&h.key) {
        None
    } else if !on_disk {
        Some(Message::Fetch(h.key))
    } else {
        Some(Message::PreviewPause)
    };
    Some(hero::maximised(hero::Maximised {
        eyebrow: t!(c_how_it_works),
        title: tr(h.title),
        desc: tr(h.desc),
        frame: player.and_then(|(_, p)| p.frame().cloned()),
        width: (state.stage.clone(), state.scale, state.win_h),
        playing,
        elapsed_secs,
        total_secs,
        share,
        reduced_motion: reduced,
        rm_label: t!(c_rm_still),
        on_play_pause,
        aspect: player.and_then(|(_, p)| p.aspect()),
        on_seek: Some(Message::PreviewSeek),
        on_close: Message::PreviewMax(None),
        pager: player.and_then(|(_, p)| {
            let (at, n) = p.position();
            (n > 1).then_some((
                at,
                n,
                Message::Step(h.key, -1),
                Message::Step(h.key, 1),
                crate::shared::app_language::fmt(S::c_clip_of, &[&(at + 1), &n]),
            ))
        }),
        prev_tip: t!(c_prev_preview),
        next_tip: t!(c_next_preview),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::settings::pages::about::{
        CLIP_CREDITS, NOT_AFFILIATED_CLIP, clip_credits,
    };

    fn hero(key: &str) -> &'static Hero {
        HEROES.iter().find(|h| h.key == key).unwrap()
    }

    /// A fake bundle of stills.
    fn bundle(have: &'static [&'static str]) -> impl Fn(&str) -> bool {
        move |n| have.contains(&n)
    }

    #[test]
    fn a_page_without_files_has_no_clips_and_a_missing_one_is_skipped() {
        let c = Config::default();
        assert!(chosen_from(hero("text_reading"), &c, bundle(&[])).is_empty());
        // Snip with only its long capture bundled: just that one
        let got = chosen_from(hero("snip"), &c, bundle(&["snip-long"]));
        assert_eq!(got, ["snip-long"]);
    }

    /// Every page plays all its clips, in order, in a loop (owner,
    /// 2026-11-04: no more one per opening).
    #[test]
    fn a_page_plays_every_clip_in_order() {
        let c = Config::default();
        let b = bundle(&[
            "circle-3",
            "circle-1",
            "circle-2",
            "snip-long",
            "snip-blur",
            "snip-comment",
        ]);
        let look = chosen_from(hero("look"), &c, &b);
        assert_eq!(look, ["circle-1", "circle-2", "circle-3"]);
        let snip = chosen_from(hero("snip"), &c, &b);
        assert_eq!(snip, ["snip-blur", "snip-comment", "snip-long"]);
    }

    /// AI: the chat clip with a provider, the browser's without.
    #[test]
    fn ai_picks_its_clip_by_provider() {
        let b = bundle(&["ai-chat", "ai-browser"]);
        let mut c = Config::default();
        assert_eq!(chosen_from(hero("ai"), &c, &b), ["ai-browser"]);
        for p in [Provider::Anthropic, Provider::OpenaiCompatible] {
            c.ai.provider = p;
            assert_eq!(chosen_from(hero("ai"), &c, &b), ["ai-chat"]);
        }
    }

    /// What ships: Look, Text, Translate, AI (both providers) and Snip have
    /// clips; Live and Song stay hidden until theirs arrive. Every
    /// clip with a still is pinned for download, and only those.
    #[test]
    fn the_shipped_clips_are_what_the_pages_name() {
        let mut c = Config::default();
        let has = |k, c: &Config| !chosen(hero(k), c).is_empty();
        assert!(has("look", &c) && has("translate", &c) && has("snip", &c));
        assert!(has("ai", &c));
        c.ai.provider = Provider::Anthropic;
        assert!(has("ai", &c));
        assert!(has("text_reading", &c) && !has("song", &c));
        assert_eq!(chosen(hero("snip"), &c).len(), 3);
        assert_eq!(chosen(hero("look"), &c).len(), 3);
        assert_eq!(
            chosen(hero("translate"), &c),
            ["translate-page", "translate-2", "translate-3"]
        );
        let stills: Vec<_> = (online::CLIPS.iter())
            .map(|f| f.name.strip_suffix(".ivf").unwrap())
            .collect();
        for name in &stills {
            assert!(player::still(name).is_some(), "{name} has no still");
        }
        assert_eq!(stills.len(), 12);
        // the web page replaced translate-4 (owner, 2026-11-10): no pin, no still
        assert!(!stills.contains(&"translate-4") && player::still("translate-4").is_none());
        for f in &online::CLIPS {
            assert!(f.size <= 1_800_000, "{} too big for a preview", f.name);
            assert!(f.sha256.len() == 64 && f.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        }
    }

    /// About lists the credits of exactly the bundled clips.
    #[test]
    fn about_credits_follow_the_bundled_clips() {
        assert!(clip_credits(|_| false).is_empty());
        assert_eq!(clip_credits(|_| true).len(), CLIP_CREDITS.len());
        let demo_snips = clip_credits(|c| c == "snip-blur" || c == "snip-comment");
        assert!(demo_snips.is_empty(), "the demo snips need no credit");
        let ai = clip_credits(|c| c == "ai-chat");
        assert!(ai.iter().any(|c| c.line.contains("IRENA (2025)")));
        // the Google line follows the browser clip alone
        assert_eq!(NOT_AFFILIATED_CLIP, "ai-browser");
        assert!(
            ai.iter().all(|c| !c.line.contains("Google")),
            "no Google note"
        );
        // COFFEE: bundled, credited under the Unsplash License
        assert!(player::still("text").is_some());
        assert!(
            CLIP_CREDITS
                .iter()
                .any(|c| c.line.contains("Unsplash License"))
        );
        // what ships: 3 photos, COFFEE, the Wikipedia page, the game screens,
        // OWID solar, OWID tourism (the Google line and the caveat are their own)
        let shipped = clip_credits(|c| player::still(c).is_some());
        assert_eq!(shipped.len(), 8);
        assert!(player::still(NOT_AFFILIATED_CLIP).is_some());
        let page = clip_credits(|c| c == "translate-page");
        assert!(
            page.iter()
                .any(|c| c.line.contains("Plante d") && c.line.contains("CC BY-SA 4.0"))
        );
        let games = clip_credits(|c| c == "translate-3");
        assert!(games.iter().any(|c| c.line.contains("no real game")));
        assert!(games.iter().all(|c| !c.line.contains("YouTube")));
    }
}
