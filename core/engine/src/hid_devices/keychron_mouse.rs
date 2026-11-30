//! Keychron M3 Mini over its 4K receiver, USB cable or Bluetooth.

use super::*;

/// Routed requests reach the mouse through the receiver. Each one keeps the mouse awake, and an awake
/// mouse reports pointer activity that stops the computer idling, so the mouse is read once per link
/// and its battery only every `KEYCHRON_POWER_REFRESH`.
const KEYCHRON_POWER_REFRESH: Duration = Duration::from_secs(10 * 60);
/// After a linked mouse fails to answer (asleep), wait this long before asking again.
const KEYCHRON_ASLEEP_RETRY: Duration = Duration::from_secs(30);
/// The receiver and cable answer within milliseconds; an awake mouse through the receiver too.
const KEYCHRON_TIMEOUT_MS: i32 = 1000;
const KEYCHRON_ROUTED_TIMEOUT_MS: i32 = 300;

pub(super) struct KeychronLink {
    dev: Box<dyn HidTransport + Send>,
    routed: bool,
    /// Settings and power were read during this link.
    loaded: bool,
    last_power: Option<Instant>,
    retry_after: Option<Instant>,
}

impl HidManager {
    /// `Err` means the handle itself failed (device gone or re-enumerated); `Ok(None)` is no reply.
    pub(super) fn keychron_request(dev: &dyn HidTransport, pkt: &[u8; 64]) -> Result<Option<Vec<u8>>, ()> {
        let mut with_id = [0u8; 65];
        with_id[0] = 0x00;
        with_id[1..].copy_from_slice(pkt);
        dev.write(&with_id).map_err(|_| ())?;
        let timeout = if pkt[0] & keychron::ROUTE_BIT != 0 {
            KEYCHRON_ROUTED_TIMEOUT_MS
        } else {
            KEYCHRON_TIMEOUT_MS
        };
        let mut buf = [0u8; 65];
        for _ in 0..8 {
            let n = dev.read_timeout(&mut buf, timeout).map_err(|_| ())?;
            if n == 0 {
                return Ok(None);
            }
            let slice = Self::keychron_report(&buf, n);
            if keychron::is_reply(slice, pkt) {
                return Ok(Some(slice.to_vec()));
            }
        }
        Ok(None)
    }

    pub(super) fn keychron_report(buf: &[u8; 65], n: usize) -> &[u8] {
        if n == 65 && buf[0] == 0 {
            &buf[1..65]
        } else {
            &buf[..n]
        }
    }

    /// Sends one request on the open handle for `path`. A failed handle is dropped, so the next
    /// scan opens the device again.
    pub(super) fn keychron_send(&mut self, path: &str, pkt: &[u8; 64]) -> Option<Vec<u8>> {
        let link = self.keychron_links.get(path)?;
        match Self::keychron_request(link.dev.as_ref(), pkt) {
            Ok(reply) => reply,
            Err(()) => {
                self.keychron_links.remove(path);
                None
            }
        }
    }

    /// Handles the reports the receiver and mouse sent on their own since the last read:
    /// the receiver's link changes, and the mouse's power reports (DPI button, charging).
    pub(super) fn drain_keychron_reports(&mut self, path: &str) {
        let Some(link) = self.keychron_links.get(path) else {
            return;
        };
        let routed = link.routed;
        let mut reports = Vec::new();
        let mut buf = [0u8; 65];
        let mut failed = false;
        for _ in 0..64 {
            match link.dev.read_timeout(&mut buf, 0) {
                Ok(n) if n > 0 => reports.push(Self::keychron_report(&buf, n).to_vec()),
                Ok(_) => break,
                Err(_) => {
                    failed = true;
                    break;
                }
            }
        }
        if failed {
            self.keychron_links.remove(path);
            return;
        }
        for report in reports {
            if report.len() <= 4 || report[3] != keychron::Command::POWER.sub {
                continue;
            }
            if report[0] & !keychron::ROUTE_BIT != keychron::Command::POWER.id {
                continue;
            }
            let from_receiver = routed && report[0] & keychron::ROUTE_BIT == 0;
            if from_receiver {
                // The mouse joined the receiver (woke, or came back from cable or Bluetooth) or left it.
                if let Some(link) = self.keychron_links.get_mut(path) {
                    link.loaded = false;
                    link.retry_after = None;
                }
            } else if let Some(power) = keychron::PowerReply::parse(&report) {
                self.apply_keychron_power(path, power);
            }
        }
    }

