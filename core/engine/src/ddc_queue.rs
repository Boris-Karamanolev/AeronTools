//! The coalescing DDC/CI write queue every backend uses. A slider drag produces many values a
//! second and a monitor takes tens of milliseconds per command, so writes go to a worker thread
//! that keeps only the newest value per monitor and VCP code. Callers return at once and the
//! monitor never falls behind the slider.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

/// How far apart writes must be for a monitor to take them all.
// Each backend uses one of the two, so the other is unused in any one build.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub(crate) enum Spacing {
    /// Wait after every write, whichever monitor it went to.
    AfterEveryWrite(Duration),
    /// Wait only between writes to the same monitor; others can be written meanwhile.
    PerMonitor(Duration),
}

struct QueueState<M, T> {
    /// The newest unsent value per monitor and VCP code, with the handle it goes through.
    pending: HashMap<(M, u8), (T, u16)>,
    last_sent: HashMap<(M, u8), u16>,
    last_write_at: HashMap<M, Instant>,
    shutdown: bool,
}

type Shared<M, T> = Arc<(Mutex<QueueState<M, T>>, Condvar)>;

/// `M` identifies a monitor. `T` is what a write needs besides the value, taken from the newest
/// enqueue: a retained service handle on macOS, nothing where `M` is enough to reach the monitor.
pub(crate) struct DdcWriteQueue<M, T> {
    state: Shared<M, T>,
}

fn lock<M, T>(state: &Shared<M, T>) -> MutexGuard<'_, QueueState<M, T>> {
    state.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl<M, T> DdcWriteQueue<M, T>
