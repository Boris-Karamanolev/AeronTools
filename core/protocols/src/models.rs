//! Shared cross-platform application state, telemetry, display, caffeine, game mode,
//! and hotkey models mirroring AeronTools (excluding macOS-only Wireless Display).

use serde::de::{DeserializeOwned, IntoDeserializer};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;

use crate::dock_topology::DockLayout;
use crate::hidpp::MxWheelMode;
use crate::logitech_g::TriggerSettings;
use crate::logitech_keyboard::{BacklightEffect, RgbColor, RgbEffect, RgbLighting};
use crate::razer_chroma::RazerLighting;

/// Persisted per-monitor settings keyed by EDID identity.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreMonitorSettings"))]
#[serde(rename_all = "camelCase")]
pub struct MonitorSettings {
    pub brightness: Option<f32>,
    pub volume: Option<f32>,
    #[serde(default)]
    pub is_muted: bool,
    pub input_sources: Option<Vec<u8>>,
}

fn default_true() -> bool {
    true
}

fn default_low_battery_threshold() -> u8 {
    15
}

/// Reads a unit enum, taking its default for a value this build doesn't know (one written by a
/// newer version), so one unknown setting doesn't throw away the whole file.
fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let name = String::deserialize(deserializer)?;
    let value: serde::de::value::StringDeserializer<serde::de::value::Error> = name.into_deserializer();
    Ok(T::deserialize(value).unwrap_or_default())
}

fn default_mac_hotkeys() -> Vec<MacHotkey> {
    vec![MacHotkey {
        action: "restoreBuiltinScreen".into(),
        // ⇧⌘D: kVK_ANSI_D, shiftKey | cmdKey.
        key_code: 0x02,
        carbon_modifiers: 0x0200 | 0x0100,
        key_label: "D".into(),
    }]
}

fn default_schedule_night_start() -> u16 {
    21 * 60
}

fn default_schedule_day_start() -> u16 {
    7 * 60
}

fn default_schedule_day_brightness() -> f32 {
    0.8
}

