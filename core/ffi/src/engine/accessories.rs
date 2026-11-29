//! `AeronEngine` accessory setters. Each returns the accessories after the change.

use aeron_protocols::hidpp::MxWheelMode;
use aeron_protocols::logitech_g::TriggerSettings;
use aeron_protocols::logitech_keyboard::{BacklightEffect, RgbLighting};
use aeron_protocols::models::{AccessoryButtonAction, MxMasterOptions};
use aeron_protocols::razer_chroma::RazerLighting;

use super::AeronEngine;
use crate::CoreAccessoriesSnapshot;

#[uniffi::export]
impl AeronEngine {
    pub fn set_mx_master_dpi(&self, dpi: u16) -> CoreAccessoriesSnapshot {
        self.core.set_mx_master_dpi(dpi).into()
    }

    pub fn set_mx_master_smart_shift(
        &self,
        wheel_mode: MxWheelMode,
        smart_shift_enabled: bool,
        threshold: u8,
    ) -> CoreAccessoriesSnapshot {
        self.core
            .set_mx_master_smart_shift(wheel_mode, smart_shift_enabled, threshold)
            .into()
    }

    pub fn set_mx_master_options(&self, opts: MxMasterOptions) -> CoreAccessoriesSnapshot {
        self.core.set_mx_master_options(opts).into()
    }

    pub fn set_logitech_g_dpi(&self, dpi: u16) -> CoreAccessoriesSnapshot {
        self.core.set_logitech_g_dpi(dpi).into()
    }

    pub fn set_logitech_g_report_rate(&self, hz: u16) -> CoreAccessoriesSnapshot {
        self.core.set_logitech_g_report_rate(hz).into()
    }

    pub fn set_logitech_g_triggers(&self, triggers: TriggerSettings) -> CoreAccessoriesSnapshot {
        self.core.set_logitech_g_triggers(triggers).into()
    }

    pub fn set_logitech_g_options(
        &self,
        back_button: AccessoryButtonAction,
        forward_button: AccessoryButtonAction,
        saves_to_onboard_profile: bool,
    ) -> CoreAccessoriesSnapshot {
        self.core
            .set_logitech_g_options(
                back_button,
                forward_button,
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
        effect: BacklightEffect,
    ) -> CoreAccessoriesSnapshot {
        self.core
            .set_mx_keyboard_backlight(
                enabled,
                auto_brightness,
                battery_saving,
                level,
                duration_seconds,
                effect,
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
        action: AccessoryButtonAction,
    ) -> CoreAccessoriesSnapshot {
        self.core
            .set_mx_keyboard_key_action(position, action)
            .into()
    }

    pub fn set_g_keyboard_lighting(
        &self,
        brightness: u16,
        lighting: RgbLighting,
    ) -> CoreAccessoriesSnapshot {
        self.core
            .set_g_keyboard_lighting(brightness, lighting)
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
        back_button: AccessoryButtonAction,
        forward_button: AccessoryButtonAction,
    ) -> CoreAccessoriesSnapshot {
        self.core
            .set_keychron_side_buttons(back_button, forward_button)
            .into()
    }

    pub fn set_razer_dock_lighting(
        &self,
        brightness: Option<u8>,
        lighting: Option<RazerLighting>,
    ) -> CoreAccessoriesSnapshot {
        self.core
            .set_razer_dock_lighting(brightness, lighting)
            .into()
    }
}
