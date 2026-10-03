mod decoder;
mod message;
mod schedule;

pub use decoder::{MidiDecoder, MidiDecoderStatus};
pub use message::{MAX_MIDI_MESSAGE_BYTES, MidiMessage};
pub use schedule::{
    MidiDispatch, MidiQueueOptions, MidiQueueStatus, MidiScheduleId, MidiScheduler,
};

fn invalid(reason: &'static str) -> crate::AudioError {
    crate::AudioError::InvalidParameter {
        name: "MIDI",
        reason,
    }
}

#[cfg(test)]
#[path = "tests/midi.rs"]
mod tests;
