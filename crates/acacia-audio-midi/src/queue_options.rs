use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct MidiQueueOptions {
    pub capacity: u32,
    pub max_bytes: u32,
}

impl MidiQueueOptions {
    /// Replaces [`Self::capacity`].
    pub fn with_capacity(mut self, capacity: u32) -> Self {
        self.capacity = capacity;
        self
    }

    /// Replaces [`Self::max_bytes`].
    pub fn with_max_bytes(mut self, max_bytes: u32) -> Self {
        self.max_bytes = max_bytes;
        self
    }
}

impl Default for MidiQueueOptions {
    fn default() -> Self {
        Self {
            capacity: 1024,
            max_bytes: 1_048_576,
        }
    }
}

impl Validate for MidiQueueOptions {
    fn validate(&self) -> Result<(), AudioError> {
        if !(1..=65536).contains(&self.capacity) || !(1..=67_108_864).contains(&self.max_bytes) {
            return Err(super::invalid(
                "queue requires 1..=65536 messages and 1..=67108864 bytes",
            ));
        }
        Ok(())
    }
}