    pub(super) fn apply_keychron_power(&mut self, path: &str, power: keychron::PowerReply) {
        let mouse = &mut self.state.keychron_m3_mini;
        mouse.battery_percent = power.percent;
        mouse.is_charging = power.is_charging;
        mouse.active_stage = power.active_stage;
        if let Some(max_hz) = power.max_report_rate_hz {
            mouse.max_report_rate_hz = max_hz;
        }
        if let Some(block) = self.keychron_settings_block.as_mut() {
            let count = block.stage_count();
            block.set_active_stage(power.active_stage.min(count.saturating_sub(1) as u8));
        }
        if let Some(link) = self.keychron_links.get_mut(path) {
            link.last_power = Some(Instant::now());
        }
    }

    pub(super) fn read_keychron_power(&mut self, path: &str, routed: bool) -> Option<keychron::PowerReply> {
        let pkt = keychron::packet(keychron::Command::POWER, routed, &[]);
        let reply = self.keychron_send(path, &pkt);
        let power = reply.as_deref().and_then(keychron::PowerReply::parse);
        match power {
            Some(power) => self.apply_keychron_power(path, power),
            None => {
                if let Some(link) = self.keychron_links.get_mut(path) {
                    link.retry_after = Some(Instant::now() + KEYCHRON_ASLEEP_RETRY);
                }
            }
        }
        power
    }

    pub(super) fn probe_keychron(&mut self, path: &str, routed: bool, seen: &mut ScanSeen) {
        if !self.ensure_keychron_link(path, routed) {
            return;
        }
        self.drain_keychron_reports(path);
        if !self.keychron_links.contains_key(path) {
            // The old handle failed (replug or resume); the next scan opens a fresh one.
            return;
        }

        // On the 4K Link receiver, first ask the receiver itself whether a mouse is linked
        // (it answers even while the mouse sleeps).
        if routed {
            let link_pkt = keychron::packet(keychron::Command::POWER, false, &[]);
            let Some(link_rep) = self.keychron_send(path, &link_pkt) else {
                return;
            };
            if link_rep.get(4).copied() != Some(keychron::LINKED_STATE) {
                if let Some(link) = self.keychron_links.get_mut(path) {
                    link.loaded = false;
                    link.retry_after = None;
                }
                return;
            }
        }

        let forced = self.forced_scan;
        let now = Instant::now();
        let (loaded, last_power, retry_after) = match self.keychron_links.get(path) {
            Some(link) => (link.loaded, link.last_power, link.retry_after),
            None => return,
        };

        // Already read during this link: keep the cached state rather than waking the mouse.
        if loaded && !forced {
            self.mark_keychron_seen(path, routed, seen);
            if !retry_after.is_some_and(|at| now < at) {
                self.flush_keychron_pending(path, routed);
            }
            let power_due = last_power.is_none_or(|at| now.duration_since(at) >= KEYCHRON_POWER_REFRESH);
            let asleep = retry_after.is_some_and(|at| now < at);
            if power_due && !asleep {
                self.read_keychron_power(path, routed);
            }
            return;
        }
        // Linked but asleep at the last try: don't ask again on every scan.
        if !forced && retry_after.is_some_and(|at| now < at) {
            self.mark_keychron_seen(path, routed, seen);
            return;
        }

        if routed {
            // If awake, verify it is actually an M3 Mini 4K (model ID 0x0622).
            let ver_pkt = keychron::packet(keychron::Command::VERSION, true, &[]);
            if let Some(ver_rep) = self.keychron_send(path, &ver_pkt) {
                if ver_rep.len() > 5 {
                    let model = u16::from_le_bytes([ver_rep[4], ver_rep[5]]);
                    if model != 0 && model != keychron::M3_MINI_MODEL_ID {
                        return;
                    }
                }
            }
        }

        self.mark_keychron_seen(path, routed, seen);

        // Nothing answering means the mouse is linked on the receiver, just asleep right now.
        let Some(power) = self.read_keychron_power(path, routed) else {
            return;
        };

        // A change the mouse missed while dozing: send it now rather than reading the old values back.
        if self.flush_keychron_pending(path, routed) {
            if let Some(link) = self.keychron_links.get_mut(path) {
                link.loaded = true;
                link.retry_after = None;
            }
            #[cfg(target_os = "macos")]
            self.read_keychron_buttons(path, routed);
            return;
        }

        let settings_pkt = keychron::packet(keychron::Command::READ_SETTINGS, routed, &[]);
        let Some(rep) = self.keychron_send(path, &settings_pkt) else {
            return;
        };
        let Some(mut block) = KeychronSettingsBlock::parse(&rep) else {
            return;
        };
        let count = block.stage_count();
        self.state.keychron_m3_mini.stage_dpis = (0..count).map(|i| block.dpi(i)).collect();
        let stage = power.active_stage.min(count.saturating_sub(1) as u8);
        block.set_active_stage(stage);
        self.state.keychron_m3_mini.active_stage = stage;
        if let Some(hz) = block.report_rate_hz() {
            self.state.keychron_m3_mini.report_rate_hz = hz;
        }
        self.state.keychron_m3_mini.lift_off_mm = block.lift_off_mm();
        self.state.keychron_m3_mini.motion_sync = block.motion_sync();
        self.state.keychron_m3_mini.angle_snapping = block.angle_snapping();
        self.keychron_settings_block = Some(block);
        if let Some(link) = self.keychron_links.get_mut(path) {
            link.loaded = true;
            link.retry_after = None;
        }
        #[cfg(target_os = "macos")]
        self.read_keychron_buttons(path, routed);
    }

