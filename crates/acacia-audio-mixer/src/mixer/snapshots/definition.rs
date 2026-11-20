use crate::SnapshotData;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use std::{ops::Deref, sync::Arc};
test_access! {

pub(super) struct Definition {
    data: SnapshotData,
    _storage: MemoryReservation,
}
}

impl Definition {
    pub(super) fn matches(&self, data: &SnapshotData) -> bool {
        self.data == *data
    }

    pub(super) fn new(data: &SnapshotData, memory: &AudioMemory) -> Result<Arc<Self>, AudioError> {
        let parts = [
            arc_storage_bytes::<Self>(),
            data.name.len(),
            std::mem::size_of_val(data.bus_volumes.as_slice()),
            std::mem::size_of_val(data.effect_params.as_slice()),
        ];
        let bytes = parts
            .into_iter()
            .chain(data.bus_volumes.iter().map(|(path, _)| path.len()))
            .chain(data.effect_params.iter().map(|(path, _, _, _)| path.len()))
            .try_fold(0usize, |sum, bytes| sum.checked_add(bytes))
            .ok_or(AudioError::InvalidParameter {
                name: "snapshot storage",
                reason: "size exceeds the addressable range",
            })?;
        let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        Ok(Arc::new(Self {
            data: data.clone(),
            _storage: storage,
        }))
    }
}

impl Deref for Definition {
    type Target = SnapshotData;
    fn deref(&self) -> &SnapshotData {
        &self.data
    }
}
