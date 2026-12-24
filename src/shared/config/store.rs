//! The running app's config: one source of truth, and the one writer of the file.

use std::path::Path;
use std::sync::RwLock;

use toml::{Table, Value};

use super::*;

static CURRENT: RwLock<Option<Config>> = RwLock::new(None);

/// The active look, without cloning the whole config (the screen edge reads it
/// every frame, the widgets on every style).
pub fn look() -> Look {
    look_config().active()
}

/// The Widget size choice, without cloning the whole config (every widget view reads it).
pub fn widget_size() -> WidgetSize {
    #[cfg(test)]
    if let Some(s) = TEST_CONFIG.with(|t| t.borrow().as_ref().map(|c| c.general.widget_size)) {
        return s;
    }
    if let Some(c) = CURRENT.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return c.general.widget_size;
    }
    current().general.widget_size
}

/// Makes `size` the running Widget size at once (Settings saves it with the rest a moment
/// later), in memory, under the writer's lock like every other change of the config.
pub fn set_widget_size(size: WidgetSize) {
    #[cfg(test)]
    if TEST_CONFIG.with(|t| {
        t.borrow_mut()
            .as_mut()
            .map(|c| c.general.widget_size = size)
            .is_some()
    }) {
        return;
    }
    let _w = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut running = current();
    running.general.widget_size = size;
    set_current(running);
}

/// Whether the touch button is switched on (asked after every message: no clone).
pub fn touch_button() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_CONFIG
        .with(|t| (t.borrow().as_ref()).map(|c| c.general.touch_button == TouchButton::On))
    {
        return on;
    }
    let running = CURRENT.read().unwrap_or_else(|e| e.into_inner());
    match running.as_ref() {
        Some(c) => c.general.touch_button == TouchButton::On,
        None => {
            drop(running);
            current().general.touch_button == TouchButton::On
        }
    }
}

/// The touch button's size choice, `None` = Auto (asked after every message: no clone).
pub fn touch_button_size() -> Option<WidgetSize> {
    #[cfg(test)]
    if let Some(s) =
        TEST_CONFIG.with(|t| (t.borrow().as_ref()).map(|c| c.general.touch_button_size))
    {
        return s;
    }
    if let Some(c) = CURRENT.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return c.general.touch_button_size;
    }
    current().general.touch_button_size
}

/// The touch button switched by the button itself (dropped to put it away, or its Undo): the
/// running config at once, the file in the background.
pub fn set_touch_button(on: bool) {
    let value = if on {
        TouchButton::On
    } else {
        TouchButton::Off
    };
    {
        let _w = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        // (before the first read, `current` loads the file)
        let mut running = current();
        running.general.touch_button = value;
        set_current(running);
    }
    update_in_background(move |c| c.general.touch_button = value);
}

/// The stored look choice (which design look, and the user's own).
pub fn look_config() -> LookConfig {
    if let Some(c) = CURRENT.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return c.look;
    }
    current().look
}

/// The theme picks, without loading the file (defaults until the app has read it).
pub fn appearance() -> AppearanceConfig {
    let c = CURRENT.read().unwrap_or_else(|e| e.into_inner());
    c.as_ref().map(|c| c.appearance.clone()).unwrap_or_default()
}

/// The config the running app uses (any thread). Read from disk on first use;
/// after that only `set_current` changes it (Settings saved, onboarding finished).
pub fn current() -> Config {
    // (a test's own config, on its own thread: other tests never see it)
    #[cfg(test)]
    if let Some(c) = TEST_CONFIG.with(|t| t.borrow().clone()) {
        return c;
    }
    if let Some(c) = CURRENT.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return c.clone();
    }
    let (config, warnings) = Config::load();
    for warning in warnings {
        crate::log!("[opencircle] config: {warning}");
    }
    CURRENT
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert(config)
        .clone()
}

#[cfg(test)]
thread_local! {
    static TEST_CONFIG: std::cell::RefCell<Option<Config>> = const { std::cell::RefCell::new(None) };
}

