//! One session per HID path, on two handles, for every device on that path the app follows: an
//! MX mouse or keyboard and a G mouse on macOS, where their input is diverted, and a G keyboard
//! on every platform, for its Game Mode key and to keep the lighting the user chose on it. A pump
//! thread blocks on the first until the device sends a report. The session thread owns the second, sends commands on it and reads their
//! replies there. It sleeps until a report, a queued write, or a timed job is due, so an idle
//! device costs no wakeups. A G keyboard's session may also read the keyboard's key presses on a
//! third, read-only handle with a pump of its own, to put the lighting back when it is typed on
//! after a pause.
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

use crate::hid_input::{GKeyboardLive, GMouseLive, KeyboardLive, MxLive};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Interest {
    pub mx: Option<u8>,
    pub keyboard: Option<u8>,
    pub g_mouse: Option<u8>,
    /// The session follows the Game Mode key and sends the lighting the user chose: when it is
    /// set, and again whenever the keyboard falls back to its onboard lighting. It doesn't own the
    /// keyboard: the device scan still reads its battery, brightness and effects.
    pub g_keyboard: Option<u8>,
}

impl Interest {
    /// The session owns a device on this path: it reads its telemetry and sends its settings, and
    /// the device scan leaves those devices to it.
    pub fn owns_a_device(&self) -> bool {
        self.mx.is_some() || self.keyboard.is_some() || self.g_mouse.is_some()
    }
}

/// A session's live device state. The session thread copies it for each device step (see
/// `shared`), so the queued writes are kept beside it, not in it.
#[derive(Clone)]
pub struct DeviceRuntime {
    pub mx: Option<MxLive>,
    pub keyboard: Option<KeyboardLive>,
    pub g_mouse: Option<GMouseLive>,
    pub g_keyboard: Option<GKeyboardLive>,
}
