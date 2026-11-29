//! The external displays a backend last read, and the changes every backend makes the same way:
//! scale a level to the monitor's range, queue the DDC/CI write, update the listed display.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use aeron_protocols::ddc::{self, vcp};
use aeron_protocols::models::{ExternalDisplayInfo, InputSourceOption};

use crate::PlatformBackend;

/// The range assumed for a monitor that hasn't reported one. Most use 0-100.
pub(crate) const DEFAULT_VCP_MAX: u16 = 100;

/// The maximum each monitor reported per VCP code, by `PlatformBackend::monitor_key`. Shared with
/// the DDC/CI write queue, whose worker reads a maximum nobody has read yet.
type Maxima = Arc<Mutex<HashMap<(String, u8), u16>>>;

fn lock(maxima: &Maxima) -> MutexGuard<'_, HashMap<(String, u8), u16>> {
    maxima.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Default)]
pub struct DisplayList {
    displays: Vec<ExternalDisplayInfo>,
    maxima: Maxima,
}

impl DisplayList {
    pub fn all(&self) -> &[ExternalDisplayInfo] {
        &self.displays
    }

    /// Empties the list before the displays are read again. Their ranges go too.
    pub fn clear(&mut self) {
        self.displays.clear();
        lock(&self.maxima).clear();
    }

    pub fn push(&mut self, display: ExternalDisplayInfo) {
        self.displays.push(display);
    }

    /// Remembers the maximum a monitor reported for a VCP code, which level writes are scaled to.
    /// A monitor that reports 0 keeps the default.
    pub fn record_max(&mut self, monitor_key: &str, vcp: u8, max: u16) {
        self.range(monitor_key, vcp).record(max);
    }

    /// One monitor's range for one VCP code, for the write queue to read and fill in.
    pub(crate) fn range(&self, monitor_key: &str, vcp: u8) -> VcpRange {
        VcpRange {
            maxima: Arc::clone(&self.maxima),
            key: (monitor_key.to_string(), vcp),
        }
    }
}

/// A monitor's maximum for one VCP code, in the list it came from. It outlives the engine lock,
/// so the write queue's worker can record a maximum it read.
pub(crate) struct VcpRange {
    maxima: Maxima,
    key: (String, u8),
}

impl VcpRange {
    /// The maximum the monitor reported, if it was read.
    pub(crate) fn max(&self) -> Option<u16> {
        lock(&self.maxima).get(&self.key).copied()
    }

    /// A monitor that reports 0 keeps the default.
    pub(crate) fn record(&self, max: u16) {
        if max > 0 {
            lock(&self.maxima).insert(self.key.clone(), max);
        }
    }
}

/// A 0-1 level as the value to write to a monitor whose maximum is `max`.
pub(crate) fn scale_level(level: f32, max: u16) -> u16 {
    (level.clamp(0.0, 1.0) * f32::from(max)).round() as u16
}

/// The inputs to offer for a monitor until its own list is known.
pub(crate) fn common_input_sources() -> Vec<InputSourceOption> {
    ddc::COMMON_INPUT_SOURCES
        .into_iter()
        .map(|code| InputSourceOption { code, name: ddc::input_source_name(code) })
        .collect()
}

/// One change to an external display. Levels are 0-1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DisplayChange {
    Brightness(f32),
    Volume(f32),
    Muted(bool),
    Input(u8),
}

/// Queues the DDC/CI write for a change and updates the listed display to match. A level is
/// clamped and scaled to the maximum the monitor reported.
pub(crate) fn apply_change(backend: &mut dyn PlatformBackend, display_id: &str, change: DisplayChange) {
    match change {
        DisplayChange::Brightness(level) => write_level(backend, display_id, vcp::BRIGHTNESS, level),
        DisplayChange::Volume(level) => write_level(backend, display_id, vcp::AUDIO_SPEAKER_VOLUME, level),
        DisplayChange::Muted(muted) => {
            backend.write_display_vcp(display_id, vcp::AUDIO_MUTE, if muted { 1 } else { 2 });
        }
        DisplayChange::Input(input) => {
            backend.write_display_vcp(display_id, vcp::INPUT_SOURCE, u16::from(input));
        }
    }

    let Some(display) = backend.displays_mut().displays.iter_mut().find(|d| d.id == display_id) else {
        return;
    };
    match change {
        DisplayChange::Brightness(level) => display.brightness = level.clamp(0.0, 1.0),
        DisplayChange::Volume(level) => display.volume = level.clamp(0.0, 1.0),
        DisplayChange::Muted(muted) => display.is_muted = muted,
        DisplayChange::Input(input) => display.current_input = Some(input),
    }
}

