use super::{Allocation, Payload, Record, SampleMemory};
use crate::memory::{MemoryReservation, arc_storage_bytes};
use crate::{AudioClip, AudioClipMetadata, AudioError, AudioMemoryCategory, SpeakerLayout};
use std::sync::Arc;

pub(crate) struct ExportRecords {
    pub(crate) metadata: Arc<AudioClipMetadata>,
    sample: Box<Record>,
    metadata_record: Box<Record>,
}

impl SampleMemory {
    pub(crate) fn reserve_export(
        &mut self,
        layout: &SpeakerLayout,
    ) -> Result<ExportRecords, AudioError> {
        self.collect();
        let metadata_bytes =
            arc_storage_bytes::<AudioClipMetadata>() + layout.speakers().map_or(0, size_of_val);
        let mut storage = self.budget.reserve(
            AudioMemoryCategory::Dsp,
            (2 * size_of::<Record>() + metadata_bytes) as u64,
        )?;
        let sample = Record::from_reservation(None, storage.split(size_of::<Record>() as u64));
        let metadata = Arc::new(AudioClipMetadata {
            speaker_layout: Some(layout.clone()),
            ..Default::default()
        });
        let metadata_record = Record::from_reservation(
            Some(Allocation {
                payload: Payload::Metadata(Arc::downgrade(&metadata)),
                bytes: metadata_bytes as u64,
                _reservation: Some(storage.split(metadata_bytes as u64)),
            }),
            storage,
        );
        Ok(ExportRecords {
            metadata,
            sample,
            metadata_record,
        })
    }

    pub(crate) fn finish_export(
        &mut self,
        mut records: ExportRecords,
        clip: &AudioClip,
        working_bytes: u64,
        reservation: &mut MemoryReservation,
    ) -> Result<(), AudioError> {
        self.collect();
        if !Arc::ptr_eq(&clip.metadata, &records.metadata) {
            return Err(super::super::invalid(
                "recording export replaced its prepared metadata",
            ));
        }
        if self.untracked_bytes(clip) > working_bytes {
            return Err(super::super::invalid(
                "clip exceeded its memory reservation",
            ));
        }
        if let Some(payload) = Payload::from_clip(clip)
            && !self.allocations.contains(&payload)
        {
            let bytes = clip.sample_bytes();
            records.sample.value = Some(Allocation {
                payload,
                bytes,
                _reservation: Some(reservation.split(bytes)),
            });
            self.allocations.push(records.sample);
        }
        if !self.allocations.contains(
            &records
                .metadata_record
                .value
                .as_ref()
                .expect("metadata record")
                .payload,
        ) {
            self.allocations.push(records.metadata_record);
        }
        Ok(())
    }
}
