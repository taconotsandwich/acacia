use super::{Allocation, Payload, Record};
use crate::memory::{MemoryBudget, MemoryReservation, arc_storage_bytes};
use crate::{AudioClip, AudioError, AudioMemoryCategory};
use std::sync::Arc;

pub(crate) struct ClipPreparation {
    storage: MemoryReservation,
}

#[cfg(test)]
#[path = "../../tests/samples/clip_owners.rs"]
mod tests;

impl ClipPreparation {
    pub(crate) fn new(budget: &MemoryBudget) -> Result<Self, AudioError> {
        let bytes = (arc_storage_bytes::<AudioClip>() + size_of::<Record>()) as u64;
        Ok(Self {
            storage: budget.reserve(AudioMemoryCategory::Dsp, bytes)?,
        })
    }

    pub(crate) fn finish(mut self, clip: AudioClip) -> (Arc<AudioClip>, Box<Record>) {
        let clip = Arc::new(clip);
        let record_storage = self.storage.split(size_of::<Record>() as u64);
        let record = Record::from_reservation(
            Some(Allocation {
                payload: Payload::Clip(Arc::downgrade(&clip)),
                bytes: arc_storage_bytes::<AudioClip>() as u64,
                _reservation: Some(self.storage),
            }),
            record_storage,
        );
        (clip, record)
    }
}
