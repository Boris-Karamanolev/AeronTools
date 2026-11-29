//! `AeronEngine` accessory setters. Each returns the accessories after the change.

use super::AeronEngine;
use crate::{
    CoreAccessoriesSnapshot, CoreBacklightEffect, CoreButtonAction, CoreMxMasterOptions,
    CoreRazerLighting, CoreRgbLighting, CoreTriggerSettings, CoreWheelMode,
};

#[uniffi::export]
impl AeronEngine {
    pub fn set_mx_master_dpi(&self, dpi: u16) -> CoreAccessoriesSnapshot {
        self.core.set_mx_master_dpi(dpi).into()
    }

    pub fn set_mx_master_smart_shift(
        &self,
        wheel_mode: CoreWheelMode,
        smart_shift_enabled: bool,
        threshold: u8,
    ) -> CoreAccessoriesSnapshot {
        self.core
            .set_mx_master_smart_shift(wheel_mode.into(), smart_shift_enabled, threshold)
            .into()
    }

    pub fn set_mx_master_options(&self, opts: CoreMxMasterOptions) -> CoreAccessoriesSnapshot {
        self.core.set_mx_master_options(opts.into()).into()
    }

    pub fn set_logitech_g_dpi(&self, dpi: u16) -> CoreAccessoriesSnapshot {
        self.core.set_logitech_g_dpi(dpi).into()
    }

    pub fn set_logitech_g_report_rate(&self, hz: u16) -> CoreAccessoriesSnapshot {
        self.core.set_logitech_g_report_rate(hz).into()
    }

    pub fn set_logitech_g_triggers(&self, triggers: CoreTriggerSettings) -> CoreAccessoriesSnapshot {
        self.core.set_logitech_g_triggers(triggers.into()).into()
    }

    pub fn set_logitech_g_options(
        &self,
        back_button: CoreButtonAction,
        forward_button: CoreButtonAction,
        saves_to_onboard_profile: bool,
    ) -> CoreAccessoriesSnapshot {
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
    ) -> CoreAccessoriesSnapshot {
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

    pub fn set_mx_keyboard_fn_inversion(&self, standard_fn: bool) -> CoreAccessoriesSnapshot {
        self.core
            .set_mx_keyboard_fn_inversion(standard_fn)
            .into()
    }

    pub fn set_mx_keyboard_key_action(
        &self,
        position: u8,
        action: CoreButtonAction,
    ) -> CoreAccessoriesSnapshot {
        self.core
            .set_mx_keyboard_key_action(position, action.into())
            .into()
    }

    pub fn set_g_keyboard_lighting(
        &self,
        brightness: u16,
        lighting: CoreRgbLighting,
    ) -> CoreAccessoriesSnapshot {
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
    ) -> CoreAccessoriesSnapshot {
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
    ) -> CoreAccessoriesSnapshot {
        self.core
            .set_keychron_side_buttons(back_button.into(), forward_button.into())
            .into()
    }

    pub fn set_razer_dock_lighting(
        &self,
        brightness: Option<u8>,
        lighting: Option<CoreRazerLighting>,
    ) -> CoreAccessoriesSnapshot {
        self.core
            .set_razer_dock_lighting(brightness, lighting.map(Into::into))
            .into()
    }
}
