use std::{ops::Deref, sync::Arc};

use super::meter::BusMeter;
use crate::{AudioError, AudioMemory, AudioMemoryCategory};

#[derive(Debug)]
pub(crate) struct PreparedMeters {
    meters: Box<[Arc<BusMeter>]>,
    _reservation: crate::memory::MemoryReservation,
}

impl PreparedMeters {
    pub(crate) fn new(
        meters: impl ExactSizeIterator<Item = Arc<BusMeter>>,
        memory: &AudioMemory,
    ) -> Result<Arc<Self>, AudioError> {
        let bytes = meters
            .len()
            .checked_mul(size_of::<Arc<BusMeter>>())
            .and_then(|bytes| bytes.checked_add(crate::memory::arc_storage_bytes::<Self>()))
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or(AudioError::InvalidParameter {
                name: "render meters",
                reason: "storage exceeds the addressable range",
            })?;
        // This reservation owns the index. Each shared meter keeps its own lifetime.
        let reservation = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        Ok(Arc::new(Self {
            meters: meters.collect(),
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
#[path = "../tests/mixer/prepared_meters.rs"]
mod tests;
