//! The `Core*` records and enums Swift sees, each with its `From` conversions to and from the
//! engine's models, grouped by what they describe.

mod accessories;
mod display_policy;
mod displays;
mod preferences;
mod snapshot;
mod telemetry;

pub use accessories::*;
pub use display_policy::*;
pub use displays::*;
pub use preferences::*;
pub use snapshot::*;
pub use telemetry::*;
