pub mod automation;
pub use automation::{AutomationCurve, AutomationHandle, AutomationPoint, ClockAutomationTarget};
pub mod beat_clock;
pub mod deadline;
pub use deadline::{MusicalTime, ScheduledTime};
pub mod dsp_clock;
pub mod scheduling;

pub use beat_clock::{TempoMap, TempoSegment};
pub type BeatClock = beat_clock::BeatClock<crate::ports::RuntimeHost>;
pub use dsp_clock::DspClock;
pub use scheduling::{BeatNotice, BeatTracker, Quantization};
