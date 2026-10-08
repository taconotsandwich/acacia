use super::{Allocation, Payload, Record, SampleMemory};
use crate::memory::MemoryReservation;
use crate::{AudioClip, AudioError};

impl SampleMemory {
    pub(crate) fn reserve_export(&mut self) -> Result<Box<Record>, AudioError> {
        self.collect();
        Record::new(None, &self.budget)
    }

    pub(crate) fn finish_export(
        &mut self,
        mut record: Box<Record>,
        clip: &AudioClip,
        working_bytes: u64,
        reservation: &mut MemoryReservation,
    ) -> Result<(), AudioError> {
        self.collect();
        if self.untracked_bytes(clip) > working_bytes {
            return Err(super::super::invalid(
                "clip exceeded its memory reservation",
            ));
        }
        if let Some(payload) = Payload::from_clip(clip)
            && !self.allocations.contains(&payload)
        {
            let bytes = clip.sample_bytes();
            record.value = Some(Allocation {
                payload,
                bytes,
                _reservation: Some(reservation.split(bytes)),
            });
            self.allocations.push(record);
        }
        Ok(())
    }
}
