//! Logitech G records: the mouse and keyboard states, RGB lighting and analog trigger settings.

use aeron_protocols::logitech_g::TriggerSettings;
use aeron_protocols::logitech_keyboard::{RgbColor, RgbEffect, RgbLighting};
use aeron_protocols::models::{LogitechGKeyboardState, LogitechGMouseState};

use super::{CoreAccessoryConnection, CoreButtonAction};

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
