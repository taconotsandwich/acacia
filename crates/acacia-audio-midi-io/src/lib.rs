//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.
//!
//! The platform side of MIDI: device lists, input and output ports, the
//! scheduler and MIDI file playback, driven by the audio runtime's clock.

#[cfg(feature = "test-support")]
pub mod backend;
#[cfg(not(feature = "test-support"))]
mod backend;

#[cfg(feature = "test-support")]
pub mod file;

#[cfg(not(feature = "test-support"))]
mod file;

#[cfg(feature = "test-support")]
pub mod input;

#[cfg(not(feature = "test-support"))]
mod input;

pub mod output;

#[cfg(feature = "test-support")]
pub mod runtime;

#[cfg(not(feature = "test-support"))]
mod runtime;

#[cfg(feature = "test-support")]
pub mod schedule;

#[cfg(not(feature = "test-support"))]
mod schedule;

pub use file::{
    MidiFileDispatch, MidiFilePlayback, MidiFilePlaybackInternal, MidiFilePlaybackStatus, MidiFileTimelineScriptExt,
};
pub use input::{MidiInput, MidiInputEvent, MidiInputEventInfo, MidiInputOptions, MidiInputStatus};
#[cfg(feature = "script-bridge")]
pub use output::MidiOutputInternal;
pub use output::{MidiOutput, MidiOutputStatus};
#[cfg(feature = "script-bridge")]
pub use schedule::MidiScheduleIdInternal;
pub use schedule::{MidiDispatch, MidiQueueStatus, MidiScheduleId, MidiScheduler, MidiSchedulerInternal};

/// The audio runtime MIDI schedules against: its clock, memory budget and
/// runtime generation.
pub trait MidiHost: acacia_audio_clock::ports::ScheduleHost {
    fn memory(&self) -> acacia_audio_core::AudioMemory;
    fn runtime_lifecycle(&self) -> Option<(acacia_audio_io::runtime_control::AudioRuntimeControl, u64)>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiDirection {
    Input,
    Output,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct MidiPortInfo {
    /// Backend identity, interpreted together with direction, not a list index.
    pub id: String,
    pub name: String,
    pub direction: MidiDirection,
}

impl MidiPortInfo {
    pub fn new(id: impl Into<String>, name: impl Into<String>, direction: MidiDirection) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            direction,
        }
    }
}

pub struct MidiDevices;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MidiAccessState {
    Unsupported,
    Undetermined,
    Pending,
    Granted,
    Denied,
    Failed,
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct MidiAccessStatus {
    pub state: MidiAccessState,
    pub sys_ex_enabled: bool,
    pub last_error: Option<String>,
}

impl MidiDevices {
    pub fn access_status() -> MidiAccessStatus {
        backend::access_status()
    }
    /// Request browser access, optionally including system-exclusive messages.
    /// Native backends require no MIDI permission prompt. Enumerating ports
    /// never implicitly requests permission.
    pub fn request_access(sys_ex: bool) -> Result<(), acacia_audio_core::AudioError> {
        backend::request_access(sys_ex)
    }
    pub fn inputs() -> Result<Vec<MidiPortInfo>, acacia_audio_core::AudioError> {
        backend::inputs()
    }
    pub fn outputs() -> Result<Vec<MidiPortInfo>, acacia_audio_core::AudioError> {
        backend::outputs()
    }
    /// The ports of one direction, [`inputs`](Self::inputs) or
    /// [`outputs`](Self::outputs).
    pub fn list(direction: MidiDirection) -> Result<Vec<MidiPortInfo>, acacia_audio_core::AudioError> {
        match direction {
            MidiDirection::Input => Self::inputs(),
            MidiDirection::Output => Self::outputs(),
        }
    }
}
fn invalid(reason: &'static str) -> acacia_audio_core::AudioError {
    acacia_audio_core::AudioError::InvalidParameter { name: "MIDI", reason }
}

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(test)]
#[path = "tests/support/host.rs"]
pub(crate) mod test_host;

#[cfg(test)]
#[path = "tests/midi.rs"]
pub(crate) mod tests;
