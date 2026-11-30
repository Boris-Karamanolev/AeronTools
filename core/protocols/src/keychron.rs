//! Keychron M3 Mini 4K vendor HID protocol (collection 0xFF0A / 0x01).

use serde::{Deserialize, Serialize};

pub const VENDOR_ID: u16 = 0x3434;
pub const USAGE_PAGE: u16 = 0xFF0A;
pub const USAGE: u16 = 0x01;
pub const RECEIVER_PRODUCT_ID: u16 = 0xD038;
pub const M3_MINI_PRODUCT_ID: u16 = 0xD041;
pub const M3_MINI_MODEL_ID: u16 = 0x0622;

pub const PACKET_LENGTH: usize = 64;
pub const DPI_MIN: u16 = 100;
pub const DPI_MAX: u16 = 26_000;
pub const DPI_STEP: u16 = 50;
pub const STAGE_COUNT: usize = 5;
pub const ROUTE_BIT: u8 = 0x40;
pub const LINKED_STATE: u8 = 0x0A;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    pub id: u8,
    pub length: u8,
    pub sub: u8,
}

impl Command {
    pub const VERSION: Self = Self { id: 0x00, length: 0x81, sub: 0x00 };
    pub const POWER: Self = Self { id: 0x01, length: 0x81, sub: 0x01 };
    pub const READ_SETTINGS: Self = Self { id: 0x04, length: 0x81, sub: 0x01 };
    pub const WRITE_SETTINGS: Self = Self { id: 0x04, length: 0xB5, sub: 0x02 };
    pub const SAVE: Self = Self { id: 0x0A, length: 0x81, sub: 0x01 };
    pub const READ_BUTTONS: Self = Self { id: 0x03, length: 0x81, sub: 0x01 };
    pub const WRITE_BUTTON: Self = Self { id: 0x03, length: 0x85, sub: 0x04 };
}

/// Builds a 64-byte Keychron 4K packet with trailing `0xA1 - sum` checksum.
pub fn packet(cmd: Command, routed: bool, payload: &[u8]) -> [u8; PACKET_LENGTH] {
    let mut pkt = [0u8; PACKET_LENGTH];
    pkt[0] = if routed { cmd.id | ROUTE_BIT } else { cmd.id };
    pkt[2] = cmd.length;
    pkt[3] = cmd.sub;
    let copy_len = payload.len().min(PACKET_LENGTH - 5);
    pkt[4..4 + copy_len].copy_from_slice(&payload[..copy_len]);
    let sum = pkt[..PACKET_LENGTH - 1]
        .iter()
        .fold(0u8, |acc, &b| acc.wrapping_add(b));
    pkt[PACKET_LENGTH - 1] = 0xA1u8.wrapping_sub(sum);
    pkt
}

pub const BUTTON_BACK: usize = 3;
pub const BUTTON_FORWARD: usize = 4;

/// One 4-byte button entry from a `READ_BUTTONS` reply. Slots are the button numbers.
pub fn button_entry(report: &[u8], slot: usize) -> Option<[u8; 4]> {
    let offset = 4 + slot * 4;
    if report.len() < offset + 4 || report[3] != Command::READ_BUTTONS.sub {
        return None;
    }
    let mut entry = [0u8; 4];
    entry.copy_from_slice(&report[offset..offset + 4]);
    Some(entry)
}

pub fn is_reply(report: &[u8], request: &[u8]) -> bool {
    report.len() > 3 && request.len() > 3 && report[0] == request[0] && report[3] == request[3]
}

pub fn report_rate_hz(code: u8) -> Option<u16> {
    (code <= 5).then(|| 125u16 << code)
}

pub fn report_rate_code(hz: u16) -> Option<u8> {
    (0u8..=5).find(|&c| (125u16 << c) == hz)
}

