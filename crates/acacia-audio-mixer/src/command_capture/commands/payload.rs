use serde::Serialize;

use super::RecordedAudioCommand;

use crate::command_capture::json::JsonStorage;

pub(crate) use crate::command_capture::json::encoded_size;

use acacia_audio_core::{AudioError, AudioMemory};
test_access! {

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Value,
    Group,
    Transition,
    Unavailable,
}
}
test_access! {


pub(crate) struct EncodedCommand {
    bytes: JsonStorage,
    pub kind: Kind,
}
}

impl EncodedCommand {
    pub(super) fn new(
        value: &impl Serialize,
        kind: Kind,
        limit: usize,
        memory: &AudioMemory,
    ) -> Option<(Self, usize)> {
        Self::try_new(value, kind, limit, memory).ok()
    }

    pub(super) fn try_new(
        value: &impl Serialize,
        kind: Kind,
        limit: usize,
        memory: &AudioMemory,
    ) -> Result<(Self, usize), AudioError> {
        // JSON turns non-finite numbers into null. Reject that lossy conversion
        // without constructing another owned recipe.
        value
            .serialize(super::finite::Finite)
            .map_err(|_| super::super::replay::invalid("command payload cannot be serialized"))?;
        let bytes = JsonStorage::encode(value, limit, memory)?;
        let count = bytes.as_slice().len();
        Ok((Self { bytes, kind }, count))
    }
    test_access! {

        pub(crate) fn decode(&self) -> RecordedAudioCommand {
            // Only the producer can change these bytes; it serializes this schema.
            serde_json::from_slice(self.bytes.as_slice())
                .expect("captured command matches its recorded schema")
        }
    }
}
