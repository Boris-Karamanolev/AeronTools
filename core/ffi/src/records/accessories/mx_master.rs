//! Logitech MX Master records: the mouse state, its options, and the wheel and thumbwheel enums.

use aeron_protocols::hidpp::MxWheelMode;
use aeron_protocols::models::{MxMasterOptions, MxMasterState, MxThumbwheelAction};

use super::{CoreAccessoryConnection, CoreButtonAction};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreThumbwheelAction {
    HorizontalScroll,
    DisplayBrightness,
    DisplayVolume,
    SwitchWorkspaces,
    SwitchTabs,
    Zoom,
}

impl From<MxThumbwheelAction> for CoreThumbwheelAction {
    fn from(v: MxThumbwheelAction) -> Self {
        match v {
            MxThumbwheelAction::HorizontalScroll => Self::HorizontalScroll,
            MxThumbwheelAction::DisplayBrightness => Self::DisplayBrightness,
            MxThumbwheelAction::DisplayVolume => Self::DisplayVolume,
            MxThumbwheelAction::SwitchWorkspaces => Self::SwitchWorkspaces,
            MxThumbwheelAction::SwitchTabs => Self::SwitchTabs,
            MxThumbwheelAction::Zoom => Self::Zoom,
        }
    }
}

impl From<CoreThumbwheelAction> for MxThumbwheelAction {
    fn from(v: CoreThumbwheelAction) -> Self {
        match v {
            CoreThumbwheelAction::HorizontalScroll => Self::HorizontalScroll,
            CoreThumbwheelAction::DisplayBrightness => Self::DisplayBrightness,
            CoreThumbwheelAction::DisplayVolume => Self::DisplayVolume,
            CoreThumbwheelAction::SwitchWorkspaces => Self::SwitchWorkspaces,
            CoreThumbwheelAction::SwitchTabs => Self::SwitchTabs,
            CoreThumbwheelAction::Zoom => Self::Zoom,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreWheelMode {
    Ratchet,
    FreeSpin,
}

impl From<MxWheelMode> for CoreWheelMode {
    fn from(v: MxWheelMode) -> Self {
        match v {
            MxWheelMode::Ratchet => Self::Ratchet,
            MxWheelMode::FreeSpin => Self::FreeSpin,
        }
    }
}

impl From<CoreWheelMode> for MxWheelMode {
    fn from(v: CoreWheelMode) -> Self {
        match v {
            CoreWheelMode::Ratchet => Self::Ratchet,
            CoreWheelMode::FreeSpin => Self::FreeSpin,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreMxMasterOptions {
    pub standard_vertical_scroll: bool,
    pub smooth_scrolling: bool,
    pub scroll_speed_multiplier: f64,
    pub thumbwheel_action: CoreThumbwheelAction,
    pub invert_thumbwheel: bool,
    pub middle_button_action: CoreButtonAction,
    pub back_button_action: CoreButtonAction,
    pub forward_button_action: CoreButtonAction,
    pub gesture_button_action: CoreButtonAction,
    pub mode_shift_button_action: CoreButtonAction,
    pub haptic_panel_button_action: CoreButtonAction,
    pub gestures_enabled: bool,
    pub gesture_up_action: CoreButtonAction,
    pub gesture_down_action: CoreButtonAction,
    pub gesture_left_action: CoreButtonAction,
    pub gesture_right_action: CoreButtonAction,
    pub saves_to_mouse: bool,
}

impl From<CoreMxMasterOptions> for MxMasterOptions {
    fn from(v: CoreMxMasterOptions) -> Self {
        Self {
            standard_vertical_scroll: v.standard_vertical_scroll,
            smooth_scrolling: v.smooth_scrolling,
            scroll_speed_multiplier: v.scroll_speed_multiplier,
            thumbwheel_action: v.thumbwheel_action.into(),
            invert_thumbwheel: v.invert_thumbwheel,
            middle_button_action: v.middle_button_action.into(),
            back_button_action: v.back_button_action.into(),
            forward_button_action: v.forward_button_action.into(),
            gesture_button_action: v.gesture_button_action.into(),
            mode_shift_button_action: v.mode_shift_button_action.into(),
            haptic_panel_button_action: v.haptic_panel_button_action.into(),
            gestures_enabled: v.gestures_enabled,
            gesture_up_action: v.gesture_up_action.into(),
            gesture_down_action: v.gesture_down_action.into(),
            gesture_left_action: v.gesture_left_action.into(),
            gesture_right_action: v.gesture_right_action.into(),
            saves_to_mouse: v.saves_to_mouse,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreMxMasterState {
    pub connected: bool,
    pub name: String,
    pub connection: Option<CoreAccessoryConnection>,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
    pub dpi: u16,
    pub min_dpi: u16,
    pub max_dpi: u16,
    pub dpi_step: u16,
    pub wheel_mode: CoreWheelMode,
    pub smart_shift_enabled: bool,
    pub smart_shift_threshold: u8,
    pub standard_vertical_scroll: bool,
    pub smooth_scrolling: bool,
    pub scroll_speed_multiplier: f64,
    pub thumbwheel_action: CoreThumbwheelAction,
    pub invert_thumbwheel: bool,
    pub middle_button_action: CoreButtonAction,
    pub back_button_action: CoreButtonAction,
    pub forward_button_action: CoreButtonAction,
    pub gesture_button_action: CoreButtonAction,
    pub mode_shift_button_action: CoreButtonAction,
    pub haptic_panel_button_action: CoreButtonAction,
    pub gestures_enabled: bool,
    pub gesture_up_action: CoreButtonAction,
    pub gesture_down_action: CoreButtonAction,
    pub gesture_left_action: CoreButtonAction,
    pub gesture_right_action: CoreButtonAction,
    pub saves_to_mouse: bool,
}

impl From<MxMasterState> for CoreMxMasterState {
    fn from(v: MxMasterState) -> Self {
        let options = v.options;
        Self {
            connected: v.connected,
            name: v.name,
            connection: v.connection.map(Into::into),
            battery_percent: v.battery_percent,
            is_charging: v.is_charging,
            dpi: v.dpi,
            min_dpi: v.min_dpi,
            max_dpi: v.max_dpi,
            dpi_step: v.dpi_step,
            wheel_mode: v.wheel_mode.into(),
            smart_shift_enabled: v.smart_shift_enabled,
            smart_shift_threshold: v.smart_shift_threshold,
            standard_vertical_scroll: options.standard_vertical_scroll,
            smooth_scrolling: options.smooth_scrolling,
            scroll_speed_multiplier: options.scroll_speed_multiplier,
            thumbwheel_action: options.thumbwheel_action.into(),
            invert_thumbwheel: options.invert_thumbwheel,
            middle_button_action: options.middle_button_action.into(),
            back_button_action: options.back_button_action.into(),
            forward_button_action: options.forward_button_action.into(),
            gesture_button_action: options.gesture_button_action.into(),
            mode_shift_button_action: options.mode_shift_button_action.into(),
            haptic_panel_button_action: options.haptic_panel_button_action.into(),
            gestures_enabled: options.gestures_enabled,
            gesture_up_action: options.gesture_up_action.into(),
            gesture_down_action: options.gesture_down_action.into(),
            gesture_left_action: options.gesture_left_action.into(),
            gesture_right_action: options.gesture_right_action.into(),
            saves_to_mouse: options.saves_to_mouse,
        }
    }
}
