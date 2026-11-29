//! One session per HID path, on two handles. A pump thread blocks on the first until the device
//! sends a report. The session thread owns the second, sends commands on it and reads their
//! replies there. It sleeps until a report, a queued write, or a timed job is due, so an idle
//! device costs no wakeups.
//!
//! `session` runs the two threads, `device_write` holds the queued writes, `discovery` resolves
//! features, `apply` sends settings and writes, `g_profile` saves a G mouse's onboard profile,
//! `telemetry` reads battery and backlight state back, and `exchange` is the HID++ request/reply.

mod apply;
mod device_write;
mod discovery;
mod exchange;
mod g_profile;
#[cfg(test)]
mod replay_tests;
mod session;
mod telemetry;
#[cfg(test)]
mod tests;

pub(crate) use device_write::DeviceWrite;
pub(crate) use session::PathSession;

use crate::hid_input::{GMouseLive, KeyboardLive, MxLive};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Interest {
    pub mx: Option<u8>,
    pub keyboard: Option<u8>,
    pub g_mouse: Option<u8>,
}

pub struct DeviceRuntime {
    pub mx: Option<MxLive>,
    pub keyboard: Option<KeyboardLive>,
    pub g_mouse: Option<GMouseLive>,
    pub pending: Vec<DeviceWrite>,
}
