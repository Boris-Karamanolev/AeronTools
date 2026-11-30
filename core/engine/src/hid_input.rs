//! Pure HID++ input decisions: diversion, gestures, scroll, keyboard keys, G side buttons.
//! The platform posts the resulting effects. Nothing here opens a device.

// Only macOS sessions divert input. Elsewhere a session just follows a G keyboard's Game Mode key
// and lighting, and the rest is compiled so the device manager's setters read the same everywhere.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use aeron_protocols::hidpp::{
    self, KeyControl, MxWheelMode, CID_BACK_BUTTON, CID_FORWARD_BUTTON, CID_GESTURE_THUMB_BUTTON,
    CID_HAPTIC_PANEL_BUTTON, CID_MIDDLE_BUTTON, CID_MODE_SHIFT_BUTTON,
};
use aeron_protocols::logitech_g::{self, TriggerSettings, SIDE_BUTTON_BACK, SIDE_BUTTON_FORWARD};
use aeron_protocols::logitech_keyboard::{self, BacklightConfig, BacklightEffect, RgbEffect, RgbLighting};
use aeron_protocols::models::{
    AccessoryButtonAction, MxMasterOptions, MxMasterState, MxThumbwheelAction,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GestureDirection {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GestureOutcome {
    Click,
    Gesture(GestureDirection),
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GestureTracker {
    held: Option<u16>,
    dx: i32,
    dy: i32,
}

impl GestureTracker {
    pub fn press(&mut self, cid: u16) {
        if self.held.is_some() {
            return;
        }
        self.held = Some(cid);
        self.dx = 0;
        self.dy = 0;
    }

    pub fn move_by(&mut self, dx: i32, dy: i32) {
        if self.held.is_none() {
            return;
        }
        self.dx += dx;
        self.dy += dy;
    }

    pub fn release(&mut self, cid: u16, threshold: i32) -> GestureOutcome {
        if self.held != Some(cid) {
            return GestureOutcome::None;
        }
        let (dx, dy) = (self.dx, self.dy);
        self.cancel();
        if dx.abs().max(dy.abs()) < threshold {
            return GestureOutcome::Click;
        }
        if dy.abs() >= dx.abs() {
            GestureOutcome::Gesture(if dy < 0 {
                GestureDirection::Up
            } else {
                GestureDirection::Down
            })
        } else {
            GestureOutcome::Gesture(if dx < 0 {
                GestureDirection::Left
            } else {
                GestureDirection::Right
            })
        }
    }

    pub fn cancel(&mut self) {
        self.held = None;
        self.dx = 0;
        self.dy = 0;
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputEffect {
    Scroll {
        pixels: bool,
        vertical: i32,
        horizontal: i32,
    },
    Key {
        code: u16,
        command: bool,
        shift: bool,
        control: bool,
        option: bool,
    },
    Host(&'static str),
    ToggleWheel,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ScrollState {
    pending_line: f64,
    velocity_y: f64,
}

impl ScrollState {
    pub fn push_line(&mut self, ticks: f64) -> Option<i32> {
        self.pending_line += ticks;
        let lines = self.pending_line.trunc() as i32;
        if lines == 0 {
            return None;
        }
        self.pending_line -= f64::from(lines);
        Some(lines)
    }

    pub fn push_smooth(&mut self, ticks: f64) {
        self.velocity_y += ticks * 9.5;
    }

    pub fn step_smooth(&mut self) -> Option<i32> {
        if self.velocity_y.abs() < 0.45 {
            self.velocity_y = 0.0;
            return None;
        }
        let step = self.velocity_y.round() as i32;
        self.velocity_y *= 0.84;
        (step != 0).then_some(step)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlDiversion {
    pub cid: u16,
    pub diverted: bool,
    pub raw_xy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MxFeatures {
    pub reprog: Option<u8>,
    pub wheel: Option<u8>,
    pub thumb: Option<u8>,
    pub smart: Option<u8>,
    pub smart_enhanced: bool,
    pub dpi: Option<u8>,
}

/// A device's battery features and its last reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BatteryLive {
    pub unified: Option<u8>,
    pub legacy: Option<u8>,
    pub percent: Option<u8>,
    pub is_charging: bool,
}

pub fn diverts_wheel(options: &MxMasterOptions) -> bool {
    options.standard_vertical_scroll
        || options.smooth_scrolling
        || options.scroll_speed_multiplier != 1.0
}

pub fn diverts_thumbwheel(options: &MxMasterOptions) -> bool {
    options.invert_thumbwheel || options.thumbwheel_action != MxThumbwheelAction::HorizontalScroll
}

pub fn button_diversions(options: &MxMasterOptions) -> Vec<ControlDiversion> {
    let gestures = options.gestures_enabled;
    let diverted = |action: AccessoryButtonAction| action != AccessoryButtonAction::SystemDefault;
    vec![
        ControlDiversion {
            cid: CID_GESTURE_THUMB_BUTTON,
            diverted: gestures || diverted(options.gesture_button_action),
            raw_xy: gestures,
        },
        ControlDiversion {
            cid: CID_MIDDLE_BUTTON,
            diverted: diverted(options.middle_button_action),
            raw_xy: false,
        },
        ControlDiversion {
            cid: CID_BACK_BUTTON,
            diverted: diverted(options.back_button_action),
            raw_xy: false,
        },
        ControlDiversion {
            cid: CID_FORWARD_BUTTON,
            diverted: diverted(options.forward_button_action),
            raw_xy: false,
        },
        ControlDiversion {
            cid: CID_MODE_SHIFT_BUTTON,
            diverted: diverted(options.mode_shift_button_action),
            raw_xy: false,
        },
        ControlDiversion {
            cid: CID_HAPTIC_PANEL_BUTTON,
            diverted: gestures || diverted(options.haptic_panel_button_action),
            raw_xy: gestures,
        },
    ]
}

pub fn gesture_threshold(dpi: u16) -> i32 {
    (36).max((f64::from(dpi) * 0.12) as i32)
}

#[derive(Debug, Clone)]
pub struct MxLive {
    pub device_index: u8,
    pub options: MxMasterOptions,
    pub dpi: u16,
    pub wheel_mode: MxWheelMode,
    pub smart_shift_enabled: bool,
    pub smart_shift_threshold: u8,
    pub battery: BatteryLive,
    pub features: MxFeatures,
    pub dirty: bool,
    /// Saved DPI should be written back on connect.
    pub reapply_dpi: bool,
    /// Saved SmartShift should be written back on connect.
    pub reapply_smart_shift: bool,
    pressed: HashSet<u16>,
    gesture: GestureTracker,
    scroll: ScrollState,
    last_thumb_ms: u64,
}

impl MxLive {
    pub fn from_state(
        device_index: u8,
        mx: &MxMasterState,
        reapply_dpi: bool,
        reapply_smart_shift: bool,
    ) -> Self {
        Self {
            device_index,
            options: mx.options.clone(),
            dpi: mx.dpi,
            wheel_mode: mx.wheel_mode,
            smart_shift_enabled: mx.smart_shift_enabled,
            smart_shift_threshold: mx.smart_shift_threshold,
            battery: BatteryLive {
                percent: mx.battery_percent,
                is_charging: mx.is_charging,
                ..BatteryLive::default()
            },
            features: MxFeatures::default(),
            dirty: true,
            reapply_dpi,
            reapply_smart_shift,
            pressed: HashSet::new(),
            gesture: GestureTracker::default(),
            scroll: ScrollState::default(),
            last_thumb_ms: 0,
        }
    }

    pub fn apply_options(&mut self, options: MxMasterOptions) {
        self.options = options;
        self.dirty = true;
    }

    pub fn handle_report(&mut self, report: &[u8], now_ms: u64, scroll_sign: f64) -> Vec<InputEffect> {
        let Some(norm) = hidpp::normalize_report(report) else {
            return Vec::new();
        };
        if norm.len() < 4 || norm[1] != self.device_index {
            return Vec::new();
        }
        let feature = norm[2];
        let mut effects = Vec::new();

        if self.features.wheel == Some(feature) {
            if let Some(notches) = hidpp::parse_wheel_movement_event(&norm, feature) {
                effects.extend(self.on_wheel(notches, scroll_sign));
            }
            return effects;
        }
        if self.features.thumb == Some(feature) {
            if let Some(rotation) = hidpp::parse_thumbwheel_event(&norm, feature) {
                effects.extend(self.on_thumbwheel(rotation, now_ms));
            }
            return effects;
        }
        if self.features.reprog == Some(feature) {
            if let Some((dx, dy)) = hidpp::parse_raw_xy_event(&norm, feature) {
                if self.options.gestures_enabled {
                    self.gesture.move_by(i32::from(dx), i32::from(dy));
                }
                return effects;
            }
            if let Some(cids) = hidpp::parse_diverted_buttons_event(&norm, feature) {
                effects.extend(self.on_buttons(&cids));
            }
        }
        effects
    }

    pub fn step_smooth(&mut self) -> Option<InputEffect> {
        self.scroll.step_smooth().map(|vertical| InputEffect::Scroll {
            pixels: true,
            vertical,
            horizontal: 0,
        })
    }

    pub fn toggle_wheel(&mut self) -> MxWheelMode {
        self.wheel_mode = match self.wheel_mode {
            MxWheelMode::Ratchet => MxWheelMode::FreeSpin,
            MxWheelMode::FreeSpin => MxWheelMode::Ratchet,
        };
        self.wheel_mode
    }

    fn on_wheel(&mut self, notches: i16, scroll_sign: f64) -> Vec<InputEffect> {
        if notches == 0 {
            return Vec::new();
        }
        let ticks = f64::from(notches) * scroll_sign * self.options.scroll_speed_multiplier;
        if self.options.smooth_scrolling {
            self.scroll.push_smooth(ticks);
            Vec::new()
        } else if let Some(lines) = self.scroll.push_line(ticks) {
            vec![InputEffect::Scroll {
                pixels: false,
                vertical: lines,
                horizontal: 0,
            }]
        } else {
            Vec::new()
        }
    }

    fn on_thumbwheel(&mut self, rotation: i16, now_ms: u64) -> Vec<InputEffect> {
        if rotation == 0 {
            return Vec::new();
        }
        let delta = if self.options.invert_thumbwheel {
            -i32::from(rotation)
        } else {
            i32::from(rotation)
        };
        let since = now_ms.saturating_sub(self.last_thumb_ms);
        let (effect, debounce_ms) = match self.options.thumbwheel_action {
            MxThumbwheelAction::HorizontalScroll => (
                InputEffect::Scroll {
                    pixels: true,
                    vertical: 0,
                    horizontal: delta * 2,
                },
                0,
            ),
            MxThumbwheelAction::DisplayBrightness => (
                InputEffect::Host(if delta > 0 {
                    "brightnessUp"
                } else {
                    "brightnessDown"
                }),
                0,
            ),
            MxThumbwheelAction::DisplayVolume => (
                InputEffect::Host(if delta > 0 { "volumeUp" } else { "volumeDown" }),
                0,
            ),
            MxThumbwheelAction::SwitchWorkspaces => (
                InputEffect::Host(if delta > 0 { "spaceRight" } else { "spaceLeft" }),
                280,
            ),
            MxThumbwheelAction::SwitchTabs => (
                InputEffect::Key {
                    code: if delta > 0 { 0x1E } else { 0x21 },
                    command: true,
                    shift: true,
                    control: false,
                    option: false,
                },
                160,
            ),
            MxThumbwheelAction::Zoom => (
                InputEffect::Key {
                    code: if delta > 0 { 0x18 } else { 0x1B },
                    command: true,
                    shift: false,
                    control: false,
                    option: false,
                },
                120,
            ),
        };
        if debounce_ms > 0 && since < debounce_ms {
            return Vec::new();
        }
        if debounce_ms > 0 {
            self.last_thumb_ms = now_ms;
        }
        vec![effect]
    }

    fn on_buttons(&mut self, cids: &[u16]) -> Vec<InputEffect> {
        let pressed: HashSet<u16> = cids.iter().copied().collect();
        let previous = self.pressed.clone();
        self.pressed = pressed.clone();
        let mut effects = Vec::new();
        for cid in pressed.difference(&previous) {
            effects.extend(self.on_edge(*cid, true));
        }
        for cid in previous.difference(&pressed) {
            effects.extend(self.on_edge(*cid, false));
        }
        effects
    }

    fn on_edge(&mut self, cid: u16, is_down: bool) -> Vec<InputEffect> {
        let click = match cid {
            CID_GESTURE_THUMB_BUTTON => Some(self.options.gesture_button_action),
            CID_HAPTIC_PANEL_BUTTON => Some(self.options.haptic_panel_button_action),
            CID_MIDDLE_BUTTON => {
                return if is_down {
                    self.action_effect(self.options.middle_button_action)
                } else {
                    Vec::new()
                };
            }
            CID_BACK_BUTTON => {
                return if is_down {
                    self.action_effect(self.options.back_button_action)
                } else {
                    Vec::new()
                };
            }
            CID_FORWARD_BUTTON => {
                return if is_down {
                    self.action_effect(self.options.forward_button_action)
                } else {
                    Vec::new()
                };
            }
            CID_MODE_SHIFT_BUTTON => {
                return if is_down {
                    self.action_effect(self.options.mode_shift_button_action)
                } else {
                    Vec::new()
                };
            }
            _ => return Vec::new(),
        };
        let Some(click_action) = click else {
            return Vec::new();
        };
        if is_down {
            self.gesture.press(cid);
            return Vec::new();
        }
        let outcome = self.gesture.release(cid, gesture_threshold(self.dpi));
        let action = match outcome {
            GestureOutcome::Click => click_action,
            GestureOutcome::Gesture(GestureDirection::Up) => self.options.gesture_up_action,
            GestureOutcome::Gesture(GestureDirection::Down) => self.options.gesture_down_action,
            GestureOutcome::Gesture(GestureDirection::Left) => self.options.gesture_left_action,
            GestureOutcome::Gesture(GestureDirection::Right) => self.options.gesture_right_action,
            GestureOutcome::None => return Vec::new(),
        };
        self.action_effect(action)
    }

    fn action_effect(&self, action: AccessoryButtonAction) -> Vec<InputEffect> {
        match action {
            AccessoryButtonAction::SystemDefault => Vec::new(),
            AccessoryButtonAction::ToggleWheelMode => vec![InputEffect::ToggleWheel],
            other => vec![InputEffect::Host(other.host_token())],
        }
    }
}

#[derive(Debug, Clone)]
pub struct KeyboardLive {
    pub device_index: u8,
    pub reprog: Option<u8>,
    pub keys: Vec<KeyControl>,
    pub actions: HashMap<u8, AccessoryButtonAction>,
    pub dirty: bool,
    pub battery: BatteryLive,
    pub backlight: Option<BacklightConfig>,
    pub backlight_effect: Option<BacklightEffect>,
    /// Feature index of Backlight (0x1982), looked up once per link.
    pub backlight_feature: Option<u8>,
    /// The keyboard reported a backlight change made on the keyboard itself.
    pub backlight_changed: bool,
    pub fn_standard: Option<bool>,
    pub current_host: Option<u8>,
    /// CIDs this app diverted. Keys outside this set are never handed back.
    pub diverted: HashSet<u16>,
    pressed: HashSet<u16>,
}

impl KeyboardLive {
    pub fn new(device_index: u8, actions: HashMap<u8, AccessoryButtonAction>) -> Self {
        Self {
            device_index,
            reprog: None,
            keys: Vec::new(),
            actions,
            dirty: true,
            battery: BatteryLive::default(),
            backlight: None,
            backlight_effect: None,
            backlight_feature: None,
            backlight_changed: false,
            fn_standard: None,
            current_host: None,
            diverted: HashSet::new(),
            pressed: HashSet::new(),
        }
    }

    pub fn handle_report(&mut self, report: &[u8]) -> Vec<InputEffect> {
        let Some(norm) = hidpp::normalize_report(report) else {
            return Vec::new();
        };
        if norm.len() < 4 || norm[1] != self.device_index {
            return Vec::new();
        }
        // The backlight keys change the configuration on the keyboard, which then reports it
        // (software ID 0). Replies to this app's own requests carry its non-zero software ID.
        if self.backlight_feature.is_some_and(|feature| norm[2] == feature) && norm[3] & 0x0F == 0 {
            self.backlight_changed = true;
            return Vec::new();
        }
        let Some(index) = self.reprog else {
            return Vec::new();
        };
        let Some(cids) = hidpp::parse_diverted_buttons_event(&norm, index) else {
            return Vec::new();
        };
        let pressed: HashSet<u16> = cids.into_iter().collect();
        let previous = self.pressed.clone();
        self.pressed = pressed.clone();
        let mut effects = Vec::new();
        for cid in pressed.difference(&previous) {
            let Some(control) = self.keys.iter().find(|key| key.cid == *cid) else {
                continue;
            };
            let Some(action) = self.actions.get(&control.f_key_position).copied() else {
                continue;
            };
            if action != AccessoryButtonAction::SystemDefault {
                effects.push(InputEffect::Host(action.host_token()));
            }
        }
        effects
    }
}

/// After answering a G keyboard's request for its lighting, further requests are let go for this
/// long: the keyboard sends a burst of them, each about twice as long after the last, and one
/// answer is enough for those that come close together. One that comes later is answered again.
pub const G_LIGHTING_ANSWER_QUIET: Duration = Duration::from_millis(500);

/// A G keyboard typed on after this long without a key reloads its onboard profile's lighting,
/// mostly without saying so, so the session sends the chosen lighting again on that first key.
/// G HUB keeps the lighting the same way: it resends it as the user types after a pause. Keys
/// closer together than this are one stretch of typing and send nothing.
pub const G_KEY_PAUSE: Duration = Duration::from_secs(2);

/// The least time between two lighting sends that keys set off, so a key after a pause doesn't
/// send again what another trigger has only just sent.
pub const G_KEY_RESEND_GAP: Duration = Duration::from_millis(300);

/// At most this many answers to the keyboard's own lighting requests within
/// `G_LIGHTING_ANSWER_WINDOW`. A G515 whose onboard profile keeps the lighting can go on asking
/// after every answer; answering each time kept the app and the keyboard busy, drained the
/// keyboard's battery and restarted animated effects. Game Mode and link-up still put the
/// lighting back.
pub const G_LIGHTING_ANSWERS_PER_WINDOW: usize = 3;
pub const G_LIGHTING_ANSWER_WINDOW: Duration = Duration::from_secs(60);

/// The lighting the user chose in the app for a G keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GLighting {
    pub brightness: u16,
    pub lighting: RgbLighting,
}

/// What a G keyboard's report asks of its session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GKeyboardReport {
    /// The Game Mode key changed the state the snapshot shows.
    pub game_mode_changed: bool,
    /// The keyboard is showing its onboard lighting: take lighting control back and send the
    /// chosen effect again.
    pub reapply_effect: bool,
    /// The keyboard reported going idle: the answer acknowledges idle instead of taking active
    /// control.
    pub idle: bool,
}

/// A G keyboard on a session: the state of its Game Mode key, and the lighting the user chose,
/// which the session puts back whenever the keyboard falls back to its onboard profile's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GKeyboardLive {
    pub device_index: u8,
    /// Feature index of Game Mode (0x4523), once the keyboard has answered for it.
    pub game_mode_feature: Option<u8>,
    /// `None` until the keyboard has said.
    pub game_mode_on: Option<bool>,
    /// Feature indices of RGB Effects (0x8071) and Brightness Control (0x8040), once known.
    pub rgb_feature: Option<u8>,
    pub brightness_feature: Option<u8>,
    /// Each effect's index in the keyboard's one lighting zone. Empty until read.
    pub effect_indices: HashMap<RgbEffect, u8>,
    /// `None` while the user hasn't chosen lighting in the app: the keyboard keeps its onboard
    /// lighting, and its requests go unanswered.
    pub chosen: Option<GLighting>,
    /// The keyboard linked up again, and comes back on its onboard lighting.
    pub relinked: bool,
    /// When the session last took the lighting back.
    last_answer: Option<Instant>,
    /// The keyboard's last reported activity, as answered: `Some(true)` active, `Some(false)` idle.
    last_activity: Option<bool>,
    /// When the keyboard was last typed on, as far as the session can see.
    last_key: Option<Instant>,
    /// When the keyboard's own lighting requests were answered, within the last window.
    request_answers: Vec<Instant>,
}

impl GKeyboardLive {
    pub fn new(device_index: u8) -> Self {
        Self {
            device_index,
            game_mode_feature: None,
            game_mode_on: None,
            rgb_feature: None,
            brightness_feature: None,
            effect_indices: HashMap::new(),
            chosen: None,
            relinked: false,
            last_answer: None,
            last_activity: None,
            last_key: None,
            request_answers: Vec::new(),
        }
    }

    /// Takes the keyboard's Game Mode notification and its requests for the lighting.
    pub fn handle_report(&mut self, report: &[u8], now: Instant) -> GKeyboardReport {
        let mut outcome = GKeyboardReport::default();
        if report.get(1) == Some(&self.device_index) {
            tracing::debug!(
                report = ?&report[..report.len().min(8)],
                rgb = ?self.rgb_feature,
                game_mode = ?self.game_mode_feature,
                chosen = self.chosen.is_some(),
                "G keyboard report"
            );
        }
        let game_mode = self
            .game_mode_feature
            .and_then(|feature| logitech_keyboard::parse_game_mode_event(report, self.device_index, feature));
        if let Some(on) = game_mode {
            outcome.game_mode_changed = self.game_mode_on.replace(on) != Some(on);
            // Switching loads that mode's lighting from the keyboard's onboard profile (set in
            // G HUB), so the chosen lighting is put back on every switch.
            outcome.reapply_effect = self.take_lighting_back(now, false);
        } else if let Some(feature) = self
            .rgb_feature
            .filter(|&feature| logitech_keyboard::is_lighting_request(report, self.device_index, feature))
        {
            // The report says whether the keyboard went idle or active. A change is always
            // answered, the way that state needs; a repeat of the same state is debounced and
            // capped as before.
            let active = logitech_keyboard::lighting_activity(report, self.device_index, feature).unwrap_or(true);
            outcome.idle = !active;
            if self.last_activity != Some(active) && self.chosen.is_some() {
                self.last_activity = Some(active);
                self.last_answer = Some(now);
                outcome.reapply_effect = true;
            } else {
                outcome.reapply_effect = self.take_lighting_back(now, true);
            }
        }
        if outcome.reapply_effect || outcome.game_mode_changed {
            tracing::debug!(?outcome, "G keyboard: lighting request answered or Game Mode changed");
        }
        outcome
    }

    /// Takes a key report from the keyboard. True if it is the first key after a pause and the
    /// chosen lighting is to be sent again now: the keyboard has just reloaded its onboard
    /// lighting. Its key codes are never looked at.
    pub fn key_activity(&mut self, now: Instant) -> bool {
        let after_pause = self
            .last_key
            .is_none_or(|at| now.saturating_duration_since(at) >= G_KEY_PAUSE);
        self.last_key = Some(now);
        if !after_pause || self.chosen.is_none() {
            return false;
        }
        let sent_just_now = self
            .last_answer
            .is_some_and(|at| now.saturating_duration_since(at) < G_KEY_RESEND_GAP);
        if sent_just_now {
            return false;
        }
        // Typing means the keyboard is active again.
        self.last_activity = Some(true);
        self.last_answer = Some(now);
        true
    }

    /// True once after the keyboard linked up again, if there is chosen lighting to put back.
    pub fn take_relinked(&mut self, now: Instant) -> bool {
        std::mem::take(&mut self.relinked) && self.take_lighting_back(now, false)
    }

    /// True if the chosen lighting is to be sent again now. With `debounce`, not when it was
    /// just sent for an earlier request of the same burst.
    fn take_lighting_back(&mut self, now: Instant, debounce: bool) -> bool {
        if self.chosen.is_none() {
            return false;
        }
        let answered_just_now = self
            .last_answer
            .is_some_and(|at| now.saturating_duration_since(at) < G_LIGHTING_ANSWER_QUIET);
        if debounce && answered_just_now {
            return false;
        }
        // `debounce` marks the keyboard's own requests: answer only a few of those per window.
        if debounce {
            self.request_answers
                .retain(|at| now.saturating_duration_since(*at) < G_LIGHTING_ANSWER_WINDOW);
            if self.request_answers.len() >= G_LIGHTING_ANSWERS_PER_WINDOW {
                return false;
            }
            self.request_answers.push(now);
        }
        if !debounce {
            // Game Mode and link-up put the lighting back as active.
            self.last_activity = Some(true);
        }
        self.last_answer = Some(now);
        true
    }
}

#[derive(Debug, Clone)]
pub struct GMouseLive {
    pub device_index: u8,
    pub spy: Option<u8>,
    pub button_count: u8,
    pub back: AccessoryButtonAction,
    pub forward: AccessoryButtonAction,
    pub dirty: bool,
    pub spying: bool,
    pub dpi: u16,
    pub lift_off: u8,
    pub report_rate_hz: u16,
    pub triggers: TriggerSettings,
    /// The user chose this setting in the app, so it is written to the mouse and into its onboard
    /// profile. Until then the mouse keeps its own (or G HUB's) and the app only reads it.
    pub reapply_dpi: bool,
    pub reapply_rate: bool,
    pub reapply_triggers: bool,
    pub saves_profile: bool,
    pub profile_dirty: bool,
    pub battery: BatteryLive,
    last_mask: u16,
}

impl GMouseLive {
    pub fn new(device_index: u8, back: AccessoryButtonAction, forward: AccessoryButtonAction) -> Self {
        Self {
            device_index,
            spy: None,
            button_count: 0,
            back,
            forward,
            dirty: true,
            spying: false,
            dpi: 1600,
            lift_off: 1,
            report_rate_hz: 1000,
            triggers: TriggerSettings::default(),
            reapply_dpi: false,
            reapply_rate: false,
            reapply_triggers: false,
            saves_profile: false,
            profile_dirty: true,
            battery: BatteryLive::default(),
            last_mask: 0,
        }
    }

    /// The receiver reported the mouse going offline or coming back: it no longer spies or holds our map.
    pub fn link_changed(&mut self) {
        self.spying = false;
        self.last_mask = 0;
    }

    pub fn wants_spy(&self) -> bool {
        self.back != AccessoryButtonAction::SystemDefault
            || self.forward != AccessoryButtonAction::SystemDefault
    }

    pub fn handle_report(&mut self, report: &[u8]) -> Vec<InputEffect> {
        let Some(norm) = hidpp::normalize_report(report) else {
            return Vec::new();
        };
        if norm.len() < 4 || norm[1] != self.device_index {
            return Vec::new();
        }
        let Some(index) = self.spy else {
            return Vec::new();
        };
        let Some(mask) = logitech_g::parse_button_spy_event(&norm, index) else {
            return Vec::new();
        };
        let previous = self.last_mask;
        self.last_mask = mask;
        let mut effects = Vec::new();
        for (button, action) in [
            (SIDE_BUTTON_BACK, self.back),
            (SIDE_BUTTON_FORWARD, self.forward),
        ] {
            if action != AccessoryButtonAction::SystemDefault
                && logitech_g::button_pressed(button, mask)
                && !logitech_g::button_pressed(button, previous)
            {
                effects.push(InputEffect::Host(action.host_token()));
            }
        }
        effects
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> MxMasterOptions {
        crate::hid_devices::default_accessories_snapshot().mx_master.options
    }

    #[test]
    fn gesture_click_stays_a_click_below_the_threshold() {
        let mut tracker = GestureTracker::default();
        tracker.press(0x00C3);
        tracker.move_by(4, -3);
        assert_eq!(tracker.release(0x00C3, 36), GestureOutcome::Click);
    }

    #[test]
    fn gesture_uses_the_dominant_axis() {
        let mut tracker = GestureTracker::default();
        tracker.press(0x00C3);
        tracker.move_by(-10, -80);
        assert_eq!(
            tracker.release(0x00C3, 36),
            GestureOutcome::Gesture(GestureDirection::Up)
        );
    }

    #[test]
    fn line_scroll_carries_a_fractional_tick() {
        let mut scroll = ScrollState::default();
        assert_eq!(scroll.push_line(0.6), None);
        assert_eq!(scroll.push_line(0.6), Some(1));
    }

    #[test]
    fn smooth_scroll_decays() {
        let mut scroll = ScrollState::default();
        scroll.push_smooth(1.0);
        let first = scroll.step_smooth();
        assert!(first.is_some());
        let mut steps = 0;
        while scroll.step_smooth().is_some() {
            steps += 1;
            assert!(steps < 80);
        }
    }

    #[test]
    fn standard_scroll_diverts_the_wheel() {
        let mut options = options();
        options.standard_vertical_scroll = true;
        options.smooth_scrolling = false;
        options.scroll_speed_multiplier = 1.0;
        assert!(diverts_wheel(&options));
    }

    #[test]
    fn system_default_buttons_are_not_diverted() {
        let mut options = options();
        options.gestures_enabled = false;
        options.gesture_button_action = AccessoryButtonAction::SystemDefault;
        options.middle_button_action = AccessoryButtonAction::SystemDefault;
        options.back_button_action = AccessoryButtonAction::SystemDefault;
        options.forward_button_action = AccessoryButtonAction::SystemDefault;
        options.mode_shift_button_action = AccessoryButtonAction::SystemDefault;
        options.haptic_panel_button_action = AccessoryButtonAction::SystemDefault;
        let diverted: Vec<_> = button_diversions(&options)
            .into_iter()
            .filter(|control| control.diverted)
            .collect();
        assert!(diverted.is_empty());
    }
}

#[cfg(test)]
mod keyboard_backlight_tests {
    use super::KeyboardLive;
    use std::collections::HashMap;

    #[test]
    fn keyboard_backlight_notification_marks_a_change() {
        let mut keyboard = KeyboardLive::new(0x02, HashMap::new());
        keyboard.backlight_feature = Some(0x0B);
        // Long HID++ report: device 2, feature 0x0B, function 0 with software ID 0 (a notification).
        let mut report = [0u8; 20];
        report[..4].copy_from_slice(&[0x11, 0x02, 0x0B, 0x00]);
        assert!(keyboard.handle_report(&report).is_empty());
        assert!(keyboard.backlight_changed);

        // A reply to this app's own request (non-zero software ID) is not a change.
        let mut keyboard = KeyboardLive::new(0x02, HashMap::new());
        keyboard.backlight_feature = Some(0x0B);
        report[3] = 0x0A;
        keyboard.handle_report(&report);
        assert!(!keyboard.backlight_changed);
    }
}
