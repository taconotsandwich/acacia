#[cfg(feature = "test-support")]
macro_rules! test_access {
    ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* pub $kind $($rest)*};
}
#[cfg(not(feature = "test-support"))]
macro_rules! test_access {
    ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* $vis $kind $($rest)*};
}

pub mod bank;
pub mod message;
pub mod sampler;
#[cfg(feature = "wav")]
#[cfg(feature = "test-support")]
pub use bank::dls;
pub use bank::{
    MidiArticulation, MidiBankOptions, MidiEnvelope, MidiInstrument, MidiKeyRange, MidiRegion,
    MidiSampleBank, MidiSampleBankInternal, MidiSampleLoop, MidiSampleOptions, storage_bytes,
};
#[cfg(feature = "test-support")]
pub use bank::{articulation, recording};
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

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