fn default_schedule_night_brightness() -> f32 {
    0.3
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputSourceOption {
    pub code: u8,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalDisplayInfo {
    pub id: String,
    pub settings_key: String,
    pub name: String,
    pub brightness: f32,
    pub volume: f32,
    pub is_muted: bool,
    pub input_sources: Vec<InputSourceOption>,
    pub current_input: Option<u8>,
    pub has_hardware_control: bool,
    pub is_builtin: bool,
    pub is_enabled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreBuiltinDisplayState"))]
#[serde(rename_all = "camelCase")]
pub struct BuiltinDisplayState {
    pub present: bool,
    pub is_turned_off: bool,
    pub can_turn_off: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreThermalPressure"))]
#[serde(rename_all = "camelCase")]
pub enum ThermalPressure {
    Nominal,
    Fair,
    Serious,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreFanReading"))]
#[serde(rename_all = "camelCase")]
pub struct FanReading {
    pub index: u32,
    pub name: String,
    pub rpm: u32,
    pub max_rpm: Option<u32>,
    /// Software set the fan's speed instead of the system.
    #[serde(default)]
    pub is_manual: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreThermalSnapshot"))]
#[serde(rename_all = "camelCase")]
pub struct ThermalSnapshot {
    pub supported: bool,
    pub pressure: ThermalPressure,
    pub cpu_celsius: Option<f64>,
    pub gpu_celsius: Option<f64>,
    pub battery_celsius: Option<f64>,
    pub fans: Vec<FanReading>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreWattageSnapshot"))]
#[serde(rename_all = "camelCase")]
pub struct WattageSnapshot {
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
    /// The cycle count the battery is rated for.
    #[serde(default)]
    pub design_cycle_count: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreGameModePolicy"))]
#[serde(rename_all = "camelCase")]
pub enum GameModePolicy {
    Automatic,
    ForcedOn,
    ForcedOff,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreGameModeState"))]
#[serde(rename_all = "camelCase")]
pub struct GameModeState {
    pub supported: bool,
    pub is_active: bool,
    pub policy: GameModePolicy,
    pub backend_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreCaffeineState"))]
#[serde(rename_all = "camelCase")]
pub struct CaffeineState {
    /// Keep-awake is on, by hand or by a rule. This is what holds the system awake.
    pub is_active: bool,
    /// Unix timestamp in milliseconds when timed caffeine ends (`None` = indefinite).
    pub ends_at_ms: Option<u64>,
    /// A keep-awake rule applies right now (an external display, the power adapter, streaming).
    pub is_automatic: bool,
    /// Turned on by hand, optionally until `ends_at_ms`.
    #[serde(default)]
    pub is_manual: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreAccessoryConnection"))]
#[serde(rename_all = "camelCase")]
pub enum AccessoryConnection {
    BluetoothLe,
    LogiBolt,
    Unifying,
    Lightspeed,
    UsbWired,
    Thunderbolt,
    Wireless4k,
}

/// Action assignable to an accessory's buttons, keyboard F-keys, or MX Master gestures.
/// Matches `AccessoryButtonAction` in `platforms/macos/app/AccessoryActions.swift`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreButtonAction"))]
#[serde(rename_all = "camelCase")]
pub enum AccessoryButtonAction {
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

impl AccessoryButtonAction {
    /// Token the macOS app matches in `EngineHostActions`. `toggleBuiltinScreen` stays
    /// `toggleMacBookScreen` so it lines up with the Swift enum's raw value.
    pub fn host_token(self) -> &'static str {
        match self {
            Self::SystemDefault => "systemDefault",
            Self::MissionControl => "missionControl",
            Self::AppExpose => "appExpose",
            Self::ShowDesktop => "showDesktop",
            Self::Launchpad => "launchpad",
            Self::SpaceLeft => "spaceLeft",
            Self::SpaceRight => "spaceRight",
            Self::NavigateBack => "navigateBack",
            Self::NavigateForward => "navigateForward",
            Self::PlayPause => "playPause",
            Self::MutePointerDisplay => "mutePointerDisplay",
            Self::ToggleBuiltinScreen => "toggleMacBookScreen",
            Self::ToggleCaffeine => "toggleCaffeine",
            Self::ToggleWheelMode => "toggleWheelMode",
            Self::Copy => "copy",
            Self::Paste => "paste",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreThumbwheelAction"))]
#[serde(rename_all = "camelCase")]
pub enum MxThumbwheelAction {
    HorizontalScroll,
    DisplayBrightness,
    DisplayVolume,
    SwitchWorkspaces,
    SwitchTabs,
    Zoom,
}

/// Editable MX Master behavioral settings (scrolling, thumbwheel, buttons, gestures, onboard memory).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreMxMasterOptions"))]
#[serde(rename_all = "camelCase")]
pub struct MxMasterOptions {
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreMxMasterState"))]
#[serde(rename_all = "camelCase")]
pub struct MxMasterState {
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
    /// Serialized inline, so the JSON carries the options next to the fields above.
    #[serde(flatten)]
    pub options: MxMasterOptions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreMxKeyboardState"))]
#[serde(rename_all = "camelCase")]
pub struct MxKeyboardState {
    pub connected: bool,
    pub name: String,
    pub connection: Option<AccessoryConnection>,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
    pub backlight_enabled: bool,
    pub automatic_brightness: bool,
    pub battery_saving: bool,
    pub backlight_level: u8,
    pub backlight_effect: BacklightEffect,
    pub supported_effects: Vec<BacklightEffect>,
    pub duration_seconds: u16,
    pub fn_inversion: Option<bool>,
    pub current_host: Option<u8>,
    /// Remapped actions for F1..=F12 (keyed by 1-based F-key position).
    pub key_actions: HashMap<u8, AccessoryButtonAction>,
    /// The keyboard answered with its backlight settings. Until then the backlight fields are
    /// placeholders and shouldn't be shown or written back.
    #[serde(default)]
    pub backlight_available: bool,
    /// The F-row as the keyboard reports it (Reprogrammable Controls), in F-key order.
    #[serde(default)]
    pub keys: Vec<MxKeyboardKey>,
}

/// One F-row key: what's printed on it (its task ID) and whether it can be remapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreMxKeyboardKey"))]
#[serde(rename_all = "camelCase")]
pub struct MxKeyboardKey {
    /// 1-based F-key position.
    pub position: u8,
    pub task_id: u16,
    pub divertable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreLogitechGMouseState"))]
#[serde(rename_all = "camelCase")]
pub struct LogitechGMouseState {
    pub connected: bool,
    pub name: String,
    pub connection: Option<AccessoryConnection>,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
    pub dpi: u16,
    pub min_dpi: u16,
    pub max_dpi: u16,
    pub report_rate_hz: u16,
    pub supported_report_rates: Vec<u16>,
    pub lift_off_distance: u8,
    pub triggers: Option<TriggerSettings>,
    pub back_button_action: AccessoryButtonAction,
    pub forward_button_action: AccessoryButtonAction,
    pub saves_to_onboard_profile: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreLogitechGKeyboardState"))]
#[serde(rename_all = "camelCase")]
pub struct LogitechGKeyboardState {
    pub connected: bool,
    pub name: String,
    pub connection: Option<AccessoryConnection>,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
    pub brightness: u16,
    pub max_brightness: u16,
    pub lighting: RgbLighting,
    pub supported_effects: Vec<RgbEffect>,
    pub game_mode_on: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreKeychronM3MiniState"))]
#[serde(rename_all = "camelCase")]
pub struct KeychronM3MiniState {
    pub connected: bool,
    pub name: String,
    pub connection: Option<AccessoryConnection>,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
    /// The one DPI the mouse uses: setting it writes it to every stage.
    pub dpi: u16,
    pub report_rate_hz: u16,
    pub max_report_rate_hz: u16,
    pub lift_off_mm: u8,
    pub motion_sync: bool,
    pub angle_snapping: bool,
    pub back_button_action: AccessoryButtonAction,
    pub forward_button_action: AccessoryButtonAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreRazerDockState"))]
#[serde(rename_all = "camelCase")]
pub struct RazerDockState {
    pub connected: bool,
    pub name: String,
    pub firmware: Option<String>,
    pub serial_number: Option<String>,
    pub brightness: Option<u8>,
    pub lighting: Option<RazerLighting>,
    pub ports: DockLayout,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreSatechiHubState"))]
#[serde(rename_all = "camelCase")]
pub struct SatechiHubState {
    pub connected: bool,
    pub name: String,
    pub ports: DockLayout,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreAccessoriesSnapshot"))]
#[serde(rename_all = "camelCase")]
pub struct AccessoriesSnapshot {
    pub mx_master: MxMasterState,
    pub mx_keyboard: MxKeyboardState,
    pub logitech_g_mouse: LogitechGMouseState,
    pub logitech_g_keyboard: LogitechGKeyboardState,
    pub keychron_m3_mini: KeychronM3MiniState,
    pub razer_dock: RazerDockState,
    pub satechi_hub: SatechiHubState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreHotkeyBinding"))]
#[serde(rename_all = "camelCase")]
pub struct HotkeyBinding {
    pub action: String,
    pub label: String,
    pub accelerator: Option<String>,
}

/// What the Mac menu bar item shows next to its icon.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreMenuBarStat"))]
#[serde(rename_all = "camelCase")]
pub enum MenuBarStat {
    #[default]
    None,
    Watts,
    CpuTemperature,
    WattsAndTemperature,
}

/// How external monitor brightness follows something else on the Mac.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreBrightnessAutomation"))]
#[serde(rename_all = "camelCase")]
pub enum BrightnessAutomation {
    #[default]
    Off,
    /// Follow the MacBook screen's brightness.
    MatchMacBook,
    /// Day and night levels at set times.
    Schedule,
}

/// A global shortcut in the Mac app: a Carbon virtual key code and modifier flags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreMacHotkey"))]
#[serde(rename_all = "camelCase")]
pub struct MacHotkey {
    /// The Mac app's `HotKeyAction` raw value, e.g. `toggleCaffeine`.
    pub action: String,
    pub key_code: u32,
    pub carbon_modifiers: u32,
    /// The key as printed on the user's keyboard layout when it was recorded.
    pub key_label: String,
}

/// How a device reaches the Mac's Wireless Display stream.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreWirelessConnectionMode"))]
#[serde(rename_all = "camelCase")]
pub enum WirelessConnectionMode {
    #[default]
    SameNetwork,
    HotspotSharedInternet,
    /// A hotspot that answers captive portal checks, for screen streaming only.
    HotspotScreenOnly,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreWirelessDisplaySource"))]
#[serde(rename_all = "camelCase")]
pub enum WirelessDisplaySource {
    /// A virtual display that extends the desktop.
    #[default]
    VirtualExtended,
    MainDisplayMirror,
}

/// Resolution presets for the virtual display.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreWirelessDisplayPreset"))]
#[serde(rename_all = "camelCase")]
pub enum WirelessDisplayPreset {
    #[default]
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreWirelessDisplayScale"))]
#[serde(rename_all = "camelCase")]
pub enum WirelessDisplayScale {
    Compact,
    #[default]
    Standard,
    Crisp,
    Retina,
}

/// The Mac app's Wireless Display settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreWirelessDisplaySettings"))]
#[serde(rename_all = "camelCase", default)]
pub struct WirelessDisplaySettings {
    #[serde(deserialize_with = "lenient")]
    pub connection_mode: WirelessConnectionMode,
    pub server_port: u16,
    /// Answer captive portal checks so a client stays on the hotspot.
    pub captive_portal_bypass: bool,
    #[serde(deserialize_with = "lenient")]
    pub source: WirelessDisplaySource,
    #[serde(deserialize_with = "lenient")]
    pub preset: WirelessDisplayPreset,
    #[serde(deserialize_with = "lenient")]
    pub scale: WirelessDisplayScale,
    pub fps: u32,
    pub jpeg_quality: f64,
    pub allow_touch: bool,
}

impl Default for WirelessDisplaySettings {
    fn default() -> Self {
        Self {
            connection_mode: WirelessConnectionMode::SameNetwork,
            server_port: 8080,
            captive_portal_bypass: true,
            source: WirelessDisplaySource::VirtualExtended,
            preset: WirelessDisplayPreset::TeslaModel3Y,
            scale: WirelessDisplayScale::Standard,
            fps: 30,
            jpeg_quality: 0.72,
            allow_touch: true,
        }
    }
}

/// A field missing from a saved file takes its default, so older files and other platforms' files load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreAppPreferences"))]
#[serde(rename_all = "camelCase", default)]
pub struct AppPreferences {
    #[serde(default = "default_true")]
    pub show_accessories_card: bool,
    #[serde(default = "default_true")]
    pub show_wattage_meter: bool,
    #[serde(default = "default_true")]
    pub show_battery_health: bool,
    #[serde(default = "default_true")]
    pub show_thermals: bool,
    #[serde(default = "default_true")]
    pub auto_turn_off_builtin: bool,
    #[serde(default = "default_true")]
    pub show_input_switching: bool,
    #[serde(default = "default_true")]
    pub media_keys_control_pointer_display: bool,
    #[serde(default)]
    pub launch_at_login: bool,
    #[serde(default = "default_true")]
    pub low_battery_alert_enabled: bool,
    #[serde(default = "default_low_battery_threshold")]
    pub low_battery_threshold: u8,
    #[serde(default)]
    pub caffeine_with_external_display: bool,
    #[serde(default)]
    pub caffeine_on_power_adapter: bool,
    /// Keep awake while Wireless Display streams. Mac only.
    #[serde(default = "default_true")]
    pub caffeine_while_streaming: bool,
    // Mac-only settings. The Mac app reads and writes them here; other platforms ignore them.
    #[serde(default)]
    pub turn_off_keyboard_with_screen: bool,
    #[serde(default)]
    pub quit_app_on_last_window_closed: bool,
    /// Glides a wheel mouse's steps like a trackpad's scrolling.
    #[serde(default)]
    pub smooth_wheel_scrolling: bool,
    #[serde(default = "default_true")]
    pub switch_audio_to_monitor: bool,
    #[serde(default = "default_true")]
    pub show_menu_bar_icon: bool,
    #[serde(default)]
    pub show_dock_icon: bool,
    #[serde(default = "default_true")]
    pub show_wireless_display_card: bool,
    #[serde(default = "default_true")]
    pub show_resolution_menu: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub menu_bar_stat: MenuBarStat,
    #[serde(default, deserialize_with = "lenient")]
    pub brightness_automation: BrightnessAutomation,
    /// Minutes after midnight.
    #[serde(default = "default_schedule_night_start")]
    pub schedule_night_start: u16,
    /// Minutes after midnight.
    #[serde(default = "default_schedule_day_start")]
    pub schedule_day_start: u16,
    #[serde(default = "default_schedule_day_brightness")]
    pub schedule_day_brightness: f32,
    #[serde(default = "default_schedule_night_brightness")]
    pub schedule_night_brightness: f32,
    /// The Mac app's global shortcuts. `hotkeys` holds the Windows and Linux app's, as accelerators.
    #[serde(default = "default_mac_hotkeys")]
    pub mac_hotkeys: Vec<MacHotkey>,
    #[serde(default)]
    pub wireless_display: WirelessDisplaySettings,
    pub daemon_port: u16,
    pub hotkeys: Vec<HotkeyBinding>,
    pub monitor_settings: HashMap<String, MonitorSettings>,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            show_accessories_card: true,
            show_wattage_meter: true,
            show_battery_health: true,
            show_thermals: true,
            auto_turn_off_builtin: true,
            show_input_switching: true,
            media_keys_control_pointer_display: true,
            launch_at_login: false,
            low_battery_alert_enabled: true,
            low_battery_threshold: 15,
            caffeine_with_external_display: false,
            caffeine_on_power_adapter: false,
            caffeine_while_streaming: true,
            turn_off_keyboard_with_screen: false,
            quit_app_on_last_window_closed: false,
            smooth_wheel_scrolling: false,
            switch_audio_to_monitor: true,
            show_menu_bar_icon: true,
            show_dock_icon: false,
            show_wireless_display_card: true,
            show_resolution_menu: true,
            menu_bar_stat: MenuBarStat::None,
            brightness_automation: BrightnessAutomation::Off,
            schedule_night_start: default_schedule_night_start(),
            schedule_day_start: default_schedule_day_start(),
            schedule_day_brightness: default_schedule_day_brightness(),
            schedule_night_brightness: default_schedule_night_brightness(),
            mac_hotkeys: default_mac_hotkeys(),
            wireless_display: WirelessDisplaySettings::default(),
            daemon_port: 47620,
            hotkeys: vec![
                HotkeyBinding {
                    action: "brightnessUp".into(),
                    label: "Increase Monitor Brightness".into(),
                    accelerator: Some("Ctrl+Alt+F2".into()),
                },
                HotkeyBinding {
                    action: "brightnessDown".into(),
                    label: "Decrease Monitor Brightness".into(),
                    accelerator: Some("Ctrl+Alt+F1".into()),
                },
                HotkeyBinding {
                    action: "toggleCaffeine".into(),
                    label: "Toggle Caffeine".into(),
                    accelerator: Some("Ctrl+Alt+C".into()),
                },
            ],
            monitor_settings: HashMap::new(),
        }
    }
}

/// Complete state payload synced to the Tauri React UI and the SteamOS Decky Loader plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub platform: String,
    pub is_steamos: bool,
    pub displays: Vec<ExternalDisplayInfo>,
    #[serde(default)]
    pub builtin_display: BuiltinDisplayState,
    pub accessories: AccessoriesSnapshot,
    pub wattage: WattageSnapshot,
    pub thermals: ThermalSnapshot,
    pub caffeine: CaffeineState,
    pub game_mode: GameModeState,
    pub preferences: AppPreferences,
    /// What this platform supports. A UI hides any setting whose capability is false.
    #[serde(default)]
    pub capabilities: PlatformCapabilities,
}

/// Features that exist on some platforms only. The Mac app has them all. The Windows and Linux
/// app and the Steam Deck panel hide each one this reports as false. A missing field (an older
/// daemon) reads as false, so the setting stays hidden.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformCapabilities {
    /// Mouse button, gesture, scroll-wheel and keyboard key remapping. Stays macOS-only.
    pub supports_input_remapping: bool,
    /// Start the app when the user logs in.
    pub supports_launch_at_login: bool,
    /// Brightness keys or shortcuts act on the display under the pointer. Linux can't read the
    /// pointer position under Wayland.
    pub supports_media_keys_follow_pointer: bool,
    /// Keep awake automatically while an external display or the power adapter is connected, or
    /// Wireless Display streams.
    pub supports_caffeine_rules: bool,
    /// Notify when an accessory's battery runs low.
    pub supports_battery_alerts: bool,
    /// Game Mode, which only macOS has. Elsewhere `AppSnapshot::game_mode` reports unsupported.
    pub supports_game_mode: bool,
}

impl PlatformCapabilities {
    /// The capabilities of the platform this was built for.
    pub fn current() -> Self {
        let mac = cfg!(target_os = "macos");
        let desktop = mac || cfg!(any(windows, target_os = "linux"));
        Self {
            supports_input_remapping: mac,
            // On Windows and Linux the Tauri app provides these two.
            supports_launch_at_login: desktop,
            supports_battery_alerts: desktop,
            supports_media_keys_follow_pointer: mac || cfg!(windows),
            supports_caffeine_rules: mac,
            supports_game_mode: mac,
        }
    }
}

/// Helper to create a default RGB white color when initializing keyboard state.
pub fn default_rgb_lighting() -> RgbLighting {
    RgbLighting {
        effect: RgbEffect::Fixed,
        color: RgbColor::WHITE,
        speed: 5,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mx_master_state_keeps_its_flat_json_shape() {
        // What the UI, Decky and the daemon's clients read: every option beside the device
        // fields, with no nested `options` object.
        let json = concat!(
            r#"{"connected":true,"name":"MX Master 3S","connection":"logiBolt","batteryPercent":85,"#,
            r#""isCharging":false,"dpi":1600,"minDpi":200,"maxDpi":8000,"dpiStep":50,"#,
            r#""wheelMode":"ratchet","smartShiftEnabled":true,"smartShiftThreshold":25,"#,
            r#""standardVerticalScroll":true,"smoothScrolling":false,"scrollSpeedMultiplier":1.25,"#,
            r#""thumbwheelAction":"horizontalScroll","invertThumbwheel":false,"#,
            r#""middleButtonAction":"systemDefault","backButtonAction":"navigateBack","#,
            r#""forwardButtonAction":"navigateForward","gestureButtonAction":"missionControl","#,
            r#""modeShiftButtonAction":"toggleWheelMode","hapticPanelButtonAction":"systemDefault","#,
            r#""gesturesEnabled":true,"gestureUpAction":"missionControl","#,
            r#""gestureDownAction":"appExpose","gestureLeftAction":"spaceLeft","#,
            r#""gestureRightAction":"spaceRight","savesToMouse":true}"#,
        );
        let state: MxMasterState = serde_json::from_str(json).unwrap();
        assert_eq!(state.dpi, 1600);
        assert_eq!(state.options.scroll_speed_multiplier, 1.25);
        assert_eq!(state.options.mode_shift_button_action, AccessoryButtonAction::ToggleWheelMode);
        assert!(state.options.saves_to_mouse);
        assert_eq!(serde_json::to_string(&state).unwrap(), json);

        // The options alone, as `accessories.json` stores them, are the same keys.
        let options = serde_json::to_value(&state.options).unwrap();
        let whole = serde_json::to_value(&state).unwrap();
        for (key, value) in options.as_object().unwrap() {
            assert_eq!(whole.get(key), Some(value), "{key}");
        }
        assert_eq!(options.as_object().unwrap().len(), 17);
        assert_eq!(whole.as_object().unwrap().len(), 29);
    }

    #[test]
    fn game_mode_is_a_capability_of_the_mac_alone() {
        assert_eq!(PlatformCapabilities::current().supports_game_mode, cfg!(target_os = "macos"));
        // What a snapshot without capabilities (an older daemon) reads as.
        assert!(!PlatformCapabilities::default().supports_game_mode);
        // The Windows and Linux app's shortcuts have none for it.
        assert!(AppPreferences::default().hotkeys.iter().all(|hotkey| hotkey.action != "toggleGameMode"));
    }

    #[test]
    fn an_older_preferences_file_loads_with_defaults_for_new_fields() {
        let saved = r#"{"showThermals": false, "caffeineOnPowerAdapter": true}"#;
        let prefs: AppPreferences = serde_json::from_str(saved).unwrap();
        assert!(!prefs.show_thermals);
        assert!(prefs.caffeine_on_power_adapter);
        assert!(prefs.caffeine_while_streaming);
        assert!(prefs.show_menu_bar_icon);
        assert_eq!(prefs.menu_bar_stat, MenuBarStat::None);
        assert_eq!(prefs.brightness_automation, BrightnessAutomation::Off);
        assert_eq!(prefs.schedule_night_start, 21 * 60);
        assert_eq!(prefs.daemon_port, 47620);
        assert!(!prefs.hotkeys.is_empty());
        assert_eq!(prefs.mac_hotkeys, default_mac_hotkeys());
        assert_eq!(prefs.wireless_display, WirelessDisplaySettings::default());
    }

    #[test]
    fn an_unknown_setting_value_falls_back_without_losing_the_rest() {
        let saved = r#"{
            "showThermals": false,
            "menuBarStat": "batteryPercent",
            "wirelessDisplay": {"preset": "visionPro", "fps": 60, "serverPort": 9090}
        }"#;
        let prefs: AppPreferences = serde_json::from_str(saved).unwrap();
        assert!(!prefs.show_thermals);
        assert_eq!(prefs.menu_bar_stat, MenuBarStat::None);
        assert_eq!(prefs.wireless_display.preset, WirelessDisplayPreset::TeslaModel3Y);
        assert_eq!(prefs.wireless_display.fps, 60);
        assert_eq!(prefs.wireless_display.server_port, 9090);
        assert!(prefs.wireless_display.captive_portal_bypass);
    }

    #[test]
    fn cleared_mac_hotkeys_stay_cleared() {
        let prefs: AppPreferences = serde_json::from_str(r#"{"macHotkeys": []}"#).unwrap();
        assert!(prefs.mac_hotkeys.is_empty());
    }

    #[test]
    fn mac_settings_use_the_swift_raw_values() {
        let prefs = AppPreferences {
            menu_bar_stat: MenuBarStat::WattsAndTemperature,
            brightness_automation: BrightnessAutomation::MatchMacBook,
            ..AppPreferences::default()
        };
        let json = serde_json::to_value(&prefs).unwrap();
        assert_eq!(json["menuBarStat"], "wattsAndTemperature");
        assert_eq!(json["brightnessAutomation"], "matchMacBook");
        let back: AppPreferences = serde_json::from_value(json).unwrap();
        assert_eq!(back, prefs);
    }

    /// Serializes `value`, checks the JSON, and reads it back.
    fn assert_json<T>(value: T, json: serde_json::Value)
    where
        T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
    {
        assert_eq!(serde_json::to_value(&value).unwrap(), json);
        assert_eq!(serde_json::from_value::<T>(json).unwrap(), value);
    }

    #[test]
    fn the_models_swift_reads_keep_their_json() {
        // These models also derive their UniFFI records under the `ffi` feature. The JSON the
        // daemon, the UI and the saved files use is the same with the feature on or off.
        use crate::ddc::VcpValue;
        use crate::dock_topology::{DockAttachedDevice, DockPort, DockPortKind};
        use serde_json::json;

        assert_json(
            MxKeyboardState {
                connected: true,
                name: "MX Keys S".into(),
                connection: Some(AccessoryConnection::BluetoothLe),
                battery_percent: Some(70),
                is_charging: false,
                backlight_enabled: true,
                automatic_brightness: false,
                battery_saving: true,
                backlight_level: 4,
                backlight_effect: BacklightEffect::StaticLight,
                supported_effects: vec![BacklightEffect::StaticLight, BacklightEffect::Waves],
                duration_seconds: 30,
                fn_inversion: Some(true),
                current_host: None,
                key_actions: HashMap::from([(3, AccessoryButtonAction::MissionControl)]),
                backlight_available: true,
                keys: vec![MxKeyboardKey { position: 3, task_id: 0x00E0, divertable: true }],
            },
            json!({
                "connected": true, "name": "MX Keys S", "connection": "bluetoothLe",
                "batteryPercent": 70, "isCharging": false, "backlightEnabled": true,
                "automaticBrightness": false, "batterySaving": true, "backlightLevel": 4,
                "backlightEffect": "staticLight", "supportedEffects": ["staticLight", "waves"],
                "durationSeconds": 30, "fnInversion": true, "currentHost": null,
                "keyActions": {"3": "missionControl"}, "backlightAvailable": true,
                "keys": [{"position": 3, "taskId": 224, "divertable": true}],
            }),
        );

        assert_json(
            RazerDockState {
                connected: true,
                name: "Razer Thunderbolt 4 Dock".into(),
                firmware: Some("1.2".into()),
                serial_number: None,
                brightness: Some(128),
                lighting: Some(RazerLighting::default()),
                ports: DockLayout {
                    is_present: true,
                    thunderbolt: vec![DockPort {
                        id: "tb-1".into(),
                        kind: DockPortKind::Thunderbolt,
                        number: 1,
                        title: "Thunderbolt 1".into(),
                        devices: vec![DockAttachedDevice {
                            id: "disk".into(),
                            name: "SSD".into(),
                            detail: "10 Gb/s".into(),
                            icon: "externaldrive".into(),
                        }],
                    }],
                    usb_a: vec![],
                    ethernet_interface: Some("en7".into()),
                    ethernet_link_active: Some(false),
                    serial_number: None,
                },
            },
            json!({
                "connected": true, "name": "Razer Thunderbolt 4 Dock", "firmware": "1.2",
                "serialNumber": null, "brightness": 128,
                "lighting": {
                    "mode": "spectrum",
                    "primary": {"red": 68, "green": 214, "blue": 44},
                    "secondary": {"red": 0, "green": 122, "blue": 255},
                    "breathing": "single", "waveDirection": "leftToRight",
                },
                "ports": {
                    "isPresent": true,
                    "thunderbolt": [{
                        "id": "tb-1", "kind": "thunderbolt", "number": 1, "title": "Thunderbolt 1",
                        "devices": [{"id": "disk", "name": "SSD", "detail": "10 Gb/s", "icon": "externaldrive"}],
                    }],
                    "usbA": [], "ethernetInterface": "en7", "ethernetLinkActive": false,
                    "serialNumber": null,
                },
            }),
        );

        assert_json(
            LogitechGMouseState {
                connected: true,
                name: "PRO X2".into(),
                connection: Some(AccessoryConnection::Lightspeed),
                battery_percent: None,
                is_charging: true,
                dpi: 800,
                min_dpi: 100,
                max_dpi: 32000,
                report_rate_hz: 1000,
                supported_report_rates: vec![500, 1000],
                lift_off_distance: 1,
                triggers: Some(TriggerSettings { actuation: 4, rapid_trigger: 2, haptics: 5 }),
                back_button_action: AccessoryButtonAction::ToggleBuiltinScreen,
                forward_button_action: AccessoryButtonAction::Paste,
                saves_to_onboard_profile: false,
            },
            json!({
                "connected": true, "name": "PRO X2", "connection": "lightspeed", "batteryPercent": null,
                "isCharging": true, "dpi": 800, "minDpi": 100, "maxDpi": 32000, "reportRateHz": 1000,
                "supportedReportRates": [500, 1000], "liftOffDistance": 1,
                "triggers": {"actuation": 4, "rapidTrigger": 2, "haptics": 5},
                "backButtonAction": "toggleBuiltinScreen", "forwardButtonAction": "paste",
                "savesToOnboardProfile": false,
            }),
        );

        assert_json(
            LogitechGKeyboardState {
                connected: false,
                name: "G515".into(),
                connection: Some(AccessoryConnection::UsbWired),
                battery_percent: Some(100),
                is_charging: false,
                brightness: 50,
                max_brightness: 100,
                lighting: RgbLighting { effect: RgbEffect::ColorWave, color: RgbColor::WHITE, speed: 5 },
                supported_effects: vec![RgbEffect::Off, RgbEffect::ColorCycle],
                game_mode_on: true,
            },
            json!({
                "connected": false, "name": "G515", "connection": "usbWired", "batteryPercent": 100,
                "isCharging": false, "brightness": 50, "maxBrightness": 100,
                "lighting": {"effect": "colorWave", "color": {"red": 255, "green": 255, "blue": 255}, "speed": 5},
                "supportedEffects": ["off", "colorCycle"], "gameModeOn": true,
            }),
        );

        assert_json(
            WirelessDisplaySettings::default(),
            json!({
                "connectionMode": "sameNetwork", "serverPort": 8080, "captivePortalBypass": true,
                "source": "virtualExtended", "preset": "teslaModel3Y", "scale": "standard",
                "fps": 30, "jpegQuality": 0.72, "allowTouch": true,
            }),
        );
        assert_json(
            MonitorSettings { brightness: Some(0.5), volume: None, is_muted: true, input_sources: Some(vec![15, 17]) },
            json!({"brightness": 0.5, "volume": null, "isMuted": true, "inputSources": [15, 17]}),
        );
        assert_json(
            GameModeState {
                supported: true,
                is_active: false,
                policy: GameModePolicy::ForcedOff,
                backend_name: "gamepolicyctl".into(),
            },
            json!({"supported": true, "isActive": false, "policy": "forcedOff", "backendName": "gamepolicyctl"}),
        );
        assert_json(
            CaffeineState { is_active: true, ends_at_ms: Some(1_700_000_000_000), is_automatic: false, is_manual: true },
            json!({"isActive": true, "endsAtMs": 1_700_000_000_000u64, "isAutomatic": false, "isManual": true}),
        );
        assert_json(VcpValue { current: 40, max: 100 }, json!({"current": 40, "max": 100}));
        assert_json(MxWheelMode::FreeSpin, json!("freeSpin"));
        assert_json(MxThumbwheelAction::SwitchWorkspaces, json!("switchWorkspaces"));
        assert_json(ThermalPressure::Serious, json!("serious"));
    }
}
