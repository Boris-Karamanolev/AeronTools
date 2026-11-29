//! `AeronEngine` accessory setters. Each returns the accessories after the change.

use aeron_protocols::hidpp::MxWheelMode;
use aeron_protocols::logitech_g::TriggerSettings;
use aeron_protocols::logitech_keyboard::{BacklightEffect, RgbLighting};
use aeron_protocols::models::{AccessoriesSnapshot, AccessoryButtonAction, MxMasterOptions};
use aeron_protocols::razer_chroma::RazerLighting;

use super::AeronEngine;

#[uniffi::export]
impl AeronEngine {
    pub fn set_mx_master_dpi(&self, dpi: u16) -> AccessoriesSnapshot {
        self.core.set_mx_master_dpi(dpi)
    }

    pub fn set_mx_master_smart_shift(
        &self,
        wheel_mode: MxWheelMode,
        smart_shift_enabled: bool,
        threshold: u8,
    ) -> AccessoriesSnapshot {
        self.core.set_mx_master_smart_shift(wheel_mode, smart_shift_enabled, threshold)
    }

    pub fn set_mx_master_options(&self, opts: MxMasterOptions) -> AccessoriesSnapshot {
        self.core.set_mx_master_options(opts)
    }

    pub fn set_logitech_g_dpi(&self, dpi: u16) -> AccessoriesSnapshot {
        self.core.set_logitech_g_dpi(dpi)
    }

    pub fn set_logitech_g_report_rate(&self, hz: u16) -> AccessoriesSnapshot {
        self.core.set_logitech_g_report_rate(hz)
    }

    pub fn set_logitech_g_triggers(&self, triggers: TriggerSettings) -> AccessoriesSnapshot {
        self.core.set_logitech_g_triggers(triggers)
    }

    pub fn set_logitech_g_options(
        &self,
        back_button: AccessoryButtonAction,
        forward_button: AccessoryButtonAction,
        saves_to_onboard_profile: bool,
    ) -> AccessoriesSnapshot {
        self.core.set_logitech_g_options(
            back_button,
            forward_button,
            saves_to_onboard_profile,
        )
    }

    pub fn set_mx_keyboard_backlight(
        &self,
        enabled: bool,
        auto_brightness: bool,
        battery_saving: bool,
        level: u8,
        duration_seconds: u16,
        effect: BacklightEffect,
    ) -> AccessoriesSnapshot {
        self.core.set_mx_keyboard_backlight(
            enabled,
            auto_brightness,
            battery_saving,
            level,
            duration_seconds,
            effect,
        )
    }

    pub fn set_mx_keyboard_fn_inversion(&self, standard_fn: bool) -> AccessoriesSnapshot {
        self.core.set_mx_keyboard_fn_inversion(standard_fn)
    }

    pub fn set_mx_keyboard_key_action(
        &self,
        position: u8,
        action: AccessoryButtonAction,
    ) -> AccessoriesSnapshot {
        self.core.set_mx_keyboard_key_action(position, action)
    }

    pub fn set_g_keyboard_lighting(
        &self,
        brightness: u16,
        lighting: RgbLighting,
    ) -> AccessoriesSnapshot {
        self.core.set_g_keyboard_lighting(brightness, lighting)
    }

    pub fn set_keychron_settings(
        &self,
        active_stage: u8,
        dpi: u16,
        report_rate_hz: u16,
        lift_off_mm: u8,
        motion_sync: bool,
        angle_snapping: bool,
    ) -> AccessoriesSnapshot {
        self.core.set_keychron_settings(
            active_stage,
            dpi,
            report_rate_hz,
            lift_off_mm,
            motion_sync,
            angle_snapping,
        )
    }

    pub fn set_keychron_side_buttons(
        &self,
        back_button: AccessoryButtonAction,
        forward_button: AccessoryButtonAction,
    ) -> AccessoriesSnapshot {
        self.core.set_keychron_side_buttons(back_button, forward_button)
    }

    pub fn set_razer_dock_lighting(
        &self,
        brightness: Option<u8>,
        lighting: Option<RazerLighting>,
    ) -> AccessoriesSnapshot {
        self.core.set_razer_dock_lighting(brightness, lighting)
    }
}
