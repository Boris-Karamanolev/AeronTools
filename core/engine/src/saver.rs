//! A debounced background writer for a settings file, so a slider dragged through many values
//! costs one disk write.
//!
//! The saver holds no copy of what it saves. A change only marks it dirty, and the write, when
//! it runs, reads the settings as they are at that moment. Writes are serialized, so the file
//! always ends up holding the newest settings: an older value can't be written over a newer one.

use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tracing::{debug, warn};

use crate::sync::{lock, recover};

/// How long the settings must stay unchanged before they're written.
pub(crate) const DEBOUNCE: Duration = Duration::from_millis(350);

struct SaveState {
    /// The settings changed since they were last written.
    dirty: bool,
    last_change: Instant,
    shutdown: bool,
}

struct Shared {
    state: Mutex<SaveState>,
    wake: Condvar,
    /// Held across a write, so the settings are read and written by one thread at a time.
    writing: Mutex<()>,
    /// Reads the current settings and writes their file.
    write: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    /// Writes the current settings, or with `only_if_dirty` only when they changed since the last
    /// write. The settings are read after the dirty flag is cleared, so a change that comes in
    /// during the write marks them dirty again and is written later.
    fn write(&self, only_if_dirty: bool) {
        let _writing = lock(&self.writing);
        let was_dirty = std::mem::take(&mut lock(&self.state).dirty);
        if was_dirty || !only_if_dirty {
            (self.write)();
        }
    }
}

/// The handle to one saver thread, which stops when the handle is shut down or dropped.
pub(crate) struct DebouncedSaver {
    shared: Arc<Shared>,
}

impl DebouncedSaver {
    /// Starts the saver thread. `write` reads the current settings and writes their file. It runs
    /// on the saver thread, and on the caller's for `save_now`, `flush` and `shut_down`.
    pub(crate) fn start(thread_name: &str, write: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(SaveState {
                dirty: false,
                last_change: Instant::now(),
                shutdown: false,
            }),
            wake: Condvar::new(),
            writing: Mutex::new(()),
            write: Box::new(write),
        });
        let worker = Arc::clone(&shared);
        let name = thread_name.to_string();
        let spawned = thread::Builder::new().name(name.clone()).spawn(move || {
            run(&worker);
            debug!("{name} stopped: the saver was shut down");
        });
        if let Err(err) = spawned {
            warn!("{thread_name} didn't start, so changes are saved only on quit: {err}");
        }
        Self { shared }
    }

    /// Notes that the settings changed. They're written once they've stayed unchanged for
    /// `DEBOUNCE`. After `shut_down` there's no thread left to do that, so they're written at
    /// once; like `save_now`, don't call it while holding a lock `write` takes.
    pub(crate) fn mark_dirty(&self) {
        let mut state = lock(&self.shared.state);
        state.dirty = true;
        state.last_change = Instant::now();
        let stopped = state.shutdown;
        drop(state);
        if stopped {
            self.shared.write(true);
        } else {
            self.shared.wake.notify_one();
        }
    }

    /// Writes the current settings at once, which also settles a save still waiting.
    pub(crate) fn save_now(&self) {
        self.shared.write(false);
    }

    /// Writes the current settings at once if a save is still waiting.
    pub(crate) fn flush(&self) {
        self.shared.write(true);
    }

    /// Writes what is still waiting and stops the saver thread.
    pub(crate) fn shut_down(&self) {
        lock(&self.shared.state).shutdown = true;
        self.shared.wake.notify_all();
        self.flush();
    }

    /// Whether a save is waiting.
    #[cfg(test)]
    pub(crate) fn is_dirty(&self) -> bool {
        lock(&self.shared.state).dirty
    }
}

impl Drop for DebouncedSaver {
    fn drop(&mut self) {
        self.shut_down();
    }
}

/// The saver thread: waits for a change, then for the debounce to pass, and writes.
fn run(shared: &Shared) {
    loop {
        let mut state = lock(&shared.state);
        loop {
            if state.shutdown {
                return;
            }
            if !state.dirty {
                state = recover(shared.wake.wait(state));
                continue;
            }
            let since_change = state.last_change.elapsed();
            if since_change >= DEBOUNCE {
                break;
            }
            state = recover(shared.wake.wait_timeout(state, DEBOUNCE - since_change)).0;
        }
        drop(state);
        shared.write(true);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// A saver that counts its writes.
    fn counting_saver() -> (DebouncedSaver, Arc<AtomicU32>) {
        let writes = Arc::new(AtomicU32::new(0));
        let counter = Arc::clone(&writes);
        let saver = DebouncedSaver::start("aeron-test-saver", move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        (saver, writes)
    }

    #[test]
    fn a_burst_of_changes_is_written_once() {
        let (saver, writes) = counting_saver();
        for _ in 0..20 {
            saver.mark_dirty();
        }
        assert_eq!(writes.load(Ordering::SeqCst), 0);
        thread::sleep(DEBOUNCE * 3);
        assert_eq!(writes.load(Ordering::SeqCst), 1);
        assert!(!saver.is_dirty());
    }

    #[test]
    fn saving_now_settles_the_save_that_was_waiting() {
        let (saver, writes) = counting_saver();
        saver.mark_dirty();
        saver.save_now();
        assert_eq!(writes.load(Ordering::SeqCst), 1);
        assert!(!saver.is_dirty());
        thread::sleep(DEBOUNCE * 3);
        assert_eq!(writes.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn shutting_down_writes_what_is_waiting_and_nothing_otherwise() {
        let (saver, writes) = counting_saver();
        saver.shut_down();
        assert_eq!(writes.load(Ordering::SeqCst), 0);

        let (saver, writes) = counting_saver();
        saver.mark_dirty();
        saver.shut_down();
        assert_eq!(writes.load(Ordering::SeqCst), 1);
        // With the thread gone, a later change is written on the spot.
        saver.mark_dirty();
        assert_eq!(writes.load(Ordering::SeqCst), 2);
        drop(saver);
        assert_eq!(writes.load(Ordering::SeqCst), 2);
    }
}
