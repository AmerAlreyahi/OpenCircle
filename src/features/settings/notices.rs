//! What the title bar's bell lists (`kit::notice_panel`): the waiting update, downloads under way, and
//! the files saved since the app started (`shared::notices`).
use iced::widget::container;
use iced::{Element, Fill, Padding};

use super::state::{Message, State};
use crate::shared::app_language::{S, ago, fmt};
use crate::shared::kit::icon::Icon;
use crate::shared::kit::notice_panel::{Notice, Words, panel};
use crate::shared::kit::tokens::settings::GUTTER;
use crate::shared::notices::{self, What};
use crate::shared::update::How;
use crate::t;

/// The waiting update's version.
fn waiting(state: &State) -> Option<&str> {
    state.update_waiting.as_ref().map(|(v, _)| v.as_str())
}

/// How many entries the user has not seen.
pub(super) fn unseen(state: &State) -> usize {
    notices::unseen(waiting(state))
}

/// The panel opened.
pub(super) fn seen(state: &State) {
    notices::seen(waiting(state));
}

fn list(state: &State) -> Vec<Notice<'_, Message>> {
    let mut all = Vec::new();
    if let Some((_, how)) = &state.update_waiting {
        let go = match how {
            How::Restart | How::Setup => t!(g_restart_now),
            How::GetIt => t!(g_get_it),
            How::Store => t!(up_open_store),
        };
        let (title, line) = super::pages::updates_words(state);
        let mut actions = vec![(go, Message::RestartToUpdate)];
        // (the Store gives no notes)
        if *how != How::Store {
            actions.push((t!(g_whats_new), Message::WhatsNew));
        }
        all.push(Notice {
            glyph: Icon::Send,
            title,
            line,
            share: None,
            actions,
            main: true,
        });
    }
    if let Some((name, share)) = state.models.under_way() {
        all.push(Notice {
            glyph: Icon::Translate,
            title: match name {
                Some(name) => fmt(S::no_loading, &[&name]),
                None => t!(no_updating).to_string(),
            },
            line: fmt(S::no_share, &[&((share * 100.0) as u32)]),
            share: Some(share),
            actions: Vec::new(),
            main: false,
        });
    }
    for s in notices::all() {
        let (glyph, title) = match s.what {
            What::Picture => (Icon::Picture, t!(no_picture)),
            What::Video => (Icon::Video, t!(no_video)),
            What::Audio => (Icon::AudioLines, t!(no_audio)),
            What::File => (Icon::FileText, t!(no_file)),
        };
        let folder = s.path.parent().unwrap_or(&s.path);
        let folder = crate::features::circle::short_path(folder);
        all.push(Notice {
            glyph,
            title: title.to_string(),
            line: fmt(S::no_where, &[&folder, &ago(s.at.elapsed().as_secs())]),
            share: None,
            actions: vec![(t!(rec_show_folder), Message::ShowSaved(s.path))],
            main: false,
        });
    }
    all
}

/// The panel under the bell: its top and end edges on the page card's.
pub(super) fn view(state: &State) -> Element<'_, Message> {
    let words = Words {
        title: t!(no_title),
        clear: t!(no_clear),
        none: t!(no_none),
        none_d: t!(no_none_d),
    };
    let clear = (!notices::all().is_empty()).then_some(Message::NoticesClear);
    let most = (state.win_h - 260.0).max(120.0);
    hang(panel(list(state), words, clear, most))
}

/// Where a panel of the title bar's icons stands, the notifications' and the report's.
pub(super) fn hang<'a>(panel: Element<'a, Message>) -> Element<'a, Message> {
    // (the title bar is never mirrored, so the panel hangs at the right in every language)
    let gap = match crate::shared::kit::dir::rtl() {
        true => GUTTER,
        false => crate::shared::kit::scroll::LANE,
    };
    container(panel)
        .width(Fill)
        .align_right(Fill)
        .padding(Padding::ZERO.right(gap))
        .into()
}