/// The nearest DPI the mouse takes. Clamped before it's rounded to a step: rounding a value
/// near `u16::MAX` up would overflow.
pub fn clamp_dpi(dpi: u16) -> u16 {
    let in_range = dpi.clamp(DPI_MIN, DPI_MAX);
    let rounded = ((in_range as f64 / DPI_STEP as f64).round() as u16) * DPI_STEP;
    rounded.clamp(DPI_MIN, DPI_MAX)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerReply {
    pub percent: Option<u8>,
    pub is_charging: bool,
    pub active_stage: u8,
    pub max_report_rate_hz: Option<u16>,
}

impl PowerReply {
    pub fn parse(report: &[u8]) -> Option<Self> {
        if report.len() <= 8 || report[3] != Command::POWER.sub {
            return None;
        }
        Some(Self {
            percent: (report[6] <= 100).then_some(report[6]),
            is_charging: report[5] != 0,
            active_stage: report[8],
            max_report_rate_hz: report.get(10).copied().and_then(report_rate_hz),
        })
    }
}

/// Raw 52-byte settings block (bytes 4..=55 of the read/write report).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeychronSettingsBlock {
    /// Stored with original report indices [4..=55] mapped to [0..52].
    pub raw: [u8; 52],
}

impl KeychronSettingsBlock {
    const ANGLE_SNAPPING_BIT: u8 = 0x01;
    const MOTION_SYNC_BIT: u8 = 0x20;

    pub fn parse(report: &[u8]) -> Option<Self> {
        if report.len() < 56 || report[3] != Command::READ_SETTINGS.sub {
            return None;
        }
        let mut raw = [0u8; 52];
        raw.copy_from_slice(&report[4..56]);
        Some(Self { raw })
    }

    pub fn stage_count(&self) -> usize {
        (self.raw[6 - 4].count_ones() as usize).clamp(1, STAGE_COUNT)
    }

    /// The stage the mouse is on.
    pub fn active_stage(&self) -> u8 {
        self.raw[7 - 4].min((self.stage_count() - 1) as u8)
    }

    pub fn set_active_stage(&mut self, stage: u8) {
        self.raw[7 - 4] = stage.min((self.stage_count() - 1) as u8);
    }

    /// The DPI the mouse is using: its active stage's.
    pub fn active_dpi(&self) -> u16 {
        self.dpi(self.active_stage() as usize)
    }

    /// Gives every stage the same DPI, so the mouse's DPI button changes nothing. The stage count
    /// and the active stage stay as they are.
    pub fn set_all_dpi(&mut self, dpi: u16) {
        for stage in 0..STAGE_COUNT {
            self.set_dpi(stage, dpi);
        }
    }

    /// Where a stage's DPI entry starts in `raw`. `None` for a stage the mouse doesn't have: the
    /// active stage is a byte the mouse reports.
    fn stage_offset(stage: usize) -> Option<usize> {
        (stage < STAGE_COUNT).then(|| (8 - 4) + stage * 4)
    }

    /// The DPI of a stage, or 0 for a stage the mouse doesn't have.
    pub fn dpi(&self, stage: usize) -> u16 {
        Self::stage_offset(stage)
            .map_or(0, |offset| u16::from_le_bytes([self.raw[offset], self.raw[offset + 1]]))
    }

    /// Sets the DPI of a stage. A stage the mouse doesn't have is left alone.
    pub fn set_dpi(&mut self, stage: usize, dpi: u16) {
        let Some(offset) = Self::stage_offset(stage) else {
            return;
        };
        let clamped = clamp_dpi(dpi);
        let bytes = clamped.to_le_bytes();
        self.raw[offset..offset + 2].copy_from_slice(&bytes);
        self.raw[offset + 2..offset + 4].copy_from_slice(&bytes);
    }

    pub fn report_rate_hz(&self) -> Option<u16> {
        report_rate_hz(self.raw[5 - 4])
    }

    pub fn set_report_rate_hz(&mut self, hz: u16) {
        if let Some(code) = report_rate_code(hz) {
            self.raw[5 - 4] = code;
        }
    }

    pub fn lift_off_mm(&self) -> u8 {
        self.raw[43 - 4]
    }

