//! Accessory records: the types every device shares, the accessories snapshot and low-battery
//! alerts. Each device's own records are in its file.

mod docks;
mod keychron;
mod logitech_g;
mod mx_keyboard;
mod mx_master;
mod razer;

pub use docks::*;
pub use keychron::*;
pub use logitech_g::*;
pub use mx_keyboard::*;
pub use mx_master::*;
pub use razer::*;

use aeron_protocols::models::{AccessoriesSnapshot, AccessoryButtonAction, AccessoryConnection};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreAccessoryConnection {
    BluetoothLe,
    LogiBolt,
    Unifying,
    Lightspeed,
    UsbWired,
    Thunderbolt,
    Wireless4k,
}

impl From<AccessoryConnection> for CoreAccessoryConnection {
    fn from(v: AccessoryConnection) -> Self {
        match v {
            AccessoryConnection::BluetoothLe => Self::BluetoothLe,
            AccessoryConnection::LogiBolt => Self::LogiBolt,
            AccessoryConnection::Unifying => Self::Unifying,
            AccessoryConnection::Lightspeed => Self::Lightspeed,
            AccessoryConnection::UsbWired => Self::UsbWired,
            AccessoryConnection::Thunderbolt => Self::Thunderbolt,
            AccessoryConnection::Wireless4k => Self::Wireless4k,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreButtonAction {
    SystemDefault,
    MissionControl,
    AppExpose,
    ShowDesktop,
    Launchpad,
    SpaceLeft,
    SpaceRight,
    NavigateBack,
    NavigateForward,
    PlayPause,
    MutePointerDisplay,
    ToggleBuiltinScreen,
    ToggleCaffeine,
    ToggleWheelMode,
    Copy,
    Paste,
}

impl From<AccessoryButtonAction> for CoreButtonAction {
    fn from(v: AccessoryButtonAction) -> Self {
        match v {
            AccessoryButtonAction::SystemDefault => Self::SystemDefault,
            AccessoryButtonAction::MissionControl => Self::MissionControl,
            AccessoryButtonAction::AppExpose => Self::AppExpose,
            AccessoryButtonAction::ShowDesktop => Self::ShowDesktop,
            AccessoryButtonAction::Launchpad => Self::Launchpad,
            AccessoryButtonAction::SpaceLeft => Self::SpaceLeft,
            AccessoryButtonAction::SpaceRight => Self::SpaceRight,
            AccessoryButtonAction::NavigateBack => Self::NavigateBack,
            AccessoryButtonAction::NavigateForward => Self::NavigateForward,
            AccessoryButtonAction::PlayPause => Self::PlayPause,
            AccessoryButtonAction::MutePointerDisplay => Self::MutePointerDisplay,
            AccessoryButtonAction::ToggleBuiltinScreen => Self::ToggleBuiltinScreen,
            AccessoryButtonAction::ToggleCaffeine => Self::ToggleCaffeine,
            AccessoryButtonAction::ToggleWheelMode => Self::ToggleWheelMode,
            AccessoryButtonAction::Copy => Self::Copy,
            AccessoryButtonAction::Paste => Self::Paste,
        }
    }
}

impl From<CoreButtonAction> for AccessoryButtonAction {
    fn from(v: CoreButtonAction) -> Self {
        match v {
            CoreButtonAction::SystemDefault => Self::SystemDefault,
            CoreButtonAction::MissionControl => Self::MissionControl,
            CoreButtonAction::AppExpose => Self::AppExpose,
            CoreButtonAction::ShowDesktop => Self::ShowDesktop,
            CoreButtonAction::Launchpad => Self::Launchpad,
            CoreButtonAction::SpaceLeft => Self::SpaceLeft,
            CoreButtonAction::SpaceRight => Self::SpaceRight,
            CoreButtonAction::NavigateBack => Self::NavigateBack,
            CoreButtonAction::NavigateForward => Self::NavigateForward,
            CoreButtonAction::PlayPause => Self::PlayPause,
            CoreButtonAction::MutePointerDisplay => Self::MutePointerDisplay,
            CoreButtonAction::ToggleBuiltinScreen => Self::ToggleBuiltinScreen,
            CoreButtonAction::ToggleCaffeine => Self::ToggleCaffeine,
            CoreButtonAction::ToggleWheelMode => Self::ToggleWheelMode,
            CoreButtonAction::Copy => Self::Copy,
            CoreButtonAction::Paste => Self::Paste,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreAccessoriesSnapshot {
    pub mx_master: CoreMxMasterState,
    pub mx_keyboard: CoreMxKeyboardState,
    pub logitech_g_mouse: CoreLogitechGMouseState,
    pub logitech_g_keyboard: CoreLogitechGKeyboardState,
    pub keychron_m3_mini: CoreKeychronM3MiniState,
    pub razer_dock: CoreRazerDockState,
    pub satechi_hub: CoreSatechiHubState,
}

impl From<AccessoriesSnapshot> for CoreAccessoriesSnapshot {
    fn from(v: AccessoriesSnapshot) -> Self {
        Self {
            mx_master: v.mx_master.into(),
            mx_keyboard: v.mx_keyboard.into(),
            logitech_g_mouse: v.logitech_g_mouse.into(),
            logitech_g_keyboard: v.logitech_g_keyboard.into(),
            keychron_m3_mini: v.keychron_m3_mini.into(),
            razer_dock: v.razer_dock.into(),
            satechi_hub: v.satechi_hub.into(),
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

#[cfg(test)]
mod tests {
    use aeron_protocols::logitech_g::TriggerSettings;
    use aeron_protocols::razer_chroma::RazerLighting;

    use super::*;

    #[test]
    fn lighting_and_trigger_round_trips() {
        let lighting = RazerLighting::default();
        let back: RazerLighting = CoreRazerLighting::from(lighting.clone()).into();
        assert_eq!(lighting, back);

        let trigger = TriggerSettings {
            actuation: 4,
            rapid_trigger: 2,
            haptics: 5,
        };
        let back_trigger: TriggerSettings = CoreTriggerSettings::from(trigger).into();
        assert_eq!(trigger, back_trigger);
    }
}
