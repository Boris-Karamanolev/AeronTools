//! External and built-in display records, and DDC/CI values.

use aeron_protocols::models::{BuiltinDisplayState, ExternalDisplayInfo, InputSourceOption};

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreInputSourceOption {
    pub code: u8,
    pub name: String,
}

impl From<InputSourceOption> for CoreInputSourceOption {
    fn from(v: InputSourceOption) -> Self {
        Self {
            code: v.code,
            name: v.name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreExternalDisplayInfo {
    pub id: String,
    pub settings_key: String,
    pub name: String,
    pub brightness: f32,
    pub volume: f32,
    pub is_muted: bool,
    pub input_sources: Vec<CoreInputSourceOption>,
    pub current_input: Option<u8>,
    pub has_hardware_control: bool,
    pub is_builtin: bool,
    pub is_enabled: bool,
}

impl From<ExternalDisplayInfo> for CoreExternalDisplayInfo {
    fn from(v: ExternalDisplayInfo) -> Self {
        Self {
            id: v.id,
            settings_key: v.settings_key,
            name: v.name,
            brightness: v.brightness,
            volume: v.volume,
            is_muted: v.is_muted,
            input_sources: v.input_sources.into_iter().map(Into::into).collect(),
            current_input: v.current_input,
            has_hardware_control: v.has_hardware_control,
            is_builtin: v.is_builtin,
            is_enabled: v.is_enabled,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreBuiltinDisplayState {
    pub present: bool,
    pub is_turned_off: bool,
    pub can_turn_off: bool,
}

impl From<BuiltinDisplayState> for CoreBuiltinDisplayState {
    fn from(v: BuiltinDisplayState) -> Self {
        Self {
            present: v.present,
            is_turned_off: v.is_turned_off,
            can_turn_off: v.can_turn_off,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct CoreVcpValue {
    pub current: u16,
    pub max: u16,
}
