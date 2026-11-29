//! UniFFI bridge exposing `AeronCore` to Swift.
//! The menu-bar app calls it through `SharedCoreEngine`. That process does not drive
//! display policy (schedules and auto-off stay in Swift) and it does
//! own HID input. Windows and Linux use `AeronCore` directly.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Arc;

use aeron_platform::keep_awake::KeepAwakeConditions;
use aeron_platform::AeronCore;
use aeron_protocols::dock_topology::{DockAttachedDevice, DockLayout, DockPort, DockPortKind};
use aeron_protocols::hidpp::MxWheelMode;
use aeron_protocols::logitech_g::TriggerSettings;
use aeron_protocols::logitech_keyboard::{BacklightEffect, RgbColor, RgbEffect, RgbLighting};
use aeron_protocols::models::{
    AccessoriesSnapshot, AccessoryButtonAction, AccessoryConnection, AppPreferences, AppSnapshot,
    BrightnessAutomation, BuiltinDisplayState, CaffeineState, MenuBarStat, ExternalDisplayInfo, FanReading, GameModePolicy,
    GameModeState, HotkeyBinding, InputSourceOption, KeychronM3MiniState, LogitechGKeyboardState,
    LogitechGMouseState, MacHotkey, MonitorSettings, MxKeyboardKey, MxKeyboardState, MxMasterOptions,
    MxMasterState,
    MxThumbwheelAction, RazerDockState, SatechiHubState, ThermalPressure, ThermalSnapshot,
    WattageSnapshot, WirelessConnectionMode, WirelessDisplayPreset, WirelessDisplayScale,
    WirelessDisplaySettings, WirelessDisplaySource,
};
use aeron_protocols::razer_chroma::{
    BreathingStyle, RazerLighting, RazerMode, RazerRgb, WaveDirection,
};

uniffi::setup_scaffolding!();

#[no_mangle]
pub extern "C" fn aeron_set_host_action_handler(
    handler: aeron_platform::host_actions::HostFn,
) {
    aeron_platform::host_actions::set_handler(handler);
}

// The menu bar calls this by name. A release staticlib drops an unreferenced
// `no_mangle` function, so `AeronEngine::new` stores the address.
#[used]
static KEEP_HOST_ACTION_EXPORT: extern "C" fn(aeron_platform::host_actions::HostFn) =
    aeron_set_host_action_handler;

static EXPORTED_HOST_ACTION: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

// MARK: - Error

#[derive(Debug, uniffi::Error)]
pub enum AeronEngineError {
    OperationFailed { message: String },
}

impl fmt::Display for AeronEngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OperationFailed { message } => write!(f, "{message}"),
        }
    }
}

impl From<String> for AeronEngineError {
    fn from(message: String) -> Self {
        Self::OperationFailed { message }
    }
}

// MARK: - Enums

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreThermalPressure {
    Nominal,
    Fair,
    Serious,
    Critical,
}

