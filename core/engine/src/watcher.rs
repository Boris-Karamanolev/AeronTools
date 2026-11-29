//! The background hardware watcher thread and its wake state. It rescans docks and HID accessories
//! when the OS reports a change, when asked to, and when a timed job is due.

use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use aeron_protocols::dock_topology::DockLayout;
use tracing::warn;

use crate::accessories_cell::AccessoriesCell;
use crate::aeron_core::{now_ms, InnerState};
use crate::hid_devices::{self, HidManager};
use crate::{device_events, AeronCore};
#[cfg(target_os = "linux")]
use crate::linux;
#[cfg(target_os = "macos")]
use crate::macos;
#[cfg(target_os = "windows")]
use crate::windows;

pub(crate) struct WatchWake {
    force_hid: bool,
    /// The forced scan follows a system wake: devices may have power-cycled and lost host settings.
    woke: bool,
    /// The OS reported a device arriving or leaving.
    devices_changed: bool,
    /// The OS reported a network link change.
    network_changed: bool,
    /// An input session changed what the accessories snapshot shows.
    republish: bool,
    /// A timed job changed, so the next due time has to be worked out again.
    recompute: bool,
    replies: Vec<mpsc::Sender<()>>,
    pub(crate) shutdown: bool,
}

/// With no OS device notifications, scan this often.
const FALLBACK_SCAN: Duration = Duration::from_secs(4);
/// With no OS network notifications, re-read the dock Ethernet link this often while a dock has one.
const FALLBACK_LINK_CHECK: Duration = Duration::from_secs(5);
/// A hub or dock brings a burst of attach events; they're collected into one scan.
const DEVICE_SETTLE: Duration = Duration::from_millis(300);

/// OS dock walk. Must not run while `AeronCore.inner` is held.
pub(crate) fn scan_host_docks() -> (DockLayout, DockLayout) {
    #[cfg(target_os = "macos")]
    {
        macos::scan_macos_usb_docks()
    }
    #[cfg(target_os = "linux")]
    {
        linux::scan_sysfs_usb_docks()
    }
    #[cfg(target_os = "windows")]
    {
        windows::scan_windows_usb_docks()
    }
}

impl WatchWake {
    /// Something is waiting for the watcher, so it shouldn't sleep.
    fn pending(&self) -> bool {
        self.force_hid
            || self.shutdown
            || self.devices_changed
            || self.network_changed
            || self.republish
            || self.recompute
    }
}

/// What one wake asked the watcher to do.
struct Wake {
    force: bool,
    woke: bool,
    devices_changed: bool,
    network_changed: bool,
    republish: bool,
    replies: Vec<mpsc::Sender<()>>,
}

impl Wake {
    /// Tells everyone waiting on a requested scan that this pass is over.
    fn reply(self) {
        send_replies(self.replies);
    }
}

fn send_replies(replies: Vec<mpsc::Sender<()>>) {
    for reply in replies {
        let _ = reply.send(());
    }
}

/// What the attached devices need from the timer.
#[derive(Clone, Copy)]
struct TimedJobs {
    /// Some accessories only answer when asked, so they're scanned again after this long.
    recheck: Option<Duration>,
    dock_ethernet: bool,
}

/// When the watcher last scanned, and which OS notifications stand in for its timers.
struct Schedule {
    /// False in an engine built for tests, which never scans the machine's devices.
    live_hardware: bool,
    sources: device_events::Sources,
    last_scan: Instant,
    last_link_check: Instant,
}

impl Schedule {
    /// When the next timed job is due, if any. `keep_awake_left` is how long a timed keep-awake
    /// still has to run.
    fn next_deadline(
        &self,
        jobs: TimedJobs,
        keep_awake_left: Option<Duration>,
        now: Instant,
    ) -> Option<Instant> {
        let mut due: Option<Instant> = None;
        let mut consider = |at: Instant| due = Some(due.map_or(at, |d| d.min(at)));
        if !self.sources.devices {
            consider(self.last_scan + FALLBACK_SCAN);
        } else if let Some(interval) = jobs.recheck {
            consider(self.last_scan + interval);
        }
        if !self.sources.network && jobs.dock_ethernet {
            consider(self.last_link_check + FALLBACK_LINK_CHECK);
        }
        if let Some(left) = keep_awake_left {
            consider(now + left);
        }
        due
    }

