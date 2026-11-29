//! UniFFI bridge exposing `AeronCore` to Swift.
//! The menu-bar app calls it through `SharedCoreEngine`. That process keeps its own display
//! state (schedules and auto-off stay in Swift) and it does own HID input. Windows and Linux
//! use `AeronCore` directly.
//!
//! This file sets up the scaffolding and the host action export. Most records and enums Swift
//! sees are the `aeron-protocols` models and the engine's display policy types themselves, which
//! derive them behind those crates' `ffi` features and take their `Core…` Swift names there. The
//! few written by hand are in `records`, the free functions in `functions`, the error in `error`,
//! and the `AeronEngine` object in `engine`.

mod engine;
mod error;
mod functions;
mod records;

pub use engine::AeronEngine;
pub use error::AeronEngineError;
pub use functions::*;
pub use records::*;

use std::sync::atomic::AtomicPtr;

uniffi::setup_scaffolding!();

#[no_mangle]
pub extern "C" fn aeron_set_host_action_handler(
    handler: aeron_platform::host_actions::HostFn,
) {
    aeron_platform::host_actions::set_handler(handler);
}

// The menu bar calls this by name. A release staticlib drops an unreferenced
// `no_mangle` function, so `AeronEngine::new` stores the address.
#[used]
static KEEP_HOST_ACTION_EXPORT: extern "C" fn(aeron_platform::host_actions::HostFn) =
    aeron_set_host_action_handler;

static EXPORTED_HOST_ACTION: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
