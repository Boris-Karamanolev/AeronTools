//! Every change a frontend can ask the engine for, as one JSON-tagged enum. The Tauri app and
//! the HTTP API both decode into it and call `apply`, so each change is wired once.

use aeron_platform::AeronCore;
use aeron_protocols::hidpp::MxWheelMode;
use aeron_protocols::logitech_g::TriggerSettings;
use aeron_protocols::logitech_keyboard::{BacklightEffect, RgbLighting};
use aeron_protocols::models::{AppPreferences, AppSnapshot, GameModePolicy};
use aeron_protocols::razer_chroma::RazerLighting;
use serde::Deserialize;
use serde_json::{Map, Value};

/// A change, as `{"type": "<name>", ...fields}` in camelCase.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Action {
    /// Rescans the hardware. Waits for the watcher's scan, which takes seconds on Windows.
    Refresh,
    SetDisplayBrightness { display_id: String, level: f32 },
    SetDisplayVolume { display_id: String, level: f32 },
    SetDisplayMuted { display_id: String, muted: bool },
    SetDisplayInput { display_id: String, code: u8 },
    SetCaffeine { active: bool, duration_seconds: Option<u64> },
    ToggleCaffeine,
    SetGameMode { policy: GameModePolicy },
    ToggleGameModeForced,
    /// The preferences' own fields sit next to `type`.
    UpdatePreferences(AppPreferences),
    SetMxMasterDpi { dpi: u16 },
    SetMxMasterSmartShift { wheel_mode: MxWheelMode, smart_shift_enabled: bool, threshold: u8 },
    SetLogitechGDpi { dpi: u16 },
    SetLogitechGReportRate { hz: u16 },
    /// The trigger settings' own fields sit next to `type`.
    SetLogitechGTriggers(TriggerSettings),
    SetMxKeyboardBacklight {
        enabled: bool,
        auto_brightness: bool,
        #[serde(default)]
        battery_saving: bool,
        level: u8,
        #[serde(default = "default_backlight_duration")]
        duration_seconds: u16,
        effect: BacklightEffect,
    },
    SetMxKeyboardFnInversion { standard_fn: bool },
    SetGKeyboardLighting { brightness: u16, lighting: RgbLighting },
    SetKeychronSettings {
        active_stage: u8,
        dpi: u16,
        report_rate_hz: u16,
        lift_off_mm: u8,
        motion_sync: bool,
        angle_snapping: bool,
    },
    SetRazerDockLighting { brightness: Option<u8>, lighting: Option<RazerLighting> },
}

fn default_backlight_duration() -> u16 {
    60
}

impl Action {
    /// Decodes the body of one of the HTTP API's per-setting routes: the route names the action,
    /// and its path names the display.
    pub fn from_route(kind: &str, display_id: Option<String>, body: Value) -> Result<Self, String> {
        let mut fields = match body {
            Value::Object(fields) => fields,
            Value::Null => Map::new(),
            _ => return Err("expected a JSON object".into()),
        };
        fields.insert("type".into(), kind.into());
        if let Some(id) = display_id {
            fields.insert("displayId".into(), id.into());
        }
        serde_json::from_value(Value::Object(fields)).map_err(|err| err.to_string())
    }
}

/// Makes the change and answers with the state after it. Device I/O blocks (HID reads with
/// timeouts, DDC), so call this off the async workers and the UI thread.
pub fn apply(core: &AeronCore, action: Action) -> Result<AppSnapshot, String> {
    match action {
        Action::Refresh => core.refresh_all(),
        Action::SetDisplayBrightness { display_id, level } => core.set_display_brightness(&display_id, level),
        Action::SetDisplayVolume { display_id, level } => core.set_display_volume(&display_id, level),
        Action::SetDisplayMuted { display_id, muted } => core.set_display_muted(&display_id, muted),
        Action::SetDisplayInput { display_id, code } => core.set_display_input(&display_id, code),
        Action::SetCaffeine { active, duration_seconds } => {
            core.set_keep_awake(active, duration_seconds)?;
        }
        Action::ToggleCaffeine => {
            core.toggle_keep_awake()?;
        }
        Action::SetGameMode { policy } => {
            core.set_game_mode(policy)?;
        }
        Action::ToggleGameModeForced => {
            core.toggle_game_mode_forced()?;
        }
        Action::UpdatePreferences(prefs) => core.update_preferences(prefs),
        Action::SetMxMasterDpi { dpi } => {
            core.set_mx_master_dpi(dpi);
        }
        Action::SetMxMasterSmartShift { wheel_mode, smart_shift_enabled, threshold } => {
            core.set_mx_master_smart_shift(wheel_mode, smart_shift_enabled, threshold);
        }
        Action::SetLogitechGDpi { dpi } => {
            core.set_logitech_g_dpi(dpi);
        }
        Action::SetLogitechGReportRate { hz } => {
            core.set_logitech_g_report_rate(hz);
        }
        Action::SetLogitechGTriggers(triggers) => {
            core.set_logitech_g_triggers(triggers);
        }
        Action::SetMxKeyboardBacklight { enabled, auto_brightness, battery_saving, level, duration_seconds, effect } => {
            core.set_mx_keyboard_backlight(enabled, auto_brightness, battery_saving, level, duration_seconds, effect);
        }
        Action::SetMxKeyboardFnInversion { standard_fn } => {
            core.set_mx_keyboard_fn_inversion(standard_fn);
        }
        Action::SetGKeyboardLighting { brightness, lighting } => {
            core.set_g_keyboard_lighting(brightness, lighting);
        }
        Action::SetKeychronSettings { active_stage, dpi, report_rate_hz, lift_off_mm, motion_sync, angle_snapping } => {
            core.set_keychron_settings(active_stage, dpi, report_rate_hz, lift_off_mm, motion_sync, angle_snapping);
        }
        Action::SetRazerDockLighting { brightness, lighting } => {
            core.set_razer_dock_lighting(brightness, lighting);
        }
    }
    Ok(core.snapshot())
}
