//! Razer Thunderbolt dock: Chroma lighting and its serial and firmware.

use super::*;

impl HidManager {
    pub(super) fn razer_request(dev: &dyn HidTransport, pkt: &[u8; 90]) -> Option<Vec<u8>> {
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
        let Some(dev) = self.take_probe_handle(path) else {
            return;
        };
        self.probe_razer_dock_on(&dev, path, seen);
        self.keep_probe_handle(path, dev);
    }

    pub(super) fn probe_razer_dock_on(&mut self, dev: &dyn HidTransport, path: &str, seen: &mut ScanSeen) {
        seen.razer_dock_hid = true;
        self.razer_dock_path = Some(path.to_string());
        self.state.razer_dock.connected = true;

        if let Some(rep) = Self::razer_request(
            dev,
            &razer_chroma::packet(razer_chroma::Command::FIRMWARE, &[]),
        ) {
            self.state.razer_dock.firmware = razer_chroma::parse_firmware(&rep);
        }
        if let Some(rep) = Self::razer_request(
            dev,
            &razer_chroma::packet(razer_chroma::Command::SERIAL, &[]),
        ) {
            self.state.razer_dock.serial_number = razer_chroma::parse_serial(&rep);
        }
        if let Some(rep) = Self::razer_request(dev, &razer_chroma::get_brightness_packet()) {
            self.state.razer_dock.brightness = razer_chroma::parse_brightness(&rep);
        }
        if let Some(rep) = Self::razer_request(dev, &razer_chroma::get_effect_packet()) {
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
                        let _ = Self::razer_request(&dev, &pkt);
                    }
                }
                if let Some(b) = brightness {
                    let pkt = razer_chroma::set_brightness_packet(b);
                    let _ = Self::razer_request(&dev, &pkt);
                }
            }
        } else {
            debug!("Razer dock lighting updated in state (hardware not attached)");
        }
    }
}

/// The dock probe against the recorded traffic in `core/protocols/fixtures`.
#[cfg(test)]
mod replay_tests {
    use super::*;
    use crate::hid_transport::replay::Replay;
    use aeron_protocols::razer_chroma::{BreathingStyle, RazerMode, RazerRgb};
    use aeron_protocols::trace::{fixture, Exchange, Incoming, Trace};

    #[test]
    fn dock_probe_reads_firmware_serial_and_lighting() {
        let replay = Replay::new(fixture("razer_dock_probe"));
        let mut manager = HidManager::for_tests();
        let mut seen = ScanSeen::default();
        manager.probe_razer_dock_on(&replay, "dock", &mut seen);
        replay.assert_done();

        assert!(seen.razer_dock_hid);
        assert_eq!(manager.razer_dock_path.as_deref(), Some("dock"));
        let dock = &manager.state.razer_dock;
        assert!(dock.connected);
        assert_eq!(dock.firmware.as_deref(), Some("1.10"));
        assert_eq!(dock.serial_number.as_deref(), Some("PM0000T00000000"));
        assert_eq!(dock.brightness, Some(191));
        let lighting = dock.lighting.clone().unwrap();
        assert_eq!(lighting.mode, Some(RazerMode::Breathing));
        assert_eq!(lighting.breathing, BreathingStyle::Dual);
        assert_eq!(lighting.primary, RazerRgb::RAZER_GREEN);
        assert_eq!(lighting.secondary, RazerRgb::BLUE);
    }

    #[test]
    fn a_refused_command_gets_no_reply() {
        let request = razer_chroma::set_brightness_packet(0x80);
        let mut wire = vec![0x00];
        wire.extend_from_slice(&request);
        let mut refused = wire.clone();
        refused[1] = ReplyStatus::NotSupported as u8;
        let replay = Replay::new(Trace {
            exchanges: vec![Exchange {
                request: Some(wire),
                replies: vec![Incoming::Report(refused)],
                line: 0,
            }],
        });
        assert_eq!(HidManager::razer_request(&replay, &request), None);
        replay.assert_done();
    }
}
