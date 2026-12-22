//! The UI's test harness: headless renders (`shot`), golden images
//! (`golden`) and the kit's gallery sheets (`gallery`).
pub mod golden;
pub mod shot;

mod gallery;

/// Arabic for as long as the guard lives: the app's language and the layout
/// direction (a view and its size are built in it), English again after.
#[must_use]
pub struct Arabic(#[allow(dead_code)] super::dir::Scope);

pub fn arabic() -> Arabic {
    crate::shared::app_language::set(crate::shared::app_language::Lang::Ar);
    Arabic(super::dir::scope(true))
}

impl Drop for Arabic {
    fn drop(&mut self) {
        crate::shared::app_language::set(crate::shared::app_language::Lang::En);
    }
}

/// `check` once in every UI language (the app's language and the layout
/// direction set; English after): what each reports, led by the language (L-01).
pub fn every_language(mut check: impl FnMut() -> Vec<String>) -> Vec<String> {
    use crate::shared::app_language::{self, Lang};
    let mut bad = Vec::new();
    for lang in Lang::ALL {
        app_language::set(lang);
        let _dir = super::dir::scope(lang.rtl());
        bad.extend(check().into_iter().map(|b| format!("{}: {b}", lang.code())));
    }
    app_language::set(Lang::En);
    bad
}
