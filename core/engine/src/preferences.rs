//! Preferences on disk: loading and saving the file, and the debounced background saver a running
//! engine writes through.

use std::fs;
use std::path::{Path, PathBuf};

use aeron_protocols::models::AppPreferences;
use tracing::warn;

use crate::saver::DebouncedSaver;

/// Starts the debounced background preferences writer, so dragging monitor sliders does no disk
/// I/O. It writes what `current` returns at the time to `path`.
pub(crate) fn start_saver(
    path: Option<PathBuf>,
    current: impl Fn() -> AppPreferences + Send + Sync + 'static,
) -> DebouncedSaver {
    DebouncedSaver::start("aeron-prefs-saver", move || save_to(path.as_deref(), &current()))
}

/// The user's preferences file.
pub(crate) fn preferences_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("AeronTools").join("preferences.json"))
}

/// The preferences saved on disk, read without starting an engine.
pub fn load_preferences() -> AppPreferences {
    load_from(preferences_path().as_deref())
}

/// The preferences saved in `path`, or the defaults.
pub(crate) fn load_from(path: Option<&Path>) -> AppPreferences {
    let Some(path) = path else {
        return AppPreferences::default();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Writes the preferences file at once. A running engine keeps its own copy, so an app with an
/// engine changes preferences through it instead.
pub fn save_preferences(prefs: &AppPreferences) {
    save_to(preferences_path().as_deref(), prefs);
}

fn save_to(path: Option<&Path>, prefs: &AppPreferences) {
    let Some(path) = path else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    match serde_json::to_string_pretty(prefs) {
        Ok(json) => {
            if let Err(err) = fs::write(path, json) {
                warn!("Failed saving preferences to {}: {err}", path.display());
            }
        }
        Err(err) => warn!("Failed serializing preferences: {err}"),
    }
}
