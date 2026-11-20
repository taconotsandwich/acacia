pub mod bank;
pub mod message;
pub mod sampler;
pub use bank::*;
pub use message::{MAX_MIDI_MESSAGE_BYTES, MidiMessage};
pub use sampler::{MidiSamplerMonitor, MidiSamplerOptions, MidiSamplerStatus};
test_access! {
fn invalid(reason: &'static str)->acacia_audio_core::AudioError {acacia_audio_core::AudioError::InvalidParameter{name:"MIDI",reason}}
}

pub mod decoder;
pub mod file;
mod queue_options;
pub use decoder::{MidiDecoder, MidiDecoderStatus};
pub use file::{
    MidiFile, MidiFileDivision, MidiFileEvent, MidiFileEventKind, MidiFileFormat, MidiFileOptions,
    MidiFileTimedEvent, MidiFileTimeline, MidiFileTrack, MidiFrameRate,
};
pub use queue_options::MidiQueueOptions;
