//! Keep-awake and Game Mode state.

use aeron_protocols::models::{CaffeineState, GameModePolicy, GameModeState};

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
