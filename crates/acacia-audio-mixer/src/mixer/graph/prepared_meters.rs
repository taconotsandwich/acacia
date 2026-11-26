use acacia_audio_core::memory::AudioMemoryInternal;
use std::{ops::Deref, sync::Arc};

use super::meter::BusMeter;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

#[derive(Debug)]
pub struct PreparedMeters {
    meters: Box<[Arc<BusMeter>]>,
    _reservation: acacia_audio_core::memory::MemoryReservation,
}

impl PreparedMeters {
    pub fn new(
        meters: impl ExactSizeIterator<Item = Result<Arc<BusMeter>, AudioError>>,
        memory: &AudioMemory,
    ) -> Result<Arc<Self>, AudioError> {
        let bytes = meters
            .len()
            .checked_mul(size_of::<Arc<BusMeter>>())
            .and_then(|bytes| {
                bytes.checked_add(acacia_audio_core::memory::arc_storage_bytes::<Self>())
            })
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or(AudioError::InvalidParameter {
                name: "render meters",
                reason: "storage exceeds the addressable range",
            })?;
        // This reservation owns the index. Each shared meter keeps its own lifetime.
        let reservation = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        let mut values = Vec::with_capacity(meters.len());
        for meter in meters {
            values.push(meter?);
        }
        Ok(Arc::new(Self {
            meters: values.into_boxed_slice(),
            _reservation: reservation,
        }))
    }
}

impl Deref for PreparedMeters {
    type Target = [Arc<BusMeter>];
    fn deref(&self) -> &Self::Target {
        &self.meters
    }
}

#[cfg(test)]
#[path = "../../tests/mixer/graph_prepared_meters.rs"]
mod tests;