/// Runs `body` with `config` as THIS thread's running config (and no other thread's).
#[cfg(test)]
pub fn with_test_config<R>(config: Config, body: impl FnOnce() -> R) -> R {
    let before = TEST_CONFIG.with(|t| t.replace(Some(config)));
    let out = body();
    TEST_CONFIG.with(|t| *t.borrow_mut() = before);
    out
}

pub fn set_current(config: Config) {
    // (a test with its own config: only its own thread's, never the process's)
    #[cfg(test)]
    if TEST_CONFIG.with(|t| t.borrow().is_some()) {
        TEST_CONFIG.with(|t| *t.borrow_mut() = Some(config));
        return;
    }
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(config);
}

static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The one way to change the saved config: under one lock, apply `f` to the
/// config as it is NOW (not to a copy somebody opened earlier), write it
/// atomically and make it the running app's config. Returns the result.
pub fn update(f: impl FnOnce(&mut Config)) -> std::io::Result<Config> {
    update_at(None, f)
}

/// `update` on a worker thread, for a one-time flag (a seen hint): it never blocks the UI and a
/// failure is only logged. In tests it never touches the disk: with `with_test_config` it edits
/// that config (on the calling thread, at once), else it does nothing.
pub fn update_in_background(f: impl FnOnce(&mut Config) + Send + 'static) {
    #[cfg(test)]
    TEST_CONFIG.with(|t| {
        if let Some(c) = t.borrow_mut().as_mut() {
            f(c);
        }
    });
    #[cfg(not(test))]
    std::thread::spawn(move || {
        if let Err(e) = update(f) {
            crate::log!("[opencircle] config: {e}");
        }
    });
}

/// `update` on another file (`Some`, Settings and onboarding tests); the
/// running app's config is then left alone.
pub fn update_at(path: Option<&Path>, f: impl FnOnce(&mut Config)) -> std::io::Result<Config> {
    let real = path.is_none();
    let path = match path {
        Some(p) => p.to_path_buf(),
        None => Config::path().ok_or_else(|| std::io::Error::other("no user config directory"))?,
    };
    // ponytail: one process-wide lock, fsync inside it; a per-file lock if a second file ever needs writing.
    let _w = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = if real {
        current()
    } else {
        Config::load_from(&path).0
    };
    f(&mut c);
    c.save_to(&path)?;
    if real {
        set_current(c.clone());
    }
    Ok(c)
}

/// `base` with the edits that turned `from` into `to` laid on it: what Settings
/// saves, so a value changed elsewhere while it was open survives. Compared
/// leaf by leaf in the file's own shape (a list counts as one leaf).
pub fn rebase(base: &Config, from: &Config, to: &Config) -> Config {
    fn table(c: &Config) -> Table {
        match Value::try_from(c) {
            Ok(Value::Table(t)) => t,
            _ => Table::new(),
        }
    }
    fn merge(base: &mut Table, from: &Table, to: &Table) {
        for (k, v) in to {
            match (from.get(k), v) {
                (Some(old), _) if old == v => {}
                (Some(Value::Table(f)), Value::Table(t))
                    if matches!(base.get(k), Some(Value::Table(_))) =>
                {
                    if let Some(Value::Table(b)) = base.get_mut(k) {
                        merge(b, f, t);
                    }
                }
                _ => {
                    base.insert(k.clone(), v.clone());
                }
            }
        }
        for k in from.keys().filter(|k| !to.contains_key(*k)) {
            base.remove(k);
        }
    }
    let mut t = table(base);
    merge(&mut t, &table(from), &table(to));
    let mut out = toml::to_string(&t).map_or_else(|_| base.clone(), |s| Config::parse(&s).0);
    // the seen tips only ever grow: a tip marked seen while Settings was open is kept
    // (the list is one leaf above, so the saved copy would have replaced it)
    out.tips.seen = base.tips.seen.clone();
    for id in &to.tips.seen {
        if !out.tips.seen.contains(id) {
            out.tips.seen.push(id.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// A-01: the touch button's switch waits for the config's writer, like every change.
    #[test]
    fn a01_the_touch_switch_waits_for_the_writer() {
        let writing = super::WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let turned = std::thread::spawn(|| super::set_touch_button(false));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!turned.is_finished());
        drop(writing);
        turned.join().unwrap();
    }
}
