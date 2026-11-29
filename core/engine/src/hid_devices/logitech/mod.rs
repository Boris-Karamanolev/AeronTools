//! Logitech HID++ devices: discovery behind Bolt, Unifying and LIGHTSPEED receivers or direct,
//! MX Master and MX keyboard settings, and Logitech G mice and keyboards.
//!
//! `requests` holds the HID++ request/reply exchange and the receiver and identity queries,
//! `discovery` the device probe, and `settings` the setters and the priming of G devices. Each
//! adds methods to `HidManager`. `writes` holds the G mouse writes the input session sends too.

mod discovery;
mod requests;
mod settings;
pub(crate) mod writes;
#[cfg(test)]
mod tests;
