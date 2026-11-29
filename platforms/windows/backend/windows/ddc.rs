//! DDC/CI over the Win32 Monitor Configuration API (`dxva2.dll`), and the write queue.

use std::ffi::c_void;
use std::time::Duration;

use tracing::warn;
use windows_sys::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, SetVCPFeature,
    PHYSICAL_MONITOR,
};

use super::displays::enumerate_hmonitors;
use crate::ddc_queue::{DdcWriteQueue, Spacing};

/// Minimum spacing between consecutive DDC/CI VCP writes to the same physical monitor.
const DDC_MIN_WRITE_SPACING: Duration = Duration::from_millis(35);

pub(super) fn write_queue() -> DdcWriteQueue<usize, ()> {
    let read_max = |display_index: &usize, _: &(), vcp| read_max_sync(*display_index, vcp);
    DdcWriteQueue::new(Spacing::PerMonitor(DDC_MIN_WRITE_SPACING), read_max, |display_index: &usize, _: &(), vcp, value| {
        let written = write_vcp_sync(*display_index, vcp, value.into());
        if let Err(err) = &written {
            warn!("Windows DDC write failed (monitor {display_index}, VCP 0x{vcp:02X}={value}): {err}");
        }
        (written.is_ok(), ())
    })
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

/// The maximum the monitor reports for a VCP code.
fn read_max_sync(display_index: usize, vcp_code: u8) -> Option<u16> {
    let mut max = None;
    let _ = with_physical_monitors(display_index, |pm| {
        max = read_vcp(pm.hPhysicalMonitor, vcp_code)
            .map(|(_, maximum)| u16::try_from(maximum).unwrap_or(u16::MAX));
        Ok(())
    });
    max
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
