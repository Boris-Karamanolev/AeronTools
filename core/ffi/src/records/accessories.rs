//! The accessories snapshot, the MX Master state it carries, and low-battery alerts.

use aeron_protocols::hidpp::MxWheelMode;
use aeron_protocols::models::{
    AccessoriesSnapshot, AccessoryButtonAction, AccessoryConnection, KeychronM3MiniState,
    LogitechGKeyboardState, LogitechGMouseState, MxKeyboardState, MxMasterState, MxThumbwheelAction,
    RazerDockState, SatechiHubState,
};

/// `MxMasterState` with its options inline. The model nests them in `options` and flattens that
/// for JSON only, and Swift reads them as plain fields of the state.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreMxMasterState {
    pub connected: bool,
    pub name: String,
    pub connection: Option<AccessoryConnection>,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
    pub dpi: u16,
    pub min_dpi: u16,
    pub max_dpi: u16,
    pub dpi_step: u16,
    pub wheel_mode: MxWheelMode,
    pub smart_shift_enabled: bool,
    pub smart_shift_threshold: u8,
    pub standard_vertical_scroll: bool,
    pub smooth_scrolling: bool,
    pub scroll_speed_multiplier: f64,
    pub thumbwheel_action: MxThumbwheelAction,
    pub invert_thumbwheel: bool,
    pub middle_button_action: AccessoryButtonAction,
    pub back_button_action: AccessoryButtonAction,
    pub forward_button_action: AccessoryButtonAction,
    pub gesture_button_action: AccessoryButtonAction,
    pub mode_shift_button_action: AccessoryButtonAction,
    pub haptic_panel_button_action: AccessoryButtonAction,
    pub gestures_enabled: bool,
    pub gesture_up_action: AccessoryButtonAction,
    pub gesture_down_action: AccessoryButtonAction,
    pub gesture_left_action: AccessoryButtonAction,
    pub gesture_right_action: AccessoryButtonAction,
    pub saves_to_mouse: bool,
}

impl From<MxMasterState> for CoreMxMasterState {
    fn from(v: MxMasterState) -> Self {
        let options = v.options;
        Self {
            connected: v.connected,
            name: v.name,
            connection: v.connection,
            battery_percent: v.battery_percent,
            is_charging: v.is_charging,
            dpi: v.dpi,
            min_dpi: v.min_dpi,
            max_dpi: v.max_dpi,
            dpi_step: v.dpi_step,
            wheel_mode: v.wheel_mode,
            smart_shift_enabled: v.smart_shift_enabled,
            smart_shift_threshold: v.smart_shift_threshold,
            standard_vertical_scroll: options.standard_vertical_scroll,
            smooth_scrolling: options.smooth_scrolling,
            scroll_speed_multiplier: options.scroll_speed_multiplier,
            thumbwheel_action: options.thumbwheel_action,
            invert_thumbwheel: options.invert_thumbwheel,
            middle_button_action: options.middle_button_action,
            back_button_action: options.back_button_action,
            forward_button_action: options.forward_button_action,
            gesture_button_action: options.gesture_button_action,
            mode_shift_button_action: options.mode_shift_button_action,
            haptic_panel_button_action: options.haptic_panel_button_action,
            gestures_enabled: options.gestures_enabled,
            gesture_up_action: options.gesture_up_action,
            gesture_down_action: options.gesture_down_action,
            gesture_left_action: options.gesture_left_action,
            gesture_right_action: options.gesture_right_action,
            saves_to_mouse: options.saves_to_mouse,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreAccessoriesSnapshot {
    pub mx_master: CoreMxMasterState,
    pub mx_keyboard: MxKeyboardState,
    pub logitech_g_mouse: LogitechGMouseState,
    pub logitech_g_keyboard: LogitechGKeyboardState,
    pub keychron_m3_mini: KeychronM3MiniState,
    pub razer_dock: RazerDockState,
    pub satechi_hub: SatechiHubState,
}

impl From<AccessoriesSnapshot> for CoreAccessoriesSnapshot {
    fn from(v: AccessoriesSnapshot) -> Self {
        Self {
            mx_master: v.mx_master.into(),
            mx_keyboard: v.mx_keyboard,
            logitech_g_mouse: v.logitech_g_mouse,
            logitech_g_keyboard: v.logitech_g_keyboard,
            keychron_m3_mini: v.keychron_m3_mini,
            razer_dock: v.razer_dock,
            satechi_hub: v.satechi_hub,
        }
    }
}

/// A low-battery notification to show, decided by the engine.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CoreLowBatteryAlert {
    /// Stable per accessory, for replacing an earlier notification.
    pub id: String,
    pub title: String,
    pub body: String,
}
