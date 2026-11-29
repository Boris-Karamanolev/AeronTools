//! Windows hardware backend:
//! - External Monitor DDC/CI via Win32 `dxva2.dll` (`GetVCPFeatureAndVCPFeatureReply` / `SetVCPFeature`)
//!   with a non-blocking coalescing background write queue (`aeron-ddc-writer`) so slider drags never stall
//! - Caffeine keep-awake via `SetThreadExecutionState`
//! - Battery & power status via `GetSystemPowerStatus`
//! - Windows Game Mode registry policy (`HKCU\Software\Microsoft\GameBar\AutoGameModeEnabled`)
//! - USB / Thunderbolt 4 dock port topology via the SetupAPI PnP USB tree -> `dock_topology::build_layout()`
//! - ACPI thermal zone temperatures via the Performance Data Helper (no admin rights, no child processes)

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use aeron_protocols::ddc;
use aeron_protocols::dock_topology::{
    self, DockLayout, DockModel, UsbNode, USB_BILLBOARD_CLASS, USB_HUB_CLASS,
};
use aeron_protocols::models::{
    ExternalDisplayInfo, GameModePolicy, GameModeState, InputSourceOption, ThermalPressure,
    ThermalSnapshot, WattageSnapshot,
};
use tracing::warn;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceInstanceIdW, SetupDiGetDevicePropertyW, DIGCF_ALLCLASSES, DIGCF_PRESENT,
    HDEVINFO, SP_DEVINFO_DATA,
};
use windows_sys::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, SetVCPFeature,
    PHYSICAL_MONITOR,
};
use windows_sys::Win32::Devices::Properties::{
    DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_Class, DEVPKEY_Device_CompatibleIds,
    DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_FriendlyName, DEVPKEY_Device_LocationInfo,
    DEVPKEY_Device_Manufacturer, DEVPKEY_Device_Parent, DEVPROPKEY, DEVPROPTYPE,
    DEVPROP_TYPE_STRING, DEVPROP_TYPE_STRING_LIST,
};
use windows_sys::Win32::Foundation::{BOOL, INVALID_HANDLE_VALUE, LPARAM, POINT, RECT, TRUE};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, MonitorFromPoint, HDC, HMONITOR, MONITOR_DEFAULTTONULL,
};
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_MORE_DATA,
};
use windows_sys::Win32::System::Power::{
    GetSystemPowerStatus, SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED,
    ES_SYSTEM_REQUIRED, SYSTEM_POWER_STATUS,
};
use windows_sys::Win32::System::Registry::{
    RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::PlatformBackend;

const DOCK_SCAN_CACHE_TTL: Duration = Duration::from_secs(5);

const GAME_BAR_KEY: &str = r"Software\Microsoft\GameBar";
const GAME_MODE_VALUE: &str = "AutoGameModeEnabled";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Reads HKCU\Software\Microsoft\GameBar\AutoGameModeEnabled without starting `reg.exe`.
fn read_game_mode_enabled() -> Option<bool> {
    let (key, value) = (wide(GAME_BAR_KEY), wide(GAME_MODE_VALUE));
    let mut data: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: NUL-terminated names and a DWORD-sized buffer whose size is passed along.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    (status == 0).then_some(data != 0)
}

fn write_game_mode_enabled(enabled: bool) -> Result<(), String> {
    let (key, value) = (wide(GAME_BAR_KEY), wide(GAME_MODE_VALUE));
    let data: u32 = enabled.into();
    // SAFETY: NUL-terminated names and a DWORD whose size is passed along.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            REG_DWORD,
            (&data as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(format!("Unable to set Game Mode (error {status})"))
    }
}

// MARK: - Coalescing Non-Blocking Windows DDC Write Queue

/// Minimum spacing between consecutive DDC/CI VCP writes to the same physical monitor.
const DDC_MIN_WRITE_SPACING: Duration = Duration::from_millis(35);

struct WindowsDdcQueueState {
    pending: HashMap<(usize, u8), u32>,
    last_sent: HashMap<(usize, u8), u32>,
    last_write_at: HashMap<usize, Instant>,
    shutdown: bool,
}

struct WindowsDdcWriteQueue {
    inner: Arc<(Mutex<WindowsDdcQueueState>, Condvar)>,
}

impl WindowsDdcWriteQueue {
    fn new() -> Self {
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

    fn enqueue(&self, display_index: usize, vcp_code: u8, value: u32) {
        let (lock, cv) = &*self.inner;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        let key = (display_index, vcp_code);
        if !st.pending.contains_key(&key) && st.last_sent.get(&key) == Some(&value) {
            return;
        }
        st.pending.insert(key, value);
        cv.notify_one();
    }

    fn clear_cache(&self) {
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

pub struct WindowsBackend {
    cached_displays: Vec<ExternalDisplayInfo>,
    /// The monitor (HMONITOR) each display id belongs to, for finding the display under the pointer.
    display_monitors: Vec<(isize, String)>,
    vcp_max_brightness: HashMap<usize, u32>,
    vcp_max_volume: HashMap<usize, u32>,
    game_mode_policy: GameModePolicy,
    ddc_queue: WindowsDdcWriteQueue,
    /// The thermal zone query, opened on the first read and kept for later reads.
    /// `None` inside means the counters aren't available on this machine.
    thermal_query: OnceLock<Option<Mutex<ThermalQuery>>>,
}

impl Default for WindowsBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsBackend {
    pub fn new() -> Self {
        let mut backend = Self {
            cached_displays: Vec::new(),
            display_monitors: Vec::new(),
            vcp_max_brightness: HashMap::new(),
            vcp_max_volume: HashMap::new(),
            game_mode_policy: GameModePolicy::Automatic,
            ddc_queue: WindowsDdcWriteQueue::new(),
            thermal_query: OnceLock::new(),
        };
        backend.refresh_displays();
        backend
    }
}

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

fn enumerate_hmonitors() -> Vec<HMONITOR> {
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

fn read_vcp(handle: *mut c_void, code: u8) -> Option<(u32, u32)> {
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

impl PlatformBackend for WindowsBackend {
    fn platform_name(&self) -> &'static str {
        "windows"
    }

    fn is_steamos(&self) -> bool {
        false
    }

    fn refresh_displays(&mut self) -> Vec<ExternalDisplayInfo> {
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

    fn display_under_pointer(&self) -> Option<String> {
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

    fn displays(&self) -> Vec<ExternalDisplayInfo> {
        self.cached_displays.clone()
    }

    fn set_display_brightness(&mut self, display_id: &str, level: f32) -> Result<(), String> {
        let clamped = level.clamp(0.0, 1.0);
        if let Some(idx) = display_id
            .strip_prefix("win-")
            .and_then(|s| s.parse::<usize>().ok())
        {
            let max = self.vcp_max_brightness.get(&idx).copied().unwrap_or(100);
            let val = (clamped * max as f32).round() as u32;
            self.ddc_queue.enqueue(idx, ddc::vcp::BRIGHTNESS, val);
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.brightness = clamped;
        }
        Ok(())
    }

    fn set_display_volume(&mut self, display_id: &str, level: f32) -> Result<(), String> {
        let clamped = level.clamp(0.0, 1.0);
        if let Some(idx) = display_id
            .strip_prefix("win-")
            .and_then(|s| s.parse::<usize>().ok())
        {
            let max = self.vcp_max_volume.get(&idx).copied().unwrap_or(100);
            let val = (clamped * max as f32).round() as u32;
            self.ddc_queue
                .enqueue(idx, ddc::vcp::AUDIO_SPEAKER_VOLUME, val);
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.volume = clamped;
        }
        Ok(())
    }

    fn set_display_muted(&mut self, display_id: &str, muted: bool) -> Result<(), String> {
        if let Some(idx) = display_id
            .strip_prefix("win-")
            .and_then(|s| s.parse::<usize>().ok())
        {
            let val = if muted { 1 } else { 2 };
            self.ddc_queue.enqueue(idx, ddc::vcp::AUDIO_MUTE, val);
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.is_muted = muted;
        }
        Ok(())
    }

    fn set_display_input(&mut self, display_id: &str, input_code: u8) -> Result<(), String> {
        if let Some(idx) = display_id
            .strip_prefix("win-")
            .and_then(|s| s.parse::<usize>().ok())
        {
            self.ddc_queue
                .enqueue(idx, ddc::vcp::INPUT_SOURCE, input_code as u32);
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.current_input = Some(input_code);
        }
        Ok(())
    }

    fn set_caffeine_active(&mut self, active: bool) -> Result<(), String> {
        let flags = if active {
            ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
        } else {
            ES_CONTINUOUS
        };
        let prev = unsafe { SetThreadExecutionState(flags) };
        if prev == 0 {
            return Err("SetThreadExecutionState failed".into());
        }
        Ok(())
    }

    /// Reports the hottest ACPI thermal zone as the CPU temperature. Zones sit on or near the
    /// processor on most machines, though the firmware decides what each one measures.
    ///
    /// GPU, battery and fan readings stay empty: Windows doesn't expose them to user-mode code
    /// without a kernel driver (the kind LibreHardwareMonitor installs).
    fn read_thermals(&self) -> ThermalSnapshot {
        let cpu = self
            .thermal_query
            .get_or_init(|| ThermalQuery::open().map(Mutex::new))
            .as_ref()
            .and_then(|query| {
                query
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .hottest_celsius()
            });
        ThermalSnapshot {
            supported: cpu.is_some(),
            pressure: cpu.map_or(ThermalPressure::Nominal, thermal_pressure),
            cpu_celsius: cpu,
            gpu_celsius: None,
            battery_celsius: None,
            fans: Vec::new(),
        }
    }

    fn read_wattage(&self) -> WattageSnapshot {
        let mut status = SYSTEM_POWER_STATUS {
            ACLineStatus: 255,
            BatteryFlag: 255,
            BatteryLifePercent: 255,
            SystemStatusFlag: 0,
            BatteryLifeTime: u32::MAX,
            BatteryFullLifeTime: u32::MAX,
        };
        let ok = unsafe { GetSystemPowerStatus(&mut status) } != 0;
        if !ok {
            return WattageSnapshot {
                supported: false,
                is_plugged_in: true,
                is_charging: false,
                battery_level: None,
                system_load_watts: None,
                input_watts: None,
                adapter_watts: None,
                battery_watts: None,
                voltage: None,
                amperage: None,
                battery_health_percent: None,
                cycle_count: None,
                design_cycle_count: None,
            };
        }

        let is_plugged_in = status.ACLineStatus == 1;
        let is_charging = (status.BatteryFlag & 8) != 0;
        let battery_level = (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent);

        WattageSnapshot {
            supported: true,
            is_plugged_in,
            is_charging,
            battery_level,
            system_load_watts: None,
            input_watts: None,
            adapter_watts: None,
            battery_watts: None,
            voltage: None,
            amperage: None,
            battery_health_percent: None,
            cycle_count: None,
            design_cycle_count: None,
        }
    }

    fn read_game_mode(&self) -> GameModeState {
        // Game Mode is on unless the user turned it off; a missing value means the default.
        let reg_enabled = read_game_mode_enabled().unwrap_or(true);

        let is_active = match self.game_mode_policy {
            GameModePolicy::ForcedOn => true,
            GameModePolicy::ForcedOff => false,
            GameModePolicy::Automatic => reg_enabled,
        };

        GameModeState {
            supported: true,
            is_active,
            policy: self.game_mode_policy,
            backend_name: "Windows Game Mode".into(),
        }
    }

    fn set_game_mode_policy(&mut self, policy: GameModePolicy) -> Result<GameModeState, String> {
        self.game_mode_policy = policy;
        write_game_mode_enabled(policy != GameModePolicy::ForcedOff)?;
        Ok(self.read_game_mode())
    }

    fn read_dock_layouts(&self) -> (DockLayout, DockLayout) {
        cached_dock_layouts()
    }
}

// MARK: - ACPI Thermal Zones (Performance Data Helper)

/// Tenths of a Kelvin, available on Windows 10 and later.
const THERMAL_COUNTER_HIGH_PRECISION: &str =
    r"\Thermal Zone Information(*)\High Precision Temperature";
/// Whole Kelvin, the older counter.
const THERMAL_COUNTER_KELVIN: &str = r"\Thermal Zone Information(*)\Temperature";
/// `PDH_FMT_NOSCALE`, which `windows-sys` doesn't export: return the raw value, unscaled.
const PDH_FMT_NOSCALE: u32 = 0x0000_1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThermalUnit {
    TenthsKelvin,
    Kelvin,
}

/// Converts a raw thermal zone value to Celsius. Returns `None` for zones that report nothing
/// usable: zero, which firmware uses for "no reading", or anything outside 1-150 °C.
fn thermal_zone_celsius(raw: f64, unit: ThermalUnit) -> Option<f64> {
    if !raw.is_finite() || raw <= 0.0 {
        return None;
    }
    let kelvin = match unit {
        ThermalUnit::TenthsKelvin => raw / 10.0,
        ThermalUnit::Kelvin => raw,
    };
    let celsius = kelvin - 273.15;
    (1.0..=150.0).contains(&celsius).then_some(celsius)
}

/// The same thresholds the macOS backend used before it read the system's thermal state.
fn thermal_pressure(celsius: f64) -> ThermalPressure {
    if celsius >= 95.0 {
        ThermalPressure::Critical
    } else if celsius >= 85.0 {
        ThermalPressure::Serious
    } else if celsius >= 72.0 {
        ThermalPressure::Fair
    } else {
        ThermalPressure::Nominal
    }
}

/// An open PDH query over every thermal zone instance. Temperatures are instantaneous counters,
/// so one collection per read is enough (rate counters would need two).
struct ThermalQuery {
    query: isize,
    /// High precision first, so it wins when both counters exist.
    counters: Vec<(isize, ThermalUnit)>,
}

impl ThermalQuery {
    fn open() -> Option<Self> {
        let mut query: isize = 0;
        // SAFETY: a null data source means live data; PDH writes the handle into `query`.
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut counters = Vec::new();
        for (path, unit) in [
            (THERMAL_COUNTER_HIGH_PRECISION, ThermalUnit::TenthsKelvin),
            (THERMAL_COUNTER_KELVIN, ThermalUnit::Kelvin),
        ] {
            let path = wide(path);
            let mut counter: isize = 0;
            // SAFETY: an open query, a NUL-terminated path and a place for the counter handle.
            if unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) } == 0 {
                counters.push((counter, unit));
            }
        }
        if counters.is_empty() {
            // SAFETY: the query was opened above and is closed once.
            unsafe { PdhCloseQuery(query) };
            return None;
        }
        Some(Self { query, counters })
    }

    /// The hottest zone in Celsius, from the high precision counter, or from the Kelvin counter
    /// when the high precision one has no usable zone.
    fn hottest_celsius(&self) -> Option<f64> {
        // SAFETY: `self.query` stays open until drop.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        self.counters.iter().find_map(|&(counter, unit)| {
            read_counter_values(counter)
                .into_iter()
                .filter_map(|raw| thermal_zone_celsius(raw, unit))
                .reduce(f64::max)
        })
    }
}

impl Drop for ThermalQuery {
    fn drop(&mut self) {
        // SAFETY: closing the query also frees its counters; nothing uses them afterwards.
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// Reads every instance of `counter` as raw doubles. The item array is followed in the same
/// buffer by the instance name strings, so the first call only asks for the size in bytes.
fn read_counter_values(counter: isize) -> Vec<f64> {
    let item_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    let mut items: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = Vec::new();
    // Instances can appear between the size query and the read, so allow a couple of retries.
    for _ in 0..3 {
        let mut size_bytes = (items.len() * item_size) as u32;
        let mut count = 0u32;
        let buffer = if items.is_empty() {
            std::ptr::null_mut()
        } else {
            items.as_mut_ptr()
        };
        // SAFETY: `buffer` is null with a size of zero, or holds `size_bytes` writable bytes.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE | PDH_FMT_NOSCALE,
                &mut size_bytes,
                &mut count,
                buffer,
            )
        };
        if status == PDH_MORE_DATA {
            let len = (size_bytes as usize).div_ceil(item_size).max(1);
            // SAFETY: the item is plain data (pointers, integers and a union), so zero is valid.
            items = vec![unsafe { std::mem::zeroed() }; len];
            continue;
        }
        if status != 0 {
            return Vec::new();
        }
        let count = (count as usize).min(items.len());
        return items[..count]
            .iter()
            .filter(|item| {
                matches!(
                    item.FmtValue.CStatus,
                    PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
                )
            })
            // SAFETY: PDH_FMT_DOUBLE fills the `doubleValue` member.
            .map(|item| unsafe { item.FmtValue.Anonymous.doubleValue })
            .collect();
    }
    Vec::new()
}

pub(crate) fn cached_dock_layouts() -> (DockLayout, DockLayout) {
    static CACHE: Mutex<Option<(Instant, DockLayout, DockLayout)>> = Mutex::new(None);
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, razer, satechi)) = guard.as_ref() {
        if at.elapsed() < DOCK_SCAN_CACHE_TTL {
            return (razer.clone(), satechi.clone());
        }
    }
    let scanned = scan_windows_usb_docks();
    *guard = Some((Instant::now(), scanned.0.clone(), scanned.1.clone()));
    scanned
}

// MARK: - Windows PnP USB Dock Port Topology Scanner

/// One present PnP device, with the properties the dock topology needs.
#[derive(Debug, Default)]
struct WinPnpUsbRecord {
    instance_id: String,
    parent_id: Option<String>,
    friendly_name: Option<String>,
    bus_desc: Option<String>,
    manufacturer: Option<String>,
    location_info: Option<String>,
    compat_ids: Vec<String>,
    class_name: Option<String>,
}

fn scan_windows_usb_docks() -> (DockLayout, DockLayout) {
    let records = query_windows_pnp_usb();
    if records.is_empty() {
        return (DockLayout::empty_razer(), DockLayout::empty_satechi());
    }
    let nodes = build_windows_usb_nodes(&records);
    let razer_model = DockModel::razer_thunderbolt_4();
    let satechi_model = DockModel::satechi_slim_hub_pro();

    let razer_nodes = normalize_windows_roots(&nodes, &razer_model);
    let satechi_nodes = normalize_windows_roots(&nodes, &satechi_model);

    let razer = dock_topology::build_layout(&razer_model, &razer_nodes, &[]);
    let satechi = dock_topology::build_layout(&satechi_model, &satechi_nodes, &[]);
    (razer, satechi)
}

/// Whether a device belongs in the scan: USB devices, minus the `&MI_` interface nodes of composite
/// devices, plus every network adapter (they name the dock's Ethernet port).
fn keep_pnp_device(instance_id: &str, class_name: Option<&str>) -> bool {
    let upper = instance_id.to_ascii_uppercase();
    let is_net = class_name.is_some_and(|c| c.eq_ignore_ascii_case("Net"));
    if is_net {
        return true;
    }
    upper.starts_with("USB\\") && !upper.contains("&MI_")
}

/// Lists present devices through SetupAPI, the same set `Get-PnpDevice -PresentOnly` reports.
fn query_windows_pnp_usb() -> Vec<WinPnpUsbRecord> {
    // SAFETY: no class GUID, enumerator or window; the flags ask for every present device.
    let set = unsafe {
        SetupDiGetClassDevsW(
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            DIGCF_ALLCLASSES | DIGCF_PRESENT,
        )
    };
    if set == INVALID_HANDLE_VALUE as HDEVINFO {
        return Vec::new();
    }

    let mut records = Vec::new();
    for index in 0u32.. {
        // SAFETY: SP_DEVINFO_DATA is plain data; SetupAPI only needs `cbSize` set.
        let mut info: SP_DEVINFO_DATA = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<SP_DEVINFO_DATA>() as u32;
        // SAFETY: a valid device information set and a sized SP_DEVINFO_DATA.
        if unsafe { SetupDiEnumDeviceInfo(set, index, &mut info) } == 0 {
            break; // ERROR_NO_MORE_ITEMS
        }
        let Some(instance_id) = device_instance_id(set, &info) else {
            continue;
        };
        let class_name = device_string_property(set, &info, &DEVPKEY_Device_Class);
        if !keep_pnp_device(&instance_id, class_name.as_deref()) {
            continue;
        }
        records.push(WinPnpUsbRecord {
            parent_id: device_string_property(set, &info, &DEVPKEY_Device_Parent),
            friendly_name: device_string_property(set, &info, &DEVPKEY_Device_FriendlyName)
                .or_else(|| device_string_property(set, &info, &DEVPKEY_Device_DeviceDesc)),
            bus_desc: device_string_property(set, &info, &DEVPKEY_Device_BusReportedDeviceDesc),
            manufacturer: device_string_property(set, &info, &DEVPKEY_Device_Manufacturer),
            location_info: device_string_property(set, &info, &DEVPKEY_Device_LocationInfo),
            compat_ids: device_string_list_property(set, &info, &DEVPKEY_Device_CompatibleIds),
            class_name,
            instance_id,
        });
    }

    // SAFETY: the set came from SetupDiGetClassDevsW and is destroyed once.
    unsafe { SetupDiDestroyDeviceInfoList(set) };
    records
}

fn device_instance_id(set: HDEVINFO, info: &SP_DEVINFO_DATA) -> Option<String> {
    let mut required = 0u32;
    // SAFETY: a null buffer of size zero only asks for the required length in characters.
    unsafe { SetupDiGetDeviceInstanceIdW(set, info, std::ptr::null_mut(), 0, &mut required) };
    if required == 0 {
        return None;
    }
    let mut buffer = vec![0u16; required as usize];
    // SAFETY: the buffer holds `required` UTF-16 units.
    let ok = unsafe {
        SetupDiGetDeviceInstanceIdW(set, info, buffer.as_mut_ptr(), required, &mut required)
    };
    (ok != 0)
        .then(|| utf16_until_nul(&buffer))
        .filter(|id| !id.is_empty())
}

/// Reads a device property as UTF-16 units along with its type.
fn device_property(
    set: HDEVINFO,
    info: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<(DEVPROPTYPE, Vec<u16>)> {
    let mut prop_type: DEVPROPTYPE = 0;
    let mut required = 0u32;
    // SAFETY: a null buffer of size zero only asks for the required size in bytes.
    unsafe {
        SetupDiGetDevicePropertyW(
            set,
            info,
            key,
            &mut prop_type,
            std::ptr::null_mut(),
            0,
            &mut required,
            0,
        )
    };
    if required == 0 {
        return None;
    }
    // u16 units keep the buffer aligned for the UTF-16 strings this backend reads.
    let mut buffer = vec![0u16; (required as usize).div_ceil(2)];
    // SAFETY: the buffer holds at least `required` bytes, and its byte size is passed along.
    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            set,
            info,
            key,
            &mut prop_type,
            buffer.as_mut_ptr().cast(),
            (buffer.len() * 2) as u32,
            &mut required,
            0,
        )
    };
    (ok != 0).then_some((prop_type, buffer))
}

