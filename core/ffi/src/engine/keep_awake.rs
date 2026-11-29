//! `AeronEngine` keep-awake methods.

use aeron_platform::keep_awake::KeepAwakeConditions;
use aeron_protocols::models::CaffeineState;

use super::AeronEngine;
use crate::AeronEngineError;

#[uniffi::export]
impl AeronEngine {
    /// Keep-awake state. Ends a timer whose time is up.
    pub fn keep_awake_state(&self) -> CaffeineState {
        self.core.keep_awake_state()
    }

    /// Manual keep-awake: on until turned off, or for `duration_seconds`.
    pub fn set_keep_awake(
        &self,
        active: bool,
        duration_seconds: Option<u64>,
    ) -> Result<CaffeineState, AeronEngineError> {
        self.core
            .set_keep_awake(active, duration_seconds)
            .map_err(Into::into)
    }

    /// Reports the facts the keep-awake rules need. Call it whenever one changes.
    pub fn set_keep_awake_conditions(
        &self,
        external_display_connected: bool,
        on_power_adapter: bool,
        wireless_display_streaming: bool,
    ) -> Result<CaffeineState, AeronEngineError> {
        self.core
            .set_keep_awake_conditions(KeepAwakeConditions {
                external_display_connected,
                on_power_adapter,
                wireless_display_streaming,
            })
            .map_err(Into::into)
    }
}
