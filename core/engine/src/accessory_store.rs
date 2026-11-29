//! Button maps and scroll options, stored next to `preferences.json`.
//! Connection and battery stay live; only the choices the user made are written.

use std::fs;
use std::path::PathBuf;

use aeron_protocols::hidpp::MxWheelMode;
use aeron_protocols::logitech_g::TriggerSettings;
use aeron_protocols::logitech_keyboard::RgbLighting;
use aeron_protocols::models::{AccessoriesSnapshot, AccessoryButtonAction, MxMasterOptions};
use serde::{Deserialize, Serialize};

/// Which user choices were actually in the file. Absent fields stay device-owned.
#[derive(Debug, Clone, Copy, Default)]
pub struct Stored {
    pub mx_dpi: bool,
    pub mx_smart_shift: bool,
    pub g_dpi: bool,
    pub g_report_rate: bool,
    pub g_triggers: bool,
    pub g_lighting: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct AccessoryFile {
    /// 2 = device-owned values (DPI, wheel, rate, triggers, lighting) are written only after the user set them.
    /// Older files wrote them unconditionally, so their copies are ignored.
    version: u32,
    mx: Option<MxMasterOptions>,
    mx_dpi: Option<u16>,
    mx_wheel_mode: Option<MxWheelMode>,
    mx_smart_shift_enabled: Option<bool>,
    mx_smart_shift_threshold: Option<u8>,
    keyboard_key_actions: Vec<(u8, AccessoryButtonAction)>,
    keyboard_fn_inversion: Option<bool>,
    g_back: Option<AccessoryButtonAction>,
    g_forward: Option<AccessoryButtonAction>,
    g_saves_profile: Option<bool>,
    g_dpi: Option<u16>,
    g_report_rate_hz: Option<u16>,
    g_triggers: Option<TriggerSettings>,
    g_lighting: Option<RgbLighting>,
    g_brightness: Option<u16>,
    keychron_back: Option<AccessoryButtonAction>,
    keychron_forward: Option<AccessoryButtonAction>,
}

const FILE_VERSION: u32 = 2;

fn path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("AeronTools").join("accessories.json"))
}

pub fn apply(state: &mut AccessoriesSnapshot) -> Stored {
    let Some(path) = path() else {
        return Stored::default();
    };
    let Ok(text) = fs::read_to_string(path) else {
        return Stored::default();
    };
    let Ok(mut saved) = serde_json::from_str::<AccessoryFile>(&text) else {
        return Stored::default();
    };
    if saved.version < FILE_VERSION {
        saved.mx_dpi = None;
        saved.mx_wheel_mode = None;
        saved.mx_smart_shift_enabled = None;
        saved.mx_smart_shift_threshold = None;
        saved.g_dpi = None;
        saved.g_report_rate_hz = None;
        saved.g_triggers = None;
        saved.g_lighting = None;
        saved.g_brightness = None;
    }
    if let Some(mx) = saved.mx {
        state.mx_master.options = mx;
    }
    if let Some(dpi) = saved.mx_dpi {
        state.mx_master.dpi = dpi;
    }
    if let Some(mode) = saved.mx_wheel_mode {
        state.mx_master.wheel_mode = mode;
    }
    if let Some(enabled) = saved.mx_smart_shift_enabled {
        state.mx_master.smart_shift_enabled = enabled;
    }
    if let Some(threshold) = saved.mx_smart_shift_threshold {
        state.mx_master.smart_shift_threshold = threshold;
    }
    if !saved.keyboard_key_actions.is_empty() {
        state.mx_keyboard.key_actions = saved.keyboard_key_actions.into_iter().collect();
    }
    if let Some(standard) = saved.keyboard_fn_inversion {
        state.mx_keyboard.fn_inversion = Some(standard);
    }
    if let Some(back) = saved.g_back {
        state.logitech_g_mouse.back_button_action = back;
    }
    if let Some(forward) = saved.g_forward {
        state.logitech_g_mouse.forward_button_action = forward;
    }
    if let Some(saves) = saved.g_saves_profile {
        state.logitech_g_mouse.saves_to_onboard_profile = saves;
    }
    if let Some(back) = saved.keychron_back {
        state.keychron_m3_mini.back_button_action = back;
    }
    if let Some(forward) = saved.keychron_forward {
        state.keychron_m3_mini.forward_button_action = forward;
    }
    if let Some(dpi) = saved.g_dpi {
        state.logitech_g_mouse.dpi = dpi;
    }
    if let Some(hz) = saved.g_report_rate_hz {
        state.logitech_g_mouse.report_rate_hz = hz;
    }
    if let Some(triggers) = saved.g_triggers {
        state.logitech_g_mouse.triggers = Some(triggers);
    }
    if let Some(lighting) = saved.g_lighting {
        state.logitech_g_keyboard.lighting = lighting;
    }
    if let Some(brightness) = saved.g_brightness {
        state.logitech_g_keyboard.brightness = brightness;
    }
    Stored {
        mx_dpi: saved.mx_dpi.is_some(),
        mx_smart_shift: saved.mx_wheel_mode.is_some()
            || saved.mx_smart_shift_enabled.is_some()
            || saved.mx_smart_shift_threshold.is_some(),
        g_dpi: saved.g_dpi.is_some(),
        g_report_rate: saved.g_report_rate_hz.is_some(),
        g_triggers: saved.g_triggers.is_some(),
        g_lighting: saved.g_lighting.is_some(),
    }
}

