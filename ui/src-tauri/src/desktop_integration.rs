//! Launch at login and low-battery notifications for the Windows and Linux app. The Mac app has
//! its own.

use aeron_platform::AeronCore;
use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;
use tracing::warn;

/// Makes the OS login item match the "Launch at login" preference.
pub fn sync_launch_at_login(app: &AppHandle, enabled: bool) {
    let launcher = app.autolaunch();
    if launcher.is_enabled().ok() == Some(enabled) {
        return;
    }
    let result = if enabled { launcher.enable() } else { launcher.disable() };
    if let Err(err) = result {
        warn!("Could not update launch at login: {err}");
    }
}

/// Follows accessory changes, without polling, and shows the low-battery notifications the engine
/// decides are due.
pub fn watch_battery_levels(app: AppHandle, core: AeronCore) {
    let spawned = std::thread::Builder::new()
        .name("aeron-battery-alerts".into())
        .spawn(move || {
            let mut seen = 0;
            loop {
                seen = core.wait_for_accessories_change(seen);
                for alert in core.take_low_battery_alerts() {
                    let shown = app
                        .notification()
                        .builder()
                        .title(alert.title())
                        .body(alert.body())
                        .show();
                    if let Err(err) = shown {
                        warn!("Could not show the low battery notification: {err}");
                    }
                }
            }
        });
    if let Err(err) = spawned {
        warn!("Could not start low battery alerts: {err}");
    }
}