fn device_string_property(
    set: HDEVINFO,
    info: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<String> {
    match device_property(set, info, key)? {
        (DEVPROP_TYPE_STRING, buffer) => Some(utf16_until_nul(&buffer)).filter(|s| !s.is_empty()),
        _ => None,
    }
}

fn device_string_list_property(
    set: HDEVINFO,
    info: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Vec<String> {
    match device_property(set, info, key) {
        Some((DEVPROP_TYPE_STRING_LIST, buffer)) => parse_multi_sz(&buffer),
        _ => Vec::new(),
    }
}

fn utf16_until_nul(units: &[u16]) -> String {
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// Splits a `REG_MULTI_SZ`-style list (strings separated by NUL, ending with an empty one).
fn parse_multi_sz(units: &[u16]) -> Vec<String> {
    units
        .split(|&c| c == 0)
        .take_while(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn build_windows_usb_nodes(records: &[WinPnpUsbRecord]) -> Vec<UsbNode> {
    // Map USB device InstanceId (uppercased) -> Ethernet adapter name from `Net` class nodes.
    let mut net_by_usb_id: HashMap<String, String> = HashMap::new();
    for rec in records {
        if rec.class_name.as_deref() == Some("Net") {
            let name = rec
                .friendly_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("Ethernet")
                .to_string();
            let upper_id = rec.instance_id.to_ascii_uppercase();
            if upper_id.starts_with("USB\\") && !upper_id.contains("&MI_") {
                // Single-interface USB Ethernet adapter (e.g. Realtek RTL8153 on Razer Dock)
                net_by_usb_id.insert(upper_id, name.clone());
            }
            if let Some(parent) = rec.parent_id.as_deref().filter(|s| !s.is_empty()) {
                let upper_parent = parent.to_ascii_uppercase();
                net_by_usb_id
                    .entry(upper_parent.clone())
                    .or_insert_with(|| name.clone());
                if let Some(base) = strip_mi_suffix(&upper_parent) {
                    net_by_usb_id.entry(base).or_insert(name);
                }
            }
        }
    }

    // Collect physical USB device records (exclude composite `&MI_XX` child interfaces).
    let usb_records: Vec<&WinPnpUsbRecord> = records
        .iter()
        .filter(|r| {
            let upper = r.instance_id.to_ascii_uppercase();
            upper.starts_with("USB\\") && !upper.contains("&MI_")
        })
        .collect();

    if usb_records.is_empty() {
        return Vec::new();
    }

    // Assign stable IDs to each uppercased USB InstanceId.
    let mut id_map: HashMap<String, u64> = HashMap::new();
    let mut record_by_key: HashMap<String, &WinPnpUsbRecord> = HashMap::new();
    for (idx, rec) in usb_records.iter().enumerate() {
        let key = rec.instance_id.to_ascii_uppercase();
        id_map.entry(key.clone()).or_insert((idx as u64) + 1);
        record_by_key.insert(key, rec);
    }

    // Assign a bus byte (1..=255) per PCI host controller (parent of `USB\ROOT_HUB*`).
    let mut pci_bus_map: HashMap<String, u8> = HashMap::new();
    let mut next_bus: u8 = 1;
    for rec in &usb_records {
        let key = rec.instance_id.to_ascii_uppercase();
        if is_windows_root_hub(&key) {
            let pci_parent = rec
                .parent_id
                .as_deref()
                .map(|s| s.to_ascii_uppercase())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| key.clone());
            pci_bus_map.entry(pci_parent).or_insert_with(|| {
                let b = next_bus;
                next_bus = next_bus.wrapping_add(1).max(1);
                b
            });
        }
    }

    // Build UsbNodes with nibble-encoded location_ids derived from each node's chain up to its root hub.
    let mut nodes: Vec<UsbNode> = Vec::with_capacity(usb_records.len());
    for rec in &usb_records {
        let key = rec.instance_id.to_ascii_uppercase();
        let id = id_map[&key];
        let parent_key = rec
            .parent_id
            .as_deref()
            .map(|s| s.to_ascii_uppercase())
            .filter(|k| id_map.contains_key(k));
        let parent_id = parent_key.as_ref().and_then(|k| id_map.get(k).copied());

        let (bus, port_chain) = resolve_windows_bus_and_ports(&key, &record_by_key, &pci_bus_map);
        let location_id = encode_location_id(bus, &port_chain);

        let is_root = is_windows_root_hub(&key);
        let (vendor_id, product_id) = if is_root {
            (0x1D6B, 0x0003) // synthetic root hub marker (same convention as Linux)
        } else {
            parse_vid_pid(&key).unwrap_or((0, 0))
        };

        let device_class = if is_root {
            USB_HUB_CLASS
        } else {
            parse_usb_class(&rec.compat_ids, rec.friendly_name.as_deref())
        };

        let name = rec
            .bus_desc
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                rec.friendly_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or(if device_class == USB_HUB_CLASS {
                "USB Hub"
            } else {
                "USB Device"
            })
            .to_string();

        let vendor_name = rec
            .manufacturer
            .as_deref()
            .map(str::trim)
            .filter(|s| {
                !s.is_empty()
                    && !s.starts_with('(')
                    && !s.eq_ignore_ascii_case("Microsoft")
                    && !s.eq_ignore_ascii_case("Generic")
            })
            .map(ToString::to_string);

        let serial_number = parse_windows_serial(&rec.instance_id);
        let network_interface = net_by_usb_id.get(&key).cloned();

        nodes.push(UsbNode {
            id,
            parent_id,
            location_id,
            vendor_id,
            product_id,
            name,
            vendor_name,
            device_class,
            speed: None,
            network_interface,
            serial_number,
        });
    }

    nodes
}

/// If the dock's anchor sits behind an intermediate hardware hub (depth >= 2 beneath a Windows
/// `ROOT_HUB30`), drop the synthetic root hubs so the controller's hardware USB 2.0 + USB 3.0
/// hubs become the top-level roots expected by `dock_topology::build_layout()`.
/// Conversely, if the anchor is a direct child of `ROOT_HUB30` (Goshen Ridge PCIe xHCI),
/// keep `ROOT_HUB30` as the controller hub.
fn normalize_windows_roots(nodes: &[UsbNode], model: &DockModel) -> Vec<UsbNode> {
    let Some(anchor) = nodes
        .iter()
        .find(|n| n.vendor_id == model.vendor_id && n.product_id == model.anchor_product_id)
    else {
        return nodes.to_vec();
    };

    let by_id: HashMap<u64, &UsbNode> = nodes.iter().map(|n| (n.id, n)).collect();
    let parent_is_synthetic_root = anchor
        .parent_id
        .and_then(|pid| by_id.get(&pid))
        .map(|p| p.parent_id.is_none() && p.vendor_id == 0x1D6B)
        .unwrap_or(false);

    if parent_is_synthetic_root {
        return nodes.to_vec();
    }

    let root_hub_ids: HashSet<u64> = nodes
        .iter()
        .filter(|n| n.parent_id.is_none() && n.vendor_id == 0x1D6B)
        .map(|n| n.id)
        .collect();

    if root_hub_ids.is_empty() {
        return nodes.to_vec();
    }

    nodes
        .iter()
        .filter(|n| !root_hub_ids.contains(&n.id))
        .cloned()
        .map(|mut n| {
            if let Some(pid) = n.parent_id {
                if root_hub_ids.contains(&pid) {
                    n.parent_id = None;
                }
            }
            n
        })
        .collect()
}

fn is_windows_root_hub(upper_instance_id: &str) -> bool {
    upper_instance_id.starts_with("USB\\ROOT_HUB")
}

fn resolve_windows_bus_and_ports(
    start_key: &str,
    records: &HashMap<String, &WinPnpUsbRecord>,
    pci_bus_map: &HashMap<String, u8>,
) -> (u8, Vec<u8>) {
    let mut ports_rev: Vec<u8> = Vec::new();
    let mut cur_key = start_key.to_string();
    let mut bus: u8 = 1;

    for _ in 0..10 {
        let Some(rec) = records.get(&cur_key) else {
            break;
        };
        if is_windows_root_hub(&cur_key) {
            let pci_parent = rec
                .parent_id
                .as_deref()
                .map(|s| s.to_ascii_uppercase())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| cur_key.clone());
            bus = pci_bus_map.get(&pci_parent).copied().unwrap_or(1);
            break;
        }
        if let Some(port) = rec
            .location_info
            .as_deref()
            .and_then(parse_windows_port_number)
        {
            ports_rev.push(port);
        }
        match rec
            .parent_id
            .as_deref()
            .map(|s| s.to_ascii_uppercase())
            .filter(|k| records.contains_key(k))
        {
            Some(parent) => cur_key = parent,
            None => break,
        }
    }

    ports_rev.reverse();
    (bus, ports_rev)
}

fn encode_location_id(bus: u8, ports: &[u8]) -> u32 {
    let mut loc = (bus as u32) << 24;
    for (idx, &port) in ports.iter().take(6).enumerate() {
        let shift = 20 - (idx as u32) * 4;
        loc |= ((port & 0x0F) as u32) << shift;
    }
    loc
}

/// Parses `"Port_#0004.Hub_#0002"` -> `Some(4)`.
fn parse_windows_port_number(location_info: &str) -> Option<u8> {
    let idx = location_info.find("Port_#")?;
    let rest = &location_info[idx + 6..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let val = digits.parse::<u16>().ok()?;
    (val > 0 && val <= 15).then_some(val as u8)
}

/// Parses `"USB\\VID_310E&PID_0952\\..."` -> `Some((0x310E, 0x0952))`.
fn parse_vid_pid(upper_instance_id: &str) -> Option<(u16, u16)> {
    let vid_idx = upper_instance_id.find("VID_")?;
    let vid_hex = upper_instance_id.get(vid_idx + 4..vid_idx + 8)?;
    let pid_idx = upper_instance_id.find("PID_")?;
    let pid_hex = upper_instance_id.get(pid_idx + 4..pid_idx + 8)?;
    let vid = u16::from_str_radix(vid_hex, 16).ok()?;
    let pid = u16::from_str_radix(pid_hex, 16).ok()?;
    Some((vid, pid))
}

fn parse_usb_class(compat_ids: &[String], friendly_name: Option<&str>) -> u8 {
    for cid in compat_ids {
        let upper = cid.to_ascii_uppercase();
        if let Some(idx) = upper.find("CLASS_") {
            if let Some(hex) = upper.get(idx + 6..idx + 8) {
                if let Ok(cls) = u8::from_str_radix(hex, 16) {
                    if cls != 0 {
                        return cls;
                    }
                }
            }
        }
    }
    if let Some(name) = friendly_name {
        let lower = name.to_ascii_lowercase();
        if lower.contains("billboard") {
            return USB_BILLBOARD_CLASS;
        }
        if lower.contains("hub") {
            return USB_HUB_CLASS;
        }
    }
    0
}

fn parse_windows_serial(instance_id: &str) -> Option<String> {
    // Format: USB\VID_XXXX&PID_YYYY\<serial>
    // Windows synthesizes container IDs containing `&` when no hardware serial is present.
    let seg = instance_id.split('\\').nth(2)?.trim();
    if seg.is_empty() || seg.contains('&') {
        return None;
    }
    Some(seg.to_string())
}

fn strip_mi_suffix(upper_id: &str) -> Option<String> {
    let mi_idx = upper_id.find("&MI_")?;
    let slash_idx = upper_id[mi_idx..].find('\\').map(|i| i + mi_idx)?;
    Some(format!("{}{}", &upper_id[..mi_idx], &upper_id[slash_idx..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_usb_devices_and_network_adapters_like_the_old_script() {
        assert!(keep_pnp_device(
            r"USB\VID_1532&PID_0F20\000000001",
            Some("USB")
        ));
        assert!(keep_pnp_device(r"usb\root_hub30\4&1a2b3c&0&0", Some("USB")));
        assert!(keep_pnp_device(r"USB\VID_0BDA&PID_8153\001000001", None));
        // Composite interface nodes are skipped unless they are network adapters.
        assert!(!keep_pnp_device(
            r"USB\VID_046D&PID_C52B&MI_00\7&2a&0&0000",
            Some("HIDClass")
        ));
        assert!(!keep_pnp_device(
            r"USB\VID_046D&PID_C52B&mi_01\7&2a&0&0001",
            None
        ));
        assert!(keep_pnp_device(
            r"USB\VID_0BDA&PID_8156&MI_00\7&3b&0&0000",
            Some("Net")
        ));
        // Network adapters on other buses stay; everything else off USB goes.
        assert!(keep_pnp_device(
            r"PCI\VEN_8086&DEV_15F3&SUBSYS_00008086\3&11583659&0&E8",
            Some("net")
        ));
        assert!(!keep_pnp_device(
            r"PCI\VEN_8086&DEV_A0ED\3&11583659&0&A0",
            Some("USB")
        ));
        assert!(!keep_pnp_device(
            r"HID\VID_046D&PID_C52B\8&1&0&0000",
            Some("HIDClass")
        ));
    }

    #[test]
    fn converts_thermal_zone_values_to_celsius() {
        let close = |a: Option<f64>, b: f64| (a.expect("a reading") - b).abs() < 1e-9;
        assert!(close(
            thermal_zone_celsius(3231.5, ThermalUnit::TenthsKelvin),
            50.0
        ));
        assert!(close(
            thermal_zone_celsius(3731.5, ThermalUnit::TenthsKelvin),
            100.0
        ));
        assert!(close(
            thermal_zone_celsius(323.15, ThermalUnit::Kelvin),
            50.0
        ));
        assert!(close(
            thermal_zone_celsius(301.0, ThermalUnit::Kelvin),
            27.85
        ));
        // Zero means no reading; Kelvin values read as tenths land below freezing.
        assert_eq!(thermal_zone_celsius(0.0, ThermalUnit::TenthsKelvin), None);
        assert_eq!(thermal_zone_celsius(323.0, ThermalUnit::TenthsKelvin), None);
        assert_eq!(thermal_zone_celsius(-5.0, ThermalUnit::Kelvin), None);
        assert_eq!(thermal_zone_celsius(f64::NAN, ThermalUnit::Kelvin), None);
        assert_eq!(thermal_zone_celsius(500.0, ThermalUnit::Kelvin), None);
    }

    #[test]
    fn derives_pressure_from_temperature() {
        assert_eq!(thermal_pressure(50.0), ThermalPressure::Nominal);
        assert_eq!(thermal_pressure(72.0), ThermalPressure::Fair);
        assert_eq!(thermal_pressure(85.0), ThermalPressure::Serious);
        assert_eq!(thermal_pressure(95.0), ThermalPressure::Critical);
    }

    #[test]
    fn splits_multi_string_properties() {
        let units: Vec<u16> = "USB\\Class_09&SubClass_00\0USB\\Class_09\0\0"
            .encode_utf16()
            .collect();
        assert_eq!(
            parse_multi_sz(&units),
            vec![
                r"USB\Class_09&SubClass_00".to_string(),
                r"USB\Class_09".to_string()
            ]
        );
        assert!(parse_multi_sz(&[0, 0]).is_empty());
        assert_eq!(
            parse_usb_class(&parse_multi_sz(&units), None),
            USB_HUB_CLASS
        );
    }
}
