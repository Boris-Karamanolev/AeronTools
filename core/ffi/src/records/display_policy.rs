//! Display policy records: what the Mac app observed about its screens and what the engine
//! decided, for the built-in screen and brightness automation.

/// What the Mac app observed about its screens; see `display_policy::ScreenObservation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct CoreScreenObservation {
    pub builtin_present: bool,
    pub builtin_off: bool,
    pub external_count: u32,
    pub previous_external_count: u32,
    pub external_added: bool,
    pub known_externals_recorded: bool,
    pub any_known_external_active: bool,
    pub virtual_display_active: bool,
    pub transitioning: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreBuiltinAction {
    Keep,
    TurnOff,
    TurnOn,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum CoreInitialLevel {
    Set { level: f32 },
    ReadFromMonitor,
    Keep,
}

impl From<aeron_platform::display_policy::InitialLevel> for CoreInitialLevel {
    fn from(v: aeron_platform::display_policy::InitialLevel) -> Self {
        use aeron_platform::display_policy::InitialLevel;
        match v {
            InitialLevel::Set(level) => Self::Set { level },
            InitialLevel::ReadFromMonitor => Self::ReadFromMonitor,
            InitialLevel::Keep => Self::Keep,
        }
    }
}

/// What brightness automation last applied; see `display_policy::AutomationMemory`.
#[derive(Debug, Clone, Copy, PartialEq, Default, uniffi::Record)]
pub struct CoreAutomationMemory {
    pub last_matched: Option<f32>,
    pub last_was_night: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct CoreAutomationStep {
    /// The level to apply to every external monitor now, if any.
    pub level: Option<f32>,
    /// Pass this back next time.
    pub memory: CoreAutomationMemory,
}