    pub fn set_lift_off_mm(&mut self, mm: u8) {
        self.raw[43 - 4] = mm.clamp(1, 2);
    }

    pub fn motion_sync(&self) -> bool {
        (self.raw[0] & Self::MOTION_SYNC_BIT) != 0
    }

    pub fn set_motion_sync(&mut self, on: bool) {
        if on {
            self.raw[0] |= Self::MOTION_SYNC_BIT;
        } else {
            self.raw[0] &= !Self::MOTION_SYNC_BIT;
        }
    }

    pub fn angle_snapping(&self) -> bool {
        (self.raw[0] & Self::ANGLE_SNAPPING_BIT) != 0
    }

    pub fn set_angle_snapping(&mut self, on: bool) {
        if on {
            self.raw[0] |= Self::ANGLE_SNAPPING_BIT;
        } else {
            self.raw[0] &= !Self::ANGLE_SNAPPING_BIT;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpi_is_clamped_to_the_range_and_rounded_to_a_step() {
        assert_eq!(clamp_dpi(0), DPI_MIN);
        assert_eq!(clamp_dpi(1624), 1600);
        assert_eq!(clamp_dpi(1625), 1650);
        assert_eq!(clamp_dpi(DPI_MAX), DPI_MAX);
        // Rounding these up to a step doesn't fit in 16 bits.
        assert_eq!(clamp_dpi(65_530), DPI_MAX);
        assert_eq!(clamp_dpi(u16::MAX), DPI_MAX);
    }

    #[test]
    fn a_stage_the_mouse_does_not_have_reads_as_zero_and_is_not_written() {
        let mut block = KeychronSettingsBlock { raw: [0xAB; 52] };
        let before = block.clone();
        for stage in [STAGE_COUNT, 12, 255, usize::MAX] {
            assert_eq!(block.dpi(stage), 0, "stage {stage}");
            block.set_dpi(stage, 1600);
            assert_eq!(block, before, "stage {stage}");
        }
        block.set_dpi(STAGE_COUNT - 1, 1600);
        assert_eq!(block.dpi(STAGE_COUNT - 1), 1600);
    }

    #[test]
    fn one_dpi_goes_to_every_stage_and_nothing_else() {
        let mut block = KeychronSettingsBlock { raw: [0xAB; 52] };
        // Three stages, the last one active.
        block.raw[6 - 4] = 0b0000_0111;
        block.raw[7 - 4] = 2;
        let before = block.clone();
        block.set_all_dpi(1624);

        for stage in 0..STAGE_COUNT {
            assert_eq!(block.dpi(stage), 1600, "stage {stage}");
        }
        assert_eq!(block.active_dpi(), 1600);
        assert_eq!(block.stage_count(), 3);
        assert_eq!(block.active_stage(), 2);
        let stages = (8 - 4)..(8 - 4) + STAGE_COUNT * 4;
        assert_eq!(block.raw[..stages.start], before.raw[..stages.start]);
        assert_eq!(block.raw[stages.end..], before.raw[stages.end..]);
        // X and Y of each stage.
        assert!(block.raw[stages].chunks(2).all(|dpi| dpi == 1600u16.to_le_bytes()));
    }

    #[test]
    fn the_active_stage_is_one_the_mouse_has() {
        let mut block = KeychronSettingsBlock { raw: [0; 52] };
        block.raw[6 - 4] = 0b0000_0011;
        block.raw[7 - 4] = 9;
        block.set_dpi(1, 800);
        assert_eq!(block.active_stage(), 1);
        assert_eq!(block.active_dpi(), 800);
    }

    #[test]
    fn keychron_packet_checksum_and_rate_codes() {
        let pkt = packet(Command::POWER, true, &[]);
        assert_eq!(pkt[0], 0x41);
        let sum = pkt.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
        assert_eq!(sum, 0xA1);
        assert_eq!(report_rate_hz(5), Some(4000));
        assert_eq!(report_rate_code(1000), Some(3));
    }
}

/// Packet builders and reply parsers against the recorded traffic in `fixtures/`.
#[cfg(test)]
mod replay_tests {
    use super::*;
    use crate::trace::fixture;

    /// hidapi writes report ID 0 ahead of the 64-byte packet.
    fn on_wire(pkt: [u8; PACKET_LENGTH]) -> Vec<u8> {
        let mut out = vec![0x00];
        out.extend_from_slice(&pkt);
        out
    }

    #[test]
    fn receiver_scan_link_version_power_and_settings() {
        let trace = fixture("keychron_m3_mini_receiver_scan");
        let link_pkt = packet(Command::POWER, false, &[]);
        let link = trace.reply_to(&on_wire(link_pkt)).unwrap();
        assert!(is_reply(link, &link_pkt));
        assert_eq!(link[4], LINKED_STATE);

        let version_pkt = packet(Command::VERSION, true, &[]);
        let version = trace.reply_to(&on_wire(version_pkt)).unwrap();
        assert!(is_reply(version, &version_pkt));
        assert_eq!(u16::from_le_bytes([version[4], version[5]]), M3_MINI_MODEL_ID);

        let power_pkt = packet(Command::POWER, true, &[]);
        let power = trace.reply_to(&on_wire(power_pkt)).unwrap();
        assert!(is_reply(power, &power_pkt));
        // The receiver's own power reply is not the routed one.
        assert!(!is_reply(link, &power_pkt));
        assert_eq!(
            PowerReply::parse(power),
            Some(PowerReply { percent: Some(75), is_charging: false, active_stage: 2, max_report_rate_hz: Some(4000) })
        );

        let settings_pkt = packet(Command::READ_SETTINGS, true, &[]);
        let block = KeychronSettingsBlock::parse(trace.reply_to(&on_wire(settings_pkt)).unwrap()).unwrap();
        assert_eq!(block.stage_count(), 5);
        assert_eq!(block.active_stage(), 2);
        assert_eq!(block.active_dpi(), 1600);
        assert_eq!((0..5).map(|i| block.dpi(i)).collect::<Vec<_>>(), [400, 800, 1600, 3200, 6400]);
        assert_eq!(block.report_rate_hz(), Some(1000));
        assert_eq!(block.lift_off_mm(), 1);
        assert!(block.motion_sync());
        assert!(!block.angle_snapping());

        // Writing back unchanged values leaves the block as read.
        let mut copy = block.clone();
        copy.set_dpi(2, 1600);
        copy.set_report_rate_hz(1000);
        copy.set_motion_sync(true);
        copy.set_angle_snapping(false);
        assert_eq!(copy, block);
    }

    #[test]
    fn every_recorded_packet_carries_a_valid_checksum() {
        for name in ["keychron_m3_mini_receiver_scan", "keychron_m3_mini_buffered_reports", "keychron_m3_mini_buttons_asleep"] {
            let trace = fixture(name);
            let requests = trace.exchanges.iter().filter_map(|e| e.request.as_deref()).map(|r| &r[1..]);
            for pkt in requests.chain(trace.reports()) {
                assert_eq!(pkt.len(), PACKET_LENGTH, "{name}");
                assert_eq!(pkt.iter().fold(0u8, |acc, &b| acc.wrapping_add(b)), 0xA1, "{name}");
            }
        }
    }

    #[test]
    fn buffered_power_report_from_the_dpi_button() {
        let trace = fixture("keychron_m3_mini_buffered_reports");
        let reports = trace.reports();
        assert_eq!(reports[0][0], Command::POWER.id | ROUTE_BIT);
        assert_eq!(
            PowerReply::parse(reports[0]),
            Some(PowerReply { percent: Some(90), is_charging: true, active_stage: 3, max_report_rate_hz: Some(4000) })
        );
        assert_eq!(reports[1][0] & ROUTE_BIT, 0, "from the receiver itself");
        assert_ne!(reports[1][4], LINKED_STATE);
    }
}
