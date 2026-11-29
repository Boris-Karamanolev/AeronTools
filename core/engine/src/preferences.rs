//! Preferences on disk: loading and saving the file, and the debounced background saver a running
//! engine writes through.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use aeron_protocols::models::AppPreferences;
use tracing::warn;

pub(crate) struct PrefsSaveState {
    pub(crate) pending: Option<AppPreferences>,
    pub(crate) last_change: Instant,
    pub(crate) shutdown: bool,
    /// The file this engine's preferences are kept in. `None` when there's nowhere to keep them.
    path: Option<PathBuf>,
}

impl PrefsSaveState {
    /// Writes this engine's preferences file at once.
    pub(crate) fn save(&self, prefs: &AppPreferences) {
        save_to(self.path.as_deref(), prefs);
    }
}

/// Debounced background preferences writer so dragging monitor sliders does zero disk I/O.
/// It writes to `path`.
pub(crate) fn start_saver(path: Option<PathBuf>) -> Arc<(Mutex<PrefsSaveState>, Condvar)> {
    let prefs_saver = Arc::new((
        Mutex::new(PrefsSaveState {
            pending: None,
            last_change: Instant::now(),
            shutdown: false,
            path: path.clone(),
        }),
        Condvar::new(),
    ));
    let saver_ref = Arc::downgrade(&prefs_saver);
    let _ = thread::Builder::new()
        .name("aeron-prefs-saver".into())
        .spawn(move || {
            while let Some(arc) = saver_ref.upgrade() {
                let (lock, cvar) = &*arc;
                let to_save = {
                    let mut guard = match lock.lock() {
                        Ok(g) => g,
                        Err(_) => break,
                    };
                    while guard.pending.is_none() && !guard.shutdown {
                        guard = match cvar.wait(guard) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                    if guard.shutdown {
                        guard.pending.take()
                    } else {
                        let elapsed = guard.last_change.elapsed();
                        let debounce = Duration::from_millis(350);
                        if elapsed < debounce {
                            let _ = cvar.wait_timeout(guard, debounce - elapsed);
                            continue;
                        }
                        guard.pending.take()
                    }
                };
                if let Some(prefs) = to_save {
                    save_to(path.as_deref(), &prefs);
                }
                if lock.lock().map(|g| g.shutdown).unwrap_or(true) {
                    break;
                }
            }
        });
    prefs_saver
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
