//! Preferences on disk: loading and saving the file, and the debounced background saver a running
//! engine writes through.

use std::path::{Path, PathBuf};

use aeron_protocols::models::AppPreferences;

use crate::disk;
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

/// The preferences saved in `path`, or the defaults. A file that can't be parsed is moved aside
/// (`preferences.json.corrupt`) rather than left for the next save to replace.
pub(crate) fn load_from(path: Option<&Path>) -> AppPreferences {
    path.and_then(|path| disk::read_json(path, "preferences")).unwrap_or_default()
}

/// Writes the preferences file at once. A running engine keeps its own copy, so an app with an
/// engine changes preferences through it instead.
pub fn save_preferences(prefs: &AppPreferences) {
    save_to(preferences_path().as_deref(), prefs);
}

/// Replaces the file in one step, so a crash mid-save leaves the old preferences, not half a file.
fn save_to(path: Option<&Path>, prefs: &AppPreferences) {
    if let Some(path) = path {
        disk::write_json(path, prefs, "preferences");
    }
}
