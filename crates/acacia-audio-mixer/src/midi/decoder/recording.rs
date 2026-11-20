use super::*;
use serde::{Deserialize, Serialize};
test_access! {

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RecordedDecoder<B = Vec<u8>> {
    bytes: B,
    running: Option<u8>,
    dropping_sysex: bool,
    status: MidiDecoderStatus,
}
}

impl MidiDecoder {
    pub(crate) fn recorded(&self) -> RecordedDecoder<&[u8]> {
        RecordedDecoder {
            bytes: &self.bytes,
            running: self.running,
            dropping_sysex: self.dropping_sysex,
            status: self.status(),
        }
    }
}

impl RecordedDecoder {
    pub(crate) fn restore(self, decoder: &mut MidiDecoder) -> Result<(), AudioError> {
        let limit = decoder.limit;
        let invalid = || crate::midi::invalid("invalid recorded MIDI decoder state");
        if self.status.partial_bytes != self.bytes.len()
            || self.bytes.len() > limit
            || self
                .running
                .is_some_and(|status| !(0x80..=0xef).contains(&status))
            || (self.dropping_sysex && (!self.bytes.is_empty() || self.running.is_some()))
        {
            return Err(invalid());
        }
        if let Some(&status) = self.bytes.first() {
            let unfinished = if status == 0xf0 {
                true
            } else {
                crate::midi::message::length(status).is_some_and(|length| self.bytes.len() < length)
            };
            if !unfinished
                || status < 0x80
                || self.bytes[1..].iter().any(|byte| *byte >= 0x80)
                || self.running != (status < 0xf0).then_some(status)
            {
                return Err(invalid());
            }
        }
        decoder.bytes.clear();
        decoder.bytes.extend_from_slice(&self.bytes);
        decoder.running = self.running;
        decoder.dropping_sysex = self.dropping_sysex;
        decoder.status = self.status;
        Ok(())
    }
}
