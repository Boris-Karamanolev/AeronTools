//! Display enumeration and the built-in screen: which displays are online and active, turning the
//! panel off and on, and display names from the IORegistry.

use std::collections::HashMap;
use std::process::Command;
use std::thread;
use std::time::Duration;

use plist::Value as PlistValue;
use tracing::{info, warn};

use super::ffi::*;
use super::power::dict_i64;
use super::MacosBackend;
use crate::display_policy::ScreenObservation;
use crate::PlatformBackend;

/// `CGDisplayIsActive` returns -1 for a disabled panel once macOS's placeholder display takes over,
/// so only `1` means actively displaying (exact match to Swift `DisplayHardwareManager.swift`).
pub(super) fn is_display_active(display_id: CGDirectDisplayID) -> bool {
    unsafe { CGDisplayIsActive(display_id) == 1 }
}

impl MacosBackend {
    fn online_display_ids() -> Vec<CGDirectDisplayID> {
        let mut ids = [0u32; 32];
        let mut count = 0u32;
        unsafe {
            CGGetOnlineDisplayList(32, ids.as_mut_ptr(), &mut count);
        }
        ids[..count as usize]
            .iter()
            .copied()
            .filter(|&id| unsafe { CGDisplayIsOnline(id) } != 0)
            .collect()
    }

    pub(super) fn find_builtin_display_id(&self) -> Option<CGDirectDisplayID> {
        for id in Self::online_display_ids() {
            if unsafe { CGDisplayIsBuiltin(id) } != 0 {
                return Some(id);
            }
        }
        if let Some(list_fn) = self.fns.sls_get_display_list {
            let mut list = [0u32; 32];
            let mut count = 0u32;
            if unsafe { list_fn(32, list.as_mut_ptr(), &mut count) } == 0 {
                for &id in &list[..count as usize] {
                    if unsafe { CGDisplayIsBuiltin(id) } != 0 {
                        return Some(id);
                    }
                }
            }
        }
        None
    }

    pub(super) fn external_display_ids(&self) -> Vec<CGDirectDisplayID> {
        Self::online_display_ids()
            .into_iter()
            .filter(|&id| {
                Some(id) != self.builtin_display_id
                    && Some(id) != self.saved_panel_id
                    && unsafe { CGDisplayIsBuiltin(id) } == 0
                    && is_display_active(id)
            })
            .collect()
    }

    fn set_display_enabled(&self, display_id: CGDirectDisplayID, enabled: bool) -> bool {
        let Some(configure_fn) = self.fns.sls_configure_display_enabled else {
            warn!("SLSConfigureDisplayEnabled not available");
            return false;
        };
        if enabled && is_display_active(display_id) {
            return true;
        }
        let mut config: CGDisplayConfigRef = std::ptr::null_mut();
        let begin_status = unsafe { CGBeginDisplayConfiguration(&mut config) };
        if begin_status != 0 || config.is_null() {
            warn!("CGBeginDisplayConfiguration failed: {begin_status}");
            return false;
        }
        let cfg_status = unsafe { configure_fn(config, display_id, enabled) };
        if cfg_status != 0 {
            warn!("SLSConfigureDisplayEnabled({display_id}, {enabled}) failed: {cfg_status}");
            unsafe { CGCancelDisplayConfiguration(config) };
            return false;
        }
        // kCGConfigureForSession so a disabled panel always recovers on logout/reboot.
        let complete_status =
            unsafe { CGCompleteDisplayConfiguration(config, K_CG_CONFIGURE_FOR_SESSION) };
        if complete_status != 0 {
            warn!("CGCompleteDisplayConfiguration failed: {complete_status}");
            unsafe { CGCancelDisplayConfiguration(config) };
            return false;
        }
        info!("macOS display {display_id} {}", if enabled { "enabled" } else { "disabled" });
        true
    }

    pub(super) fn turn_off_builtin_display(&mut self) -> Result<(), String> {
        let Some(panel_id) = self
            .saved_panel_id
            .or(self.builtin_display_id)
            .or_else(|| self.find_builtin_display_id())
        else {
            return Err("No built-in display detected".to_string());
        };
        self.builtin_display_id = Some(panel_id);

        let externals = self.external_display_ids();
        if externals.is_empty() {
            return Err(
                "Cannot turn off built-in display when no external monitor is active".to_string(),
            );
        }

        if let Some(get_fn) = self.fns.ds_get_brightness {
            let mut br = 0.0f32;
            if unsafe { get_fn(panel_id, &mut br) } == 0 && br > 0.05 {
                self.saved_builtin_brightness = br.clamp(0.05, 1.0);
            }
        }

        self.real_external_ids = externals;

        if self.set_display_enabled(panel_id, false) {
            self.saved_panel_id = Some(panel_id);
            self.is_builtin_turned_off = true;
            Ok(())
        } else {
            Err("macOS rejected disabling the built-in display".to_string())
        }
    }