where
    M: Clone + Eq + Hash + Send + 'static,
    T: Send + 'static,
{
    /// Starts the worker thread. `write` sends one value to a monitor. Whatever it returns is
    /// kept until `Spacing::AfterEveryWrite` has passed, so it can hold a bus lock through the gap.
    pub(crate) fn new<G>(
        spacing: Spacing,
        write: impl Fn(&M, &T, u8, u16) -> G + Send + 'static,
    ) -> Self {
        let state: Shared<M, T> = Arc::new((
            Mutex::new(QueueState {
                pending: HashMap::new(),
                last_sent: HashMap::new(),
                last_write_at: HashMap::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let worker_state = Arc::clone(&state);
        let _ = thread::Builder::new()
            .name("aeron-ddc-writer".into())
            .spawn(move || {
                while let Some((monitor, target, vcp, value)) = next_write(&worker_state, spacing) {
                    let held = write(&monitor, &target, vcp, value);
                    if let Spacing::AfterEveryWrite(gap) = spacing {
                        thread::sleep(gap);
                    }
                    drop(held);
                }
            });
        Self { state }
    }

    /// Queues a value, replacing one still waiting for the same monitor and VCP code. A value
    /// equal to the one waiting, or to the last one sent, is dropped.
    pub(crate) fn enqueue(&self, monitor: M, target: T, vcp: u8, value: u16) {
        let mut state = lock(&self.state);
        let key = (monitor, vcp);
        let unchanged = match state.pending.get(&key) {
            Some((_, waiting)) => *waiting == value,
            None => state.last_sent.get(&key) == Some(&value),
        };
        if unchanged {
            return;
        }
        state.pending.insert(key, (target, value));
        self.state.1.notify_one();
    }

    /// Forgets what was last sent, so the next value goes out even if it repeats. Call it when
    /// the monitors may have changed, or may have changed their own settings since.
    pub(crate) fn forget_sent(&self) {
        lock(&self.state).last_sent.clear();
    }
}

/// Blocks until a write is due and takes it. None once the queue is dropped.
fn next_write<M: Clone + Eq + Hash, T>(
    shared: &Shared<M, T>,
    spacing: Spacing,
) -> Option<(M, T, u8, u16)> {
    let mut state = lock(shared);
    loop {
        if state.shutdown {
            return None;
        }
        let now = Instant::now();
        let mut ready = None;
        let mut soonest: Option<Duration> = None;
        for (monitor, vcp) in state.pending.keys() {
            let remaining = match spacing {
                Spacing::AfterEveryWrite(_) => None,
                Spacing::PerMonitor(gap) => state
                    .last_write_at
                    .get(monitor)
                    .and_then(|at| gap.checked_sub(now.duration_since(*at))),
            };
            match remaining {
                None => {
                    ready = Some((monitor.clone(), *vcp));
                    break;
                }
                Some(wait) => soonest = Some(soonest.map_or(wait, |s| s.min(wait))),
            }
        }
        if let Some(key) = ready {
            if let Some((target, value)) = state.pending.remove(&key) {
                state.last_sent.insert(key.clone(), value);
                if matches!(spacing, Spacing::PerMonitor(_)) {
                    state.last_write_at.insert(key.0.clone(), now);
                }
                return Some((key.0, target, key.1, value));
            }
        }
        let cvar = &shared.1;
        state = match soonest {
            Some(wait) => cvar
                .wait_timeout(state, wait)
                .map(|(guard, _)| guard)
                .unwrap_or_else(|poisoned| poisoned.into_inner().0),
            None => cvar.wait(state).unwrap_or_else(|poisoned| poisoned.into_inner()),
        };
    }
}

impl<M, T> Drop for DdcWriteQueue<M, T> {
    fn drop(&mut self) {
        let mut state = lock(&self.state);
        state.shutdown = true;
        state.pending.clear();
        self.state.1.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    const SOON: Duration = Duration::from_secs(5);
    const BRIGHTNESS: u8 = 0x10;
    const VOLUME: u8 = 0x62;

    #[test]
    fn keeps_only_the_newest_value_and_skips_repeats() {
        let (sent_tx, sent) = mpsc::channel();
        let (release, gate) = mpsc::channel::<()>();
        let queue = DdcWriteQueue::new(Spacing::AfterEveryWrite(Duration::ZERO), move |monitor: &u32, _: &(), vcp, value| {
            let _ = sent_tx.send((*monitor, vcp, value));
            // Holds the worker in the write until the test lets it go.
            let _ = gate.recv();
        });

        queue.enqueue(1, (), BRIGHTNESS, 10);
        assert_eq!(sent.recv_timeout(SOON), Ok((1, BRIGHTNESS, 10)));
        // Both arrive while the first write is still on the wire; only the newer one is sent.
        queue.enqueue(1, (), BRIGHTNESS, 20);
        queue.enqueue(1, (), BRIGHTNESS, 30);
        release.send(()).unwrap();
        assert_eq!(sent.recv_timeout(SOON), Ok((1, BRIGHTNESS, 30)));
        release.send(()).unwrap();

        // The value last sent isn't sent again until it's forgotten.
        queue.enqueue(1, (), BRIGHTNESS, 30);
        assert!(sent.recv_timeout(Duration::from_millis(100)).is_err());
        queue.forget_sent();
        queue.enqueue(1, (), BRIGHTNESS, 30);
        assert_eq!(sent.recv_timeout(SOON), Ok((1, BRIGHTNESS, 30)));
        release.send(()).unwrap();
    }

    #[test]
    fn per_monitor_spacing_delays_only_the_same_monitor() {
        let gap = Duration::from_millis(250);
        let (sent_tx, sent) = mpsc::channel();
        let queue = DdcWriteQueue::new(Spacing::PerMonitor(gap), move |monitor: &u32, _: &(), vcp, _| {
            let _ = sent_tx.send((*monitor, vcp, Instant::now()));
        });

        queue.enqueue(1, (), BRIGHTNESS, 10);
        let (_, _, first) = sent.recv_timeout(SOON).unwrap();
        queue.enqueue(1, (), VOLUME, 10);
        queue.enqueue(2, (), BRIGHTNESS, 10);

        let (monitor, _, other) = sent.recv_timeout(SOON).unwrap();
        assert_eq!(monitor, 2);
        assert!(other.duration_since(first) < gap);
        let (monitor, vcp, second) = sent.recv_timeout(SOON).unwrap();
        assert_eq!((monitor, vcp), (1, VOLUME));
        // The worker stamps a write just before making it, so allow a little slack.
        assert!(second.duration_since(first) >= gap - Duration::from_millis(20));
    }

    #[test]
    fn dropping_the_queue_stops_the_worker() {
        let (sent_tx, sent) = mpsc::channel::<()>();
        let queue = DdcWriteQueue::new(Spacing::AfterEveryWrite(Duration::ZERO), move |_: &u32, _: &(), _, _| {
            let _ = sent_tx.send(());
        });
        drop(queue);
        // The worker owned the only sender; it's gone once the thread has exited.
        assert_eq!(sent.recv_timeout(SOON), Err(mpsc::RecvTimeoutError::Disconnected));
    }
}
