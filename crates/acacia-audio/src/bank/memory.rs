use std::sync::{Arc, Weak};

use crate::{AudioClip, AudioClipData, AudioError};

mod export;
mod records;
pub(crate) use records::Record;
use records::Records;

/// Sample payloads admitted to this audio runtime. Metadata, DSP working
/// buffers, decoder internals and separately bounded stream/recording rings
/// are not sample residency. Shared payloads are counted once until their
/// final owner releases them, including owners outside the bank registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioSampleMemory {
    pub limit_bytes: u64,
    pub pcm_bytes: u64,
    pub encoded_bytes: u64,
    /// Highest resident payload plus admitted decode reservation. This is a
    /// budget high-water mark, including headroom, not a measured heap peak.
    pub peak_bytes: u64,
    pub rejected_allocations: u64,
}

impl AudioSampleMemory {
    pub fn resident_bytes(self) -> u64 {
        self.pcm_bytes + self.encoded_bytes
    }
}

enum Payload {
    Pcm(Weak<[f32]>),
    Encoded(Weak<[u8]>),
}

impl Payload {
    fn from_clip(clip: &AudioClip) -> Option<Self> {
        match &clip.data {
            AudioClipData::Buffer(samples) if !samples.is_empty() => {
                Some(Self::Pcm(Arc::downgrade(samples)))
            }
            AudioClipData::Streaming {
                encoded: Some(bytes),
                ..
            } if !bytes.is_empty() => Some(Self::Encoded(Arc::downgrade(bytes))),
            _ => None,
        }
    }

    fn key(&self) -> (u8, usize) {
        match self {
            Self::Pcm(value) => (0, value.as_ptr().cast::<f32>() as usize),
            Self::Encoded(value) => (1, value.as_ptr().cast::<u8>() as usize),
        }
    }

    fn alive(&self) -> bool {
        match self {
            Self::Pcm(value) => value.strong_count() != 0,
            Self::Encoded(value) => value.strong_count() != 0,
        }
    }
}

struct Allocation {
    payload: Payload,
    bytes: u64,
    _reservation: Option<crate::memory::MemoryReservation>,
}

#[derive(Default)]
pub(crate) struct SampleMemory {
    allocations: Records,
    pub(crate) budget: crate::memory::MemoryBudget,
    pub(crate) resampling: crate::resample::BankCache,
    #[cfg(feature = "hrtf")]
    pub(crate) hrtf: crate::spatial::hrtf::cache::Cache,
}

impl SampleMemory {
    pub(crate) fn untracked_bytes(&self, clip: &AudioClip) -> u64 {
        Payload::from_clip(clip)
            .filter(|payload| !self.allocations.contains(payload))
            .map_or(0, |_| clip.sample_bytes())
    }

    pub(crate) fn admit_reserved(
        &mut self,
        clip: &AudioClip,
        working_bytes: u64,
        reservation: &mut crate::memory::MemoryReservation,
    ) -> Result<(), AudioError> {
        self.collect();
        if self.untracked_bytes(clip) > working_bytes {
            return Err(super::invalid("clip exceeded its memory reservation"));
        }
        if let Some(payload) = Payload::from_clip(clip)
            && !self.allocations.contains(&payload)
        {
            let bytes = clip.sample_bytes();
            let mut record = Record::new(
                Some(Allocation {
                    payload,
                    bytes,
                    _reservation: None,
                }),
                &self.budget,
            )?;
            record.value.as_mut().expect("sample record")._reservation =
                Some(reservation.split(bytes));
            self.allocations.push(record);
        }
        Ok(())
    }

    pub(crate) fn reserve_working(
        &mut self,
        bytes: u64,
    ) -> Result<crate::memory::MemoryReservation, AudioError> {
        self.collect();
        self.budget
            .reserve(crate::AudioMemoryCategory::Samples, bytes)
    }

    pub(crate) fn collect(&mut self) -> AudioSampleMemory {
        self.resampling.collect();
        #[cfg(feature = "hrtf")]
        self.hrtf.collect();
        self.allocations.collect();
        let usage = self.budget.usage(Some(crate::AudioMemoryCategory::Samples));
        let mut result = AudioSampleMemory {
            limit_bytes: usage.limit_bytes,
            pcm_bytes: 0,
            encoded_bytes: 0,
            peak_bytes: usage.peak_bytes,
            rejected_allocations: usage.rejected_allocations,
        };
        for allocation in self.allocations.iter() {
            match allocation.payload {
                Payload::Pcm(_) => result.pcm_bytes += allocation.bytes,
                Payload::Encoded(_) => result.encoded_bytes += allocation.bytes,
            }
        }
        result
    }

    pub(crate) fn admit<'a>(
        &mut self,
        clips: impl IntoIterator<Item = &'a AudioClip>,
    ) -> Result<(), AudioError> {
        self.collect();
        let mut pending = Records::default();
        for clip in clips {
            if let Some(payload) = Payload::from_clip(clip) {
                if self.allocations.contains(&payload) || pending.contains(&payload) {
                    continue;
                }
                pending.push(Record::new(
                    Some(Allocation {
                        payload,
                        bytes: clip.sample_bytes(),
                        _reservation: None,
                    }),
                    &self.budget,
                )?);
            }
        }
        let bytes = pending
            .iter()
            .try_fold(0_u64, |total, entry| total.checked_add(entry.bytes))
            .ok_or_else(|| super::invalid("sample residency size overflow"))?;
        let mut reservation = self
            .budget
            .reserve(crate::AudioMemoryCategory::Samples, bytes)?;
        for entry in pending.iter_mut() {
            entry._reservation = Some(reservation.split(entry.bytes));
        }
        self.allocations.append(pending);
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/bank/sample_registry.rs"]
mod tests;
