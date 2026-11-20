use super::{Allocation, Payload, Record, SampleMemory};
use crate::clip::metadata::AudioClipMetadataInternal;
use crate::memory::{MemoryBudget, MemoryReservation};
use crate::{AudioClipMetadata, AudioError, AudioMemoryCategory};
use std::sync::Arc;

pub(crate) struct MetadataPreparation {
    storage: MemoryReservation,
    bytes: u64,
}

impl MetadataPreparation {
    pub(crate) fn new(budget: &MemoryBudget, bytes: u64) -> Result<Self, AudioError> {
        let total = bytes
            .checked_add(size_of::<Record>() as u64)
            .ok_or_else(|| super::invalid("clip metadata size overflow"))?;
        Ok(Self {
            storage: budget.reserve(AudioMemoryCategory::Dsp, total)?,
            bytes,
        })
    }

    pub(crate) fn finish(
        mut self,
        metadata: AudioClipMetadata,
    ) -> Result<(Arc<AudioClipMetadata>, Box<Record>), AudioError> {
        let bytes = metadata.storage_bytes()?;
        if bytes > self.bytes {
            return Err(super::invalid(
                "clip metadata exceeded its memory reservation",
            ));
        }
        let metadata = Arc::new(metadata);
        let record_storage = self.storage.split(size_of::<Record>() as u64);
        let record = Record::from_reservation(
            Some(Allocation {
                payload: Payload::Metadata(Arc::downgrade(&metadata)),
                bytes,
                _reservation: Some(self.storage.split(bytes)),
            }),
            record_storage,
        );
        Ok((metadata, record))
    }
}

impl SampleMemory {
    pub(crate) fn admit_record(&mut self, record: Box<Record>) {
        self.allocations.push(record);
    }
}
