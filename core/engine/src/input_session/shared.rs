//! `SessionState`: what a session shares with the device manager, and the rule that keeps its lock
//! short. The lock is never held while the session talks to the device.
//!
//! The session thread is the only one that does device I/O. It runs each step (discovery,
//! telemetry, applying settings, queued writes) on a private copy of the live state, with the lock
//! released, and puts the copy back when the step ends. The manager's side, which runs under the
//! `hid` lock on a UI or watcher thread, only ever takes the lock for a few field reads or writes:
//!
//! - `live()` reads the state for the snapshot. During a step it sees the state from before the
//!   step plus any edits made since, never a half-finished step.
//! - `edit()` changes the state at once. An edit made during a step is also kept and run again on
//!   the step's copy when it is put back, so the outcome is the one the old lock order gave: the
//!   step finishes, then the edit lands on its result.
//! - `enqueue()` adds to the queued writes, which a step never touches.

// Input sessions run only on macOS. The device manager compiles their types everywhere so its
// setters read the same on every platform; elsewhere they are never started.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use std::ops::Deref;
use std::sync::{Mutex, MutexGuard};

use super::{DeviceRuntime, DeviceWrite};

/// A change to the live state made by a setter. `Fn`, not `FnOnce`: one made during a device
/// step runs twice, on the state the snapshot reads and later on the step's result.
type LiveEdit = Box<dyn Fn(&mut DeviceRuntime) + Send>;

pub(crate) struct SessionState {
    shared: Mutex<Shared>,
}

pub(super) struct Shared {
    pub(super) live: DeviceRuntime,
    pub(super) pending: Vec<DeviceWrite>,
    /// `Some` while the session thread runs a device step on its copy: the edits made since the
    /// copy was taken, in order.
    during_step: Option<Vec<LiveEdit>>,
}

/// The live state, locked for reading.
pub(crate) struct LiveGuard<'a>(MutexGuard<'a, Shared>);

impl Deref for LiveGuard<'_> {
    type Target = DeviceRuntime;

    fn deref(&self) -> &DeviceRuntime {
        &self.0.live
    }
}

impl SessionState {
    pub(crate) fn new(live: DeviceRuntime) -> Self {
        Self {
            shared: Mutex::new(Shared {
                live,
                pending: Vec::new(),
                during_step: None,
            }),
        }
    }

    /// The live state for the snapshot. `None` if a thread panicked while holding the lock.
    pub(crate) fn live(&self) -> Option<LiveGuard<'_>> {
        self.shared.lock().ok().map(LiveGuard)
    }

    /// Changes the live state now, without waiting for a device step in progress.
    pub(crate) fn edit(&self, edit: impl Fn(&mut DeviceRuntime) + Send + 'static) {
        let Ok(mut shared) = self.shared.lock() else {
            return;
        };
        edit(&mut shared.live);
        if let Some(edits) = shared.during_step.as_mut() {
            edits.push(Box::new(edit));
        }
    }

    /// Queues a write for the session thread, without waiting for a device step in progress.
    pub(crate) fn enqueue(&self, write: DeviceWrite) {
        if let Ok(mut shared) = self.shared.lock() {
            write.queue_into(&mut shared.pending);
        }
    }

    /// For the session thread's own short work between device steps. Never held across I/O.
    pub(super) fn lock(&self) -> Option<MutexGuard<'_, Shared>> {
        self.shared.lock().ok()
    }

    /// Runs one device step on a copy of the live state with the lock released, then puts the copy
    /// back with the edits made meanwhile applied on top. Only the session thread calls this, one
    /// step at a time. `None` if the lock is poisoned.
    pub(super) fn with_device<R>(&self, step: impl FnOnce(&mut DeviceRuntime) -> R) -> Option<R> {
        let mut work = {
            let mut shared = self.shared.lock().ok()?;
            shared.during_step = Some(Vec::new());
            shared.live.clone()
        };
        // If the step panics, stop collecting edits nobody will replay.
        let collecting = StopCollecting(&self.shared);
        let result = step(&mut work);
        std::mem::forget(collecting);
        let mut shared = self.shared.lock().ok()?;
        for edit in shared.during_step.take().unwrap_or_default() {
            edit(&mut work);
        }
        shared.live = work;
        Some(result)
    }
}

struct StopCollecting<'a>(&'a Mutex<Shared>);

impl Drop for StopCollecting<'_> {
    fn drop(&mut self) {
        if let Ok(mut shared) = self.0.lock() {
            shared.during_step = None;
        }
    }
}
