//! The built-in screen's state, and DDC/CI values.

use aeron_protocols::models::BuiltinDisplayState;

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
