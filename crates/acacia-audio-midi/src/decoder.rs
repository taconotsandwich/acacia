use acacia_audio_core::AudioError;
#[cfg(feature = "test-support")]
pub mod recording;
#[cfg(not(feature = "test-support"))]
pub(crate) mod recording;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct MidiDecoderStatus {
    pub messages: u64,
    pub malformed: u64,
    pub oversized: u64,
    pub partial_bytes: usize,
}

impl MidiDecoderStatus {
    /// Replaces [`Self::messages`].
    pub fn with_messages(mut self, messages: u64) -> Self {
        self.messages = messages;
        self
    }

    /// Replaces [`Self::malformed`].
    pub fn with_malformed(mut self, malformed: u64) -> Self {
        self.malformed = malformed;
        self
    }

    /// Replaces [`Self::oversized`].
    pub fn with_oversized(mut self, oversized: u64) -> Self {
        self.oversized = oversized;
        self
    }

    /// Replaces [`Self::partial_bytes`].
    pub fn with_partial_bytes(mut self, partial_bytes: usize) -> Self {
        self.partial_bytes = partial_bytes;
        self
    }
}

/// Incremental MIDI 1.0 wire decoder. Storage is allocated at construction;
/// push emits borrowed complete messages without allocating. Running status,
/// fragmented SysEx and interleaved real-time messages survive chunk boundaries.
pub struct MidiDecoder {
    bytes: Vec<u8>,
    limit: usize,
    running: Option<u8>,
    dropping_sysex: bool,
    status: MidiDecoderStatus,
}

impl MidiDecoder {
    pub fn new(max_message_bytes: usize) -> Result<Self, AudioError> {
        if !(3..=super::MidiMessage::MAX_BYTES).contains(&max_message_bytes) {
            return Err(super::invalid("decoder capacity must be 3..=1048576 bytes"));
        }
        Ok(Self {
            bytes: Vec::with_capacity(max_message_bytes),
            limit: max_message_bytes,
            running: None,
            dropping_sysex: false,
            status: Default::default(),
        })
    }

    pub fn status(&self) -> MidiDecoderStatus {
        MidiDecoderStatus {
            partial_bytes: self.bytes.len(),
            ..self.status
        }
    }

    /// Discard an unfinished message and running status, retaining counters.
    pub fn reset(&mut self) {
        if !self.bytes.is_empty() {
            self.status.malformed = self.status.malformed.saturating_add(1);
        }
        self.bytes.clear();
        self.running = None;
        self.dropping_sysex = false;
    }

    pub fn push(&mut self, bytes: &[u8], mut emit: impl FnMut(&[u8])) {
        for &byte in bytes {
            if byte >= 0xf8 {
                if super::message::length(byte).is_some() {
                    emit(&[byte]);
                    self.status.messages = self.status.messages.saturating_add(1);
                } else {
                    self.status.malformed = self.status.malformed.saturating_add(1);
                }
                continue;
            }
            if byte == 0xf7 && (self.bytes.first() == Some(&0xf0) || self.dropping_sysex) {
                if !self.dropping_sysex && self.append(byte) {
                    self.emit(&mut emit);
                }
                self.dropping_sysex = false;
                continue;
            }
            if byte >= 0x80 {
                if !self.bytes.is_empty() {
                    self.status.malformed = self.status.malformed.saturating_add(1);
                }
                self.bytes.clear();
                self.dropping_sysex = false;
                self.running = (byte < 0xf0).then_some(byte);
                if byte == 0xf0 || super::message::length(byte).is_some() {
                    self.bytes.push(byte);
                } else {
                    self.status.malformed = self.status.malformed.saturating_add(1);
                }
            } else {
                if self.dropping_sysex {
                    continue;
                }
                if self.bytes.is_empty() {
                    let Some(status) = self.running else {
                        self.status.malformed = self.status.malformed.saturating_add(1);
                        continue;
                    };
                    self.bytes.push(status);
                }
                if !self.append(byte) {
                    continue;
                }
            }
            if self.bytes.first().and_then(|status| super::message::length(*status)) == Some(self.bytes.len()) {
                self.emit(&mut emit);
            }
        }
    }

    fn append(&mut self, byte: u8) -> bool {
        if self.bytes.len() == self.limit {
            self.bytes.clear();
            self.dropping_sysex = true;
            self.status.oversized = self.status.oversized.saturating_add(1);
            return false;
        }
        self.bytes.push(byte);
        true
    }

    fn emit(&mut self, emit: &mut impl FnMut(&[u8])) {
        emit(&self.bytes);
        self.bytes.clear();
        self.status.messages = self.status.messages.saturating_add(1);
    }
}

#[cfg(test)]
#[path = "tests/decoder.rs"]
mod tests;
