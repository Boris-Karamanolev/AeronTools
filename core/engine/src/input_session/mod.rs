//! One session per HID path, on two handles. A pump thread blocks on the first until the device
//! sends a report. The session thread owns the second, sends commands on it and reads their
//! replies there. It sleeps until a report, a queued write, or a timed job is due, so an idle
//! device costs no wakeups.
//!
//! `session` runs the two threads, `shared` is the state they share with the device manager and
//! the lock around it, `device_write` holds the queued writes, `discovery` resolves features,
//! `apply` sends settings and writes, `g_profile` saves a G mouse's onboard profile, `telemetry`
//! reads battery and backlight state back, and `exchange` is the HID++ request/reply, which the
//! device manager's own requests go through too.

mod apply;
mod device_write;
mod discovery;
mod exchange;
mod g_profile;
#[cfg(test)]
mod replay_tests;
mod session;
mod shared;
mod telemetry;
#[cfg(test)]
mod tests;

pub(crate) use device_write::DeviceWrite;
pub(crate) use exchange::{exchange_within, REGISTER_REPLY_WAIT, REPLY_WAIT};
pub(crate) use session::PathSession;
pub(crate) use shared::SessionState;

use crate::hid_input::{GMouseLive, KeyboardLive, MxLive};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Interest {
    pub mx: Option<u8>,
    pub keyboard: Option<u8>,
    pub g_mouse: Option<u8>,
}

/// A session's live device state. The session thread copies it for each device step (see
/// `shared`), so the queued writes are kept beside it, not in it.
#[derive(Clone)]
pub struct DeviceRuntime {
    pub mx: Option<MxLive>,
    pub keyboard: Option<KeyboardLive>,
    pub g_mouse: Option<GMouseLive>,
}