/// Queues a level write. A monitor whose maximum nobody has read gets the level itself: its
/// backend's write queue reads the maximum first, off this thread.
fn write_level(backend: &mut dyn PlatformBackend, display_id: &str, code: u8, level: f32) {
    let range = backend.displays().range(&backend.monitor_key(display_id), code);
    match range.max() {
        Some(max) => backend.write_display_vcp(display_id, code, scale_level(level, max)),
        None => backend.write_display_level(display_id, code, level.clamp(0.0, 1.0)),
    }
}

#[cfg(test)]
mod tests {
    use aeron_protocols::models::{GameModePolicy, GameModeState, ThermalSnapshot, WattageSnapshot};

    use super::*;

    /// Records the writes it's asked for. The sensor methods are never reached.
    #[derive(Default)]
    struct FakeBackend {
        displays: DisplayList,
        writes: Vec<(String, u8, u16)>,
    }

    impl PlatformBackend for FakeBackend {
        fn platform_name(&self) -> &'static str {
            "fake"
        }
        fn refresh_displays(&mut self) {}
        fn displays(&self) -> &DisplayList {
            &self.displays
        }
        fn displays_mut(&mut self) -> &mut DisplayList {
            &mut self.displays
        }
        fn write_display_vcp(&mut self, display_id: &str, vcp: u8, value: u16) {
            self.writes.push((display_id.to_string(), vcp, value));
        }
        fn set_caffeine_active(&mut self, _active: bool) -> Result<(), String> {
            unimplemented!()
        }
        fn read_thermals(&self) -> ThermalSnapshot {
            unimplemented!()
        }
        fn read_wattage(&self) -> WattageSnapshot {
            unimplemented!()
        }
        fn read_game_mode(&self) -> GameModeState {
            unimplemented!()
        }
        fn set_game_mode_policy(&mut self, _policy: GameModePolicy) -> Result<GameModeState, String> {
            unimplemented!()
        }
    }

    fn display(id: &str) -> ExternalDisplayInfo {
        ExternalDisplayInfo {
            id: id.into(),
            settings_key: format!("key-{id}"),
            name: "Monitor".into(),
            brightness: 0.75,
            volume: 0.5,
            is_muted: false,
            input_sources: common_input_sources(),
            current_input: None,
            has_hardware_control: true,
            is_builtin: false,
            is_enabled: true,
        }
    }

    #[test]
    fn levels_scale_to_the_reported_maximum() {
        let mut backend = FakeBackend::default();
        backend.displays.push(display("a"));
        backend.displays.push(display("b"));
        backend.displays.record_max("a", vcp::BRIGHTNESS, 255);
        // A monitor that reports no range keeps the default.
        backend.displays.record_max("b", vcp::BRIGHTNESS, 0);

        apply_change(&mut backend, "a", DisplayChange::Brightness(0.5));
        apply_change(&mut backend, "b", DisplayChange::Brightness(0.5));
        apply_change(&mut backend, "a", DisplayChange::Volume(1.4));

        assert_eq!(
            backend.writes,
            [
                ("a".to_string(), vcp::BRIGHTNESS, 128),
                ("b".to_string(), vcp::BRIGHTNESS, 50),
                ("a".to_string(), vcp::AUDIO_SPEAKER_VOLUME, 100),
            ]
        );
        assert_eq!(backend.displays.all()[0].brightness, 0.5);
        assert_eq!(backend.displays.all()[0].volume, 1.0);
    }

    #[test]
    fn mute_and_input_write_their_codes_and_update_the_list() {
        let mut backend = FakeBackend::default();
        backend.displays.push(display("a"));

        apply_change(&mut backend, "a", DisplayChange::Muted(true));
        apply_change(&mut backend, "a", DisplayChange::Muted(false));
        apply_change(&mut backend, "a", DisplayChange::Input(0x11));
        // A display that isn't listed still gets its write: the menu-bar app keeps its own list.
        apply_change(&mut backend, "unlisted", DisplayChange::Input(0x0F));

        assert_eq!(
            backend.writes,
            [
                ("a".to_string(), vcp::AUDIO_MUTE, 1),
                ("a".to_string(), vcp::AUDIO_MUTE, 2),
                ("a".to_string(), vcp::INPUT_SOURCE, 0x11),
                ("unlisted".to_string(), vcp::INPUT_SOURCE, 0x0F),
            ]
        );
        let listed = &backend.displays.all()[0];
        assert!(!listed.is_muted);
        assert_eq!(listed.current_input, Some(0x11));
    }

    #[test]
    fn clearing_forgets_the_ranges() {
        let mut list = DisplayList::default();
        list.record_max("a", vcp::BRIGHTNESS, 255);
        list.clear();
        assert_eq!(list.range("a", vcp::BRIGHTNESS).max(), None);
    }
}
