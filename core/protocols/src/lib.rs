//! OS-agnostic hardware protocols and domain models for AeronTools, shared by every platform's engine.
//!
//! Covers DDC/CI, Logitech HID++ 2.0 (MX Master, MX Keyboard, Logitech G mice & G515 keyboard),
//! Keychron M3 Mini 4K, Razer Thunderbolt 4 Dock Chroma, USB/Thunderbolt dock port topology,
//! and shared application state models.

pub mod ddc;
pub mod dock_topology;
pub mod hidpp;
pub mod keychron;
pub mod logitech_g;
pub mod logitech_keyboard;
pub mod models;
pub mod razer_chroma;
#[cfg(any(test, feature = "trace"))]
pub mod trace;

// The models derive their UniFFI records and enums in this crate, so it carries its own scaffolding.
#[cfg(feature = "ffi")]
uniffi::setup_scaffolding!();
