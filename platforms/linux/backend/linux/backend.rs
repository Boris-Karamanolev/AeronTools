//! The `PlatformBackend` impl for Linux and SteamOS. Display writes and keep-awake are handled
//! here; thermals and wattage come from their own files.

use std::process::{Child, Command, Stdio};

use aeron_protocols::models::{ThermalSnapshot, WattageSnapshot};

use super::power::read_power_supply_wattage;
use super::thermals::read_hwmon_thermals;
use super::LinuxBackend;
use crate::{DisplayList, PlatformBackend};

impl PlatformBackend for LinuxBackend {
    fn platform_name(&self) -> &'static str {
        if self.is_steamos {
            "steamos"
        } else {
            "linux"
        }
    }

    fn refresh_displays(&mut self) {
        self.ddc_queue.forget_sent();
        self.ddc_queue.ask_again();
        self.read_ddc_displays();
    }

    fn displays(&self) -> &DisplayList {
        &self.displays
    }

    fn displays_mut(&mut self) -> &mut DisplayList {
        &mut self.displays
    }

    fn write_display_vcp(&mut self, display_id: &str, vcp: u8, value: u16) {
        if let Some(bus) = self.bus_for_display(display_id) {
            self.ddc_queue.enqueue(bus, (), vcp, value);
        }
    }

    fn write_display_level(&mut self, display_id: &str, vcp: u8, level: f32) {
        if let Some(bus) = self.bus_for_display(display_id) {
            let range = self.displays.range(display_id, vcp);
            self.ddc_queue.enqueue_level(bus, (), vcp, level, range);
        }
    }

    fn set_caffeine_active(&mut self, active: bool) -> Result<(), String> {
        if active {
            if self.inhibit_child.is_none() {
                self.inhibit_child = Some(spawn_inhibitor()?);
            }
        } else if let Some(child) = self.inhibit_child.take() {
            release_inhibitor(child);
        }
        Ok(())
    }

    fn read_thermals(&self) -> ThermalSnapshot {
        read_hwmon_thermals()
    }

    fn read_wattage(&self) -> WattageSnapshot {
        read_power_supply_wattage()
    }
}

/// Starts `systemd-inhibit`, which holds logind's idle and sleep lock for as long as the command
/// it runs lives. That command is `cat`, reading a pipe only this process can write to, so it
/// ends when the pipe closes: on `release_inhibitor`, and also when this process exits, crashes
/// or is killed, since the kernel closes the pipe then. With `sleep infinity` a crash or SIGKILL
/// left the lock held for good.
///
/// A parent-death signal (`PR_SET_PDEATHSIG`) isn't used: it fires when the *thread* that spawned
/// the child exits, and keep-awake is turned on from pool threads that are reaped when idle.
fn spawn_inhibitor() -> Result<Child, String> {
    Command::new("systemd-inhibit")
        .args(["--what=idle:sleep", "--who=AeronTools", "--why=Caffeine active", "cat"])
        // The write end stays in the returned `Child`. It is close-on-exec, so no other child
        // this process starts inherits it and keeps the lock alive.
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to start systemd-inhibit: {e}"))
}

/// Lets go of the lock `spawn_inhibitor` took.
pub(super) fn release_inhibitor(mut child: Child) {
    // Ends `cat`, whether or not `systemd-inhibit` passes the kill on to it.
    drop(child.stdin.take());
    let _ = child.kill();
    let _ = child.wait();
}
