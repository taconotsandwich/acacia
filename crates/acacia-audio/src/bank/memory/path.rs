use std::alloc::Layout;
use std::path::Path;
use std::sync::Arc;

use super::{Allocation, Payload, Record, SampleMemory};
use crate::memory::MemoryReservation;
use crate::{AudioError, AudioMemoryCategory};

pub(super) fn storage_bytes(path: &Path) -> Result<u64, AudioError> {
    Layout::new::<[usize; 2]>()
        .extend(Layout::for_value(path))
        .map(|(layout, _)| layout.pad_to_align().size() as u64)
        .map_err(|_| super::super::invalid("stream path size overflow"))
}

/// Admission reserves both the shared path and its registry record without
/// allocating, so a later decoder budget refusal can roll back before I/O.
pub(crate) struct PathPreparation {
    payload: Payload,
    bytes: u64,
    storage: MemoryReservation,
}

impl SampleMemory {
    pub(crate) fn prepare_path(
        &mut self,
        path: &Arc<Path>,
    ) -> Result<Option<PathPreparation>, AudioError> {
        self.collect();
        let payload = Payload::Path(Arc::downgrade(path));
        if self.allocations.contains(&payload) {
            return Ok(None);
        }
        let bytes = storage_bytes(path)?;
        let total = bytes
            .checked_add(size_of::<Record>() as u64)
            .ok_or_else(|| super::super::invalid("stream path size overflow"))?;
        Ok(Some(PathPreparation {
            payload,
            bytes,
            storage: self.budget.reserve(AudioMemoryCategory::Dsp, total)?,
        }))
    }

    pub(crate) fn finish_path(&mut self, mut prepared: PathPreparation) {
        // Another control-thread admission may have published this path while
        // the decoder reserved its other storage. Retain only one record.
        if self.allocations.contains(&prepared.payload) {
            return;
        }
        let record_storage = prepared.storage.split(size_of::<Record>() as u64);
        self.allocations.push(Record::from_reservation(
            Some(Allocation {
                payload: prepared.payload,
                bytes: prepared.bytes,
                _reservation: Some(prepared.storage),
            }),
            record_storage,
        ));
    }
}