    /// A timed scan is due: the fallback for missing device notifications, or a recheck.
    fn scan_due(&self, jobs: TimedJobs, now: Instant) -> bool {
        (!self.sources.devices && now >= self.last_scan + FALLBACK_SCAN)
            || jobs.recheck.is_some_and(|interval| now >= self.last_scan + interval)
    }

    /// The fallback Ethernet link check is due.
    fn link_check_due(&self, jobs: TimedJobs, now: Instant) -> bool {
        !self.sources.network
            && jobs.dock_ethernet
            && now >= self.last_link_check + FALLBACK_LINK_CHECK
    }

    /// Rescans docks and accessories, or only re-reads the link state, or only republishes,
    /// whichever this wake and the timers call for.
    fn run_scan(
        &mut self,
        hid: &Mutex<HidManager>,
        snapshot: &AccessoriesCell,
        jobs: TimedJobs,
        wake: &Wake,
    ) {
        let now = Instant::now();
        let scan = wake.force || wake.devices_changed || self.scan_due(jobs, now);
        let link_check = wake.network_changed || self.link_check_due(jobs, now);

        if !self.live_hardware {
            self.last_scan = now;
            self.last_link_check = now;
            return;
        }
        if scan {
            // Dock walks and HID probes stay off `inner`: the SetupAPI walk on Windows is
            // slow, and holding `inner` across it freezes brightness sliders.
            let (razer, satechi) = scan_host_docks();
            if let Ok(mut h) = hid.lock() {
                h.set_dock_layouts(razer, satechi);
                h.refresh(wake.force, wake.woke);
                snapshot.publish(h.snapshot());
            }
            self.last_scan = Instant::now();
            self.last_link_check = self.last_scan;
        } else if link_check || wake.republish {
            if let Ok(mut h) = hid.lock() {
                if link_check {
                    h.refresh_link_state();
                    self.last_link_check = Instant::now();
                }
                snapshot.publish(h.snapshot());
            }
        }
    }
}

/// Reads what the timers depend on: the accessories' needs, and when a timed keep-awake ends
/// (in epoch milliseconds). `None` when the HID lock is poisoned.
fn read_timed_jobs(
    inner: &Mutex<InnerState>,
    hid: &Mutex<HidManager>,
) -> Option<(TimedJobs, Option<u64>)> {
    let jobs = match hid.lock() {
        Ok(h) => TimedJobs {
            recheck: h.recheck_interval(),
            dock_ethernet: h.has_dock_ethernet(),
        },
        Err(_) => return None,
    };
    let keep_awake_ends = inner
        .lock()
        .ok()
        .and_then(|guard| guard.keep_awake.deadline_ms());
    Some((jobs, keep_awake_ends))
}

/// Sleeps until something is pending or `due` passes, then takes the wake flags. The wake lock is
/// held only while waiting on it and taking the flags. `None` means the watcher has to stop: it
/// was shut down, or the lock is poisoned.
fn take_wake(
    wake: &(Mutex<WatchWake>, Condvar),
    due: Option<Instant>,
    now: Instant,
) -> Option<Wake> {
    let (lock, cvar) = wake;
    let guard = lock.lock().ok()?;
    let guard = if guard.pending() {
        guard
    } else {
        match due {
            Some(at) => cvar
                .wait_timeout_while(guard, at.saturating_duration_since(now), |g| !g.pending())
                .map(|(guard, _)| guard)
                .ok()?,
            None => cvar.wait_while(guard, |g| !g.pending()).ok()?,
        }
    };
    // Let a burst of attach events settle into one scan, unless asked to scan now.
    let mut guard = if guard.devices_changed && !guard.force_hid && !guard.shutdown {
        cvar.wait_timeout_while(guard, DEVICE_SETTLE, |g| !g.force_hid && !g.shutdown)
            .ok()?
            .0
    } else {
        guard
    };
    if guard.shutdown {
        let replies = std::mem::take(&mut guard.replies);
        drop(guard);
        send_replies(replies);
        return None;
    }
    let taken = Wake {
        force: std::mem::take(&mut guard.force_hid),
        woke: std::mem::take(&mut guard.woke),
        devices_changed: std::mem::take(&mut guard.devices_changed),
        network_changed: std::mem::take(&mut guard.network_changed),
        republish: std::mem::take(&mut guard.republish),
        replies: std::mem::take(&mut guard.replies),
    };
    guard.recompute = false;
    drop(guard);
    Some(taken)
}

