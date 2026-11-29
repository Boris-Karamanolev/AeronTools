//! `AccessoriesCell`: the published accessories snapshot and its change version, which a UI can
//! wait on instead of polling.

use std::sync::{Condvar, Mutex};

use aeron_protocols::models::AccessoriesSnapshot;

/// The published accessories snapshot. `version` grows with every change, so a UI can block in
/// `wait_for_accessories_change` instead of polling for one.
pub(crate) struct AccessoriesCell {
    state: Mutex<(AccessoriesSnapshot, u64)>,
    changed: Condvar,
}

impl AccessoriesCell {
    pub(crate) fn new(initial: AccessoriesSnapshot) -> Self {
        Self {
            state: Mutex::new((initial, 1)),
            changed: Condvar::new(),
        }
    }

    pub(crate) fn get(&self) -> AccessoriesSnapshot {
        self.state.lock().expect("accessories mutex poisoned").0.clone()
    }

    pub(crate) fn publish(&self, latest: AccessoriesSnapshot) {
        let mut guard = self.state.lock().expect("accessories mutex poisoned");
        if guard.0 != latest {
            guard.0 = latest;
            guard.1 += 1;
            self.changed.notify_all();
        }
    }

    /// Releases every waiter, e.g. before quitting.
    pub(crate) fn bump(&self) {
        let mut guard = self.state.lock().expect("accessories mutex poisoned");
        guard.1 += 1;
        self.changed.notify_all();
    }

    pub(crate) fn wait_change(&self, seen: u64) -> u64 {
        let guard = self.state.lock().expect("accessories mutex poisoned");
        let guard = self
            .changed
            .wait_while(guard, |state| state.1 <= seen)
            .expect("accessories mutex poisoned");
        guard.1
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    use super::*;
    use crate::hid_devices;

    #[test]
    fn version_moves_only_when_the_snapshot_changes() {
        let cell = AccessoriesCell::new(hid_devices::default_accessories_snapshot());
        assert_eq!(cell.wait_change(0), 1);
        cell.publish(hid_devices::default_accessories_snapshot());
        assert_eq!(cell.wait_change(0), 1);
        let mut changed = hid_devices::default_accessories_snapshot();
        changed.mx_master.connected = !changed.mx_master.connected;
        cell.publish(changed);
        assert_eq!(cell.wait_change(1), 2);
    }

    #[test]
    fn a_waiter_wakes_on_publish() {
        let cell = Arc::new(AccessoriesCell::new(hid_devices::default_accessories_snapshot()));
        let waiter = {
            let cell = Arc::clone(&cell);
            thread::spawn(move || cell.wait_change(1))
        };
        thread::sleep(Duration::from_millis(50));
        let mut changed = hid_devices::default_accessories_snapshot();
        changed.mx_keyboard.connected = !changed.mx_keyboard.connected;
        cell.publish(changed);
        assert_eq!(waiter.join().unwrap(), 2);
    }
}
