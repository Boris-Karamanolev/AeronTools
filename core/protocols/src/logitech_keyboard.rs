//! Logitech MX & G keyboard HID++ 2.0 features: Backlight2 (0x1982), FnInversion (0x40A3),
//! ChangeHost (0x1814), RGB Effects (0x8071), Brightness Control (0x8040), Game Mode (0x4523).

use serde::{Deserialize, Serialize};

pub const FEATURE_BACKLIGHT: u16 = 0x1982;
pub const FEATURE_FN_INVERSION: u16 = 0x40A3;
pub const FEATURE_CHANGE_HOST: u16 = 0x1814;
pub const FEATURE_RGB_EFFECTS: u16 = 0x8071;
pub const FEATURE_BRIGHTNESS_CONTROL: u16 = 0x8040;
pub const FEATURE_GAME_MODE: u16 = 0x4523;

/// RGB Effects function 5 (software control of the lighting) parameters, as G HUB sends them
/// (docs/G515_LIGHTING_PROTOCOL.md). Reading them back: `[00 00 00]`.
pub const LIGHTING_CONTROL_READ: [u8; 3] = [0x00, 0x00, 0x00];
/// Takes the lighting from the onboard profile. Sent once, and only if the keyboard doesn't
/// already report host control: never with each effect, since that makes the keyboard report
/// itself idle and fall back to its onboard lighting.
pub const LIGHTING_TAKE_OVER: [u8; 3] = [0x01, 0x03, 0x07];
/// The answer to the keyboard's "active" event, sent before the effect again.
pub const LIGHTING_ACTIVE: [u8; 3] = [0x01, 0x03, 0x05];
/// The answer to the keyboard's "inactive" event, sent before the effect again.
pub const LIGHTING_INACTIVE: [u8; 3] = [0x01, 0x03, 0x03];

/// RGB Effects function 8 (lighting power mode) parameters: normal, and the lights-off mode
/// G HUB puts the keyboard in after its sleep delay.
pub const LIGHTING_POWER_ON: [u8; 2] = [0x01, 0x01];
pub const LIGHTING_POWER_OFF: [u8; 2] = [0x01, 0x03];

/// The share of the chosen lighting shown while the keyboard is idle, in percent: G HUB's
/// default power-saving brightness.
pub const IDLE_LIGHTING_LEVEL: u8 = 50;

