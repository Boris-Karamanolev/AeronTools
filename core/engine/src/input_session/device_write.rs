//! `DeviceWrite`, a setting change queued for a session, and how a new one replaces older ones.

// Only macOS sessions divert input. Elsewhere a session just follows a G keyboard's Game Mode key
// and lighting, and the rest is compiled so the device manager's setters read the same everywhere.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use aeron_protocols::hidpp::MxWheelMode;
use aeron_protocols::logitech_g::TriggerSettings;
use aeron_protocols::logitech_keyboard::BacklightEffect;

pub enum DeviceWrite {
    Reapply,
    MxDpi(u16),
    MxSmartShift {
        mode: MxWheelMode,
        enabled: bool,
        threshold: u8,
    },
    /// Backlight function 1. `duration_seconds` is `None` unless the timeout itself changed, so a
    /// level change doesn't overwrite the keyboard's separate typing and charging timeouts.
    KeyboardBacklightConfig {
        enabled: bool,
        auto_brightness: bool,
        battery_saving: bool,
        level: u8,
        duration_seconds: Option<u16>,
    },
    /// Backlight function 3. Sent on its own: re-sending it restarts animated effects.
    KeyboardBacklightEffect(BacklightEffect),
    /// Re-read the backlight after the keyboard reported a change made on it.
    KeyboardReadBacklight,
    KeyboardFn {
        standard: bool,
        host: u8,
    },
    GDpi { dpi: u16, lod: u8 },
    GReportRate(u16),
    GTriggers(TriggerSettings),
    /// The G keyboard's chosen lighting, as the session holds it when the write runs: the
    /// brightness, and with `effect`, the effect (taking host lighting control first if the
    /// session doesn't hold it). The effect is left out of brightness drags, since re-sending it
    /// restarts animated effects. `activity` is the keyboard's active (`true`) or inactive event
    /// to answer before the effect.
    GKeyboardLighting { brightness: bool, effect: bool, activity: Option<bool> },
    /// Turns the G keyboard's lighting off after it has been idle `G_LIGHTING_SLEEP`.
    GKeyboardLightsOff,
}

impl DeviceWrite {
    /// Queues `self`, dropping an older queued write it supersedes so a burst of slider changes
    /// sends only the newest value.
    pub fn queue_into(self, pending: &mut Vec<DeviceWrite>) {
        match self {
            DeviceWrite::KeyboardBacklightConfig {
                enabled,
                auto_brightness,
                battery_saving,
                level,
                duration_seconds,
            } => {
                let mut duration = duration_seconds;
                pending.retain(|write| match write {
                    DeviceWrite::KeyboardBacklightConfig {
                        duration_seconds: older,
                        ..
                    } => {
                        duration = duration.or(*older);
                        false
                    }
                    _ => true,
                });
                pending.push(DeviceWrite::KeyboardBacklightConfig {
                    enabled,
                    auto_brightness,
                    battery_saving,
                    level,
                    duration_seconds: duration,
                });
            }
            DeviceWrite::KeyboardBacklightEffect(_) => {
                pending.retain(|write| !matches!(write, DeviceWrite::KeyboardBacklightEffect(_)));
                pending.push(self);
            }
            DeviceWrite::KeyboardReadBacklight => {
                if !pending.iter().any(|write| matches!(write, DeviceWrite::KeyboardReadBacklight)) {
                    pending.push(self);
                }
            }
            DeviceWrite::KeyboardFn { .. } => {
                pending.retain(|write| !matches!(write, DeviceWrite::KeyboardFn { .. }));
                pending.push(self);
            }
            DeviceWrite::MxDpi(_) => {
                pending.retain(|write| !matches!(write, DeviceWrite::MxDpi(_)));
                pending.push(self);
            }
            DeviceWrite::MxSmartShift { .. } => {
                pending.retain(|write| !matches!(write, DeviceWrite::MxSmartShift { .. }));
                pending.push(self);
            }
            DeviceWrite::GDpi { .. } => {
                pending.retain(|write| !matches!(write, DeviceWrite::GDpi { .. }));
                pending.push(self);
            }
            DeviceWrite::GReportRate(_) => {
                pending.retain(|write| !matches!(write, DeviceWrite::GReportRate(_)));
                pending.push(self);
            }
            DeviceWrite::GTriggers(_) => {
                pending.retain(|write| !matches!(write, DeviceWrite::GTriggers(_)));
                pending.push(self);
            }
            DeviceWrite::GKeyboardLighting { mut brightness, mut effect, mut activity } => {
                pending.retain(|write| match write {
                    DeviceWrite::GKeyboardLighting {
                        brightness: older_brightness,
                        effect: older_effect,
                        activity: older_activity,
                    } => {
                        brightness |= *older_brightness;
                        effect |= *older_effect;
                        // The newest event is the keyboard's state now.
                        activity = activity.or(*older_activity);
                        false
                    }
                    _ => true,
                });
                pending.push(DeviceWrite::GKeyboardLighting { brightness, effect, activity });
            }
            DeviceWrite::GKeyboardLightsOff => {
                if !pending.iter().any(|write| matches!(write, DeviceWrite::GKeyboardLightsOff)) {
                    pending.push(self);
                }
            }
            DeviceWrite::Reapply => pending.push(self),
        }
    }
}
