//! The display list, read through GDI monitor enumeration and DDC/CI, and the display under the
//! pointer.

use aeron_protocols::ddc;
use aeron_protocols::models::{ExternalDisplayInfo, InputSourceOption};
use windows_sys::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR,
};
use windows_sys::Win32::Foundation::{BOOL, LPARAM, POINT, RECT, TRUE};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, MonitorFromPoint, HDC, HMONITOR, MONITOR_DEFAULTTONULL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

use super::ddc::read_vcp;
use super::WindowsBackend;

struct EnumContext {
    hmonitors: Vec<HMONITOR>,
}

unsafe extern "system" fn enum_monitor_cb(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let ctx = &mut *(lparam as *mut EnumContext);
    ctx.hmonitors.push(hmonitor);
    TRUE
}

pub(super) fn enumerate_hmonitors() -> Vec<HMONITOR> {
    let mut ctx = EnumContext {
        hmonitors: Vec::new(),
    };
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(enum_monitor_cb),
            (&mut ctx as *mut EnumContext) as LPARAM,
        );
    }
    ctx.hmonitors
}

impl WindowsBackend {
    /// Enumerates the physical monitors and reads their DDC/CI state.
    pub(super) fn read_displays(&mut self) -> Vec<ExternalDisplayInfo> {
        self.ddc_queue.clear_cache();
        self.vcp_max_brightness.clear();
        self.vcp_max_volume.clear();

        let mut out = Vec::new();
        let mut display_monitors = Vec::new();
        let monitors = enumerate_hmonitors();
        let mut index = 0usize;

        for hmon in monitors {
            let mut count = 0u32;
            if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count) } == 0
                || count == 0
            {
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

            for pm in &phys {
                // Copy out of the #[repr(C, packed(1))] Win32 PHYSICAL_MONITOR struct before slicing.
                let desc = pm.szPhysicalMonitorDescription;
                let nul = desc.iter().position(|&c| c == 0).unwrap_or(desc.len());
                let raw_name = String::from_utf16_lossy(&desc[..nul]);
                let name = if raw_name.trim().is_empty() {
                    format!("Display {}", index + 1)
                } else {
                    raw_name.trim().to_string()
                };

                let br = read_vcp(pm.hPhysicalMonitor, ddc::vcp::BRIGHTNESS);
                let has_hw = br.is_some();
                let (brightness, br_max) = br
                    .map(|(c, m)| {
                        let max = if m > 0 { m } else { 100 };
                        ((c as f32 / max as f32).clamp(0.0, 1.0), max)
                    })
                    .unwrap_or((0.75, 100));
                self.vcp_max_brightness.insert(index, br_max);

                let vol = read_vcp(pm.hPhysicalMonitor, ddc::vcp::AUDIO_SPEAKER_VOLUME);
                let (volume, vol_max) = vol
                    .map(|(c, m)| {
                        let max = if m > 0 { m } else { 100 };
                        ((c as f32 / max as f32).clamp(0.0, 1.0), max)
                    })
                    .unwrap_or((0.5, 100));
                self.vcp_max_volume.insert(index, vol_max);

                let is_muted = read_vcp(pm.hPhysicalMonitor, ddc::vcp::AUDIO_MUTE)
                    .map(|(c, _)| c == 1)
                    .unwrap_or(false);
                let current_input =
                    read_vcp(pm.hPhysicalMonitor, ddc::vcp::INPUT_SOURCE).map(|(c, _)| c as u8);

                let mut input_codes = vec![0x0F, 0x10, 0x11, 0x12, 0x1B];
                if let Some(cur) = current_input {
                    if !input_codes.contains(&cur) {
                        input_codes.push(cur);
                    }
                }
                let default_inputs = input_codes
                    .into_iter()
                    .map(|code| InputSourceOption {
                        code,
                        name: ddc::input_source_name(code),
                    })
                    .collect();

                display_monitors.push((hmon as isize, format!("win-{index}")));
                out.push(ExternalDisplayInfo {
                    id: format!("win-{index}"),
                    settings_key: format!("win-{index}-{name}"),
                    name,
                    brightness,
                    volume,
                    is_muted,
                    input_sources: default_inputs,
                    current_input,
                    has_hardware_control: has_hw,
                    is_builtin: false,
                    is_enabled: true,
                });
                index += 1;
            }

            unsafe {
                DestroyPhysicalMonitors(count, phys.as_ptr());
            }
        }

        self.cached_displays = out.clone();
        self.display_monitors = display_monitors;
        out
    }

    /// The id of the display under the pointer, from the monitor that contains it.
    pub(super) fn pointer_display(&self) -> Option<String> {
        let mut point = POINT { x: 0, y: 0 };
        // SAFETY: GetCursorPos writes the pointer position into `point`.
        if unsafe { GetCursorPos(&mut point) } == 0 {
            return None;
        }
        let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONULL) } as isize;
        if monitor == 0 {
            return None;
        }
        self.display_monitors
            .iter()
            .find(|(handle, _)| *handle == monitor)
            .map(|(_, id)| id.clone())
    }
}