/// True if a function-5 read reply says the host already controls the lighting.
pub fn is_host_lighting_control(reply: &[u8]) -> bool {
    reply.get(5) == Some(&0x03)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreBacklightEffect"))]
#[serde(rename_all = "camelCase")]
pub enum BacklightEffect {
    StaticLight = 0,
    Breathing = 2,
    Contrast = 3,
    Reaction = 4,
    Random = 5,
    Waves = 6,
}

impl BacklightEffect {
    pub const ALL: &'static [BacklightEffect] = &[
        Self::StaticLight,
        Self::Contrast,
        Self::Breathing,
        Self::Waves,
        Self::Reaction,
        Self::Random,
    ];

    pub fn from_u8(val: u8) -> Option<Self> {
        match val {
            0 => Some(Self::StaticLight),
            2 => Some(Self::Breathing),
            3 => Some(Self::Contrast),
            4 => Some(Self::Reaction),
            5 => Some(Self::Random),
            6 => Some(Self::Waves),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BacklightConfig {
    pub is_enabled: bool,
    pub options: u8,
    pub supported: u8,
    pub effects: u16,
    pub level: u8,
    pub duration_away: u16,
    pub duration_typing: u16,
    pub duration_charging: u16,
}

impl BacklightConfig {
    const MODE_MASK: u8 = 0x18;
    const AUTOMATIC_MODE: u8 = 0x08;
    const MANUAL_MODE: u8 = 0x18;
    const BATTERY_SAVING_BIT: u8 = 0x04;

    pub fn is_automatic_brightness(&self) -> bool {
        (self.options & Self::MODE_MASK) != Self::MANUAL_MODE
    }

    pub fn set_automatic_brightness(&mut self, auto: bool) {
        self.options = (self.options & !Self::MODE_MASK)
            | if auto {
                Self::AUTOMATIC_MODE
            } else {
                Self::MANUAL_MODE
            };
    }

    pub fn is_battery_saving(&self) -> bool {
        (self.options & Self::BATTERY_SAVING_BIT) != 0
    }

    pub fn set_battery_saving(&mut self, enabled: bool) {
        if enabled {
            self.options |= Self::BATTERY_SAVING_BIT;
        } else {
            self.options &= !Self::BATTERY_SAVING_BIT;
        }
    }

    pub fn supported_effects(&self) -> Vec<BacklightEffect> {
        BacklightEffect::ALL
            .iter()
            .copied()
            .filter(|e| (self.effects & (1 << (*e as u16))) != 0)
            .collect()
    }

    pub fn duration_seconds(&self) -> u16 {
        self.duration_away.saturating_mul(5)
    }

    pub fn set_duration_seconds(&mut self, seconds: u16) {
        let units = (seconds / 5).max(1);
        self.duration_away = units;
        self.duration_typing = units;
        self.duration_charging = units;
    }
}

pub fn parse_backlight_config(reply: &[u8]) -> Option<BacklightConfig> {
    if reply.len() < 16 {
        return None;
    }
    let le = |i: usize| u16::from_le_bytes([reply[i], reply[i + 1]]);
    Some(BacklightConfig {
        is_enabled: reply[4] != 0,
        options: reply[5],
        supported: reply[6],
        effects: le(7),
        level: reply[9],
        duration_away: le(10),
        duration_typing: le(12),
        duration_charging: le(14),
    })
}

pub fn set_backlight_config_params(config: &BacklightConfig) -> Vec<u8> {
    let mut out = vec![
        u8::from(config.is_enabled),
        config.options,
        0xFF,
        config.level,
    ];
    out.extend_from_slice(&config.duration_away.to_le_bytes());
    out.extend_from_slice(&config.duration_typing.to_le_bytes());
    out.extend_from_slice(&config.duration_charging.to_le_bytes());
    out
}

pub fn parse_backlight_effect(reply: &[u8]) -> Option<BacklightEffect> {
    reply.get(7).copied().and_then(BacklightEffect::from_u8)
}

pub fn parse_fn_inversion(reply: &[u8], host: u8) -> Option<bool> {
    if reply.len() < 6 || reply[4] != host {
        return None;
    }
    Some(reply[5] != 0)
}

pub fn parse_current_host(reply: &[u8]) -> Option<u8> {
    reply.get(5).copied()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreRgbEffect"))]
#[serde(rename_all = "camelCase")]
pub enum RgbEffect {
    Off = 0x0000,
    Fixed = 0x0001,
    Breathing = 0x000A,
    ColorCycle = 0x0015,
    ColorWave = 0x0016,
}

impl RgbEffect {
    /// Whether the app offers this effect on a G keyboard. Off isn't: brightness turns the
    /// lighting off.
    pub fn is_offered(self) -> bool {
        self != Self::Off
    }

    pub fn from_u16(val: u16) -> Option<Self> {
        match val {
            0x0000 => Some(Self::Off),
            0x0001 => Some(Self::Fixed),
            0x000A => Some(Self::Breathing),
            0x0015 => Some(Self::ColorCycle),
            0x0016 => Some(Self::ColorWave),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreRgbColor"))]
pub struct RgbColor {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl RgbColor {
    pub const WHITE: Self = Self {
        red: 0xFF,
        green: 0xFF,
        blue: 0xFF,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreRgbLighting"))]
#[serde(rename_all = "camelCase")]
pub struct RgbLighting {
    pub effect: RgbEffect,
    pub color: RgbColor,
    /// Speed 1 (slowest) ..= 10 (fastest).
    pub speed: u8,
}

impl RgbLighting {
    /// This lighting with an effect the app offers: an Off saved by an older version, which
    /// offered it, is shown and sent as Fixed.
    pub fn offered(self) -> Self {
        let effect = if self.effect.is_offered() { self.effect } else { RgbEffect::Fixed };
        Self { effect, ..self }
    }

    pub fn period_milliseconds(&self) -> u16 {
        let clamped = self.speed.clamp(1, 10) as u16;
        let base = 11_000 - clamped * 1_000;
        if matches!(self.effect, RgbEffect::ColorCycle | RgbEffect::ColorWave) {
            base * 2
        } else {
            base
        }
    }
}

pub fn parse_rgb_zone_effect(reply: &[u8]) -> Option<(u8, RgbEffect)> {
    if reply.len() < 8 {
        return None;
    }
    let id = ((reply[6] as u16) << 8) | (reply[7] as u16);
    RgbEffect::from_u16(id).map(|e| (reply[5], e))
}

/// The function-1 parameters showing `lighting` at `level` percent of its full brightness (100
/// normally; `IDLE_LIGHTING_LEVEL` while idle): colours are scaled, and the colour effects'
/// intensity, as G HUB dims them.
pub fn set_rgb_effect_params(zone: u8, index: u8, lighting: &RgbLighting, level: u8) -> Vec<u8> {
    let mut effect = [0u8; 10];
    let level = level.min(100) as u16;
    let scale = |value: u8| (value as u16 * level / 100) as u8;
    let c = RgbColor { red: scale(lighting.color.red), green: scale(lighting.color.green), blue: scale(lighting.color.blue) };
    let period = lighting.period_milliseconds();
    match lighting.effect {
        RgbEffect::Off => {}
        RgbEffect::Fixed => {
            effect[0] = c.red;
            effect[1] = c.green;
            effect[2] = c.blue;
            // G HUB always sends 2 here: no ramp into the colour.
            effect[3] = 0x02;
        }
        RgbEffect::Breathing => {
            effect[0] = c.red;
            effect[1] = c.green;
            effect[2] = c.blue;
            effect[3] = (period >> 8) as u8;
            effect[4] = (period & 0xFF) as u8;
            effect[6] = 100;
        }
        RgbEffect::ColorCycle | RgbEffect::ColorWave => {
            effect[1] = 0xFF;
            effect[6] = (period >> 8) as u8;
            effect[7] = (period & 0xFF) as u8;
            effect[8] = level as u8;
        }
    }
    let mut out = Vec::with_capacity(13);
    out.push(zone);
    out.push(index);
    out.extend_from_slice(&effect);
    // Show it now and keep it in RAM only, as G HUB does (2 also saves it on the keyboard).
    out.push(0x01);
    out
}

pub fn parse_brightness_level(report: &[u8]) -> Option<u16> {
    if report.len() < 6 {
        return None;
    }
    Some(((report[4] as u16) << 8) | (report[5] as u16))
}

pub fn set_brightness_params(level: u16) -> [u8; 2] {
    [(level >> 8) as u8, (level & 0xFF) as u8]
}

pub fn parse_game_mode_state(report: &[u8]) -> Option<bool> {
    report.get(4).map(|&b| b != 0)
}

/// The notification a keyboard sends when its Game Mode key is pressed: the Game Mode feature,
/// function 0, software ID 0, then the new state. A reply to a host's request carries that host's
/// software ID (never 0) and is not one.
pub fn parse_game_mode_event(report: &[u8], device_index: u8, feature_index: u8) -> Option<bool> {
    let norm = crate::hidpp::normalize_report(report)?;
    (norm.len() > 4 && norm[1] == device_index && norm[2] == feature_index && norm[3] == 0x00)
        .then(|| norm[4] != 0)
}

/// The RGB Effects activity event a G keyboard sends while the host controls its lighting:
/// function 1, software ID 0, then 0 once the keyboard has been left alone (inactive) and
/// non-zero when it is used again (active). `Some(true)` for active. The host answers each one
/// (`LIGHTING_INACTIVE` / `LIGHTING_ACTIVE`) and sends the effect again; unanswered, the keyboard
/// falls back to its onboard lighting. The function-0 event the feature sends every few seconds
/// (animation sync), and replies to a host's requests, are not it.
pub fn parse_lighting_activity(report: &[u8], device_index: u8, feature_index: u8) -> Option<bool> {
    let norm = crate::hidpp::normalize_report(report)?;
    (norm.len() > 4 && norm[1] == device_index && norm[2] == feature_index && norm[3] == 0x10)
        .then(|| norm[4] != 0)
}

#[cfg(test)]
mod game_mode_tests {
    use super::*;

    /// The G515's Game Mode feature sits at index 0x0C; the keyboard is device 1 on its receiver.
    const GAME_MODE: u8 = 0x0C;

    fn long(head: [u8; 5]) -> [u8; 20] {
        let mut report = [0u8; 20];
        report[..5].copy_from_slice(&head);
        report
    }

    #[test]
    fn the_game_mode_key_reports_the_new_state() {
        assert_eq!(parse_game_mode_event(&long([0x11, 0x01, GAME_MODE, 0x00, 0x01]), 1, GAME_MODE), Some(true));
        assert_eq!(parse_game_mode_event(&long([0x11, 0x01, GAME_MODE, 0x00, 0x00]), 1, GAME_MODE), Some(false));
    }

    #[test]
    fn replies_and_other_notifications_are_not_game_mode_events() {
        // The reply to this app's own getState (function 2, software ID 10).
        assert_eq!(parse_game_mode_event(&long([0x11, 0x01, GAME_MODE, 0x2A, 0x01]), 1, GAME_MODE), None);
        // Function 0 answered to some host: a software ID marks a reply.
        assert_eq!(parse_game_mode_event(&long([0x11, 0x01, GAME_MODE, 0x0A, 0x01]), 1, GAME_MODE), None);
        // Another feature's notification, and another device's.
        assert_eq!(parse_game_mode_event(&long([0x11, 0x01, 0x0E, 0x00, 0x01]), 1, GAME_MODE), None);
        assert_eq!(parse_game_mode_event(&long([0x11, 0x02, GAME_MODE, 0x00, 0x01]), 1, GAME_MODE), None);
        // A receiver link notification.
        assert_eq!(parse_game_mode_event(&[0x10, 0x01, 0x41, 0x04, 0x61, 0x40, 0x00], 1, GAME_MODE), None);
    }

    /// The G515's RGB Effects feature sits at index 0x09.
    const RGB_EFFECTS: u8 = 0x09;

    #[test]
    fn only_the_keyboards_function_1_event_reports_activity() {
        // Recorded from a G515 under G HUB: inactive, then active.
        assert_eq!(parse_lighting_activity(&long([0x11, 0x01, RGB_EFFECTS, 0x10, 0x00]), 1, RGB_EFFECTS), Some(false));
        assert_eq!(parse_lighting_activity(&long([0x11, 0x01, RGB_EFFECTS, 0x10, 0x01]), 1, RGB_EFFECTS), Some(true));
        // The animation sync event sent every few seconds while an effect runs.
        assert_eq!(parse_lighting_activity(&long([0x11, 0x01, RGB_EFFECTS, 0x00, 0x00]), 1, RGB_EFFECTS), None);
        // Replies to a host's function 1 and function 5 (software ID 0xB).
        assert_eq!(parse_lighting_activity(&long([0x11, 0x01, RGB_EFFECTS, 0x1B, 0x00]), 1, RGB_EFFECTS), None);
        assert_eq!(parse_lighting_activity(&long([0x11, 0x01, RGB_EFFECTS, 0x5B, 0x01]), 1, RGB_EFFECTS), None);
        // Another device's, and another feature's.
        assert_eq!(parse_lighting_activity(&long([0x11, 0x02, RGB_EFFECTS, 0x10, 0x00]), 1, RGB_EFFECTS), None);
        assert_eq!(parse_lighting_activity(&long([0x11, 0x01, GAME_MODE, 0x10, 0x00]), 1, RGB_EFFECTS), None);
    }

    #[test]
    fn a_fixed_colour_is_sent_as_g_hub_sends_it() {
        let orange = RgbLighting { effect: RgbEffect::Fixed, color: RgbColor { red: 0xFF, green: 0x80, blue: 0x00 }, speed: 3 };
        assert_eq!(
            set_rgb_effect_params(0, 1, &orange, 100),
            vec![0x00, 0x01, 0xFF, 0x80, 0x00, 0x02, 0, 0, 0, 0, 0, 0, 0x01]
        );
        // Idle, at half: G HUB scales the colour.
        assert_eq!(
            set_rgb_effect_params(0, 1, &orange, IDLE_LIGHTING_LEVEL),
            vec![0x00, 0x01, 0x7F, 0x40, 0x00, 0x02, 0, 0, 0, 0, 0, 0, 0x01]
        );
        // The colour effects keep their colours and run at half intensity.
        let wave = RgbLighting { effect: RgbEffect::ColorWave, ..orange };
        assert_eq!(set_rgb_effect_params(0, 4, &wave, 100)[10], 100);
        assert_eq!(set_rgb_effect_params(0, 4, &wave, IDLE_LIGHTING_LEVEL)[10], 50);
    }

    #[test]
    fn host_control_is_read_from_the_second_parameter() {
        let mut reply = long([0x11, 0x01, RGB_EFFECTS, 0x5B, 0x00]);
        assert!(!is_host_lighting_control(&reply));
        reply[5] = 0x03;
        assert!(is_host_lighting_control(&reply));
    }

    #[test]
    fn off_is_not_offered_and_a_saved_off_becomes_fixed() {
        assert!(!RgbEffect::Off.is_offered());
        let saved = RgbLighting { effect: RgbEffect::Off, color: RgbColor::WHITE, speed: 3 };
        assert_eq!(saved.offered(), RgbLighting { effect: RgbEffect::Fixed, ..saved });
        let wave = RgbLighting { effect: RgbEffect::ColorWave, ..saved };
        assert_eq!(wave.offered(), wave);
    }
}

/// Packet builders and reply parsers against the recorded traffic in `fixtures/`.
#[cfg(test)]
mod replay_tests {
    use super::*;
    use crate::hidpp::{self, SOFTWARE_ID};
    use crate::trace::fixture;

    const BACKLIGHT: u8 = 0x0E;

    fn read_config() -> [u8; 20] {
        hidpp::make_long_packet(2, BACKLIGHT, 0, SOFTWARE_ID, &[])
    }

    #[test]
    fn mx_mechanical_backlight_config_round_trip() {
        let trace = fixture("mx_mechanical_backlight_config");
        let feature = trace.reply_to(&hidpp::get_feature_index_packet(2, FEATURE_BACKLIGHT)).unwrap();
        assert_eq!(hidpp::parse_feature_index_reply(feature), Some(BACKLIGHT));

        let replies = trace.replies_to(&read_config());
        let before = parse_backlight_config(replies[0]).unwrap();
        assert!(before.is_enabled);
        assert!(before.is_automatic_brightness());
        assert!(!before.is_battery_saving());
        assert_eq!(before.level, 4);
        assert_eq!(before.duration_seconds(), 300);
        assert_eq!((before.duration_typing, before.duration_charging), (6, 60));
        assert_eq!(
            before.supported_effects(),
            [
                BacklightEffect::StaticLight,
                BacklightEffect::Contrast,
                BacklightEffect::Breathing,
                BacklightEffect::Waves,
                BacklightEffect::Reaction,
                BacklightEffect::Random,
            ]
        );

        // The write the app sends: only the asked-for fields change, the three timeouts stay.
        let mut wanted = before;
        wanted.level = 6;
        wanted.set_automatic_brightness(false);
        wanted.set_battery_saving(true);
        let write = hidpp::make_long_packet(2, BACKLIGHT, 1, SOFTWARE_ID, &set_backlight_config_params(&wanted));
        assert!(trace.reply_to(&write).is_some(), "the recorded write differs");

        let after = parse_backlight_config(replies[1]).unwrap();
        assert_eq!(after.level, 6);
        assert!(!after.is_automatic_brightness());
        assert!(after.is_battery_saving());
        assert_eq!(after.duration_seconds(), before.duration_seconds());
    }

    #[test]
    fn mx_mechanical_backlight_effect_read_back() {
        let config = fixture("mx_mechanical_backlight_config");
        let read_effect = hidpp::make_long_packet(2, BACKLIGHT, 2, SOFTWARE_ID, &[]);
        assert_eq!(parse_backlight_effect(config.reply_to(&read_effect).unwrap()), Some(BacklightEffect::Contrast));

        let effect = fixture("mx_mechanical_backlight_effect");
        let write = hidpp::make_long_packet(2, BACKLIGHT, 3, SOFTWARE_ID, &[BacklightEffect::Breathing as u8]);
        assert!(effect.reply_to(&write).is_some());
        assert_eq!(parse_backlight_effect(effect.reply_to(&read_effect).unwrap()), Some(BacklightEffect::Breathing));
    }
}
