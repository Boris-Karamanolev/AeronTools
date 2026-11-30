//! The HID++ request/reply exchange, for the session's command handle and the device manager's
//! own requests.

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use aeron_protocols::hidpp::{self, Reply};

use crate::hid_transport::HidTransport;

/// How long a device gets to answer a HID++ 2.0 request.
pub(crate) const REPLY_WAIT: Duration = Duration::from_millis(180);
/// A receiver answers a register request itself, without waking the device.
pub(crate) const REGISTER_REPLY_WAIT: Duration = Duration::from_millis(120);

// Input sessions run only on macOS; elsewhere only the device manager sends requests.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(super) fn exchange(dev: &dyn HidTransport, packet: &[u8; 20]) -> Option<Vec<u8>> {
    exchange_within(dev, packet, REPLY_WAIT)
}

/// For writes the user asked for: a wireless keyboard dozing between keystrokes can take several
/// hundred milliseconds to answer through its receiver, so this waits up to a second.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(super) fn exchange_patient(dev: &dyn HidTransport, packet: &[u8; 20]) -> Option<Vec<u8>> {
    exchange_within(dev, packet, Duration::from_millis(1000))
}

/// The software ID for the next feature request: 1 to 15 in turn, never 0, which devices use for
/// their own events. One counter serves every handle, so two requests in a row on any of them
/// never share an ID.
fn next_software_id() -> u8 {
    #[cfg(not(test))]
    static NEXT: AtomicU8 = AtomicU8::new(1);
    // Tests run side by side, one per thread; a counter each keeps a test's IDs in sequence.
    #[cfg(test)]
    thread_local! {
        static NEXT: AtomicU8 = const { AtomicU8::new(1) };
    }
    fn advance(next: &AtomicU8) -> u8 {
        let mut id = next.load(Ordering::Relaxed);
        loop {
            match next.compare_exchange_weak(id, id % 15 + 1, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => return id,
                Err(current) => id = current,
            }
        }
    }
    #[cfg(not(test))]
    return advance(&NEXT);
    #[cfg(test)]
    return NEXT.with(advance);
}

/// Writes `packet` and reads until its answer, an error, silence, or `wait` is up.
///
/// A feature request goes out under a fresh software ID and only a reply echoing it counts. A
/// device that answers after `wait` would otherwise answer the next request for the same feature
/// and function: every feature lookup is feature 0, function 0, so one late reply would shift
/// each index after it by one. The answer is handed back under the ID `packet` was built with.
///
/// Other reports read here (button presses, wheel motion) are dropped: a session's report handle
/// has its own copy, which the session handles.
pub(crate) fn exchange_within(dev: &dyn HidTransport, packet: &[u8], wait: Duration) -> Option<Vec<u8>> {
    let tagged = hidpp::with_software_id(packet, next_software_id());
    let mut buf = [0u8; 64];
    // The handle queues every report the device sends between commands. None of them is the
    // reply to a request not yet sent.
    while matches!(dev.read_timeout(&mut buf, 0), Ok(n) if n > 0) {}
    dev.write(&tagged).ok()?;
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
        match hidpp::classify_reply(&tagged, &buf[..n]) {
            Reply::Answer(mut reply) => {
                if hidpp::carries_software_id(packet) {
                    reply[3] = packet[3];
                }
                return Some(reply);
            }
            Reply::Error => return None,
            // Not this reply; the report handle has its own copy.
            Reply::Unrelated => {}
        }
    }
}