    /// Writes and saves a settings block. True if the mouse took it.
    pub(super) fn write_keychron_settings(&mut self, path: &str, routed: bool, block: &KeychronSettingsBlock) -> bool {
        let write_pkt = keychron::packet(keychron::Command::WRITE_SETTINGS, routed, &block.raw);
        if self.keychron_send(path, &write_pkt).is_none() {
            return false;
        }
        let save_pkt = keychron::packet(keychron::Command::SAVE, routed, &[]);
        let _ = self.keychron_send(path, &save_pkt);
        true
    }

    /// Retries a write the mouse missed. True if one was pending for `path` and it went through.
    pub(super) fn flush_keychron_pending(&mut self, path: &str, routed: bool) -> bool {
        let Some((pending_path, block)) = self.keychron_pending_write.clone() else {
            return false;
        };
        if pending_path != path || !self.write_keychron_settings(path, routed, &block) {
            return false;
        }
        self.keychron_settings_block = Some(block);
        self.keychron_pending_write = None;
        true
    }

    pub(super) fn mark_keychron_seen(&mut self, path: &str, routed: bool, seen: &mut ScanSeen) {
        seen.keychron = true;
        self.keychron_path = Some((path.to_string(), routed));
        self.state.keychron_m3_mini.connected = true;
        self.state.keychron_m3_mini.connection = Some(if routed {
            AccessoryConnection::Wireless4k
        } else {
            AccessoryConnection::UsbWired
        });
    }

    /// The side buttons are only remapped on macOS; elsewhere they work as buttons 4 and 5.
    #[cfg(target_os = "macos")]
    pub(super) fn read_keychron_buttons(&mut self, path: &str, routed: bool) {
        let packet = keychron::packet(keychron::Command::READ_BUTTONS, routed, &[]);
        let Some(reply) = self.keychron_send(path, &packet) else {
            return;
        };
        if let Some(entry) = keychron::button_entry(&reply, keychron::BUTTON_BACK) {
            if let Some(action) = crate::input_perform::action_for_keychron(entry, true) {
                self.state.keychron_m3_mini.back_button_action = action;
            }
        }
        if let Some(entry) = keychron::button_entry(&reply, keychron::BUTTON_FORWARD) {
            if let Some(action) = crate::input_perform::action_for_keychron(entry, false) {
                self.state.keychron_m3_mini.forward_button_action = action;
            }
        }
    }

