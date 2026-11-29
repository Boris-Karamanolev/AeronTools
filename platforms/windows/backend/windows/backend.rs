//! The `PlatformBackend` impl for Windows. Display writes and keep-awake are handled here; the
//! display list, thermals and power come from their own files.

use aeron_protocols::models::{ThermalSnapshot, WattageSnapshot};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Power::{
    PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired,
    PowerSetRequest, POWER_REQUEST_TYPE,
};
use windows_sys::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};

use super::power::read_system_power_status;
use super::{wide, WindowsBackend};
use crate::{DisplayList, PlatformBackend};

impl PlatformBackend for WindowsBackend {
    fn platform_name(&self) -> &'static str {
        "windows"
    }

    fn refresh_displays(&mut self) {
        self.ddc_queue.ask_again();
        self.read_displays();
    }

    fn displays(&self) -> &DisplayList {
        &self.displays
    }

    fn displays_mut(&mut self) -> &mut DisplayList {
        &mut self.displays
    }

    fn write_display_vcp(&mut self, display_id: &str, vcp: u8, value: u16) {
        let index = display_id.strip_prefix("win-").and_then(|s| s.parse::<usize>().ok());
        if let Some(index) = index {
            self.ddc_queue.enqueue(index, (), vcp, value);
        }
    }

    fn write_display_level(&mut self, display_id: &str, vcp: u8, level: f32) {
        let index = display_id.strip_prefix("win-").and_then(|s| s.parse::<usize>().ok());
        if let Some(index) = index {
            let range = self.displays.range(display_id, vcp);
            self.ddc_queue.enqueue_level(index, (), vcp, level, range);
        }
    }

    fn display_under_pointer(&self) -> Option<String> {
        self.pointer_display()
    }

    fn set_caffeine_active(&mut self, active: bool) -> Result<(), String> {
        if !active {
            // Dropping the request clears it and closes its handle.
            self.keep_awake_request = None;
        } else if self.keep_awake_request.is_none() {
            self.keep_awake_request = Some(KeepAwakeRequest::hold()?);
        }
        Ok(())
    }

    /// Reports the hottest ACPI thermal zone as the CPU temperature. Zones sit on or near the
    /// processor on most machines, though the firmware decides what each one measures.
    ///
    /// GPU, battery and fan readings stay empty: Windows doesn't expose them to user-mode code
    /// without a kernel driver (the kind LibreHardwareMonitor installs).
    fn read_thermals(&self) -> ThermalSnapshot {
        self.read_zone_thermals()
    }

    fn read_wattage(&self) -> WattageSnapshot {
        read_system_power_status()
    }
}

/// `POWER_REQUEST_CONTEXT_VERSION`.
const POWER_REQUEST_CONTEXT_VERSION: u32 = 0;

/// What keep-awake asks of the system: the display stays on and the machine doesn't idle to sleep.
const KEEP_AWAKE_REQUESTS: [POWER_REQUEST_TYPE; 2] = [PowerRequestDisplayRequired, PowerRequestSystemRequired];

/// A power request holding the display and the system awake, for as long as it lives.
///
/// The request belongs to its handle, so any thread may turn keep-awake on and any other may turn
/// it off. `SetThreadExecutionState` belongs to the calling thread instead: its hold lapses when
/// that thread exits, and another thread can't clear it. The engine calls in from pool threads
/// that come and go. Windows drops the request with the handle if the process dies.
pub(super) struct KeepAwakeRequest(HANDLE);

// SAFETY: a power request handle is owned by the process and usable from any of its threads, and
// the Power*Request calls on it are thread-safe.
unsafe impl Send for KeepAwakeRequest {}
unsafe impl Sync for KeepAwakeRequest {}

impl KeepAwakeRequest {
    fn hold() -> Result<Self, String> {
        // Shown by `powercfg /requests`.
        let mut reason = wide("Keep-awake is on in Aeron Tools");
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 { SimpleReasonString: reason.as_mut_ptr() },
        };
        // SAFETY: `context` and the string it points to outlive the call, which copies them.
        let handle = unsafe { PowerCreateRequest(&context) };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return Err(format!("PowerCreateRequest failed: {}", std::io::Error::last_os_error()));
        }
        // From here a failure drops `request`, which clears what was set and closes the handle.
        let request = Self(handle);
        for kind in KEEP_AWAKE_REQUESTS {
            // SAFETY: `handle` is the open power request created above.
            if unsafe { PowerSetRequest(request.0, kind) } == 0 {
                return Err(format!("PowerSetRequest failed: {}", std::io::Error::last_os_error()));
            }
        }
        Ok(request)
    }
}

impl Drop for KeepAwakeRequest {
    fn drop(&mut self) {
        // SAFETY: the handle is open until `CloseHandle` here, and nothing uses it afterwards.
        unsafe {
            for kind in KEEP_AWAKE_REQUESTS {
                PowerClearRequest(self.0, kind);
            }
            CloseHandle(self.0);
        }
    }
}
