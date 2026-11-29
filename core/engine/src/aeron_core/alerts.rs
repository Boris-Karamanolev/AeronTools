//! `AeronCore` low-battery alerts for accessories.

use super::AeronCore;
use crate::battery_alerts;
use crate::sync::lock;

impl AeronCore {
    /// Low-battery notifications due now. Each app calls this after every accessories change and
    /// shows what it returns; each accessory is reported once per discharge.
    pub fn take_low_battery_alerts(&self) -> Vec<battery_alerts::LowBatteryAlert> {
        let prefs = self.preferences();
        let accessories = self.accessories_snapshot();
        lock(&self.battery_alerts).check(
            &accessories,
            prefs.low_battery_alert_enabled,
            prefs.low_battery_threshold,
        )
    }
}