/// Background hardware watcher. It sleeps until something happens:
/// - the OS reports a device attached or removed: rescan docks and HID accessories,
/// - the OS reports a network link change: re-read the dock Ethernet link,
/// - an input session changed device state: republish the snapshot,
/// - a rescan was requested (settings opened, system wake),
/// - a timed job is due: a keep-awake timer ending, devices that only answer when asked.
///
/// Scans run outside the `inner` lock.
///
/// `live_hardware` is false in an engine built for tests. The watcher then runs its timed jobs
/// but never scans, and listens for no OS notifications.
pub(crate) fn start(
    inner: &Arc<Mutex<InnerState>>,
    hid: &Arc<Mutex<HidManager>>,
    hid_snapshot: &Arc<AccessoriesCell>,
    live_hardware: bool,
) -> Arc<(Mutex<WatchWake>, Condvar)> {
    let watcher_inner = Arc::downgrade(inner);
    let watcher_hid = Arc::downgrade(hid);
    let watcher_hid_snap = Arc::downgrade(hid_snapshot);
    let watch = Arc::new((
        Mutex::new(WatchWake {
            force_hid: false,
            woke: false,
            devices_changed: false,
            network_changed: false,
            republish: false,
            recompute: false,
            replies: Vec::new(),
            shutdown: false,
        }),
        Condvar::new(),
    ));
    let watcher_wake = Arc::downgrade(&watch);

    let signal = {
        let watch = Arc::downgrade(&watch);
        move |set: &dyn Fn(&mut WatchWake)| {
            let Some(watch) = watch.upgrade() else {
                return;
            };
            let (lock, cvar) = &*watch;
            if let Ok(mut guard) = lock.lock() {
                set(&mut guard);
                cvar.notify_one();
            };
        }
    };
    let session_signal = signal.clone();
    if let Ok(mut h) = hid.lock() {
        h.set_change_hook(Arc::new(move || session_signal(&|wake| wake.republish = true)));
    }
    let sources = if live_hardware {
        device_events::start(Arc::new(move |change| match change {
            device_events::Change::Devices => signal(&|wake| wake.devices_changed = true),
            device_events::Change::Network => signal(&|wake| wake.network_changed = true),
        }))
    } else {
        // Nothing to poll for either, so the timers stay off.
        device_events::Sources { devices: true, network: true }
    };
    if !sources.devices {
        warn!("No device notifications on this system; scanning every {FALLBACK_SCAN:?}");
    }

    let (hid_ready_tx, hid_ready_rx) = mpsc::channel();
    let _ = thread::Builder::new()
        .name("aeron-hw-watcher".into())
        .spawn(move || {
            if let (Some(hid_arc), Some(snap_arc)) =
                (watcher_hid.upgrade(), watcher_hid_snap.upgrade())
            {
                if let Ok(mut h) = hid_arc.lock() {
                    if live_hardware {
                        h.refresh(true, false);
                    }
                    snap_arc.publish(h.snapshot());
                }
            }
            let _ = hid_ready_tx.send(());

            let mut schedule = Schedule {
                live_hardware,
                sources,
                last_scan: Instant::now(),
                last_link_check: Instant::now(),
            };
            loop {
                let Some(wake_arc) = watcher_wake.upgrade() else {
                    break;
                };
                // The upgrades end with this block, so the engine can drop while the watcher waits.
                let (jobs, keep_awake_ends) = {
                    let (Some(inner_arc), Some(hid_arc), Some(_snap_arc)) = (
                        watcher_inner.upgrade(),
                        watcher_hid.upgrade(),
                        watcher_hid_snap.upgrade(),
                    ) else {
                        break;
                    };
                    let Some(read) = read_timed_jobs(&inner_arc, &hid_arc) else {
                        break;
                    };
                    read
                };
                let now = Instant::now();
                let keep_awake_left = keep_awake_ends
                    .map(|ends_at| Duration::from_millis(ends_at.saturating_sub(now_ms())));
                let due = schedule.next_deadline(jobs, keep_awake_left, now);

                let Some(wake) = take_wake(&wake_arc, due, now) else {
                    break;
                };
                let (Some(inner_arc), Some(hid_arc), Some(snap_arc)) = (
                    watcher_inner.upgrade(),
                    watcher_hid.upgrade(),
                    watcher_hid_snap.upgrade(),
                ) else {
                    wake.reply();
                    break;
                };

                if let Ok(mut guard) = inner_arc.lock() {
                    // A timed keep-awake ends on time even while no UI is open.
                    let _ = AeronCore::apply_keep_awake(&mut guard);
                }
                schedule.run_scan(&hid_arc, &snap_arc, jobs, &wake);
                wake.reply();
            }
            // hidapi never tears down its IOHIDManager, which stays bound to this thread's
            // run loop. Exiting would free that run loop and crash a later engine's scan.
            hid_devices::park_if_hidapi_owner();
        });
    let _ = hid_ready_rx.recv_timeout(Duration::from_secs(3));
    watch
}

