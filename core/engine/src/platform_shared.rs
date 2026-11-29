//! Small helpers the Linux and Windows backends share.

use aeron_protocols::models::GameModePolicy;

/// Whether Game Mode counts as on: a forced policy decides, otherwise what the system reports.
pub(crate) fn game_mode_active(policy: GameModePolicy, detected: bool) -> bool {
    match policy {
        GameModePolicy::ForcedOn => true,
        GameModePolicy::ForcedOff => false,
        GameModePolicy::Automatic => detected,
    }
}

/// A USB location id in the macOS layout the dock topology expects: the bus in the top byte, then
/// one nibble per port down the chain.
pub(crate) fn encode_location_id(bus: u32, port_chain: &[u8]) -> u32 {
    let mut loc = (bus & 0xFF) << 24;
    for (i, &port) in port_chain.iter().take(6).enumerate() {
        let shift = 20 - (i as u32 * 4);
        loc |= ((port as u32) & 0x0F) << shift;
    }
    loc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn location_id_packs_bus_and_ports() {
        assert_eq!(encode_location_id(2, &[1, 4, 3]), 0x0214_3000);
        assert_eq!(encode_location_id(0x1FF, &[]), 0xFF00_0000);
        // Only six ports fit below the bus byte.
        assert_eq!(encode_location_id(1, &[1, 2, 3, 4, 5, 6, 7]), 0x0112_3456);
    }

    #[test]
    fn forced_policy_overrides_detection() {
        assert!(game_mode_active(GameModePolicy::ForcedOn, false));
        assert!(!game_mode_active(GameModePolicy::ForcedOff, true));
        assert!(game_mode_active(GameModePolicy::Automatic, true));
        assert!(!game_mode_active(GameModePolicy::Automatic, false));
    }
}