impl From<ThermalPressure> for CoreThermalPressure {
    fn from(v: ThermalPressure) -> Self {
        match v {
            ThermalPressure::Nominal => Self::Nominal,
            ThermalPressure::Fair => Self::Fair,
            ThermalPressure::Serious => Self::Serious,
            ThermalPressure::Critical => Self::Critical,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreMenuBarStat {
    None,
    Watts,
    CpuTemperature,
    WattsAndTemperature,
}

impl From<MenuBarStat> for CoreMenuBarStat {
    fn from(v: MenuBarStat) -> Self {
        match v {
            MenuBarStat::None => Self::None,
            MenuBarStat::Watts => Self::Watts,
            MenuBarStat::CpuTemperature => Self::CpuTemperature,
            MenuBarStat::WattsAndTemperature => Self::WattsAndTemperature,
        }
    }
}

impl From<CoreMenuBarStat> for MenuBarStat {
    fn from(v: CoreMenuBarStat) -> Self {
        match v {
            CoreMenuBarStat::None => Self::None,
            CoreMenuBarStat::Watts => Self::Watts,
            CoreMenuBarStat::CpuTemperature => Self::CpuTemperature,
            CoreMenuBarStat::WattsAndTemperature => Self::WattsAndTemperature,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreBrightnessAutomation {
    Off,
    MatchMacBook,
    Schedule,
}

impl From<BrightnessAutomation> for CoreBrightnessAutomation {
    fn from(v: BrightnessAutomation) -> Self {
        match v {
            BrightnessAutomation::Off => Self::Off,
            BrightnessAutomation::MatchMacBook => Self::MatchMacBook,
            BrightnessAutomation::Schedule => Self::Schedule,
        }
    }
}

impl From<CoreBrightnessAutomation> for BrightnessAutomation {
    fn from(v: CoreBrightnessAutomation) -> Self {
        match v {
            CoreBrightnessAutomation::Off => Self::Off,
            CoreBrightnessAutomation::MatchMacBook => Self::MatchMacBook,
            CoreBrightnessAutomation::Schedule => Self::Schedule,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreGameModePolicy {
    Automatic,
    ForcedOn,
    ForcedOff,
}

impl From<GameModePolicy> for CoreGameModePolicy {
    fn from(v: GameModePolicy) -> Self {
        match v {
            GameModePolicy::Automatic => Self::Automatic,
            GameModePolicy::ForcedOn => Self::ForcedOn,
            GameModePolicy::ForcedOff => Self::ForcedOff,
        }
    }
}

impl From<CoreGameModePolicy> for GameModePolicy {
    fn from(v: CoreGameModePolicy) -> Self {
        match v {
            CoreGameModePolicy::Automatic => Self::Automatic,
            CoreGameModePolicy::ForcedOn => Self::ForcedOn,
            CoreGameModePolicy::ForcedOff => Self::ForcedOff,
        }
    }
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreBacklightEffect {
    StaticLight,
    Breathing,
    Contrast,
    Reaction,
    Random,
    Waves,
}

impl From<BacklightEffect> for CoreBacklightEffect {
    fn from(v: BacklightEffect) -> Self {
        match v {
            BacklightEffect::StaticLight => Self::StaticLight,
            BacklightEffect::Breathing => Self::Breathing,
            BacklightEffect::Contrast => Self::Contrast,
            BacklightEffect::Reaction => Self::Reaction,
            BacklightEffect::Random => Self::Random,
            BacklightEffect::Waves => Self::Waves,
        }
    }
}

impl From<CoreBacklightEffect> for BacklightEffect {
    fn from(v: CoreBacklightEffect) -> Self {
        match v {
            CoreBacklightEffect::StaticLight => Self::StaticLight,
            CoreBacklightEffect::Breathing => Self::Breathing,
            CoreBacklightEffect::Contrast => Self::Contrast,
            CoreBacklightEffect::Reaction => Self::Reaction,
            CoreBacklightEffect::Random => Self::Random,
            CoreBacklightEffect::Waves => Self::Waves,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreRgbEffect {
    Off,
    Fixed,
    Breathing,
    ColorCycle,
    ColorWave,
}

impl From<RgbEffect> for CoreRgbEffect {
    fn from(v: RgbEffect) -> Self {
        match v {
            RgbEffect::Off => Self::Off,
            RgbEffect::Fixed => Self::Fixed,
            RgbEffect::Breathing => Self::Breathing,
            RgbEffect::ColorCycle => Self::ColorCycle,
            RgbEffect::ColorWave => Self::ColorWave,
        }
    }
}

impl From<CoreRgbEffect> for RgbEffect {
    fn from(v: CoreRgbEffect) -> Self {
        match v {
            CoreRgbEffect::Off => Self::Off,
            CoreRgbEffect::Fixed => Self::Fixed,
            CoreRgbEffect::Breathing => Self::Breathing,
            CoreRgbEffect::ColorCycle => Self::ColorCycle,
            CoreRgbEffect::ColorWave => Self::ColorWave,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreRazerMode {
    Off,
    StaticColor,
    Breathing,
    Spectrum,
    Wave,
}

impl From<RazerMode> for CoreRazerMode {
    fn from(v: RazerMode) -> Self {
        match v {
            RazerMode::Off => Self::Off,
            RazerMode::StaticColor => Self::StaticColor,
            RazerMode::Breathing => Self::Breathing,
            RazerMode::Spectrum => Self::Spectrum,
            RazerMode::Wave => Self::Wave,
        }
    }
}

impl From<CoreRazerMode> for RazerMode {
    fn from(v: CoreRazerMode) -> Self {
        match v {
            CoreRazerMode::Off => Self::Off,
            CoreRazerMode::StaticColor => Self::StaticColor,
            CoreRazerMode::Breathing => Self::Breathing,
            CoreRazerMode::Spectrum => Self::Spectrum,
            CoreRazerMode::Wave => Self::Wave,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreBreathingStyle {
    Single,
    Dual,
    Random,
}

impl From<BreathingStyle> for CoreBreathingStyle {
    fn from(v: BreathingStyle) -> Self {
        match v {
            BreathingStyle::Single => Self::Single,
            BreathingStyle::Dual => Self::Dual,
            BreathingStyle::Random => Self::Random,
        }
    }
}

impl From<CoreBreathingStyle> for BreathingStyle {
    fn from(v: CoreBreathingStyle) -> Self {
        match v {
            CoreBreathingStyle::Single => Self::Single,
            CoreBreathingStyle::Dual => Self::Dual,
            CoreBreathingStyle::Random => Self::Random,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreWaveDirection {
    LeftToRight,
    RightToLeft,
}

impl From<WaveDirection> for CoreWaveDirection {
    fn from(v: WaveDirection) -> Self {
        match v {
            WaveDirection::LeftToRight => Self::LeftToRight,
            WaveDirection::RightToLeft => Self::RightToLeft,
        }
    }
}

impl From<CoreWaveDirection> for WaveDirection {
    fn from(v: CoreWaveDirection) -> Self {
        match v {
            CoreWaveDirection::LeftToRight => Self::LeftToRight,
            CoreWaveDirection::RightToLeft => Self::RightToLeft,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreDockPortKind {
    Thunderbolt,
    UsbA,
}

impl From<DockPortKind> for CoreDockPortKind {
    fn from(v: DockPortKind) -> Self {
        match v {
            DockPortKind::Thunderbolt => Self::Thunderbolt,
            DockPortKind::UsbA => Self::UsbA,
        }
    }
}

// MARK: - Records

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreRgbColor {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl From<RgbColor> for CoreRgbColor {
    fn from(v: RgbColor) -> Self {
        Self {
            red: v.red,
            green: v.green,
            blue: v.blue,
        }
    }
}

impl From<CoreRgbColor> for RgbColor {
    fn from(v: CoreRgbColor) -> Self {
        Self {
            red: v.red,
            green: v.green,
            blue: v.blue,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreRgbLighting {
    pub effect: CoreRgbEffect,
    pub color: CoreRgbColor,
    pub speed: u8,
}

impl From<RgbLighting> for CoreRgbLighting {
    fn from(v: RgbLighting) -> Self {
        Self {
            effect: v.effect.into(),
            color: v.color.into(),
            speed: v.speed,
        }
    }
}

impl From<CoreRgbLighting> for RgbLighting {
    fn from(v: CoreRgbLighting) -> Self {
        Self {
            effect: v.effect.into(),
            color: v.color.into(),
            speed: v.speed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreRazerRgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl From<RazerRgb> for CoreRazerRgb {
    fn from(v: RazerRgb) -> Self {
        Self {
            red: v.red,
            green: v.green,
            blue: v.blue,
        }
    }
}

impl From<CoreRazerRgb> for RazerRgb {
    fn from(v: CoreRazerRgb) -> Self {
        Self {
            red: v.red,
            green: v.green,
            blue: v.blue,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreRazerLighting {
    pub mode: Option<CoreRazerMode>,
    pub primary: CoreRazerRgb,
    pub secondary: CoreRazerRgb,
    pub breathing: CoreBreathingStyle,
    pub wave_direction: CoreWaveDirection,
}

impl From<RazerLighting> for CoreRazerLighting {
    fn from(v: RazerLighting) -> Self {
        Self {
            mode: v.mode.map(Into::into),
            primary: v.primary.into(),
            secondary: v.secondary.into(),
            breathing: v.breathing.into(),
            wave_direction: v.wave_direction.into(),
        }
    }
}

impl From<CoreRazerLighting> for RazerLighting {
    fn from(v: CoreRazerLighting) -> Self {
        Self {
            mode: v.mode.map(Into::into),
            primary: v.primary.into(),
            secondary: v.secondary.into(),
            breathing: v.breathing.into(),
            wave_direction: v.wave_direction.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreTriggerSettings {
    pub actuation: u8,
    pub rapid_trigger: u8,
    pub haptics: u8,
}

impl From<TriggerSettings> for CoreTriggerSettings {
    fn from(v: TriggerSettings) -> Self {
        Self {
            actuation: v.actuation,
            rapid_trigger: v.rapid_trigger,
            haptics: v.haptics,
        }
    }
}

impl From<CoreTriggerSettings> for TriggerSettings {
    fn from(v: CoreTriggerSettings) -> Self {
        Self {
            actuation: v.actuation,
            rapid_trigger: v.rapid_trigger,
            haptics: v.haptics,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreMonitorSettings {
    pub brightness: Option<f32>,
    pub volume: Option<f32>,
    pub is_muted: bool,
    pub input_sources: Option<Vec<u8>>,
}

impl From<MonitorSettings> for CoreMonitorSettings {
    fn from(v: MonitorSettings) -> Self {
        Self {
            brightness: v.brightness,
            volume: v.volume,
            is_muted: v.is_muted,
            input_sources: v.input_sources,
        }
    }
}

impl From<CoreMonitorSettings> for MonitorSettings {
    fn from(v: CoreMonitorSettings) -> Self {
        Self {
            brightness: v.brightness,
            volume: v.volume,
            is_muted: v.is_muted,
            input_sources: v.input_sources,
        }
    }
}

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

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreFanReading {
    pub index: u32,
    pub name: String,
    pub rpm: u32,
    pub max_rpm: Option<u32>,
    pub is_manual: bool,
}

impl From<FanReading> for CoreFanReading {
    fn from(v: FanReading) -> Self {
        Self {
            index: v.index as u32,
            name: v.name,
            rpm: v.rpm,
            max_rpm: v.max_rpm,
            is_manual: v.is_manual,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreThermalSnapshot {
    pub supported: bool,
    pub pressure: CoreThermalPressure,
    pub cpu_celsius: Option<f64>,
    pub gpu_celsius: Option<f64>,
    pub battery_celsius: Option<f64>,
    pub fans: Vec<CoreFanReading>,
}

impl From<ThermalSnapshot> for CoreThermalSnapshot {
    fn from(v: ThermalSnapshot) -> Self {
        Self {
            supported: v.supported,
            pressure: v.pressure.into(),
            cpu_celsius: v.cpu_celsius,
            gpu_celsius: v.gpu_celsius,
            battery_celsius: v.battery_celsius,
            fans: v.fans.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreWattageSnapshot {
    pub supported: bool,
    pub is_plugged_in: bool,
    pub is_charging: bool,
    pub battery_level: Option<u8>,
    pub system_load_watts: Option<f64>,
    pub input_watts: Option<f64>,
    pub adapter_watts: Option<u32>,
    pub battery_watts: Option<f64>,
    pub voltage: Option<f64>,
    pub amperage: Option<f64>,
    pub battery_health_percent: Option<u8>,
    pub cycle_count: Option<u32>,
    pub design_cycle_count: Option<u32>,
}

impl From<WattageSnapshot> for CoreWattageSnapshot {
    fn from(v: WattageSnapshot) -> Self {
        Self {
            supported: v.supported,
            is_plugged_in: v.is_plugged_in,
            is_charging: v.is_charging,
            battery_level: v.battery_level,
            system_load_watts: v.system_load_watts,
            input_watts: v.input_watts,
            adapter_watts: v.adapter_watts,
            battery_watts: v.battery_watts,
            voltage: v.voltage,
            amperage: v.amperage,
            battery_health_percent: v.battery_health_percent,
            cycle_count: v.cycle_count,
            design_cycle_count: v.design_cycle_count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreTelemetry {
    pub wattage: CoreWattageSnapshot,
    pub thermals: CoreThermalSnapshot,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreGameModeState {
    pub supported: bool,
    pub is_active: bool,
    pub policy: CoreGameModePolicy,
    pub backend_name: String,
}

impl From<GameModeState> for CoreGameModeState {
    fn from(v: GameModeState) -> Self {
        Self {
            supported: v.supported,
            is_active: v.is_active,
            policy: v.policy.into(),
            backend_name: v.backend_name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreCaffeineState {
    pub is_active: bool,
    pub ends_at_ms: Option<u64>,
    pub is_automatic: bool,
    pub is_manual: bool,
}

impl From<CaffeineState> for CoreCaffeineState {
    fn from(v: CaffeineState) -> Self {
        Self {
            is_active: v.is_active,
            ends_at_ms: v.ends_at_ms,
            is_automatic: v.is_automatic,
            is_manual: v.is_manual,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreDockAttachedDevice {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub icon: String,
}

impl From<DockAttachedDevice> for CoreDockAttachedDevice {
    fn from(v: DockAttachedDevice) -> Self {
        Self {
            id: v.id,
            name: v.name,
            detail: v.detail,
            icon: v.icon,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreDockPort {
    pub id: String,
    pub kind: CoreDockPortKind,
    pub number: u8,
    pub title: String,
    pub devices: Vec<CoreDockAttachedDevice>,
}

impl From<DockPort> for CoreDockPort {
    fn from(v: DockPort) -> Self {
        Self {
            id: v.id,
            kind: v.kind.into(),
            number: v.number,
            title: v.title,
            devices: v.devices.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreDockLayout {
    pub is_present: bool,
    pub thunderbolt: Vec<CoreDockPort>,
    pub usb_a: Vec<CoreDockPort>,
    pub ethernet_interface: Option<String>,
    pub ethernet_link_active: Option<bool>,
    pub serial_number: Option<String>,
}

impl From<DockLayout> for CoreDockLayout {
    fn from(v: DockLayout) -> Self {
        Self {
            is_present: v.is_present,
            thunderbolt: v.thunderbolt.into_iter().map(Into::into).collect(),
            usb_a: v.usb_a.into_iter().map(Into::into).collect(),
            ethernet_interface: v.ethernet_interface,
            ethernet_link_active: v.ethernet_link_active,
            serial_number: v.serial_number,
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
pub struct CoreMxKeyboardState {
    pub connected: bool,
    pub name: String,
    pub connection: Option<CoreAccessoryConnection>,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
    pub backlight_enabled: bool,
    pub automatic_brightness: bool,
    pub battery_saving: bool,
    pub backlight_level: u8,
    pub backlight_effect: CoreBacklightEffect,
    pub supported_effects: Vec<CoreBacklightEffect>,
    pub duration_seconds: u16,
    pub fn_inversion: Option<bool>,
    pub current_host: Option<u8>,
    pub key_actions: HashMap<u8, CoreButtonAction>,
    pub backlight_available: bool,
    pub keys: Vec<CoreMxKeyboardKey>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct CoreMxKeyboardKey {
    pub position: u8,
    pub task_id: u16,
    pub divertable: bool,
}

impl From<MxKeyboardKey> for CoreMxKeyboardKey {
    fn from(v: MxKeyboardKey) -> Self {
        Self {
            position: v.position,
            task_id: v.task_id,
            divertable: v.divertable,
        }
    }
}

impl From<MxKeyboardState> for CoreMxKeyboardState {
    fn from(v: MxKeyboardState) -> Self {
        Self {
            connected: v.connected,
            name: v.name,
            connection: v.connection.map(Into::into),
            battery_percent: v.battery_percent,
            is_charging: v.is_charging,
            backlight_enabled: v.backlight_enabled,
            automatic_brightness: v.automatic_brightness,
            battery_saving: v.battery_saving,
            backlight_level: v.backlight_level,
            backlight_effect: v.backlight_effect.into(),
            supported_effects: v.supported_effects.into_iter().map(Into::into).collect(),
            duration_seconds: v.duration_seconds,
            fn_inversion: v.fn_inversion,
            current_host: v.current_host,
            key_actions: v.key_actions.into_iter().map(|(k, a)| (k, a.into())).collect(),
            backlight_available: v.backlight_available,
            keys: v.keys.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreLogitechGMouseState {
    pub connected: bool,
    pub name: String,
    pub connection: Option<CoreAccessoryConnection>,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
    pub dpi: u16,
    pub min_dpi: u16,
    pub max_dpi: u16,
    pub report_rate_hz: u16,
    pub supported_report_rates: Vec<u16>,
    pub lift_off_distance: u8,
    pub triggers: Option<CoreTriggerSettings>,
    pub back_button_action: CoreButtonAction,
    pub forward_button_action: CoreButtonAction,
    pub saves_to_onboard_profile: bool,
}

impl From<LogitechGMouseState> for CoreLogitechGMouseState {
    fn from(v: LogitechGMouseState) -> Self {
        Self {
            connected: v.connected,
            name: v.name,
            connection: v.connection.map(Into::into),
            battery_percent: v.battery_percent,
            is_charging: v.is_charging,
            dpi: v.dpi,
            min_dpi: v.min_dpi,
            max_dpi: v.max_dpi,
            report_rate_hz: v.report_rate_hz,
            supported_report_rates: v.supported_report_rates,
            lift_off_distance: v.lift_off_distance,
            triggers: v.triggers.map(Into::into),
            back_button_action: v.back_button_action.into(),
            forward_button_action: v.forward_button_action.into(),
            saves_to_onboard_profile: v.saves_to_onboard_profile,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreLogitechGKeyboardState {
    pub connected: bool,
    pub name: String,
    pub connection: Option<CoreAccessoryConnection>,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
    pub brightness: u16,
    pub max_brightness: u16,
    pub lighting: CoreRgbLighting,
    pub supported_effects: Vec<CoreRgbEffect>,
    pub game_mode_on: bool,
}

impl From<LogitechGKeyboardState> for CoreLogitechGKeyboardState {
    fn from(v: LogitechGKeyboardState) -> Self {
        Self {
            connected: v.connected,
            name: v.name,
            connection: v.connection.map(Into::into),
            battery_percent: v.battery_percent,
            is_charging: v.is_charging,
            brightness: v.brightness,
            max_brightness: v.max_brightness,
            lighting: v.lighting.into(),
            supported_effects: v.supported_effects.into_iter().map(Into::into).collect(),
            game_mode_on: v.game_mode_on,
        }
    }
}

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

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreRazerDockState {
    pub connected: bool,
    pub name: String,
    pub firmware: Option<String>,
    pub serial_number: Option<String>,
    pub brightness: Option<u8>,
    pub lighting: Option<CoreRazerLighting>,
    pub ports: CoreDockLayout,
}

impl From<RazerDockState> for CoreRazerDockState {
    fn from(v: RazerDockState) -> Self {
        Self {
            connected: v.connected,
            name: v.name,
            firmware: v.firmware,
            serial_number: v.serial_number,
            brightness: v.brightness,
            lighting: v.lighting.map(Into::into),
            ports: v.ports.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreSatechiHubState {
    pub connected: bool,
    pub name: String,
    pub ports: CoreDockLayout,
}

impl From<SatechiHubState> for CoreSatechiHubState {
    fn from(v: SatechiHubState) -> Self {
        Self {
            connected: v.connected,
            name: v.name,
            ports: v.ports.into(),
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

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreHotkeyBinding {
    pub action: String,
    pub label: String,
    pub accelerator: Option<String>,
}

impl From<HotkeyBinding> for CoreHotkeyBinding {
    fn from(v: HotkeyBinding) -> Self {
        Self {
            action: v.action,
            label: v.label,
            accelerator: v.accelerator,
        }
    }
}

impl From<CoreHotkeyBinding> for HotkeyBinding {
    fn from(v: CoreHotkeyBinding) -> Self {
        Self {
            action: v.action,
            label: v.label,
            accelerator: v.accelerator,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreWirelessConnectionMode {
    SameNetwork,
    HotspotSharedInternet,
    HotspotScreenOnly,
}

impl From<WirelessConnectionMode> for CoreWirelessConnectionMode {
    fn from(v: WirelessConnectionMode) -> Self {
        match v {
            WirelessConnectionMode::SameNetwork => Self::SameNetwork,
            WirelessConnectionMode::HotspotSharedInternet => Self::HotspotSharedInternet,
            WirelessConnectionMode::HotspotScreenOnly => Self::HotspotScreenOnly,
        }
    }
}

impl From<CoreWirelessConnectionMode> for WirelessConnectionMode {
    fn from(v: CoreWirelessConnectionMode) -> Self {
        match v {
            CoreWirelessConnectionMode::SameNetwork => Self::SameNetwork,
            CoreWirelessConnectionMode::HotspotSharedInternet => Self::HotspotSharedInternet,
            CoreWirelessConnectionMode::HotspotScreenOnly => Self::HotspotScreenOnly,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreWirelessDisplaySource {
    VirtualExtended,
    MainDisplayMirror,
}

impl From<WirelessDisplaySource> for CoreWirelessDisplaySource {
    fn from(v: WirelessDisplaySource) -> Self {
        match v {
            WirelessDisplaySource::VirtualExtended => Self::VirtualExtended,
            WirelessDisplaySource::MainDisplayMirror => Self::MainDisplayMirror,
        }
    }
}

impl From<CoreWirelessDisplaySource> for WirelessDisplaySource {
    fn from(v: CoreWirelessDisplaySource) -> Self {
        match v {
            CoreWirelessDisplaySource::VirtualExtended => Self::VirtualExtended,
            CoreWirelessDisplaySource::MainDisplayMirror => Self::MainDisplayMirror,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreWirelessDisplayPreset {
    TeslaModel3Y,
    TeslaFullBrowser,
    IpadPro13,
    IpadAir11,
    Fhd16x9,
    Qhd16x9,
    Wuxga16x10,
    Hd720p,
    Ultrawide,
}

impl From<WirelessDisplayPreset> for CoreWirelessDisplayPreset {
    fn from(v: WirelessDisplayPreset) -> Self {
        match v {
            WirelessDisplayPreset::TeslaModel3Y => Self::TeslaModel3Y,
            WirelessDisplayPreset::TeslaFullBrowser => Self::TeslaFullBrowser,
            WirelessDisplayPreset::IpadPro13 => Self::IpadPro13,
            WirelessDisplayPreset::IpadAir11 => Self::IpadAir11,
            WirelessDisplayPreset::Fhd16x9 => Self::Fhd16x9,
            WirelessDisplayPreset::Qhd16x9 => Self::Qhd16x9,
            WirelessDisplayPreset::Wuxga16x10 => Self::Wuxga16x10,
            WirelessDisplayPreset::Hd720p => Self::Hd720p,
            WirelessDisplayPreset::Ultrawide => Self::Ultrawide,
        }
    }
}

impl From<CoreWirelessDisplayPreset> for WirelessDisplayPreset {
    fn from(v: CoreWirelessDisplayPreset) -> Self {
        match v {
            CoreWirelessDisplayPreset::TeslaModel3Y => Self::TeslaModel3Y,
            CoreWirelessDisplayPreset::TeslaFullBrowser => Self::TeslaFullBrowser,
            CoreWirelessDisplayPreset::IpadPro13 => Self::IpadPro13,
            CoreWirelessDisplayPreset::IpadAir11 => Self::IpadAir11,
            CoreWirelessDisplayPreset::Fhd16x9 => Self::Fhd16x9,
            CoreWirelessDisplayPreset::Qhd16x9 => Self::Qhd16x9,
            CoreWirelessDisplayPreset::Wuxga16x10 => Self::Wuxga16x10,
            CoreWirelessDisplayPreset::Hd720p => Self::Hd720p,
            CoreWirelessDisplayPreset::Ultrawide => Self::Ultrawide,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreWirelessDisplayScale {
    Compact,
    Standard,
    Crisp,
    Retina,
}

impl From<WirelessDisplayScale> for CoreWirelessDisplayScale {
    fn from(v: WirelessDisplayScale) -> Self {
        match v {
            WirelessDisplayScale::Compact => Self::Compact,
            WirelessDisplayScale::Standard => Self::Standard,
            WirelessDisplayScale::Crisp => Self::Crisp,
            WirelessDisplayScale::Retina => Self::Retina,
        }
    }
}

impl From<CoreWirelessDisplayScale> for WirelessDisplayScale {
    fn from(v: CoreWirelessDisplayScale) -> Self {
        match v {
            CoreWirelessDisplayScale::Compact => Self::Compact,
            CoreWirelessDisplayScale::Standard => Self::Standard,
            CoreWirelessDisplayScale::Crisp => Self::Crisp,
            CoreWirelessDisplayScale::Retina => Self::Retina,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreWirelessDisplaySettings {
    pub connection_mode: CoreWirelessConnectionMode,
    pub server_port: u16,
    pub captive_portal_bypass: bool,
    pub source: CoreWirelessDisplaySource,
    pub preset: CoreWirelessDisplayPreset,
    pub scale: CoreWirelessDisplayScale,
    pub fps: u32,
    pub jpeg_quality: f64,
    pub allow_touch: bool,
}

impl From<WirelessDisplaySettings> for CoreWirelessDisplaySettings {
    fn from(v: WirelessDisplaySettings) -> Self {
        Self {
            connection_mode: v.connection_mode.into(),
            server_port: v.server_port,
            captive_portal_bypass: v.captive_portal_bypass,
            source: v.source.into(),
            preset: v.preset.into(),
            scale: v.scale.into(),
            fps: v.fps,
            jpeg_quality: v.jpeg_quality,
            allow_touch: v.allow_touch,
        }
    }
}

impl From<CoreWirelessDisplaySettings> for WirelessDisplaySettings {
    fn from(v: CoreWirelessDisplaySettings) -> Self {
        Self {
            connection_mode: v.connection_mode.into(),
            server_port: v.server_port,
            captive_portal_bypass: v.captive_portal_bypass,
            source: v.source.into(),
            preset: v.preset.into(),
            scale: v.scale.into(),
            fps: v.fps,
            jpeg_quality: v.jpeg_quality,
            allow_touch: v.allow_touch,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CoreMacHotkey {
    pub action: String,
    pub key_code: u32,
    pub carbon_modifiers: u32,
    pub key_label: String,
}

impl From<MacHotkey> for CoreMacHotkey {
    fn from(v: MacHotkey) -> Self {
        Self {
            action: v.action,
            key_code: v.key_code,
            carbon_modifiers: v.carbon_modifiers,
            key_label: v.key_label,
        }
    }
}

impl From<CoreMacHotkey> for MacHotkey {
    fn from(v: CoreMacHotkey) -> Self {
        Self {
            action: v.action,
            key_code: v.key_code,
            carbon_modifiers: v.carbon_modifiers,
            key_label: v.key_label,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreAppPreferences {
    pub show_accessories_card: bool,
    pub show_wattage_meter: bool,
    pub show_battery_health: bool,
    pub show_thermals: bool,
    pub auto_turn_off_builtin: bool,
    pub show_input_switching: bool,
    pub media_keys_control_pointer_display: bool,
    pub launch_at_login: bool,
    pub low_battery_alert_enabled: bool,
    pub low_battery_threshold: u8,
    pub caffeine_with_external_display: bool,
    pub caffeine_on_power_adapter: bool,
    pub caffeine_while_streaming: bool,
    pub turn_off_keyboard_with_screen: bool,
    pub quit_app_on_last_window_closed: bool,
    pub switch_audio_to_monitor: bool,
    pub show_menu_bar_icon: bool,
    pub show_dock_icon: bool,
    pub show_wireless_display_card: bool,
    pub show_resolution_menu: bool,
    pub menu_bar_stat: CoreMenuBarStat,
    pub brightness_automation: CoreBrightnessAutomation,
    pub schedule_night_start: u16,
    pub schedule_day_start: u16,
    pub schedule_day_brightness: f32,
    pub schedule_night_brightness: f32,
    pub mac_hotkeys: Vec<CoreMacHotkey>,
    pub wireless_display: CoreWirelessDisplaySettings,
    pub daemon_port: u16,
    pub hotkeys: Vec<CoreHotkeyBinding>,
    pub monitor_settings: HashMap<String, CoreMonitorSettings>,
}

impl From<AppPreferences> for CoreAppPreferences {
    fn from(v: AppPreferences) -> Self {
        Self {
            show_accessories_card: v.show_accessories_card,
            show_wattage_meter: v.show_wattage_meter,
            show_battery_health: v.show_battery_health,
            show_thermals: v.show_thermals,
            auto_turn_off_builtin: v.auto_turn_off_builtin,
            show_input_switching: v.show_input_switching,
            media_keys_control_pointer_display: v.media_keys_control_pointer_display,
            launch_at_login: v.launch_at_login,
            low_battery_alert_enabled: v.low_battery_alert_enabled,
            low_battery_threshold: v.low_battery_threshold,
            caffeine_with_external_display: v.caffeine_with_external_display,
            caffeine_on_power_adapter: v.caffeine_on_power_adapter,
            caffeine_while_streaming: v.caffeine_while_streaming,
            turn_off_keyboard_with_screen: v.turn_off_keyboard_with_screen,
            quit_app_on_last_window_closed: v.quit_app_on_last_window_closed,
            switch_audio_to_monitor: v.switch_audio_to_monitor,
            show_menu_bar_icon: v.show_menu_bar_icon,
            show_dock_icon: v.show_dock_icon,
            show_wireless_display_card: v.show_wireless_display_card,
            show_resolution_menu: v.show_resolution_menu,
            menu_bar_stat: v.menu_bar_stat.into(),
            brightness_automation: v.brightness_automation.into(),
            schedule_night_start: v.schedule_night_start,
            schedule_day_start: v.schedule_day_start,
            schedule_day_brightness: v.schedule_day_brightness,
            schedule_night_brightness: v.schedule_night_brightness,
            mac_hotkeys: v.mac_hotkeys.into_iter().map(Into::into).collect(),
            wireless_display: v.wireless_display.into(),
            daemon_port: v.daemon_port,
            hotkeys: v.hotkeys.into_iter().map(Into::into).collect(),
            monitor_settings: v
                .monitor_settings
                .into_iter()
                .map(|(k, s)| (k, s.into()))
                .collect(),
        }
    }
}

impl From<CoreAppPreferences> for AppPreferences {
    fn from(v: CoreAppPreferences) -> Self {
        Self {
            show_accessories_card: v.show_accessories_card,
            show_wattage_meter: v.show_wattage_meter,
            show_battery_health: v.show_battery_health,
            show_thermals: v.show_thermals,
            auto_turn_off_builtin: v.auto_turn_off_builtin,
            show_input_switching: v.show_input_switching,
            media_keys_control_pointer_display: v.media_keys_control_pointer_display,
            launch_at_login: v.launch_at_login,
            low_battery_alert_enabled: v.low_battery_alert_enabled,
            low_battery_threshold: v.low_battery_threshold,
            caffeine_with_external_display: v.caffeine_with_external_display,
            caffeine_on_power_adapter: v.caffeine_on_power_adapter,
            caffeine_while_streaming: v.caffeine_while_streaming,
            turn_off_keyboard_with_screen: v.turn_off_keyboard_with_screen,
            quit_app_on_last_window_closed: v.quit_app_on_last_window_closed,
            switch_audio_to_monitor: v.switch_audio_to_monitor,
            show_menu_bar_icon: v.show_menu_bar_icon,
            show_dock_icon: v.show_dock_icon,
            show_wireless_display_card: v.show_wireless_display_card,
            show_resolution_menu: v.show_resolution_menu,
            menu_bar_stat: v.menu_bar_stat.into(),
            brightness_automation: v.brightness_automation.into(),
            schedule_night_start: v.schedule_night_start,
            schedule_day_start: v.schedule_day_start,
            schedule_day_brightness: v.schedule_day_brightness,
            schedule_night_brightness: v.schedule_night_brightness,
            mac_hotkeys: v.mac_hotkeys.into_iter().map(Into::into).collect(),
            wireless_display: v.wireless_display.into(),
            daemon_port: v.daemon_port,
            hotkeys: v.hotkeys.into_iter().map(Into::into).collect(),
            monitor_settings: v
                .monitor_settings
                .into_iter()
                .map(|(k, s)| (k, s.into()))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreAppSnapshot {
    pub platform: String,
    pub is_steamos: bool,
    pub displays: Vec<CoreExternalDisplayInfo>,
    pub builtin_display: CoreBuiltinDisplayState,
    pub accessories: CoreAccessoriesSnapshot,
    pub wattage: CoreWattageSnapshot,
    pub thermals: CoreThermalSnapshot,
    pub caffeine: CoreCaffeineState,
    pub game_mode: CoreGameModeState,
    pub preferences: CoreAppPreferences,
}

impl From<AppSnapshot> for CoreAppSnapshot {
    fn from(v: AppSnapshot) -> Self {
        Self {
            platform: v.platform,
            is_steamos: v.is_steamos,
            displays: v.displays.into_iter().map(Into::into).collect(),
            builtin_display: v.builtin_display.into(),
            accessories: v.accessories.into(),
            wattage: v.wattage.into(),
            thermals: v.thermals.into(),
            caffeine: v.caffeine.into(),
            game_mode: v.game_mode.into(),
            preferences: v.preferences.into(),
        }
    }
}

// MARK: - Free helpers (no hardware side-effects; ideal for version checks & tests)

#[uniffi::export]
pub fn aeron_engine_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[uniffi::export]
pub fn aeron_default_preferences() -> CoreAppPreferences {
    AppPreferences::default().into()
}

/// The saved preferences, read from disk without starting an engine. The app reads them at
/// launch, before the engine (which opens HID devices) is up.
#[uniffi::export]
pub fn aeron_load_preferences() -> CoreAppPreferences {
    aeron_platform::load_preferences().into()
}

/// Writes the preferences file at once, without an engine. Once an engine runs, change
/// preferences through `AeronEngine::set_preferences` so its copy stays current.
#[uniffi::export]
pub fn aeron_save_preferences(prefs: CoreAppPreferences) {
    aeron_platform::save_preferences(&prefs.into());
}

/// The MCCS name of a display input source (VCP 0x60 value), e.g. "HDMI 1".
#[uniffi::export]
pub fn ddc_input_source_name(code: u8) -> String {
    aeron_protocols::ddc::input_source_name(code)
}

/// Inputs to offer when a monitor doesn't list its own.
#[uniffi::export]
pub fn ddc_common_input_sources() -> Vec<u8> {
    aeron_protocols::ddc::COMMON_INPUT_SOURCES.to_vec()
}

/// What the Mac app observed about its screens; see `display_policy::ScreenObservation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct CoreScreenObservation {
    pub builtin_present: bool,
    pub builtin_off: bool,
    pub external_count: u32,
    pub previous_external_count: u32,
    pub external_added: bool,
    pub known_externals_recorded: bool,
    pub any_known_external_active: bool,
    pub virtual_display_active: bool,
    pub transitioning: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreBuiltinAction {
    Keep,
    TurnOff,
    TurnOn,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum CoreInitialLevel {
    Set { level: f32 },
    ReadFromMonitor,
    Keep,
}

impl From<aeron_platform::display_policy::InitialLevel> for CoreInitialLevel {
    fn from(v: aeron_platform::display_policy::InitialLevel) -> Self {
        use aeron_platform::display_policy::InitialLevel;
        match v {
            InitialLevel::Set(level) => Self::Set { level },
            InitialLevel::ReadFromMonitor => Self::ReadFromMonitor,
            InitialLevel::Keep => Self::Keep,
        }
    }
}

/// Whether to turn the built-in screen off or back on.
#[uniffi::export]
pub fn display_builtin_action(observation: CoreScreenObservation, auto_turn_off: bool) -> CoreBuiltinAction {
    use aeron_platform::display_policy::{builtin_action, BuiltinAction, ScreenObservation};
    let o = observation;
    let decided = builtin_action(
        &ScreenObservation {
            builtin_present: o.builtin_present,
            builtin_off: o.builtin_off,
            external_count: o.external_count as usize,
            previous_external_count: o.previous_external_count as usize,
            external_added: o.external_added,
            known_externals_recorded: o.known_externals_recorded,
            any_known_external_active: o.any_known_external_active,
            virtual_display_active: o.virtual_display_active,
            transitioning: o.transitioning,
        },
        auto_turn_off,
    );
    match decided {
        BuiltinAction::Keep => CoreBuiltinAction::Keep,
        BuiltinAction::TurnOff => CoreBuiltinAction::TurnOff,
        BuiltinAction::TurnOn => CoreBuiltinAction::TurnOn,
    }
}

/// A newly connected monitor's brightness: automation, then its saved level, then its own.
#[uniffi::export]
pub fn display_initial_brightness(automation: Option<f32>, saved: Option<f32>, native: bool, has_ddc: bool) -> CoreInitialLevel {
    aeron_platform::display_policy::initial_brightness(automation, saved, native, has_ddc).into()
}

/// The level brightness automation wants now given these settings, or nil when it's off.
#[uniffi::export]
pub fn display_automation_level(prefs: CoreAppPreferences, builtin_level: Option<f32>, minute_of_day: u16) -> Option<f32> {
    aeron_platform::display_policy::automation_level(&prefs.into(), builtin_level, minute_of_day)
}

/// What brightness automation last applied; see `display_policy::AutomationMemory`.
#[derive(Debug, Clone, Copy, PartialEq, Default, uniffi::Record)]
pub struct CoreAutomationMemory {
    pub last_matched: Option<f32>,
    pub last_was_night: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct CoreAutomationStep {
    /// The level to apply to every external monitor now, if any.
    pub level: Option<f32>,
    /// Pass this back next time.
    pub memory: CoreAutomationMemory,
}

/// Brightness automation's next step. It acts only on a change: following the built-in screen on
/// every 1% move, the schedule at day/night transitions.
#[uniffi::export]
pub fn display_automation_step(
    prefs: CoreAppPreferences,
    memory: CoreAutomationMemory,
    builtin_level: Option<f32>,
    minute_of_day: u16,
    has_externals: bool,
) -> CoreAutomationStep {
    let mut kept = aeron_platform::display_policy::AutomationMemory {
        last_matched: memory.last_matched,
        last_was_night: memory.last_was_night,
    };
    let level = aeron_platform::display_policy::automation_step(&prefs.into(), &mut kept, builtin_level, minute_of_day, has_externals);
    CoreAutomationStep {
        level,
        memory: CoreAutomationMemory { last_matched: kept.last_matched, last_was_night: kept.last_was_night },
    }
}

/// A newly connected monitor's volume: its saved level, else its own.
#[uniffi::export]
pub fn display_initial_volume(saved: Option<f32>, has_ddc: bool) -> CoreInitialLevel {
    aeron_platform::display_policy::initial_volume(saved, has_ddc).into()
}

/// A low-battery notification to show, decided by the engine.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CoreLowBatteryAlert {
    /// Stable per accessory, for replacing an earlier notification.
    pub id: String,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct CoreVcpValue {
    pub current: u16,
    pub max: u16,
}

// MARK: - Shared Full Engine Object

/// Thread-safe UniFFI wrapper around `aeron_platform::AeronCore`.
#[derive(uniffi::Object)]
pub struct AeronEngine {
    core: AeronCore,
}

#[uniffi::export]
impl AeronEngine {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        EXPORTED_HOST_ACTION.store(KEEP_HOST_ACTION_EXPORT as *mut (), Ordering::Relaxed);
        Arc::new(Self {
            core: AeronCore::for_menu_bar(),
        })
    }

    pub fn snapshot(&self) -> CoreAppSnapshot {
        self.core.snapshot().into()
    }

    /// Accessory state only. `snapshot` also reads displays and sensors.
    /// Power and temperatures only, for the sensor cards and menu bar stats.
    pub fn telemetry(&self) -> CoreTelemetry {
        let (wattage, thermals) = self.core.telemetry();
        CoreTelemetry {
            wattage: wattage.into(),
            thermals: thermals.into(),
        }
    }

    pub fn accessories_snapshot(&self) -> CoreAccessoriesSnapshot {
        self.core.accessories_snapshot().into()
    }

    /// Blocks until accessory state is newer than version `seen` and returns the new version.
    /// Pass 0 for the current version at once. Call it on a dedicated thread, never the main one.
    pub fn wait_for_accessories_change(&self, seen: u64) -> u64 {
        self.core.wait_for_accessories_change(seen)
    }

    pub fn snapshot_json(&self) -> Result<String, AeronEngineError> {
        serde_json::to_string(&self.core.snapshot())
            .map_err(|err| AeronEngineError::OperationFailed {
                message: err.to_string(),
            })
    }

    pub fn refresh_all(&self) -> CoreAppSnapshot {
        self.core.refresh_all().into()
    }

    pub fn refresh_accessories_and_docks(&self) {
        self.core.refresh_accessories_and_docks();
    }

    pub fn system_did_wake(&self) {
        self.core.system_did_wake();
    }

    pub fn set_display_brightness(
        &self,
        display_id: String,
        level: f32,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_display_brightness(&display_id, level)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn step_all_brightness(&self, delta: f32) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .step_all_brightness(delta)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn set_display_volume(
        &self,
        display_id: String,
        level: f32,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_display_volume(&display_id, level)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn set_display_muted(
        &self,
        display_id: String,
        muted: bool,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_display_muted(&display_id, muted)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn set_display_input(
        &self,
        display_id: String,
        input_code: u8,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_display_input(&display_id, input_code)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn set_builtin_display_enabled(
        &self,
        enabled: bool,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_builtin_display_enabled(enabled)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn toggle_builtin_display(&self) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .toggle_builtin_display()
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn set_caffeine(
        &self,
        active: bool,
        duration_seconds: Option<u64>,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_caffeine(active, duration_seconds)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn toggle_caffeine(&self) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .toggle_caffeine()
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn set_game_mode_policy(
        &self,
        policy: CoreGameModePolicy,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_game_mode_policy(policy.into())
            .map(Into::into)
            .map_err(Into::into)
    }

    /// Whether the display answers DDC/CI. Blocks briefly; call off the main thread.
    pub fn display_has_ddc(&self, display_id: String) -> bool {
        self.core.display_has_ddc(&display_id)
    }

    /// Reads one DDC/CI value. Blocks for tens of milliseconds; call off the main thread.
    pub fn read_display_vcp(&self, display_id: String, vcp: u8) -> Option<CoreVcpValue> {
        self.core
            .read_display_vcp(&display_id, vcp)
            .map(|value| CoreVcpValue { current: value.current, max: value.max })
    }

    /// The inputs the display lists. Takes a few seconds; call off the main thread and cache it.
    pub fn display_input_sources(&self, display_id: String) -> Option<Vec<u8>> {
        self.core.display_input_sources(&display_id)
    }

    /// Low-battery notifications due now. Call after each accessories change and show them.
    pub fn take_low_battery_alerts(&self) -> Vec<CoreLowBatteryAlert> {
        self.core
            .take_low_battery_alerts()
            .into_iter()
            .map(|alert| CoreLowBatteryAlert {
                id: alert.id.to_string(),
                title: alert.title(),
                body: alert.body(),
            })
            .collect()
    }

    /// Game Mode alone, without a full snapshot. `refresh` skips the short cache.
    pub fn game_mode(&self, refresh: bool) -> CoreGameModeState {
        self.core.game_mode_state(refresh).into()
    }

    pub fn set_game_mode(&self, policy: CoreGameModePolicy) -> Result<CoreGameModeState, AeronEngineError> {
        self.core
            .set_game_mode(policy.into())
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn toggle_game_mode_forced(&self) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .toggle_game_mode_forced()
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn update_preferences(&self, prefs: CoreAppPreferences) -> CoreAppSnapshot {
        self.core.update_preferences(prefs.into()).into()
    }

    pub fn preferences(&self) -> CoreAppPreferences {
        self.core.preferences().into()
    }

    /// Replaces the preferences and returns the keep-awake state they lead to. The file is
    /// written shortly after, so a dragged slider writes once.
    pub fn set_preferences(&self, prefs: CoreAppPreferences) -> CoreCaffeineState {
        self.core.set_preferences(prefs.into());
        self.core.keep_awake_state().into()
    }

    // MARK: - Keep awake

    /// Keep-awake state. Ends a timer whose time is up.
    pub fn keep_awake_state(&self) -> CoreCaffeineState {
        self.core.keep_awake_state().into()
    }

    /// Manual keep-awake: on until turned off, or for `duration_seconds`.
    pub fn set_keep_awake(
        &self,
        active: bool,
        duration_seconds: Option<u64>,
    ) -> Result<CoreCaffeineState, AeronEngineError> {
        self.core
            .set_keep_awake(active, duration_seconds)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn toggle_keep_awake(&self) -> Result<CoreCaffeineState, AeronEngineError> {
        self.core.toggle_keep_awake().map(Into::into).map_err(Into::into)
    }

    /// Reports the facts the keep-awake rules need. Call it whenever one changes.
    pub fn set_keep_awake_conditions(
        &self,
        external_display_connected: bool,
        on_power_adapter: bool,
        wireless_display_streaming: bool,
    ) -> Result<CoreCaffeineState, AeronEngineError> {
        self.core
            .set_keep_awake_conditions(KeepAwakeConditions {
                external_display_connected,
                on_power_adapter,
                wireless_display_streaming,
            })
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn prepare_for_termination(&self) {
        self.core.prepare_for_termination();
    }

    // MARK: - Accessories

    pub fn set_mx_master_dpi(&self, dpi: u16) -> CoreAppSnapshot {
        self.core.set_mx_master_dpi(dpi).into()
    }

    pub fn set_mx_master_smart_shift(
        &self,
        wheel_mode: CoreWheelMode,
        smart_shift_enabled: bool,
        threshold: u8,
    ) -> CoreAppSnapshot {
        self.core
            .set_mx_master_smart_shift(wheel_mode.into(), smart_shift_enabled, threshold)
            .into()
    }

    pub fn set_mx_master_options(&self, opts: CoreMxMasterOptions) -> CoreAppSnapshot {
        self.core.set_mx_master_options(opts.into()).into()
    }

    pub fn set_logitech_g_dpi(&self, dpi: u16) -> CoreAppSnapshot {
        self.core.set_logitech_g_dpi(dpi).into()
    }

    pub fn set_logitech_g_report_rate(&self, hz: u16) -> CoreAppSnapshot {
        self.core.set_logitech_g_report_rate(hz).into()
    }

    pub fn set_logitech_g_triggers(&self, triggers: CoreTriggerSettings) -> CoreAppSnapshot {
        self.core.set_logitech_g_triggers(triggers.into()).into()
    }

    pub fn set_logitech_g_options(
        &self,
        back_button: CoreButtonAction,
        forward_button: CoreButtonAction,
        saves_to_onboard_profile: bool,
    ) -> CoreAppSnapshot {
        self.core
            .set_logitech_g_options(
                back_button.into(),
                forward_button.into(),
                saves_to_onboard_profile,
            )
            .into()
    }

    pub fn set_mx_keyboard_backlight(
        &self,
        enabled: bool,
        auto_brightness: bool,
        battery_saving: bool,
        level: u8,
        duration_seconds: u16,
        effect: CoreBacklightEffect,
    ) -> CoreAppSnapshot {
        self.core
            .set_mx_keyboard_backlight(
                enabled,
                auto_brightness,
                battery_saving,
                level,
                duration_seconds,
                effect.into(),
            )
            .into()
    }

    pub fn set_mx_keyboard_fn_inversion(&self, standard_fn: bool) -> CoreAppSnapshot {
        self.core
            .set_mx_keyboard_fn_inversion(standard_fn)
            .into()
    }

    pub fn set_mx_keyboard_key_action(
        &self,
        position: u8,
        action: CoreButtonAction,
    ) -> CoreAppSnapshot {
        self.core
            .set_mx_keyboard_key_action(position, action.into())
            .into()
    }

    pub fn set_g_keyboard_lighting(
        &self,
        brightness: u16,
        lighting: CoreRgbLighting,
    ) -> CoreAppSnapshot {
        self.core
            .set_g_keyboard_lighting(brightness, lighting.into())
            .into()
    }

    pub fn set_keychron_settings(
        &self,
        active_stage: u8,
        dpi: u16,
        report_rate_hz: u16,
        lift_off_mm: u8,
        motion_sync: bool,
        angle_snapping: bool,
    ) -> CoreAppSnapshot {
        self.core
            .set_keychron_settings(
                active_stage,
                dpi,
                report_rate_hz,
                lift_off_mm,
                motion_sync,
                angle_snapping,
            )
            .into()
    }

    pub fn set_keychron_side_buttons(
        &self,
        back_button: CoreButtonAction,
        forward_button: CoreButtonAction,
    ) -> CoreAppSnapshot {
        self.core
            .set_keychron_side_buttons(back_button.into(), forward_button.into())
            .into()
    }

    pub fn set_razer_dock_lighting(
        &self,
        brightness: Option<u8>,
        lighting: Option<CoreRazerLighting>,
    ) -> CoreAppSnapshot {
        self.core
            .set_razer_dock_lighting(brightness, lighting.map(Into::into))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_round_trip_preserves_fields() {
        let original = AppPreferences::default();
        let ffi: CoreAppPreferences = original.clone().into();
        let back: AppPreferences = ffi.into();
        assert_eq!(original, back);
    }

    #[test]
    fn mac_preferences_round_trip() {
        let original = AppPreferences {
            caffeine_while_streaming: false,
            show_dock_icon: true,
            menu_bar_stat: aeron_protocols::models::MenuBarStat::CpuTemperature,
            brightness_automation: BrightnessAutomation::Schedule,
            schedule_night_start: 22 * 60 + 30,
            schedule_day_brightness: 0.65,
            mac_hotkeys: vec![],
            wireless_display: WirelessDisplaySettings {
                connection_mode: WirelessConnectionMode::HotspotScreenOnly,
                preset: WirelessDisplayPreset::Wuxga16x10,
                scale: WirelessDisplayScale::Retina,
                source: WirelessDisplaySource::MainDisplayMirror,
                jpeg_quality: 0.5,
                ..WirelessDisplaySettings::default()
            },
            ..AppPreferences::default()
        };
        let back: AppPreferences = CoreAppPreferences::from(original.clone()).into();
        assert_eq!(original, back);
    }

    #[test]
    fn engine_version_matches_workspace() {
        assert!(!aeron_engine_version().is_empty());
    }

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