impl AeronCore {
    /// Asks the hardware watcher to re-probe HID and docks, and waits until that scan finishes.
    pub(crate) fn request_hid_refresh(&self, woke: bool) {
        let (tx, rx) = mpsc::channel();
        {
            let (lock, cvar) = &*self.watch;
            if let Ok(mut guard) = lock.lock() {
                guard.force_hid = true;
                guard.woke |= woke;
                guard.replies.push(tx);
                cvar.notify_one();
            }
        }
        let _ = rx.recv_timeout(Duration::from_secs(20));
    }

    /// Lets the watcher recompute when its next timed job is due.
    pub(crate) fn nudge_watcher(&self) {
        let (lock, cvar) = &*self.watch;
        if let Ok(mut guard) = lock.lock() {
            guard.recompute = true;
            cvar.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WITH_EVENTS: device_events::Sources = device_events::Sources {
        devices: true,
        network: true,
    };
    const NO_EVENTS: device_events::Sources = device_events::Sources {
        devices: false,
        network: false,
    };
    const IDLE: TimedJobs = TimedJobs {
        recheck: None,
        dock_ethernet: false,
    };

    fn schedule(sources: device_events::Sources, at: Instant) -> Schedule {
        Schedule {
            live_hardware: true,
            sources,
            last_scan: at,
            last_link_check: at,
        }
    }

    fn wake_state() -> (Mutex<WatchWake>, Condvar) {
        (
            Mutex::new(WatchWake {
                force_hid: false,
                woke: false,
                devices_changed: false,
                network_changed: false,
                republish: false,
                recompute: false,
                replies: Vec::new(),
                shutdown: false,
            }),
            Condvar::new(),
        )
    }

    #[test]
    fn nothing_is_due_with_os_events_and_no_timed_jobs() {
        let t0 = Instant::now();
        assert_eq!(schedule(WITH_EVENTS, t0).next_deadline(IDLE, None, t0), None);
    }

    #[test]
    fn missing_device_events_fall_back_to_a_timed_scan() {
        let t0 = Instant::now();
        // The fallback replaces the recheck interval rather than racing it.
        let jobs = TimedJobs {
            recheck: Some(Duration::from_secs(1)),
            dock_ethernet: false,
        };
        let sources = device_events::Sources {
            devices: false,
            network: true,
        };
        assert_eq!(
            schedule(sources, t0).next_deadline(jobs, None, t0),
            Some(t0 + FALLBACK_SCAN)
        );
    }

    #[test]
    fn a_recheck_is_due_one_interval_after_the_last_scan() {
        let t0 = Instant::now();
        let jobs = TimedJobs {
            recheck: Some(Duration::from_secs(30)),
            dock_ethernet: false,
        };
        let now = t0 + Duration::from_secs(10);
        assert_eq!(
            schedule(WITH_EVENTS, t0).next_deadline(jobs, None, now),
            Some(t0 + Duration::from_secs(30))
        );
    }

    #[test]
    fn the_link_check_is_timed_only_without_network_events_and_with_dock_ethernet() {
        let t0 = Instant::now();
        let sources = device_events::Sources {
            devices: true,
            network: false,
        };
        let ethernet = TimedJobs {
            recheck: None,
            dock_ethernet: true,
        };
        assert_eq!(
            schedule(sources, t0).next_deadline(ethernet, None, t0),
            Some(t0 + FALLBACK_LINK_CHECK)
        );
        assert_eq!(schedule(sources, t0).next_deadline(IDLE, None, t0), None);
        assert_eq!(schedule(WITH_EVENTS, t0).next_deadline(ethernet, None, t0), None);
    }

    #[test]
    fn the_earliest_job_wins() {
        let t0 = Instant::now();
        let jobs = TimedJobs {
            recheck: Some(Duration::from_secs(30)),
            dock_ethernet: true,
        };
        let now = t0 + Duration::from_secs(1);
        let left = Duration::from_secs(2);
        assert_eq!(
            schedule(WITH_EVENTS, t0).next_deadline(jobs, Some(left), now),
            Some(now + left)
        );
        assert_eq!(
            schedule(NO_EVENTS, t0).next_deadline(jobs, Some(Duration::from_secs(60)), now),
            Some(t0 + FALLBACK_SCAN)
        );
    }

    #[test]
    fn timed_scans_and_link_checks_come_due_at_their_deadline() {
        let t0 = Instant::now();
        let jobs = TimedJobs {
            recheck: Some(Duration::from_secs(30)),
            dock_ethernet: true,
        };
        let with_events = schedule(WITH_EVENTS, t0);
        assert!(!with_events.scan_due(jobs, t0 + Duration::from_secs(29)));
        assert!(with_events.scan_due(jobs, t0 + Duration::from_secs(30)));
        assert!(!with_events.scan_due(IDLE, t0 + Duration::from_secs(3600)));
        assert!(!with_events.link_check_due(jobs, t0 + Duration::from_secs(3600)));

        let no_events = schedule(NO_EVENTS, t0);
        assert!(!no_events.scan_due(IDLE, t0 + FALLBACK_SCAN - Duration::from_millis(1)));
        assert!(no_events.scan_due(IDLE, t0 + FALLBACK_SCAN));
        assert!(!no_events.link_check_due(jobs, t0 + FALLBACK_LINK_CHECK - Duration::from_millis(1)));
        assert!(no_events.link_check_due(jobs, t0 + FALLBACK_LINK_CHECK));
        assert!(!no_events.link_check_due(IDLE, t0 + FALLBACK_LINK_CHECK));
    }

    #[test]
    fn take_wake_takes_the_flags_and_clears_them() {
        let state = wake_state();
        let (tx, rx) = mpsc::channel();
        {
            let mut guard = state.0.lock().unwrap();
            guard.force_hid = true;
            guard.woke = true;
            guard.devices_changed = true;
            guard.network_changed = true;
            guard.republish = true;
            guard.recompute = true;
            guard.replies.push(tx);
        }
        let wake = take_wake(&state, None, Instant::now()).expect("not shut down");
        assert!(wake.force && wake.woke && wake.devices_changed);
        assert!(wake.network_changed && wake.republish);
        assert!(!state.0.lock().unwrap().pending());
        assert!(rx.try_recv().is_err());
        wake.reply();
        assert!(rx.try_recv().is_ok());
    }

    #[test]
    fn a_nudge_alone_wakes_the_watcher_with_nothing_to_do() {
        let state = wake_state();
        state.0.lock().unwrap().recompute = true;
        let wake = take_wake(&state, None, Instant::now()).expect("not shut down");
        assert!(!(wake.force || wake.woke || wake.devices_changed));
        assert!(!(wake.network_changed || wake.republish));
        assert!(!state.0.lock().unwrap().recompute);
    }

    #[test]
    fn a_passed_deadline_wakes_the_watcher_with_nothing_pending() {
        let state = wake_state();
        let now = Instant::now();
        let wake = take_wake(&state, Some(now), now).expect("not shut down");
        assert!(!(wake.force || wake.devices_changed || wake.network_changed || wake.republish));
    }

    #[test]
    fn shutdown_stops_the_watcher_and_answers_waiters() {
        let state = wake_state();
        let (tx, rx) = mpsc::channel();
        {
            let mut guard = state.0.lock().unwrap();
            guard.shutdown = true;
            guard.devices_changed = true;
            guard.replies.push(tx);
        }
        assert!(take_wake(&state, None, Instant::now()).is_none());
        assert!(rx.try_recv().is_ok());
    }
}
