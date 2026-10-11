use serde::Serialize;

use super::RecordedAudioCommand;
use crate::{AudioError, AudioMemory, AudioMemoryCategory, memory::MemoryReservation};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Value,
    Group,
    Transition,
    Unavailable,
}

pub(crate) struct EncodedCommand {
    bytes: Vec<u8>,
    pub kind: Kind,
    _storage: MemoryReservation,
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
        let invalid = || super::super::replay::invalid("command payload cannot be serialized");
        // JSON turns non-finite numbers into null. Check borrowed fields without
        // building a second owned recipe merely to reject that lossy conversion.
        value
            .serialize(super::finite::Finite)
            .map_err(|_| invalid())?;
        let count = encoded_size(value, limit).ok_or_else(invalid)?;
        let storage = memory.reserve(AudioMemoryCategory::Recording, count as u64)?;
        let mut writer = FixedWriter {
            bytes: Vec::with_capacity(count),
            limit: count,
        };
        serde_json::to_writer(&mut writer, value).map_err(|_| invalid())?;
        let count = writer.bytes.len();
        Ok((
            Self {
                bytes: writer.bytes,
                kind,
                _storage: storage,
            },
            count,
        ))
    }

    pub(crate) fn decode(&self) -> RecordedAudioCommand {
        // The producer exclusively owns these bytes and serializes the borrowed
        // form of this schema. The returned snapshot belongs to the caller.
        serde_json::from_slice(&self.bytes).expect("captured command matches its recorded schema")
    }
}

pub(crate) fn encoded_size(value: &impl Serialize, limit: usize) -> Option<usize> {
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
