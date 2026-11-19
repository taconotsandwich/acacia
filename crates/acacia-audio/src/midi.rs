mod backend;
pub(crate) mod bank;
mod decoder;
mod file;
mod input;
pub(crate) mod message;
mod output;
mod runtime;
pub(crate) mod sampler;
mod schedule;

pub use bank::{
    MidiArticulation, MidiBankOptions, MidiEnvelope, MidiInstrument, MidiKeyRange, MidiRegion,
    MidiSampleBank, MidiSampleLoop, MidiSampleOptions,
};
pub use decoder::{MidiDecoder, MidiDecoderStatus};
pub use file::{
    MidiFile, MidiFileDispatch, MidiFileDivision, MidiFileEvent, MidiFileEventKind, MidiFileFormat,
    MidiFileOptions, MidiFilePlayback, MidiFilePlaybackStatus, MidiFileTimedEvent,
    MidiFileTimeline, MidiFileTrack, MidiFrameRate,
};
pub use input::{MidiInput, MidiInputEvent, MidiInputEventInfo, MidiInputOptions, MidiInputStatus};
pub use message::{MAX_MIDI_MESSAGE_BYTES, MidiMessage};
pub use output::{MidiOutput, MidiOutputStatus};
pub use sampler::{MidiSamplerMonitor, MidiSamplerOptions, MidiSamplerStatus};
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
    pub fn request_access(sysex: bool) -> Result<(), crate::AudioError> {
        backend::request_access(sysex)
    }
    pub fn inputs() -> Result<Vec<MidiPortInfo>, crate::AudioError> {
        backend::inputs()
    }
    pub fn outputs() -> Result<Vec<MidiPortInfo>, crate::AudioError> {
        backend::outputs()
    }
}

fn invalid(reason: &'static str) -> crate::AudioError {
    crate::AudioError::InvalidParameter {
        name: "MIDI",
        reason,
    }
}

#[cfg(test)]
#[path = "tests/midi.rs"]
mod tests;
