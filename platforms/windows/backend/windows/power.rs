//! Battery and power status from `GetSystemPowerStatus`.

use aeron_protocols::models::WattageSnapshot;
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

pub(super) fn read_system_power_status() -> WattageSnapshot {
    let mut status = SYSTEM_POWER_STATUS {
        ACLineStatus: 255,
        BatteryFlag: 255,
        BatteryLifePercent: 255,
        SystemStatusFlag: 0,
        BatteryLifeTime: u32::MAX,
        BatteryFullLifeTime: u32::MAX,
    };
    let ok = unsafe { GetSystemPowerStatus(&mut status) } != 0;
    if !ok {
        return WattageSnapshot {
            supported: false,
            is_plugged_in: true,
            is_charging: false,
            battery_level: None,
            system_load_watts: None,
            input_watts: None,
            adapter_watts: None,
            battery_watts: None,
            voltage: None,
            amperage: None,
            battery_health_percent: None,
            cycle_count: None,
            design_cycle_count: None,
        };
    }

    let is_plugged_in = status.ACLineStatus == 1;
    let is_charging = (status.BatteryFlag & 8) != 0;
    let battery_level = (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent);

    WattageSnapshot {
        supported: true,
        is_plugged_in,
        is_charging,
        battery_level,
        system_load_watts: None,
        input_watts: None,
        adapter_watts: None,
        battery_watts: None,
        voltage: None,
        amperage: None,
        battery_health_percent: None,
        cycle_count: None,
        design_cycle_count: None,
    }
}
