//! The `Core*` records written by hand. Most of what Swift sees is the protocol models
//! themselves: `aeron-protocols` derives their UniFFI records and enums behind its `ffi` feature,
//! and `build-xcframework.sh` gives them their `Core` names in Swift.
//!
//! A record stays here when its shape differs from the model (`CoreMxMasterState`,
//! `CoreFanReading`), when it holds one that does, or when it has no model in
//! `aeron-protocols` (telemetry, low-battery alerts, the display policy).

mod accessories;
mod display_policy;
mod telemetry;

pub use accessories::*;
pub use display_policy::*;
pub use telemetry::*;
