//! The display list: DDC/CI monitors found through `ddcutil detect` or `/sys/class/drm`, and the
//! built-in panel's `/sys/class/backlight`.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use aeron_protocols::ddc;
use aeron_protocols::models::{ExternalDisplayInfo, InputSourceOption};
use tracing::debug;

use super::ddc::{linux_get_vcp, native_i2c_get_vcp};
use super::{read_u64, LinuxBackend};

impl LinuxBackend {
    pub(super) fn read_ddc_displays(&mut self) -> Vec<ExternalDisplayInfo> {
        self.ddc_bus_map.clear();
        let mut displays = Vec::new();

        // Built-in laptop/handheld panels are managed via BuiltinDisplayState (not external display cards).
        let _ = read_builtin_backlight();

        // 2. External DDC/CI monitors via `ddcutil detect --terse` if installed
        let mut found_ddc = false;
        if let Ok(out) = Command::new("ddcutil")
            .args(["detect", "--terse"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                let mut current_bus: Option<String> = None;
                let mut current_name: Option<String> = None;
                let mut idx = 0usize;

                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.starts_with("Display ") {
                        if let Some(bus) = current_bus.take() {
                            let name = current_name
                                .take()
                                .unwrap_or_else(|| format!("External Display {}", idx + 1));
                            displays.push(self.build_ddc_display(idx, &bus, name));
                            idx += 1;
                            found_ddc = true;
                        }
                    } else if let Some(rest) = trimmed.strip_prefix("I2C bus:") {
                        if let Some(num) = rest.trim().rsplit('-').next() {
                            current_bus = Some(num.to_string());
                        }
                    } else if let Some(rest) = trimmed.strip_prefix("Monitor:") {
                        let parts: Vec<&str> = rest.trim().split(':').collect();
                        let model = parts.get(1).copied().unwrap_or("").trim();
                        let mfg = parts.first().copied().unwrap_or("").trim();
                        let label = if !model.is_empty() {
                            if !mfg.is_empty() {
                                format!("{mfg} {model}")
                            } else {
                                model.to_string()
                            }
                        } else {
                            rest.trim().to_string()
                        };
                        if !label.is_empty() {
                            current_name = Some(label);
                        }
                    }
                }

                if let Some(bus) = current_bus.take() {
                    let name = current_name
                        .take()
                        .unwrap_or_else(|| format!("External Display {}", idx + 1));
                    displays.push(self.build_ddc_display(idx, &bus, name));
                    found_ddc = true;
                }
            }
        }

        // 3. Native `/dev/i2c-*` DDC/CI discovery fallback when `ddcutil` is absent
        if !found_ddc {
            debug!("ddcutil unavailable or returned no monitors; probing /dev/i2c-* directly");
            for (idx, (bus, name)) in probe_native_i2c_displays().into_iter().enumerate() {
                displays.push(self.build_ddc_display(idx, &bus, name));
            }
        }

        displays
    }

    fn build_ddc_display(&mut self, index: usize, bus: &str, name: String) -> ExternalDisplayInfo {
        let id = format!("i2c-{bus}");
        self.ddc_bus_map.push((id.clone(), bus.to_string()));

        let brightness = linux_get_vcp(bus, ddc::vcp::BRIGHTNESS)
            .map(|(cur, max)| if max > 0 { cur as f32 / max as f32 } else { 0.75 })
            .unwrap_or(0.75);
        let volume = linux_get_vcp(bus, ddc::vcp::AUDIO_SPEAKER_VOLUME)
            .map(|(cur, max)| if max > 0 { cur as f32 / max as f32 } else { 0.5 })
            .unwrap_or(0.5);
        let current_input = linux_get_vcp(bus, ddc::vcp::INPUT_SOURCE).map(|(cur, _)| cur as u8);

        let default_inputs = vec![0x0F, 0x10, 0x11, 0x12, 0x1B]
            .into_iter()
            .map(|code| InputSourceOption {
                code,
                name: ddc::input_source_name(code),
            })
            .collect();

        ExternalDisplayInfo {
            id: id.clone(),
            settings_key: format!("linux-ddc-{index}-{name}"),
            name,
            brightness,
            volume,
            is_muted: false,
            input_sources: default_inputs,
            current_input,
            has_hardware_control: true,
            is_builtin: false,
            is_enabled: true,
        }
    }

    pub(super) fn bus_for_display(&self, display_id: &str) -> Option<String> {
        self.ddc_bus_map
            .iter()
            .find(|(id, _)| id == display_id)
            .map(|(_, bus)| bus.clone())
    }
}

fn read_builtin_backlight() -> Option<ExternalDisplayInfo> {
    let entries = fs::read_dir("/sys/class/backlight").ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let cur = read_u64(&path.join("brightness"))?;
        let max = read_u64(&path.join("max_brightness"))?;
        if max == 0 {
            continue;
        }
        return Some(ExternalDisplayInfo {
            id: format!("backlight:{name}"),
            settings_key: format!("linux-backlight-{name}"),
            name: "Built-in Display".into(),
            brightness: (cur as f32 / max as f32).clamp(0.0, 1.0),
            volume: 0.5,
            is_muted: false,
            input_sources: Vec::new(),
            current_input: None,
            has_hardware_control: true,
            is_builtin: true,
            is_enabled: true,
        });
    }
    None
}

pub(super) fn write_builtin_backlight(name: &str, level: f32) -> Result<(), String> {
    let base = Path::new("/sys/class/backlight").join(name);
    let max = read_u64(&base.join("max_brightness"))
        .ok_or_else(|| "Unable to read max_brightness".to_string())?;
    let val = ((level.clamp(0.01, 1.0) * max as f32).round() as u64).min(max);
    fs::write(base.join("brightness"), val.to_string())
        .map_err(|e| format!("Failed writing backlight brightness (check udev/video group): {e}"))
}

fn probe_native_i2c_displays() -> Vec<(String, String)> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return found;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        let status = fs::read_to_string(dir.join("status")).unwrap_or_default();
        if status.trim() != "connected" {
            continue;
        }
        let connector = entry.file_name().to_string_lossy().to_string();
        if connector.contains("eDP") || connector.contains("DSI") || connector.contains("LVDS") {
            continue;
        }
        let ddc_dir = dir.join("ddc");
        if let Ok(target) = fs::read_link(&ddc_dir) {
            if let Some(bus_name) = target.file_name().and_then(|s| s.to_str()) {
                if let Some(bus_num) = bus_name.strip_prefix("i2c-") {
                    if native_i2c_get_vcp(bus_num, ddc::vcp::BRIGHTNESS).is_some() {
                        let friendly = parse_edid_name(&dir.join("edid"))
                            .unwrap_or_else(|| format!("External Display ({connector})"));
                        found.push((bus_num.to_string(), friendly));
                    }
                }
            }
        }
    }
    found
}

fn parse_edid_name(path: &Path) -> Option<String> {
    let edid = fs::read(path).ok()?;
    if edid.len() < 128 {
        return None;
    }
    for block in 0..4 {
        let off = 54 + block * 18;
        if edid[off] == 0 && edid[off + 1] == 0 && edid[off + 2] == 0 && edid[off + 3] == 0xFC {
            let raw = &edid[off + 5..off + 18];
            let s = String::from_utf8_lossy(raw)
                .trim_matches(|c: char| c == '\n' || c == '\r' || c == '\0' || c.is_whitespace())
                .to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}
