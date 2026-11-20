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

pub use acacia_audio_mixer::midi::bank::{
    MidiArticulation, MidiBankOptions, MidiEnvelope, MidiInstrument, MidiKeyRange, MidiRegion,
    MidiSampleBank, MidiSampleLoop, MidiSampleOptions,
};
pub use acacia_audio_mixer::midi::decoder::{MidiDecoder, MidiDecoderStatus};
pub use acacia_audio_mixer::midi::message::{MAX_MIDI_MESSAGE_BYTES, MidiMessage};
pub use acacia_audio_mixer::midi::sampler::{
    MidiSamplerMonitor, MidiSamplerOptions, MidiSamplerStatus,
};
pub use file::{
    MidiFile, MidiFileDispatch, MidiFileDivision, MidiFileEvent, MidiFileEventKind, MidiFileFormat,
    MidiFileOptions, MidiFilePlayback, MidiFilePlaybackStatus, MidiFileTimedEvent,
    MidiFileTimeline, MidiFileTrack, MidiFrameRate,
};
pub use input::{MidiInput, MidiInputEvent, MidiInputEventInfo, MidiInputOptions, MidiInputStatus};
pub use output::{MidiOutput, MidiOutputStatus};
pub use schedule::{
    MidiDispatch, MidiQueueOptions, MidiQueueStatus, MidiScheduleId, MidiScheduler,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiDirection {
    Input,
    Output,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiPortInfo {
    /// Backend identity, interpreted together with direction, not a list index.
    pub id: String,
    pub name: String,
    pub direction: MidiDirection,
}

pub struct MidiDevices;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiAccessState {
    Unsupported,
    Undetermined,
    Pending,
    Granted,
    Denied,
    Failed,
}

#[derive(Debug, Clone)]
pub struct MidiAccessStatus {
    pub state: MidiAccessState,
    pub sysex_enabled: bool,
    pub last_error: Option<String>,
}

impl MidiDevices {
    pub fn access_status() -> MidiAccessStatus {
        backend::access_status()
    }
    /// Request browser access, optionally including system-exclusive messages.
    /// Native backends require no MIDI permission prompt. Enumerating ports
    /// never implicitly requests permission.
    pub fn request_access(sysex: bool) -> Result<(), acacia_audio_core::AudioError> {
        backend::request_access(sysex)
    }
    pub fn inputs() -> Result<Vec<MidiPortInfo>, acacia_audio_core::AudioError> {
        backend::inputs()
    }
    pub fn outputs() -> Result<Vec<MidiPortInfo>, acacia_audio_core::AudioError> {
        backend::outputs()
    }
}
test_access! {

fn invalid(reason: &'static str) -> acacia_audio_core::AudioError {
    acacia_audio_core::AudioError::InvalidParameter {
        name: "MIDI",
        reason,
    }
}
}

#[cfg(test)]
#[path = "tests/midi.rs"]
pub(crate) mod tests;