    /// The open handle for `path`, kept from an earlier scan or opened now. False if it can't be opened.
    pub(super) fn ensure_keychron_link(&mut self, path: &str, routed: bool) -> bool {
        if self.keychron_links.contains_key(path) {
            return true;
        }
        let Some(dev) = self.open_path(path) else {
            return false;
        };
        self.keychron_links.insert(
            path.to_string(),
            KeychronLink {
                dev: Box::new(dev),
                routed,
                loaded: false,
                last_power: None,
                retry_after: None,
            },
        );
        true
    }

    pub fn set_keychron_settings(
        &mut self,
        active_stage: u8,
        dpi: u16,
        report_rate_hz: u16,
        lift_off_mm: u8,
        motion_sync: bool,
        angle_snapping: bool,
    ) {
        if self.state.keychron_m3_mini.connection == Some(AccessoryConnection::BluetoothLe)
            && self.keychron_path.is_none()
        {
            return;
        }
        let link = self
            .keychron_path
            .clone()
            .filter(|(path, routed)| self.ensure_keychron_link(path, *routed));

        // The UI sends back the stage it last showed. If that isn't a stage change, use the mouse's
        // current stage instead, so a change made with the DPI button isn't undone.
        let shown_stage = self.state.keychron_m3_mini.active_stage;
        if let Some((path, routed)) = &link {
            self.drain_keychron_reports(path);
            let stale = self
                .keychron_links
                .get(path.as_str())
                .and_then(|l| l.last_power)
                .is_none_or(|at| at.elapsed() > Duration::from_secs(5));
            if active_stage == shown_stage && stale {
                self.read_keychron_power(path, *routed);
            }
        }
        let shown_dpi = self
            .state
            .keychron_m3_mini
            .stage_dpis
            .get(shown_stage as usize)
            .copied();
        let (active_stage, dpi) = if active_stage == shown_stage {
            let actual = self.state.keychron_m3_mini.active_stage;
            // The DPI sent is the shown stage's. If the user didn't change it, keep the actual
            // stage's own DPI rather than copying the shown one into it.
            let dpi = if actual != shown_stage && Some(dpi) == shown_dpi {
                self.state
                    .keychron_m3_mini
                    .stage_dpis
                    .get(actual as usize)
                    .copied()
                    .unwrap_or(dpi)
            } else {
                dpi
            };
            (actual, dpi)
        } else {
            (active_stage, dpi)
        };

        let clamped_dpi = keychron::clamp_dpi(dpi);
        self.state.keychron_m3_mini.active_stage = active_stage;
        if let Some(slot) = self
            .state
            .keychron_m3_mini
            .stage_dpis
            .get_mut(active_stage as usize)
        {
            *slot = clamped_dpi;
        }
        self.state.keychron_m3_mini.report_rate_hz = report_rate_hz;
        self.state.keychron_m3_mini.lift_off_mm = lift_off_mm.clamp(1, 2);
        self.state.keychron_m3_mini.motion_sync = motion_sync;
        self.state.keychron_m3_mini.angle_snapping = angle_snapping;

        let (Some((path, routed)), Some(mut block)) = (link, self.keychron_settings_block.clone())
        else {
            return;
        };
        block.set_active_stage(active_stage);
        block.set_dpi(active_stage as usize, clamped_dpi);
        block.set_report_rate_hz(report_rate_hz);
        block.set_lift_off_mm(lift_off_mm);
        block.set_motion_sync(motion_sync);
        block.set_angle_snapping(angle_snapping);
        self.keychron_settings_block = Some(block.clone());

        // One try only: this runs under the `hid` lock, which the snapshot and every other setter
        // wait for. A dozing mouse missed it: keep it, and the next scan sends it again once the
        // mouse answers (`flush_keychron_pending`).
        let written = self.write_keychron_settings(&path, routed, &block);
        self.keychron_pending_write = (!written).then_some((path, block));
    }

