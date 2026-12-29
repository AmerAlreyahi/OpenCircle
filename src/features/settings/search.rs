//! Help's search (Ctrl+K, Ctrl+F too, from any page): over the page titles and every row's title and
//! description, in the app's language. The index is read from the pages themselves
//! (`setting_row::harvest`: no second list of words to keep), built once when the
//! search opens, for the pages as they show now and for the rows only a choice
//! reveals (another provider). A hit lists "row title . page"; Enter
//! or a click opens the page and marks the row, or the choice that reveals it.
use super::pages;
use super::state::{CaptureTab, LookTab, Section, State};
use crate::shared::app_language::fold;
use crate::shared::app_language::tr;
use crate::shared::kit::setting_row;

/// The search field's id (it takes the focus on Ctrl+K / Ctrl+F).
pub const FIELD: &str = "settings-search";
/// The most hits listed.
pub const MAX_HITS: usize = 8;
/// The page's scroll area (`operation::snap_to`).
pub const PAGE: &str = "settings-page-scroll";
/// The marked row stays marked this long.
pub const MARK: std::time::Duration = std::time::Duration::from_millis(1500);

/// A page's tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Capture(CaptureTab),
    Look(LookTab),
}

/// One thing the search can find.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The page a hit opens.
    pub section: Section,
    /// The page's title (the breadcrumb).
    pub page: &'static str,
    /// The row's title; the page's own title for a page entry.
    pub title: String,
    pub desc: String,
    /// A page, not a row.
    pub is_page: bool,
    /// The row a hit marks: the row itself, or the choice that reveals it (`None`: a page).
    pub mark: Option<String>,
    /// Where the row is down its page, 0 (first row) to 1 (last): the scroll to it.
    pub at: f32,
    /// The tab the row is on (`None`: any, or the page has none).
    pub tab: Option<Tab>,
}

#[derive(Debug, Default)]
pub struct Search {
    pub query: String,
    index: Vec<Entry>,
    /// The hit Enter opens.
    pub at: usize,
}

impl Search {
    /// The search over what `state`'s pages say now.
    pub fn open(state: &State) -> Search {
        Search {
            index: index(state),
            ..Search::default()
        }
    }

    /// The query's words, folded; a word that folds to nothing (a lone mark) is dropped.
    fn words(&self) -> Vec<String> {
        let words = self.query.split_whitespace().map(fold);
        words.filter(|w| !w.is_empty()).collect()
    }

    /// Every hit for the query: every word of it in the row's title, description or
    /// page; title matches first (the page order within each).
    pub fn all_hits(&self) -> Vec<&Entry> {
        let words = self.words();
        if words.is_empty() {
            return Vec::new();
        }
        let has = |text: &str| {
            let text = fold(text);
            words.iter().all(|w| text.contains(w))
        };
        let mut found: Vec<(u8, &Entry)> = self
            .index
            .iter()
            .filter_map(|e| {
                let rank = if has(&e.title) {
                    0
                } else if has(&e.desc) {
                    1
                } else if has(&format!("{} {} {}", e.page, e.title, e.desc)) {
                    2
                } else {
                    return None;
                };
                Some((rank, e))
            })
            .collect();
        found.sort_by_key(|(rank, _)| *rank);
        found.into_iter().map(|(_, e)| e).collect()
    }

    /// The hits listed (the first `MAX_HITS`).
    pub fn hits(&self) -> Vec<&Entry> {
        self.all_hits().into_iter().take(MAX_HITS).collect()
    }

    /// Up (-1) or down (+1) the list.
    pub fn step(&mut self, by: i32) {
        let last = self.hits().len().saturating_sub(1);
        self.at = (self.at as i32 + by).clamp(0, last as i32) as usize;
    }

    /// The query changed: the first hit is the one Enter opens.
    pub fn typed(&mut self, query: String) {
        self.query = query;
        self.at = 0;
    }