    pub(super) fn turn_on_builtin_display(&mut self) -> Result<(), String> {
        let mut candidates = Vec::new();
        for id in [
            self.saved_panel_id,
            self.builtin_display_id,
            self.find_builtin_display_id(),
        ]
        .into_iter()
        .flatten()
        {
            if !candidates.contains(&id) {
                candidates.push(id);
            }
        }

        if candidates.is_empty() {
            self.is_builtin_turned_off = false;
            return Ok(());
        }

        let restore_level = if self.saved_builtin_brightness > 0.05 {
            self.saved_builtin_brightness
        } else {
            0.75
        };

        let mut ok = true;
        for id in candidates {
            if !is_display_active(id) {
                if !self.set_display_enabled(id, true) {
                    ok = false;
                }
                thread::sleep(Duration::from_millis(50));
            }
            if let Some(set_fn) = self.fns.ds_set_brightness {
                unsafe {
                    let _ = set_fn(id, restore_level);
                }
            }
        }

        self.saved_panel_id = None;
        self.is_builtin_turned_off = false;
        if ok {
            Ok(())
        } else {
            Err("Failed re-enabling built-in display".to_string())
        }
    }

    /// Exact port of Swift `DisplayStateModel.restoreIfRealExternalsGone`:
    /// Unplugging the last external monitor makes macOS spawn a placeholder display,
    /// so we track real external IDs seen while the panel was on and restore immediately
    /// as soon as none of those real externals remain active.
    /// What the shared display policy needs to decide about the built-in screen.
    pub(super) fn screen_observation(&self, externals: &[CGDirectDisplayID]) -> ScreenObservation {
        let state = self.builtin_display_state();
        let changed = externals != self.last_seen_external_ids.as_slice();
        ScreenObservation {
            builtin_present: state.present,
            builtin_off: state.is_turned_off,
            external_count: externals.len(),
            // Only a change counts as an arrival, so a failed turn-off isn't retried every second.
            previous_external_count: if changed { self.previous_external_count } else { externals.len() },
            external_added: changed && externals.iter().any(|id| !self.last_seen_external_ids.contains(id)),
            known_externals_recorded: !self.real_external_ids.is_empty(),
            any_known_external_active: self.real_external_ids.iter().any(|&id| is_display_active(id)),
            // The engine-driven app has no virtual display.
            virtual_display_active: false,
            transitioning: false,
        }
    }
}

pub(super) fn parse_cg_id(display_id: &str) -> Option<CGDirectDisplayID> {
    display_id.strip_prefix("cg-")?.parse::<u32>().ok()
}

pub(super) fn discover_macos_display_names() -> HashMap<(u32, u32), String> {
    let mut map = HashMap::new();
    for cls in ["AppleCLCD2", "IOMobileFramebufferShim", "IODisplayConnect"] {
        let Ok(out) = Command::new("/usr/sbin/ioreg")
            .args(["-r", "-c", cls, "-a"])
            .output()
        else {
            continue;
        };
        if let Ok(PlistValue::Array(items)) = PlistValue::from_reader_xml(out.stdout.as_slice()) {
            for item in items {
                if let Some(dict) = item.as_dictionary() {
                    if let Some(attrs) = dict
                        .get("DisplayAttributes")
                        .and_then(|v| v.as_dictionary())
                        .and_then(|d| d.get("ProductAttributes"))
                        .and_then(|v| v.as_dictionary())
                    {
                        let vendor = dict_i64(attrs, "LegacyManufacturerID").unwrap_or(0) as u32;
                        let model = dict_i64(attrs, "ProductID").unwrap_or(0) as u32;
                        if let Some(name) = attrs.get("ProductName").and_then(|v| v.as_string()) {
                            if !name.trim().is_empty() {
                                map.entry((vendor, model))
                                    .or_insert_with(|| name.trim().to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    map
}