    pub fn set_keychron_side_buttons(
        &mut self,
        back_button: AccessoryButtonAction,
        forward_button: AccessoryButtonAction,
    ) {
        if self.state.keychron_m3_mini.connection == Some(AccessoryConnection::BluetoothLe)
            && self.keychron_path.is_none()
        {
            return;
        }
        self.state.keychron_m3_mini.back_button_action = back_button;
        self.state.keychron_m3_mini.forward_button_action = forward_button;
        #[cfg(target_os = "macos")]
        if let Some((path, routed)) = self.keychron_path.clone() {
            if self.ensure_keychron_link(&path, routed) {
                for (back, action) in [(true, back_button), (false, forward_button)] {
                    let Some(assignment) = crate::input_perform::keychron_assignment(action, back)
                    else {
                        continue;
                    };
                    let slot: u8 = if back { 3 } else { 4 };
                    let mut payload = vec![slot];
                    payload.extend_from_slice(&assignment);
                    let packet =
                        keychron::packet(keychron::Command::WRITE_BUTTON, routed, &payload);
                    let _ = self.keychron_send(&path, &packet);
                }
                let save = keychron::packet(keychron::Command::SAVE, routed, &[]);
                let _ = self.keychron_send(&path, &save);
                self.read_keychron_buttons(&path, routed);
            }
        }
        accessory_store::save(&self.state, &self.stored);
    }
}

/// The Keychron link against the recorded traffic in `core/protocols/fixtures`.
#[cfg(test)]
mod replay_tests {
    use std::sync::Arc;

    use super::*;
    use crate::hid_transport::replay::{Replay, Scripted};
    use aeron_protocols::trace::{fixture, Trace};

    fn link(manager: &mut HidManager, replay: &Arc<Replay>, loaded: bool) {
        manager.keychron_links.insert(
            "rx".to_string(),
            KeychronLink {
                dev: Box::new(Arc::clone(replay)),
                routed: true,
                loaded,
                last_power: None,
                retry_after: None,
            },
        );
    }

    #[test]
    fn receiver_scan_reads_power_and_settings_once_per_link() {
        let replay = Replay::shared(fixture("keychron_m3_mini_receiver_scan"));
        #[cfg(target_os = "macos")]
        replay.then(fixture("keychron_m3_mini_buttons_asleep"));
        let mut manager = HidManager::for_tests();
        link(&mut manager, &replay, false);
        let mut seen = ScanSeen::default();
        manager.probe_keychron("rx", true, &mut seen);
        replay.assert_done();

        assert!(seen.keychron);
        assert_eq!(manager.keychron_path, Some(("rx".to_string(), true)));
        let mouse = &manager.state.keychron_m3_mini;
        assert!(mouse.connected);
        assert_eq!(mouse.connection, Some(AccessoryConnection::Wireless4k));
        assert_eq!(mouse.battery_percent, Some(75));
        assert!(!mouse.is_charging);
        assert_eq!(mouse.max_report_rate_hz, 4000);
        assert_eq!(mouse.stage_dpis, [400, 800, 1600, 3200, 6400]);
        assert_eq!(mouse.active_stage, 2);
        assert_eq!(mouse.report_rate_hz, 1000);
        assert_eq!(mouse.lift_off_mm, 1);
        assert!(mouse.motion_sync);
        assert!(!mouse.angle_snapping);
        assert!(manager.keychron_settings_block.is_some());
        let link = &manager.keychron_links["rx"];
        assert!(link.loaded);
        assert!(link.last_power.is_some());
    }

    #[test]
    fn a_loaded_link_only_asks_the_receiver() {
        // Already read during this link and power is fresh: one receiver query, the mouse is left asleep.
        let mut trace = fixture("keychron_m3_mini_receiver_scan");
        trace.exchanges.truncate(1);
        let replay = Replay::shared(trace);
        let mut manager = HidManager::for_tests();
        link(&mut manager, &replay, true);
        manager.keychron_links.get_mut("rx").unwrap().last_power = Some(Instant::now());
        let mut seen = ScanSeen::default();
        manager.probe_keychron("rx", true, &mut seen);
        replay.assert_done();
        assert!(seen.keychron);
    }

