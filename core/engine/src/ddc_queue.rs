//! The coalescing DDC/CI write queue every backend uses. A slider drag produces many values a
//! second and a monitor takes tens of milliseconds per command, so writes go to a worker thread
//! that keeps only the newest value per monitor and VCP code. Callers return at once and the
//! monitor never falls behind the slider.
//!
//! A level for a monitor whose maximum nobody has read is queued as the level. The worker reads
//! the maximum first, so the caller's thread never waits on the monitor, and scales to it.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use crate::display_list::{scale_level, VcpRange, DEFAULT_VCP_MAX};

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

/// What waits to be written.
enum Queued {
    Value(u16),
    /// A 0-1 level, and where the monitor's maximum is remembered once the worker has read it.
    Level(f32, VcpRange),
}

struct QueueState<M, T> {
    /// The newest unsent value per monitor and VCP code, with the handle it goes through.
    pending: HashMap<(M, u8), (T, Queued)>,
    last_sent: HashMap<(M, u8), u16>,
    /// The maxima a monitor didn't give when asked. They aren't asked for again on every write.
    unanswered: HashSet<(M, u8)>,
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
    /// Starts the worker thread. `read_max` asks a monitor for the maximum of a VCP code, and
    /// `write` sends one value to a monitor; both run on the worker. Whatever `write` returns is
    /// kept until `Spacing::AfterEveryWrite` has passed, so it can hold a bus lock through the gap.
    pub(crate) fn new<G>(
        spacing: Spacing,
        read_max: impl Fn(&M, &T, u8) -> Option<u16> + Send + 'static,
        write: impl Fn(&M, &T, u8, u16) -> G + Send + 'static,
    ) -> Self {
        let state: Shared<M, T> = Arc::new((
            Mutex::new(QueueState {
                pending: HashMap::new(),
                last_sent: HashMap::new(),
                unanswered: HashSet::new(),
                last_write_at: HashMap::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let worker_state = Arc::clone(&state);
        let _ = thread::Builder::new()
            .name("aeron-ddc-writer".into())
            .spawn(move || {
                while let Some((monitor, target, vcp, queued)) = next_write(&worker_state, spacing) {
                    let value = match queued {
                        Queued::Value(value) => value,
                        Queued::Level(level, range) => {
                            let key = (monitor.clone(), vcp);
                            let max = known_max(&worker_state, &key, &range, || read_max(&monitor, &target, vcp));
                            let value = scale_level(level, max);
                            if !mark_sent(&worker_state, key, value, spacing) {
                                continue;
                            }
                            value
                        }
                    };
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
            Some((_, Queued::Value(waiting))) => *waiting == value,
            Some((_, Queued::Level(..))) => false,
            None => state.last_sent.get(&key) == Some(&value),
        };
        if unchanged {
            return;
        }
        state.pending.insert(key, (target, Queued::Value(value)));
        self.state.1.notify_one();
    }

    /// Queues a 0-1 level for a monitor whose maximum for `vcp` isn't in `range` yet, replacing
    /// what still waits for the same monitor and VCP code. The worker reads the maximum, records
    /// it in `range` and scales the level to it. A monitor that doesn't answer is taken to use
    /// 0-100, and isn't asked again until `ask_again`.
    pub(crate) fn enqueue_level(&self, monitor: M, target: T, vcp: u8, level: f32, range: VcpRange) {
        let mut state = lock(&self.state);
        state.pending.insert((monitor, vcp), (target, Queued::Level(level, range)));
        self.state.1.notify_one();
    }

    /// Lets the worker ask again for the maxima monitors didn't give. Call it when the monitors
    /// may have changed.
    pub(crate) fn ask_again(&self) {
        lock(&self.state).unanswered.clear();
    }

    /// Forgets what was last sent, so the next value goes out even if it repeats. Call it when
    /// the monitors may have changed, or may have changed their own settings since.
    pub(crate) fn forget_sent(&self) {
        lock(&self.state).last_sent.clear();
    }
}

/// The maximum to scale a level to: the one in `range`, or the one `read` gets from the monitor,
/// which is then recorded. Runs on the worker, and holds no lock while the monitor is read.
fn known_max<M: Clone + Eq + Hash, T>(
    shared: &Shared<M, T>,
    key: &(M, u8),
    range: &VcpRange,
    read: impl FnOnce() -> Option<u16>,
) -> u16 {
    if let Some(max) = range.max() {
        return max;
    }
    if lock(shared).unanswered.contains(key) {
        return DEFAULT_VCP_MAX;
    }
    match read().filter(|max| *max > 0) {
        Some(max) => {
            range.record(max);
            max
        }
        None => {
            lock(shared).unanswered.insert(key.clone());
            DEFAULT_VCP_MAX
        }
    }
}

/// Notes the value a level came to as sent. False when it repeats the last one sent, which is
/// then skipped. Reading the maximum took a while, so the monitor's spacing starts over.
fn mark_sent<M: Clone + Eq + Hash, T>(
    shared: &Shared<M, T>,
    key: (M, u8),
    value: u16,
    spacing: Spacing,
) -> bool {
    let mut state = lock(shared);
    if state.last_sent.get(&key) == Some(&value) {
        return false;
    }
    if matches!(spacing, Spacing::PerMonitor(_)) {
        state.last_write_at.insert(key.0.clone(), Instant::now());
    }
    state.last_sent.insert(key, value);
    true
}

/// Blocks until a write is due and takes it. None once the queue is dropped.
fn next_write<M: Clone + Eq + Hash, T>(
    shared: &Shared<M, T>,
    spacing: Spacing,
) -> Option<(M, T, u8, Queued)> {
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
            if let Some((target, queued)) = state.pending.remove(&key) {
                if let Queued::Value(value) = queued {
                    state.last_sent.insert(key.clone(), value);
                }
                if matches!(spacing, Spacing::PerMonitor(_)) {
                    state.last_write_at.insert(key.0.clone(), now);
                }
                return Some((key.0, target, key.1, queued));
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
    use crate::DisplayList;

    const SOON: Duration = Duration::from_secs(5);
    const BRIGHTNESS: u8 = 0x10;
    const VOLUME: u8 = 0x62;

    /// For the tests that only queue values, which never ask for a maximum.
    fn no_max(_: &u32, _: &(), _: u8) -> Option<u16> {
        None
    }

    #[test]
    fn keeps_only_the_newest_value_and_skips_repeats() {
        let (sent_tx, sent) = mpsc::channel();
        let (release, gate) = mpsc::channel::<()>();
        let queue = DdcWriteQueue::new(Spacing::AfterEveryWrite(Duration::ZERO), no_max, move |monitor: &u32, _: &(), vcp, value| {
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
        let queue = DdcWriteQueue::new(Spacing::PerMonitor(gap), no_max, move |monitor: &u32, _: &(), vcp, _| {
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
        let queue = DdcWriteQueue::new(Spacing::AfterEveryWrite(Duration::ZERO), no_max, move |_: &u32, _: &(), _, _| {
            let _ = sent_tx.send(());
        });
        drop(queue);
        // The worker owned the only sender; it's gone once the thread has exited.
        assert_eq!(sent.recv_timeout(SOON), Err(mpsc::RecvTimeoutError::Disconnected));
    }

    /// What the fake monitor was asked to do, and on which thread.
    #[derive(Debug, PartialEq)]
    enum Traffic {
        ReadMax(u32, u8, thread::ThreadId),
        Write(u32, u8, u16, thread::ThreadId),
    }

    /// A queue over a fake transport whose monitors report `max` for every code.
    fn fake_monitors(max: Option<u16>) -> (DdcWriteQueue<u32, ()>, mpsc::Receiver<Traffic>) {
        let (traffic_tx, traffic) = mpsc::channel();
        let read_tx = traffic_tx.clone();
        let queue = DdcWriteQueue::new(
            Spacing::AfterEveryWrite(Duration::ZERO),
            move |monitor: &u32, _: &(), vcp| {
                let _ = read_tx.send(Traffic::ReadMax(*monitor, vcp, thread::current().id()));
                max
            },
            move |monitor: &u32, _: &(), vcp, value| {
                let _ = traffic_tx.send(Traffic::Write(*monitor, vcp, value, thread::current().id()));
            },
        );
        (queue, traffic)
    }

    #[test]
    fn a_level_for_an_unread_monitor_reads_its_maximum_on_the_worker_first() {
        let (queue, traffic) = fake_monitors(Some(255));
        let displays = DisplayList::default();
        let range = || displays.range("monitor", BRIGHTNESS);

        queue.enqueue_level(1, (), BRIGHTNESS, 0.5, range());
        let Ok(Traffic::ReadMax(1, BRIGHTNESS, worker)) = traffic.recv_timeout(SOON) else {
            panic!("the maximum is read before the write");
        };
        assert_ne!(worker, thread::current().id());
        // Scaled to the 255 the monitor reported, not the default 100.
        assert_eq!(traffic.recv_timeout(SOON), Ok(Traffic::Write(1, BRIGHTNESS, 128, worker)));
        assert_eq!(range().max(), Some(255));

        // The maximum is remembered: the next level is written without another read.
        queue.enqueue_level(1, (), BRIGHTNESS, 1.0, range());
        assert_eq!(traffic.recv_timeout(SOON), Ok(Traffic::Write(1, BRIGHTNESS, 255, worker)));
        // Each VCP code has its own maximum.
        queue.enqueue_level(1, (), VOLUME, 1.0, displays.range("monitor", VOLUME));
        assert_eq!(traffic.recv_timeout(SOON), Ok(Traffic::ReadMax(1, VOLUME, worker)));
        assert_eq!(traffic.recv_timeout(SOON), Ok(Traffic::Write(1, VOLUME, 255, worker)));
    }

    #[test]
    fn a_monitor_that_gives_no_maximum_uses_the_default_and_is_asked_once() {
        let (queue, traffic) = fake_monitors(None);
        let displays = DisplayList::default();
        let range = || displays.range("monitor", BRIGHTNESS);
        let next = || traffic.recv_timeout(SOON);

        queue.enqueue_level(1, (), BRIGHTNESS, 0.5, range());
        assert!(matches!(next(), Ok(Traffic::ReadMax(1, BRIGHTNESS, _))));
        assert!(matches!(next(), Ok(Traffic::Write(1, BRIGHTNESS, 50, _))));
        queue.enqueue_level(1, (), BRIGHTNESS, 0.25, range());
        assert!(matches!(next(), Ok(Traffic::Write(1, BRIGHTNESS, 25, _))));
        assert_eq!(range().max(), None);

        queue.ask_again();
        queue.enqueue_level(1, (), BRIGHTNESS, 0.75, range());
        assert!(matches!(next(), Ok(Traffic::ReadMax(1, BRIGHTNESS, _))));
        assert!(matches!(next(), Ok(Traffic::Write(1, BRIGHTNESS, 75, _))));
    }

    #[test]
    fn a_level_that_comes_to_the_value_last_sent_is_skipped() {
        let (queue, traffic) = fake_monitors(None);
        let displays = DisplayList::default();
        let range = || displays.range("monitor", BRIGHTNESS);
        range().record(200);

        queue.enqueue(1, (), BRIGHTNESS, 100);
        assert!(matches!(traffic.recv_timeout(SOON), Ok(Traffic::Write(1, BRIGHTNESS, 100, _))));
        queue.enqueue_level(1, (), BRIGHTNESS, 0.5, range());
        displays.range("monitor", VOLUME).record(200);
        queue.enqueue_level(1, (), VOLUME, 0.5, displays.range("monitor", VOLUME));
        // Brightness already is 100. Nothing was read either: the range was known.
        assert!(matches!(traffic.recv_timeout(SOON), Ok(Traffic::Write(1, VOLUME, 100, _))));
    }
}
