//! Razer Thunderbolt dock: Chroma lighting and its serial and firmware.

use super::*;

impl HidManager {
    pub(super) fn razer_request(&self, dev: &HidDevice, pkt: &[u8; 90]) -> Option<Vec<u8>> {
        let mut req = [0u8; 91];
        req[0] = 0x00;
        req[1..].copy_from_slice(pkt);
        dev.send_feature_report(&req).ok()?;
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(12));
            let mut rep = [0u8; 91];
            rep[0] = 0x00;
            let n = dev.get_feature_report(&mut rep).ok()?;
            let body = if n >= 91 { &rep[1..91] } else { &rep[..n] };
            match razer_chroma::status_of(body, pkt) {
                Some(ReplyStatus::Success) => return Some(body.to_vec()),
                Some(ReplyStatus::Busy) | None => continue,
                _ => return None,
            }
        }
        None
    }

    pub(super) fn probe_razer_dock(&mut self, path: &str, seen: &mut ScanSeen) {
        let Some(dev) = self.open_path(path) else {
            return;
        };
        seen.razer_dock_hid = true;
        self.razer_dock_path = Some(path.to_string());
        self.state.razer_dock.connected = true;

        if let Some(rep) = self.razer_request(
            &dev,
            &razer_chroma::packet(razer_chroma::Command::FIRMWARE, &[]),
        ) {
            self.state.razer_dock.firmware = razer_chroma::parse_firmware(&rep);
        }
        if let Some(rep) = self.razer_request(
            &dev,
            &razer_chroma::packet(razer_chroma::Command::SERIAL, &[]),
        ) {
            self.state.razer_dock.serial_number = razer_chroma::parse_serial(&rep);
        }
        if let Some(rep) = self.razer_request(&dev, &razer_chroma::get_brightness_packet()) {
            self.state.razer_dock.brightness = razer_chroma::parse_brightness(&rep);
        }
        if let Some(rep) = self.razer_request(&dev, &razer_chroma::get_effect_packet()) {
            let prev = self.state.razer_dock.lighting.clone().unwrap_or_default();
            self.state.razer_dock.lighting = razer_chroma::parse_lighting(&rep, &prev);
        }
    }

    // MARK: - Device Mutators

    pub fn set_razer_dock_lighting(
        &mut self,
        brightness: Option<u8>,
        lighting: Option<RazerLighting>,
    ) {
        if let Some(b) = brightness {
            self.state.razer_dock.brightness = Some(b);
        }
        if let Some(ref l) = lighting {
            self.state.razer_dock.lighting = Some(l.clone());
        }
        if let Some(ref path) = self.razer_dock_path.clone() {
            if let Some(dev) = self.open_path(path) {
                if let Some(ref l) = lighting {
                    if let Some(pkt) = razer_chroma::set_effect_packet(l) {
                        let _ = self.razer_request(&dev, &pkt);
                    }
                }
                if let Some(b) = brightness {
                    let pkt = razer_chroma::set_brightness_packet(b);
                    let _ = self.razer_request(&dev, &pkt);
                }
            }
        } else {
            debug!("Razer dock lighting updated in state (hardware not attached)");
        }
    }
}
