use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory, memory::MemoryReservation};
use serde::Serialize;

pub struct JsonStorage {
    bytes: Vec<u8>,
    _storage: MemoryReservation,
}

impl JsonStorage {
    pub fn encode(value: &impl Serialize, limit: usize, memory: &AudioMemory) -> Result<Self, AudioError> {
        let invalid = || AudioError::InvalidParameter {
            name: "command JSON",
            reason: "payload cannot be serialized within its byte limit",
        };
        let count = encoded_size(value, limit).ok_or_else(invalid)?;
        let storage = memory.reserve(AudioMemoryCategory::Recording, count as u64)?;
        let mut writer = FixedWriter {
            bytes: Vec::with_capacity(count),
            limit: count,
        };
        serde_json::to_writer(&mut writer, value).map_err(|_| invalid())?;
        Ok(Self {
            bytes: writer.bytes,
            _storage: storage,
        })
    }

    #[cfg(feature = "script-bridge")]
    pub fn copy_from(bytes: &[u8], memory: &AudioMemory) -> Result<Self, AudioError> {
        let storage = memory.reserve(AudioMemoryCategory::Recording, bytes.len() as u64)?;
        Ok(Self {
            bytes: bytes.to_vec(),
            _storage: storage,
        })
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.bytes
    }
}

pub fn encoded_size(value: &impl Serialize, limit: usize) -> Option<usize> {
    let mut writer = CountWriter { count: 0, limit };
    serde_json::to_writer(&mut writer, value).ok()?;
    Some(writer.count)
}

struct CountWriter {
    count: usize,
    limit: usize,
}

impl std::io::Write for CountWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.count) {
            return Err(std::io::ErrorKind::OutOfMemory.into());
        }
        self.count += bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct FixedWriter {
    bytes: Vec<u8>,
    limit: usize,
}

impl std::io::Write for FixedWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
            return Err(std::io::ErrorKind::OutOfMemory.into());
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/json.rs"]
mod tests;