    #[test]
    fn buffered_reports_apply_the_dpi_button_and_notice_the_mouse_leaving() {
        let replay = Replay::shared(fixture("keychron_m3_mini_buffered_reports"));
        let mut manager = HidManager::for_tests();
        link(&mut manager, &replay, true);
        manager.drain_keychron_reports("rx");
        replay.assert_done();

        let mouse = &manager.state.keychron_m3_mini;
        assert_eq!(mouse.battery_percent, Some(90));
        assert!(mouse.is_charging);
        assert_eq!(mouse.active_stage, 3);
        assert!(!manager.keychron_links["rx"].loaded, "read again on the next link");
    }

    #[test]
    fn a_failed_read_drops_the_handle() {
        let replay = Replay::shared(
            Trace::parse(&format!(
                "> 00 {}\n< error\n",
                aeron_protocols::trace::hex(&keychron::packet(keychron::Command::POWER, false, &[]))
            ))
            .unwrap(),
        );
        let mut manager = HidManager::for_tests();
        link(&mut manager, &replay, true);
        let pkt = keychron::packet(keychron::Command::POWER, false, &[]);
        assert_eq!(manager.keychron_send("rx", &pkt), None);
        replay.assert_done();
        assert!(!manager.keychron_links.contains_key("rx"), "the next scan opens it again");
    }

    #[test]
    fn a_settings_write_the_mouse_misses_is_tried_once_and_kept_for_the_next_scan() {
        // Read the mouse while it is awake.
        let replay = Replay::shared(fixture("keychron_m3_mini_receiver_scan"));
        #[cfg(target_os = "macos")]
        replay.then(fixture("keychron_m3_mini_buttons_asleep"));
        let mut manager = HidManager::for_tests();
        link(&mut manager, &replay, false);
        manager.probe_keychron("rx", true, &mut ScanSeen::default());
        replay.assert_done();

        // Then it dozes off: it takes the write but answers nothing.
        let writes = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = Arc::clone(&writes);
        manager.keychron_links.get_mut("rx").unwrap().dev = Box::new(Scripted::new(move |report: &[u8]| {
            seen.lock().unwrap().push(report.to_vec());
            Vec::new()
        }));
        manager.set_keychron_settings(2, 3200, 1000, 1, true, false);

        let write = keychron::packet(keychron::Command::WRITE_SETTINGS, true, &[]);
        let writes = writes.lock().unwrap();
        let tries = writes.iter().filter(|report| report[1] == write[0] && report[3] == write[2]).count();
        assert_eq!(tries, 1, "no second try while the setter holds the lock");
        let (path, block) = manager.keychron_pending_write.clone().expect("kept for the next scan");
        assert_eq!(path, "rx");
        assert_eq!(block.dpi(2), 3200);
        assert_eq!(manager.state.keychron_m3_mini.stage_dpis[2], 3200, "the UI shows what was asked for");
    }

    #[test]
    fn the_next_scan_sends_a_pending_settings_write() {
        let replay = Replay::shared(fixture("keychron_m3_mini_receiver_scan"));
        #[cfg(target_os = "macos")]
        replay.then(fixture("keychron_m3_mini_buttons_asleep"));
        let mut manager = HidManager::for_tests();
        link(&mut manager, &replay, false);
        manager.probe_keychron("rx", true, &mut ScanSeen::default());
        let mut block = manager.keychron_settings_block.clone().unwrap();
        block.set_dpi(2, 3200);
        manager.keychron_pending_write = Some(("rx".to_string(), block.clone()));

        // Awake again: every request is answered with its own header.
        let writes = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = Arc::clone(&writes);
        manager.keychron_links.get_mut("rx").unwrap().dev = Box::new(Scripted::new(move |report: &[u8]| {
            seen.lock().unwrap().push(report.to_vec());
            let mut reply = report[1..].to_vec();
            if report[1] == keychron::Command::POWER.id {
                reply[4] = keychron::LINKED_STATE;
            }
            vec![reply]
        }));
        manager.probe_keychron("rx", true, &mut ScanSeen::default());

        let write = keychron::packet(keychron::Command::WRITE_SETTINGS, true, &block.raw);
        assert!(writes.lock().unwrap().iter().any(|report| report[1..] == write), "the pending block was written");
        assert!(manager.keychron_pending_write.is_none());
    }
}
