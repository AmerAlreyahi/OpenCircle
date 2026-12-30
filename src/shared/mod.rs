//! What every feature uses and no feature owns: the UI kit and its tokens, the OS
//! layer, config, the app language, storage, updates, setup and the small
//! services (log, paths, secrets, network). Never imports a feature or the app
//! shell (`arch_tests::shared_never_imports_features_or_app`).
/// The app's name: its main window's too.
pub(crate) const APP: &str = "OpenCircle";

pub(crate) mod app_language;
pub(crate) mod config;
pub(crate) mod diagnostics;
#[cfg(test)]
pub(crate) mod fuzz_kit;
pub(crate) mod history;
pub(crate) mod kit;
pub(crate) mod log;
pub(crate) mod net;
pub(crate) mod notices;
pub(crate) mod on_screen;
pub(crate) mod paths;
pub(crate) mod picture;
pub(crate) mod platform;
pub(crate) mod replace;
pub(crate) mod secrets;
pub(crate) mod setup;
pub(crate) mod store;
pub(crate) mod theme;
pub(crate) mod tips;
pub(crate) mod touch;
pub(crate) mod update;
pub(crate) mod whats_new;
pub(crate) mod widget;
