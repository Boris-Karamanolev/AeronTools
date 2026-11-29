//! DDC/CI to external monitors over `/dev/i2c-*` with a `ddcutil` fallback, and the coalescing
//! background write queue.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use aeron_protocols::ddc;
use tracing::{debug, warn};

const I2C_SLAVE: libc::c_ulong = 0x0703;

struct LinuxDdcQueueState {
    pending: HashMap<(String, u8), u16>,
    last_sent: HashMap<(String, u8), u16>,
    shutdown: bool,
}

/// Non-blocking coalescing background DDC/I2C write queue for Linux & SteamOS.
/// Rapid slider drags collapse into only the newest value per `(bus, vcp)` so UI sliders
/// glide smoothly without queuing a lag backlog of `ddcutil` or I2C sleeps.
pub(super) struct LinuxDdcWriteQueue {
    state: Arc<(Mutex<LinuxDdcQueueState>, Condvar)>,
}

impl LinuxDdcWriteQueue {
    pub(super) fn new() -> Self {
        let state = Arc::new((
            Mutex::new(LinuxDdcQueueState {
                pending: HashMap::new(),
                last_sent: HashMap::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let worker_state = Arc::clone(&state);
        let _ = thread::Builder::new()
            .name("aeron-ddc-writer".into())
            .spawn(move || {
                let (lock, cvar) = &*worker_state;
                loop {
                    let next_job = {
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(_) => break,
                        };
                        while guard.pending.is_empty() && !guard.shutdown {
                            guard = match cvar.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        if guard.shutdown {
                            break;
                        }
                        let key = guard.pending.keys().next().unwrap().clone();
                        let val = guard.pending.remove(&key).unwrap();
                        guard.last_sent.insert(key.clone(), val);
                        (key, val)
                    };

                    let ((bus, vcp), val) = next_job;
                    if let Err(err) = linux_set_vcp(&bus, vcp, val) {
                        debug!("Linux DDC write failed (bus={bus}, vcp=0x{vcp:02X}): {err}");
                    }
                    // MCCS inter-command spacing so monitors don't drop rapid I2C writes.
                    thread::sleep(Duration::from_millis(30));
                }
            });
        Self { state }
    }

    pub(super) fn enqueue(&self, bus: String, vcp: u8, value: u16) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            let key = (bus, vcp);
            if guard.pending.get(&key) == Some(&value) {
                return;
            }
            if !guard.pending.contains_key(&key) && guard.last_sent.get(&key) == Some(&value) {
                return;
            }
            guard.pending.insert(key, value);
            cvar.notify_one();
        }
    }

    pub(super) fn clear_cache(&self) {
        let (lock, _) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            guard.last_sent.clear();
        }
    }
}

impl Drop for LinuxDdcWriteQueue {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            guard.shutdown = true;
            guard.pending.clear();
            cvar.notify_all();
        }
    }
}

// MARK: - Native `/dev/i2c-*` DDC/CI + `ddcutil` fallback

pub(super) fn native_i2c_get_vcp(bus: &str, vcp_code: u8) -> Option<(u16, u16)> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!("/dev/i2c-{bus}"))
        .ok()?;
    let rc = unsafe { libc::ioctl(file.as_raw_fd(), I2C_SLAVE, ddc::CHIP_ADDRESS as libc::c_int) };
    if rc < 0 {
        return None;
    }
    let payload = ddc::get_vcp_packet(vcp_code);
    let mut frame = Vec::with_capacity(payload.len() + 1);
    frame.push(ddc::DATA_ADDRESS);
    frame.extend_from_slice(&payload);
    file.write_all(&frame).ok()?;
    thread::sleep(Duration::from_millis(50));
    let mut reply = [0u8; 12];
    let n = file.read(&mut reply).ok()?;
    let parsed = ddc::parse_vcp_reply(&reply[..n], vcp_code)?;
    Some((parsed.current, parsed.max))
}

fn native_i2c_set_vcp(bus: &str, vcp_code: u8, value: u16) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!("/dev/i2c-{bus}"))
        .map_err(|e| format!("Failed opening /dev/i2c-{bus}: {e}"))?;
    let rc = unsafe { libc::ioctl(file.as_raw_fd(), I2C_SLAVE, ddc::CHIP_ADDRESS as libc::c_int) };
    if rc < 0 {
        return Err(format!("ioctl I2C_SLAVE failed on /dev/i2c-{bus}"));
    }
    let payload = ddc::set_vcp_packet(vcp_code, value);
    let mut frame = Vec::with_capacity(payload.len() + 1);
    frame.push(ddc::DATA_ADDRESS);
    frame.extend_from_slice(&payload);
    file.write_all(&frame)
        .map_err(|e| format!("I2C DDC write failed on bus {bus}: {e}"))?;
    Ok(())
}

pub(super) fn linux_get_vcp(bus: &str, vcp_code: u8) -> Option<(u16, u16)> {
    native_i2c_get_vcp(bus, vcp_code).or_else(|| ddcutil_get_vcp(bus, vcp_code))
}

fn linux_set_vcp(bus: &str, vcp_code: u8, value: u16) -> Result<(), String> {
    if native_i2c_set_vcp(bus, vcp_code, value).is_ok() {
        return Ok(());
    }
    ddcutil_set_vcp(bus, vcp_code, value)
}

fn ddcutil_get_vcp(bus: &str, vcp_code: u8) -> Option<(u16, u16)> {
    let out = Command::new("ddcutil")
        .args([
            "--bus",
            bus,
            "--terse",
            "getvcp",
            &format!("0x{:02X}", vcp_code),
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8_lossy(&out.stdout);
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() >= 5 && parts[2] == "C" {
        let cur = parts[3].parse::<u16>().ok()?;
        let max = parts[4].parse::<u16>().ok()?;
        return Some((cur, max));
    }
    if parts.len() >= 4 && parts[2] == "SNC" {
        let hex = parts[3].trim_start_matches('x').trim_start_matches("0x");
        let cur = u16::from_str_radix(hex, 16).ok()?;
        return Some((cur, 255));
    }
    None
}

fn ddcutil_set_vcp(bus: &str, vcp_code: u8, value: u16) -> Result<(), String> {
    let status = Command::new("ddcutil")
        .args([
            "--bus",
            bus,
            "--noverify",
            "setvcp",
            &format!("0x{:02X}", vcp_code),
            &value.to_string(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("ddcutil failed: {e}"))?;
    if !status.success() {
        warn!("ddcutil setvcp returned non-zero status on bus {bus}");
    }
    Ok(())
}
