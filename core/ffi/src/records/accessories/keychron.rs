//! Keychron M3 Mini records.

use aeron_protocols::models::KeychronM3MiniState;

use super::{CoreAccessoryConnection, CoreButtonAction};

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreKeychronM3MiniState {
    pub connected: bool,
    pub name: String,
    pub connection: Option<CoreAccessoryConnection>,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
    pub active_stage: u8,
    pub stage_dpis: Vec<u16>,
    pub report_rate_hz: u16,
    pub max_report_rate_hz: u16,
    pub lift_off_mm: u8,
    pub motion_sync: bool,
    pub angle_snapping: bool,
    pub back_button_action: CoreButtonAction,
    pub forward_button_action: CoreButtonAction,
}

impl From<KeychronM3MiniState> for CoreKeychronM3MiniState {
    fn from(v: KeychronM3MiniState) -> Self {
        Self {
            connected: v.connected,
            name: v.name,
            connection: v.connection.map(Into::into),
            battery_percent: v.battery_percent,
            is_charging: v.is_charging,
            active_stage: v.active_stage,
            stage_dpis: v.stage_dpis,
            report_rate_hz: v.report_rate_hz,
            max_report_rate_hz: v.max_report_rate_hz,
            lift_off_mm: v.lift_off_mm,
            motion_sync: v.motion_sync,
            angle_snapping: v.angle_snapping,
            back_button_action: v.back_button_action.into(),
            forward_button_action: v.forward_button_action.into(),
        }
    }
}
