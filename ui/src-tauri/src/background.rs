//! Engine calls made from the UI thread's handlers: global shortcuts, tray items and quit.
//!
//! Each of them takes the engine's lock, which a hardware scan or a snapshot can hold for
//! seconds. Taken on the UI thread, that freezes the tray, the popover and every window until the
//! scan ends, so the handlers hand the call to a thread here and return at once.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread;

use aeron_platform::AeronCore;
use tauri::AppHandle;
use tracing::warn;

type Job = Box<dyn FnOnce() + Send + 'static>;

/// One thread that runs jobs in the order they were handed over, so three presses of a brightness
/// key land as three steps in the order they were pressed.
pub(crate) struct SerialWorker {
    jobs: Mutex<Sender<Job>>,
}

impl SerialWorker {
    pub(crate) fn new(name: &str) -> Self {
        let (jobs, queue) = mpsc::channel::<Job>();
        let spawned = thread::Builder::new().name(name.to_string()).spawn(move || {
            for job in queue {
                job();
            }
        });
        if let Err(err) = spawned {
            // With no thread the queue is dropped, and `run` falls back to a thread per job.
            warn!("Could not start the {name} thread: {err}");
        }
        Self { jobs: Mutex::new(jobs) }
    }

    /// Queues `job` and returns without waiting for it.
    pub(crate) fn run(&self, job: impl FnOnce() + Send + 'static) {
        let jobs = self.jobs.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Err(mpsc::SendError(job)) = jobs.send(Box::new(job)) {
            thread::spawn(job);
        }
    }
}

/// Runs an engine call off the UI thread, after the ones queued before it.
pub(crate) fn run_engine_call(job: impl FnOnce() + Send + 'static) {
    static WORKER: OnceLock<SerialWorker> = OnceLock::new();
    WORKER.get_or_init(|| SerialWorker::new("aeron-ui-engine-calls")).run(job);
}

/// Lets the engine release what it holds, then exits the app. On its own thread, not the queue,
/// so quitting does not wait behind queued shortcut presses.
pub(crate) fn quit(app: AppHandle, core: AeronCore) {
    static QUITTING: AtomicBool = AtomicBool::new(false);
    if QUITTING.swap(true, Ordering::SeqCst) {
        return;
    }
    thread::spawn(move || {
        core.prepare_for_termination();
        app.exit(0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::sync::{Arc, Barrier};
    use std::time::Duration;

    #[test]
    fn jobs_run_in_order_on_another_thread() {
        let worker = SerialWorker::new("test-worker");
        let (done, results) = channel();
        let caller = thread::current().id();
        for n in 0..20 {
            let done = done.clone();
            worker.run(move || done.send((n, thread::current().id())).unwrap());
        }
        for expected in 0..20 {
            let (n, ran_on) = results.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(n, expected);
            assert_ne!(ran_on, caller);
        }
    }

    #[test]
    fn handing_over_a_job_does_not_wait_for_a_blocked_one() {
        let worker = SerialWorker::new("test-worker");
        let gate = Arc::new(Barrier::new(2));
        let held = gate.clone();
        // Stands in for an engine call stuck behind a hardware scan.
        worker.run(move || {
            held.wait();
        });
        let (done, results) = channel();
        // Returns although the first job is still blocked; a call made inline would deadlock here.
        worker.run(move || done.send(()).unwrap());
        gate.wait();
        results.recv_timeout(Duration::from_secs(5)).unwrap();
    }
}
