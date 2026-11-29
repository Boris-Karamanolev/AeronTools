//! The HID++ request/reply exchange on the session's command handle.

// Input sessions run only on macOS. The device manager compiles their types everywhere so its
// setters read the same on every platform; elsewhere they are never started.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use std::time::{Duration, Instant};

use aeron_protocols::hidpp;

use crate::hid_transport::HidTransport;

pub(super) fn exchange(dev: &dyn HidTransport, packet: &[u8; 20]) -> Option<Vec<u8>> {
    exchange_within(dev, packet, Duration::from_millis(180))
}

/// For writes the user asked for: a wireless keyboard dozing between keystrokes can take several
/// hundred milliseconds to answer through its receiver. The old app waited a second.
pub(super) fn exchange_patient(dev: &dyn HidTransport, packet: &[u8; 20]) -> Option<Vec<u8>> {
    exchange_within(dev, packet, Duration::from_millis(1000))
}

/// Other reports read here (button presses, wheel motion) are dropped: the report handle has its
/// own copy, which the session handles.
fn exchange_within(dev: &dyn HidTransport, packet: &[u8; 20], wait: Duration) -> Option<Vec<u8>> {
    let mut buf = [0u8; 64];
    // This handle queues every report the device sends between commands. None of them is the
    // reply to a request not yet sent.
    while matches!(dev.read_timeout(&mut buf, 0), Ok(n) if n > 0) {}
    dev.write(packet).ok()?;
    let deadline = Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        let n = dev.read_timeout(&mut buf, left.as_millis().max(1) as i32).ok()?;
        if n == 0 {
            return None;
        }
        let Some(norm) = hidpp::normalize_report(&buf[..n]) else {
            // Not this reply; the report handle has its own copy.
            continue;
        };
        if norm.len() < 5 || norm[1] != packet[1] {
            // Not this reply; the report handle has its own copy.
            continue;
        }
        if (norm[2] == 0xFF || norm[2] == 0x8F) && norm[3] == packet[2] && norm[4] == packet[3] {
            return None;
        }
        if norm[2] == packet[2] && norm[3] == packet[3] {
            return Some(norm);
        }
    }
}
