//! The engine's one policy for a poisoned lock: recover and carry on.
//!
//! A lock is poisoned when a thread panicked while holding it. The engine is called from FFI and
//! Tauri threads, and one panic there must not make every later call panic as well. What the locks
//! guard is plain state that stays usable after an interrupted update, so `lock` and `recover`
//! take the guard anyway and say so once in the log.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LockResult, Mutex, MutexGuard};

use tracing::warn;

static WARNED: AtomicBool = AtomicBool::new(false);

/// Locks `mutex`, recovering it if it's poisoned.
pub(crate) fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    recover(mutex.lock())
}

/// The guard out of a lock or a condition-variable wait, whether or not the lock is poisoned.
pub(crate) fn recover<G>(result: LockResult<G>) -> G {
    result.unwrap_or_else(|poisoned| {
        if !WARNED.swap(true, Ordering::Relaxed) {
            warn!("A thread panicked while holding an engine lock; carrying on with the state it left");
        }
        poisoned.into_inner()
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Condvar};
    use std::thread;
    use std::time::Duration;

    use super::*;

    fn poisoned(value: u32) -> Arc<Mutex<u32>> {
        let mutex = Arc::new(Mutex::new(value));
        let held = Arc::clone(&mutex);
        let _ = thread::spawn(move || {
            let _guard = held.lock().unwrap();
            panic!("poisons the lock");
        })
        .join();
        assert!(mutex.is_poisoned());
        mutex
    }

    #[test]
    fn a_poisoned_lock_is_still_taken() {
        let mutex = poisoned(7);
        *lock(&mutex) += 1;
        assert_eq!(*lock(&mutex), 8);
    }

    #[test]
    fn a_wait_on_a_poisoned_lock_still_returns_its_guard() {
        let mutex = poisoned(7);
        let (guard, timed_out) = recover(Condvar::new().wait_timeout(lock(&mutex), Duration::ZERO));
        assert!(timed_out.timed_out());
        assert_eq!(*guard, 7);
    }
}
