//! Decides when to warn that an accessory's battery is low: once per discharge, when it drops to
//! or below the threshold while not charging. The app shows the notification.

use std::collections::HashSet;

use aeron_protocols::models::AccessoriesSnapshot;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LowBatteryAlert {
    /// Stable per accessory, e.g. for replacing an earlier notification.
    pub id: &'static str,
    pub name: String,
    pub percent: u8,
}

impl LowBatteryAlert {
    pub fn title(&self) -> String {
        format!("{} Battery Low", self.name)
    }

    pub fn body(&self) -> String {
        format!("Battery is at {}%. Connect it to charge.", self.percent)
    }
}

#[derive(Debug, Default)]
pub struct BatteryAlerts {
    alerted: HashSet<&'static str>,
    threshold: Option<u8>,
}

impl BatteryAlerts {
    /// The alerts due for this snapshot. Call it on every accessories change.
    pub fn check(&mut self, accessories: &AccessoriesSnapshot, enabled: bool, threshold: u8) -> Vec<LowBatteryAlert> {
        // A new threshold starts over, so a battery already below it is reported again.
        if self.threshold != Some(threshold) {
            self.threshold = Some(threshold);
            self.alerted.clear();
        }
        let readings = [
            ("mx-master", &accessories.mx_master.name, accessories.mx_master.battery_percent, accessories.mx_master.is_charging),
            ("mx-keyboard", &accessories.mx_keyboard.name, accessories.mx_keyboard.battery_percent, accessories.mx_keyboard.is_charging),
            ("logitech-g-mouse", &accessories.logitech_g_mouse.name, accessories.logitech_g_mouse.battery_percent, accessories.logitech_g_mouse.is_charging),
            ("logitech-g-keyboard", &accessories.logitech_g_keyboard.name, accessories.logitech_g_keyboard.battery_percent, accessories.logitech_g_keyboard.is_charging),
            ("keychron", &accessories.keychron_m3_mini.name, accessories.keychron_m3_mini.battery_percent, accessories.keychron_m3_mini.is_charging),
        ];
        let mut due = Vec::new();
        for (id, name, percent, charging) in readings {
            let Some(percent) = percent else {
                continue;
            };
            if charging || percent > threshold {
                self.alerted.remove(id);
                continue;
            }
            if enabled && self.alerted.insert(id) {
                due.push(LowBatteryAlert {
                    id,
                    name: name.clone(),
                    percent,
                });
            }
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid_devices::default_accessories_snapshot;

    fn with_mouse(percent: Option<u8>, charging: bool) -> AccessoriesSnapshot {
        let mut snapshot = default_accessories_snapshot();
        snapshot.mx_master.name = "MX Master 3S".into();
        snapshot.mx_master.battery_percent = percent;
        snapshot.mx_master.is_charging = charging;
        snapshot
    }

    #[test]
    fn alerts_once_per_discharge() {
        let mut alerts = BatteryAlerts::default();
        assert!(alerts.check(&with_mouse(Some(40), false), true, 15).is_empty());
        let due = alerts.check(&with_mouse(Some(15), false), true, 15);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].title(), "MX Master 3S Battery Low");
        assert!(alerts.check(&with_mouse(Some(12), false), true, 15).is_empty());
        // Charging re-arms it.
        assert!(alerts.check(&with_mouse(Some(12), true), true, 15).is_empty());
        assert_eq!(alerts.check(&with_mouse(Some(11), false), true, 15).len(), 1);
    }

    #[test]
    fn stays_quiet_when_disabled_or_unknown() {
        let mut alerts = BatteryAlerts::default();
        assert!(alerts.check(&with_mouse(Some(5), false), false, 15).is_empty());
        assert!(alerts.check(&with_mouse(None, false), true, 15).is_empty());
    }

    #[test]
    fn a_new_threshold_reports_again() {
        let mut alerts = BatteryAlerts::default();
        assert_eq!(alerts.check(&with_mouse(Some(10), false), true, 15).len(), 1);
        assert_eq!(alerts.check(&with_mouse(Some(10), false), true, 20).len(), 1);
    }
}