    /// The `i`th hit (`None`: no such hit).
    pub fn hit(&self, i: usize) -> Option<&Entry> {
        self.hits().get(i).copied()
    }
}

/// A keyring that holds nothing: the throwaway states the index reads never touch
/// the user's keys.
struct NoKeys;

impl<K> crate::shared::secrets::KeyStore<K> for NoKeys {
    fn is_set(&self, _: K) -> Result<bool, crate::shared::secrets::SecretsError> {
        Ok(false)
    }
    fn read(
        &self,
        _: K,
    ) -> Result<Option<crate::shared::secrets::Secret>, crate::shared::secrets::SecretsError> {
        Ok(None)
    }
    fn set(
        &self,
        _: K,
        _: &crate::shared::secrets::Secret,
    ) -> Result<(), crate::shared::secrets::SecretsError> {
        Ok(())
    }
    fn delete(&self, _: K) -> Result<(), crate::shared::secrets::SecretsError> {
        Ok(())
    }
}

/// A group of rows with where it sits down its page: `offset` rows before it, `total` rows in all.
struct Group {
    tab: Option<Tab>,
    offset: usize,
    total: usize,
    rows: Rows,
}

/// Capture's rows by where they are: each tab's own (that tab), then the Saving rows every tab
/// shares (no tab: they open on whichever is showing), then the Studio tab's extra Saving rows.
/// A row's place counts the tab's rows and Saving's: Saving is the bottom of the page.
fn capture_groups(state: &State) -> Vec<Group> {
    use pages::capture::{saving, tab};
    let shared = harvest_titles(|| drop(saving(state, CaptureTab::Snip)));
    let extra: Rows = harvest_titles(|| drop(saving(state, CaptureTab::Studio)))
        .into_iter()
        .filter(|r| !shared.contains(r))
        .collect();
    let mut groups = Vec::new();
    for t in CaptureTab::ALL {
        let own = harvest_titles(|| drop(tab(state, t)));
        let more = if t == CaptureTab::Studio {
            extra.len()
        } else {
            0
        };
        if t == CaptureTab::Snip {
            // (the shared Saving rows are listed once, with the first tab's place)
            let total = own.len() + shared.len();
            let offset = own.len();
            groups.push(Group {
                tab: Some(Tab::Capture(t)),
                offset: 0,
                total,
                rows: own,
            });
            groups.push(Group {
                tab: None,
                offset,
                total,
                rows: shared.clone(),
            });
        } else {
            let total = own.len() + shared.len() + more;
            groups.push(Group {
                tab: Some(Tab::Capture(t)),
                offset: 0,
                total,
                rows: own,
            });
        }
    }
    let studio = groups
        .iter()
        .find(|g| g.tab == Some(Tab::Capture(CaptureTab::Studio)));
    let offset = studio.map_or(0, |g| g.rows.len() + shared.len());
    let total = studio.map_or(0, |g| g.total);
    groups.push(Group {
        tab: Some(Tab::Capture(CaptureTab::Studio)),
        offset,
        total,
        rows: extra,
    });
    groups
}

/// A page's rows: title, description.
type Rows = Vec<(String, String)>;

/// The rows (title, description) `build` lays out; a row built without a title has none and is not listed.
fn harvest_titles(build: impl FnOnce()) -> Rows {
    let ((), found) = setting_row::harvest(build);
    found.into_iter().filter(|(t, _)| !t.is_empty()).collect()
}

