//! App preferences: the record itself, per-monitor settings, hotkeys, menu bar and brightness
//! automation choices, and the wireless display settings.

use std::collections::HashMap;

use aeron_protocols::models::{
    AppPreferences, BrightnessAutomation, HotkeyBinding, MacHotkey, MenuBarStat, MonitorSettings,
    WirelessConnectionMode, WirelessDisplayPreset, WirelessDisplayScale, WirelessDisplaySettings,
    WirelessDisplaySource,
};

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
}
