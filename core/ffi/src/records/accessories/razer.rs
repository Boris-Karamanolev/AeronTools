//! Razer dock records: the dock state and its Chroma lighting.

use aeron_protocols::models::RazerDockState;
use aeron_protocols::razer_chroma::{
    BreathingStyle, RazerLighting, RazerMode, RazerRgb, WaveDirection,
};

use super::CoreDockLayout;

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
