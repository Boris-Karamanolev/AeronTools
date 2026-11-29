//! DDC/CI over the Win32 Monitor Configuration API (`dxva2.dll`), and the coalescing background
//! write queue that keeps slider drags from stalling.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tracing::warn;
use windows_sys::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, SetVCPFeature,
    PHYSICAL_MONITOR,
};

use super::displays::enumerate_hmonitors;

// MARK: - Coalescing Non-Blocking Windows DDC Write Queue

/// Minimum spacing between consecutive DDC/CI VCP writes to the same physical monitor.
const DDC_MIN_WRITE_SPACING: Duration = Duration::from_millis(35);

struct WindowsDdcQueueState {
    pending: HashMap<(usize, u8), u32>,
    last_sent: HashMap<(usize, u8), u32>,
    last_write_at: HashMap<usize, Instant>,
    shutdown: bool,
}

pub(super) struct WindowsDdcWriteQueue {
    inner: Arc<(Mutex<WindowsDdcQueueState>, Condvar)>,
}

impl WindowsDdcWriteQueue {
    pub(super) fn new() -> Self {
        let inner = Arc::new((
            Mutex::new(WindowsDdcQueueState {
                pending: HashMap::new(),
                last_sent: HashMap::new(),
                last_write_at: HashMap::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let worker_inner = inner.clone();
        let _ = thread::Builder::new()
            .name("aeron-ddc-writer".into())
            .spawn(move || Self::worker_loop(worker_inner));
        Self { inner }
    }

    pub(super) fn enqueue(&self, display_index: usize, vcp_code: u8, value: u32) {
        let (lock, cv) = &*self.inner;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        let key = (display_index, vcp_code);
        if !st.pending.contains_key(&key) && st.last_sent.get(&key) == Some(&value) {
            return;
        }
        st.pending.insert(key, value);
        cv.notify_one();
    }

    pub(super) fn clear_cache(&self) {
        let (lock, _) = &*self.inner;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        st.last_sent.clear();
    }

    fn worker_loop(inner: Arc<(Mutex<WindowsDdcQueueState>, Condvar)>) {
        let (lock, cv) = &*inner;
        loop {
            let task = {
                let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if st.shutdown {
                        return;
                    }
                    if st.pending.is_empty() {
                        st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
                        continue;
                    }
                    let now = Instant::now();
                    let mut ready_key: Option<(usize, u8)> = None;
                    let mut earliest_wait: Option<Duration> = None;

                    for &(display_index, vcp_code) in st.pending.keys() {
                        let wait = st.last_write_at.get(&display_index).and_then(|t| {
                            DDC_MIN_WRITE_SPACING.checked_sub(now.duration_since(*t))
                        });
                        match wait {
                            None => {
                                ready_key = Some((display_index, vcp_code));
                                break;
                            }
                            Some(rem) => {
                                earliest_wait = Some(match earliest_wait {
                                    Some(cur) => cur.min(rem),
                                    None => rem,
                                });
                            }
                        }
                    }

                    if let Some(key) = ready_key {
                        let Some(val) = st.pending.remove(&key) else {
                            continue;
                        };
                        st.last_sent.insert(key, val);
                        st.last_write_at.insert(key.0, Instant::now());
                        break (key.0, key.1, val);
                    } else if let Some(wait_dur) = earliest_wait {
                        let (guard, _) = cv
                            .wait_timeout(st, wait_dur)
                            .unwrap_or_else(|e| e.into_inner());
                        st = guard;
                    } else {
                        st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
                    }
                }
            };

            let (display_index, vcp_code, value) = task;
            if let Err(err) = write_vcp_sync(display_index, vcp_code, value) {
                warn!(
                    "Windows DDC write failed (monitor {display_index}, VCP 0x{vcp_code:02X}={value}): {err}"
                );
            }
        }
    }
}

impl Drop for WindowsDdcWriteQueue {
    fn drop(&mut self) {
        let (lock, cv) = &*self.inner;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        st.shutdown = true;
        st.pending.clear();
        cv.notify_all();
    }
}

fn with_physical_monitors<F>(display_index: usize, mut f: F) -> Result<(), String>
where
    F: FnMut(&PHYSICAL_MONITOR) -> Result<(), String>,
{
    let monitors = enumerate_hmonitors();
    let mut current_idx = 0usize;
    for hmon in monitors {
        let mut count = 0u32;
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count) } == 0 || count == 0 {
            continue;
        }
        let mut phys: Vec<PHYSICAL_MONITOR> = vec![
            PHYSICAL_MONITOR {
                hPhysicalMonitor: std::ptr::null_mut(),
                szPhysicalMonitorDescription: [0u16; 128],
            };
            count as usize
        ];
        if unsafe { GetPhysicalMonitorsFromHMONITOR(hmon, count, phys.as_mut_ptr()) } == 0 {
            continue;
        }
        let mut result = Ok(());
        let mut matched = false;
        for pm in &phys {
            if current_idx == display_index {
                result = f(pm);
                matched = true;
                break;
            }
            current_idx += 1;
        }
        unsafe {
            DestroyPhysicalMonitors(count, phys.as_ptr());
        }
        if matched {
            return result;
        }
    }
    Err(format!("Monitor index {display_index} not found"))
}

fn write_vcp_sync(display_index: usize, vcp_code: u8, value: u32) -> Result<(), String> {
    with_physical_monitors(display_index, |pm| {
        let ok = unsafe { SetVCPFeature(pm.hPhysicalMonitor, vcp_code, value) };
        if ok == 0 {
            Err(format!("SetVCPFeature(0x{vcp_code:02X}) failed"))
        } else {
            Ok(())
        }
    })
}

pub(super) fn read_vcp(handle: *mut c_void, code: u8) -> Option<(u32, u32)> {
    let mut current = 0u32;
    let mut maximum = 0u32;
    let ok = unsafe {
        GetVCPFeatureAndVCPFeatureReply(
            handle,
            code,
            std::ptr::null_mut(),
            &mut current,
            &mut maximum,
        )
    };
    (ok != 0).then_some((current, maximum))
}