/// Device-owned values are written only once the user chose them (`stored`); otherwise the device keeps its own.
pub fn save(state: &AccessoriesSnapshot, stored: &Stored) {
    let Some(path) = path() else {
        return;
    };
    let file = AccessoryFile {
        version: FILE_VERSION,
        mx: Some(state.mx_master.options.clone()),
        mx_dpi: stored.mx_dpi.then_some(state.mx_master.dpi),
        mx_wheel_mode: stored.mx_smart_shift.then_some(state.mx_master.wheel_mode),
        mx_smart_shift_enabled: stored.mx_smart_shift.then_some(state.mx_master.smart_shift_enabled),
        mx_smart_shift_threshold: stored.mx_smart_shift.then_some(state.mx_master.smart_shift_threshold),
        keyboard_key_actions: state
            .mx_keyboard
            .key_actions
            .iter()
            .map(|(position, action)| (*position, *action))
            .collect(),
        keyboard_fn_inversion: state.mx_keyboard.fn_inversion,
        g_back: Some(state.logitech_g_mouse.back_button_action),
        g_forward: Some(state.logitech_g_mouse.forward_button_action),
        g_saves_profile: Some(state.logitech_g_mouse.saves_to_onboard_profile),
        g_dpi: stored.g_dpi.then_some(state.logitech_g_mouse.dpi),
        g_report_rate_hz: stored.g_report_rate.then_some(state.logitech_g_mouse.report_rate_hz),
        g_triggers: state.logitech_g_mouse.triggers.filter(|_| stored.g_triggers),
        g_lighting: stored.g_lighting.then_some(state.logitech_g_keyboard.lighting),
        g_brightness: stored.g_lighting.then_some(state.logitech_g_keyboard.brightness),
        keychron_back: Some(state.keychron_m3_mini.back_button_action),
        keychron_forward: Some(state.keychron_m3_mini.forward_button_action),
    };
    let Ok(text) = serde_json::to_string_pretty(&file) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_file_still_loads_its_mx_options() {
        let saved = r#"{
            "version": 2,
            "mx": {
                "standardVerticalScroll": false,
                "smoothScrolling": true,
                "scrollSpeedMultiplier": 1.5,
                "thumbwheelAction": "zoom",
                "invertThumbwheel": true,
                "middleButtonAction": "systemDefault",
                "backButtonAction": "navigateBack",
                "forwardButtonAction": "navigateForward",
                "gestureButtonAction": "missionControl",
                "modeShiftButtonAction": "toggleWheelMode",
                "hapticPanelButtonAction": "systemDefault",
                "gesturesEnabled": true,
                "gestureUpAction": "missionControl",
                "gestureDownAction": "appExpose",
                "gestureLeftAction": "spaceLeft",
                "gestureRightAction": "spaceRight",
                "savesToMouse": false
            },
            "mx_dpi": 1200,
            "keyboard_key_actions": [[3, "playPause"]]
        }"#;
        let file: AccessoryFile = serde_json::from_str(saved).unwrap();
        let mx = file.mx.clone().unwrap();
        assert_eq!(mx.scroll_speed_multiplier, 1.5);
        assert_eq!(mx.thumbwheel_action, aeron_protocols::models::MxThumbwheelAction::Zoom);
        assert!(!mx.saves_to_mouse);
        assert_eq!(file.mx_dpi, Some(1200));
        assert_eq!(file.g_dpi, None);

        // Written back, the options are the object the file held.
        let written = serde_json::to_value(&file).unwrap();
        let original: serde_json::Value = serde_json::from_str(saved).unwrap();
        assert_eq!(written["mx"], original["mx"]);
    }
}
