use aeron_daemon::Action;
use aeron_platform::AeronCore;
use aeron_protocols::models::AppSnapshot;
use serde::Serialize;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, Size, State};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsNavPayload {
    tab: String,
    accessory: Option<String>,
}

/// The snapshot takes the engine's lock, which a hardware scan can hold for seconds, and reads
/// the sensors, so it runs on a blocking thread and not on an async worker.
#[tauri::command]
pub async fn get_snapshot(core: State<'_, AeronCore>) -> Result<AppSnapshot, String> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.snapshot())
        .await
        .map_err(|err| err.to_string())
}

/// Makes one change and answers with the state after it. Device I/O blocks (the hardware scan
/// takes seconds on Windows), so it runs on a blocking thread.
#[tauri::command]
pub async fn apply_action(
    app: AppHandle,
    core: State<'_, AeronCore>,
    action: Action,
) -> Result<AppSnapshot, String> {
    let launch_at_login = match &action {
        Action::UpdatePreferences(prefs) => Some(prefs.launch_at_login),
        _ => None,
    };
    let core = core.inner().clone();
    let snapshot = tauri::async_runtime::spawn_blocking(move || aeron_daemon::apply(&core, action))
        .await
        .map_err(|err| err.to_string())??;
    if let Some(enabled) = launch_at_login {
        crate::desktop_integration::sync_launch_at_login(&app, enabled);
    }
    Ok(snapshot)
}

#[tauri::command]
pub fn open_settings(app: AppHandle, tab: Option<String>, accessory: Option<String>) {
    // Trigger an immediate background refresh of HID accessories & dock topology when opening Settings
    let refresh_core = app.state::<AeronCore>().inner().clone();
    std::thread::spawn(move || {
        refresh_core.refresh_accessories_and_docks();
    });
    // Close popover like StatusBarController.shared.closePopover()
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.hide();
    }
    if let Some(settings_win) = app.get_webview_window("settings") {
        let _ = settings_win.show();
        let _ = settings_win.unminimize();
        let _ = settings_win.set_focus();
        let payload = SettingsNavPayload {
            tab: tab.unwrap_or_else(|| "general".to_string()),
            accessory,
        };
        let _ = settings_win.emit("navigate-settings", payload);
    }
}

#[tauri::command]
pub fn resize_popover(app: AppHandle, height: f64) {
    if let Some(win) = app.get_webview_window("main") {
        let clamped = height.clamp(180.0, 780.0).ceil();
        let _ = win.set_size(Size::Logical(LogicalSize::new(340.0, clamped)));
    }
}

/// A command that isn't `async` runs on the UI thread, and letting go of the engine takes its
/// lock, so the quit itself happens on another thread.
#[tauri::command]
pub fn quit_app(app: AppHandle, core: State<'_, AeronCore>) {
    crate::background::quit(app, core.inner().clone());
}
