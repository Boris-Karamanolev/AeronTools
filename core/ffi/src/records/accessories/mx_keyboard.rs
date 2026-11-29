//! Logitech MX keyboard records: the keyboard state, its keys and backlight effects.

use std::collections::HashMap;

use aeron_protocols::logitech_keyboard::BacklightEffect;
use aeron_protocols::models::{MxKeyboardKey, MxKeyboardState};

use super::{CoreAccessoryConnection, CoreButtonAction};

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