/// The page entries and the rows of the pages `state` shows, each row marked itself.
pub(super) fn rows(state: &State) -> Vec<Entry> {
    let mut all = Vec::new();
    for page in pages::visible(&state.draft.labs) {
        let name = tr(page.title);
        all.push(Entry {
            section: page.id,
            page: name,
            title: name.to_string(),
            desc: String::new(),
            is_page: true,
            mark: None,
            at: 0.0,
            tab: None,
        });
        // Capture shows one tab at a time: every tab is read, then the Saving section below it
        // (a row found twice is listed once, under the first). A row's `at` is its place down the
        // whole page: the tab's rows, then Saving's.
        let groups: Vec<Group> = match page.id {
            Section::Capture => capture_groups(state),
            Section::Appearance => (LookTab::ALL.iter())
                .map(|&t| {
                    let rows = harvest_titles(|| drop(pages::appearance::tab(state, t)));
                    Group {
                        tab: Some(Tab::Look(t)),
                        offset: 0,
                        total: rows.len(),
                        rows,
                    }
                })
                .collect(),
            _ => {
                let rows = harvest_titles(|| drop((page.view)(state)));
                vec![Group {
                    tab: None,
                    offset: 0,
                    total: rows.len(),
                    rows,
                }]
            }
        };
        for Group {
            tab,
            offset,
            total,
            rows,
        } in groups
        {
            let last = total.saturating_sub(1).max(1) as f32;
            for (i, (title, desc)) in rows.into_iter().enumerate() {
                if all
                    .iter()
                    .any(|e| e.section == page.id && !e.is_page && e.title == title)
                {
                    continue;
                }
                all.push(Entry {
                    section: page.id,
                    page: name,
                    mark: Some(title.clone()),
                    title,
                    desc,
                    is_page: false,
                    at: (offset + i) as f32 / last,
                    tab,
                });
            }
        }
    }
    all
}

/// Every page and every row: as the pages show now, then what only a choice reveals.
fn index(state: &State) -> Vec<Entry> {
    use crate::shared::config::Provider;
    // Building a State applies the language its config derives, which can differ from what the
    // window speaks: every throwaway build puts the window's own language back (W112: search
    // turned the Settings window English) and writes its quick actions' names in it.
    let spoken = crate::shared::app_language::snapshot();
    let keep = || crate::shared::app_language::restore(spoken);
    // (the window's own rows come from the live state: its song token, its update status, its
    // sign-in texts; only the rows a choice reveals come from throwaway states)
    let fresh = |cfg: crate::shared::config::Config| {
        let mut s = State::new(cfg, Vec::new(), None, Box::new(NoKeys));
        keep();
        s.refresh_quick_text();
        s
    };
    let mut all = rows(state);
    let provider_row = {
        let ((), found) = setting_row::harvest(|| drop(pages::rows::provider_row(state)));
        found.into_iter().next().map(|(t, _)| t)
    };
    let variant = |change: &dyn Fn(&mut crate::shared::config::Config)| {
        let mut cfg = state.draft.clone();
        change(&mut cfg);
        fresh(cfg)
    };
    let variants = [
        // another provider: its key and model rows (marking the provider choice)
        (
            variant(&|c| c.ai.provider = Provider::Anthropic),
            provider_row.clone(),
        ),
        (
            variant(&|c| c.ai.provider = Provider::OpenaiCompatible),
            provider_row,
        ),
    ];
    // the state the user is in is back (the throwaway states set the theme and language)
    for (other, parent) in &variants {
        for mut e in rows(other) {
            if all
                .iter()
                .any(|x| x.section == e.section && x.title == e.title && x.is_page == e.is_page)
            {
                continue;
            }
            if !e.is_page {
                e.mark = parent.clone().or(e.mark);
            }
            all.push(e);
        }
    }
    crate::shared::theme::apply(state.draft.theme);
    keep();
    all
}

#[cfg(test)]
impl Search {
    pub(super) fn index_titles(&self) -> Vec<String> {
        self.index.iter().map(|e| e.title.clone()).collect()
    }
}

/// Test support: every row hit of `page`.
#[cfg(test)]
pub(super) fn entries(state: &State, page: super::state::Section) -> Vec<Entry> {
    (index(state).into_iter())
        .filter(|e| e.section == page && !e.is_page)
        .collect()
}
