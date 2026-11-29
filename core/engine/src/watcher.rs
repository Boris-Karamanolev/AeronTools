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
use crate::macos_dock;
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

/// With no OS device notifications, scan this often as before.
const FALLBACK_SCAN: Duration = Duration::from_secs(4);
/// With no OS network notifications, re-read the dock Ethernet link this often while a dock has one.
const FALLBACK_LINK_CHECK: Duration = Duration::from_secs(5);
/// A hub or dock brings a burst of attach events; they're collected into one scan.
const DEVICE_SETTLE: Duration = Duration::from_millis(300);
/// The full app's display policy still watches the display topology on a timer.
const DISPLAY_POLICY_TICK: Duration = Duration::from_secs(1);

/// OS dock walk. Must not run while `AeronCore.inner` is held.
fn scan_host_docks() -> (DockLayout, DockLayout) {
    #[cfg(target_os = "macos")]
    {
        macos_dock::scan_macos_usb_docks()
    }
    #[cfg(target_os = "linux")]
    {
        linux::scan_sysfs_usb_docks()
    }
    #[cfg(target_os = "windows")]
    {
        windows::cached_dock_layouts()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        (DockLayout::empty_razer(), DockLayout::empty_satechi())
    }
}

/// Background hardware watcher. It sleeps until something happens:
/// - the OS reports a device attached or removed: rescan docks and HID accessories,
/// - the OS reports a network link change: re-read the dock Ethernet link,
/// - an input session changed device state: republish the snapshot,
/// - a rescan was requested (settings opened, system wake),
/// - a timed job is due: a keep-awake timer ending, devices that only answer when asked.
/// Scans run outside the `inner` lock.
pub(crate) fn start(
    inner: &Arc<Mutex<InnerState>>,
    hid: &Arc<Mutex<HidManager>>,
    hid_snapshot: &Arc<AccessoriesCell>,
    drive_display_policy: bool,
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
    let sources = device_events::start(Arc::new(move |change| match change {
        device_events::Change::Devices => signal(&|wake| wake.devices_changed = true),
        device_events::Change::Network => signal(&|wake| wake.network_changed = true),
    }));
    if !sources.devices {
        warn!("No device notifications on this system; scanning every {FALLBACK_SCAN:?}");
    }
    let display_tick = cfg!(target_os = "macos") && drive_display_policy;

    let (hid_ready_tx, hid_ready_rx) = mpsc::channel();
    let _ = thread::Builder::new()
        .name("aeron-hw-watcher".into())
        .spawn(move || {
            if let (Some(hid_arc), Some(snap_arc)) =
                (watcher_hid.upgrade(), watcher_hid_snap.upgrade())
            {
                if let Ok(mut h) = hid_arc.lock() {
                    h.refresh(true, false);
                    snap_arc.publish(h.snapshot());
                }
            }
            let _ = hid_ready_tx.send(());

            let mut last_scan = Instant::now();
            let mut last_link_check = Instant::now();
            loop {
                let (Some(inner_arc), Some(hid_arc), Some(snap_arc), Some(wake)) = (
                    watcher_inner.upgrade(),
                    watcher_hid.upgrade(),
                    watcher_hid_snap.upgrade(),
                    watcher_wake.upgrade(),
                ) else {
                    break;
                };

                // When the next timed job is due, if any.
                let (recheck, dock_ethernet) = match hid_arc.lock() {
                    Ok(h) => (h.recheck_interval(), h.has_dock_ethernet()),
                    Err(_) => break,
                };
                let caffeine_ends = inner_arc
                    .lock()
                    .ok()
                    .and_then(|guard| guard.keep_awake.deadline_ms());
                let now = Instant::now();
                let mut due: Option<Instant> = None;
                let mut consider = |at: Instant| due = Some(due.map_or(at, |d| d.min(at)));
                if !sources.devices {
                    consider(last_scan + FALLBACK_SCAN);
                } else if let Some(interval) = recheck {
                    consider(last_scan + interval);
                }
                if !sources.network && dock_ethernet {
                    consider(last_link_check + FALLBACK_LINK_CHECK);
                }
                if let Some(ends_at) = caffeine_ends {
                    consider(now + Duration::from_millis(ends_at.saturating_sub(now_ms())));
                }
                if display_tick {
                    consider(now + DISPLAY_POLICY_TICK);
                }

                let (force, woke, devices_changed, network_changed, republish, replies) = {
                    drop((inner_arc, hid_arc, snap_arc));
                    let (lock, cvar) = &*wake;
                    let Ok(guard) = lock.lock() else {
                        break;
                    };
                    let pending = |g: &WatchWake| {
                        g.force_hid
                            || g.shutdown
                            || g.devices_changed
                            || g.network_changed
                            || g.republish
                            || g.recompute
                    };
                    let guard = if pending(&guard) {
                        guard
                    } else {
                        let waited = match due {
                            Some(at) => cvar
                                .wait_timeout_while(guard, at.saturating_duration_since(now), |g| !pending(g))
                                .map(|(guard, _)| guard)
                                .ok(),
                            None => cvar.wait_while(guard, |g| !pending(g)).ok(),
                        };
                        let Some(guard) = waited else {
                            break;
                        };
                        guard
                    };
                    // Let a burst of attach events settle into one scan, unless asked to scan now.
                    let mut guard = if guard.devices_changed && !guard.force_hid && !guard.shutdown {
                        match cvar.wait_timeout_while(guard, DEVICE_SETTLE, |g| !g.force_hid && !g.shutdown) {
                            Ok((guard, _)) => guard,
                            Err(_) => break,
                        }
                    } else {
                        guard
                    };
                    if guard.shutdown {
                        let replies = std::mem::take(&mut guard.replies);
                        drop(guard);
                        for reply in replies {
                            let _ = reply.send(());
                        }
                        break;
                    }
                    let taken = (
                        std::mem::take(&mut guard.force_hid),
                        std::mem::take(&mut guard.woke),
                        std::mem::take(&mut guard.devices_changed),
                        std::mem::take(&mut guard.network_changed),
                        std::mem::take(&mut guard.republish),
                        std::mem::take(&mut guard.replies),
                    );
                    guard.recompute = false;
                    drop(guard);
                    taken
                };
                let (Some(inner_arc), Some(hid_arc), Some(snap_arc)) = (
                    watcher_inner.upgrade(),
                    watcher_hid.upgrade(),
                    watcher_hid_snap.upgrade(),
                ) else {
                    for reply in replies {
                        let _ = reply.send(());
                    }
                    break;
                };

                if let Ok(mut guard) = inner_arc.lock() {
                    // A timed keep-awake ends on time even while no UI is open.
                    let _ = AeronCore::apply_keep_awake(&mut guard);
                    // The menu-bar process doesn't watch displays: Swift owns display state there,
                    // and writes find their DDC service on demand.
                    if guard.drive_display_policy {
                        let auto_off = guard.preferences.auto_turn_off_builtin;
                        guard.backend.poll_display_topology(auto_off);
                    }
                }

                let now = Instant::now();
                let scan = force
                    || devices_changed
                    || (!sources.devices && now >= last_scan + FALLBACK_SCAN)
                    || recheck.is_some_and(|interval| now >= last_scan + interval);
                let link_check = network_changed
                    || (!sources.network && dock_ethernet && now >= last_link_check + FALLBACK_LINK_CHECK);

                if scan {
                    // Dock walks and HID probes stay off `inner`. Windows shells out to
                    // PowerShell here; holding `inner` across that freezes brightness sliders.
                    let (razer, satechi) = scan_host_docks();
                    if let Ok(mut h) = hid_arc.lock() {
                        h.set_dock_layouts(razer, satechi);
                        h.refresh(force, woke);
                        snap_arc.publish(h.snapshot());
                    }
                    last_scan = Instant::now();
                    last_link_check = last_scan;
                } else if link_check || republish {
                    if let Ok(mut h) = hid_arc.lock() {
                        if link_check {
                            h.refresh_link_state();
                            last_link_check = Instant::now();
                        }
                        snap_arc.publish(h.snapshot());
                    }
                }
                for reply in replies {
                    let _ = reply.send(());
                }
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
