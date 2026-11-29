//! `AeronEngine` keep-awake methods.

use aeron_platform::keep_awake::KeepAwakeConditions;

use super::AeronEngine;
use crate::{AeronEngineError, CoreCaffeineState};

#[uniffi::export]
impl AeronEngine {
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
}
