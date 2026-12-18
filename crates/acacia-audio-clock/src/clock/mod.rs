pub mod automation;
pub use automation::{AutomationCurve, AutomationHandle, AutomationPoint, ClockAutomationTarget};
pub mod beat_clock;
pub mod deadline;
pub use deadline::{AudioScheduledTime, MusicalTime};
pub mod dsp_clock;
pub mod scheduling;

pub use beat_clock::BeatClock;
pub use beat_clock::{TempoMap, TempoSegment};
pub use dsp_clock::{AudioClock, DspClock};
pub use scheduling::{BeatNotice, BeatTracker, Quantization};
