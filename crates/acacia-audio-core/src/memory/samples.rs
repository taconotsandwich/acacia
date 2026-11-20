use crate::clip::metadata::AudioClipMetadataInternal;
use std::sync::{Arc, Weak};

use crate::{AudioClip, AudioClipData, AudioError};

mod export;
#[cfg(feature = "hrtf")]
mod hrtf;
mod metadata;
mod owner;
mod path;
mod records;
pub(crate) use export::ExportRecords;
pub(crate) use metadata::MetadataPreparation;
pub(crate) use owner::ClipPreparation;
pub(crate) use path::PathPreparation;
use records::Record;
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
    Metadata(Weak<crate::AudioClipMetadata>),
    Path(Weak<std::path::Path>),
    Clip(Weak<AudioClip>),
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
            Self::Metadata(value) => (2, value.as_ptr() as usize),
            Self::Path(value) => (3, value.as_ptr().cast::<u8>() as usize),
            Self::Clip(value) => (4, value.as_ptr() as usize),
        }
    }

    fn category(&self) -> crate::AudioMemoryCategory {
        match self {
            Self::Pcm(_) | Self::Encoded(_) => crate::AudioMemoryCategory::Samples,
            Self::Metadata(_) | Self::Path(_) | Self::Clip(_) => crate::AudioMemoryCategory::Dsp,
        }
    }

    fn alive(&self) -> bool {
        match self {
            Self::Pcm(value) => value.strong_count() != 0,
            Self::Encoded(value) => value.strong_count() != 0,
            Self::Metadata(value) => value.strong_count() != 0,
            Self::Path(value) => value.strong_count() != 0,
            Self::Clip(value) => value.strong_count() != 0,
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
    pub(crate) hrtf: hrtf::Cache,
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
        self.admit_inner([clip], Some((working_bytes, reservation)))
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
                Payload::Metadata(_) | Payload::Path(_) | Payload::Clip(_) => {}
            }
        }
        result
    }

    pub(crate) fn admit<'a>(
        &mut self,
        clips: impl IntoIterator<Item = &'a AudioClip>,
    ) -> Result<(), AudioError> {
        self.admit_inner(clips, None)
    }
}

impl SampleMemory {
    fn admit_inner<'a>(
        &mut self,
        clips: impl IntoIterator<Item = &'a AudioClip>,
        initial: Option<(u64, &mut crate::memory::MemoryReservation)>,
    ) -> Result<(), AudioError> {
        self.collect();
        let mut pending = Records::default();
        for clip in clips {
            let path = match &clip.data {
                AudioClipData::Streaming { path, .. } => Some((
                    Payload::Path(Arc::downgrade(path)),
                    path::storage_bytes(path)?,
                )),
                _ => None,
            };
            let records = Payload::from_clip(clip)
                .map(|payload| (payload, clip.sample_bytes()))
                .into_iter()
                .chain(std::iter::once((
                    Payload::Metadata(Arc::downgrade(&clip.metadata)),
                    clip.metadata.storage_bytes()?,
                )))
                .chain(path);
            for (payload, bytes) in records {
                if self.allocations.contains(&payload) || pending.contains(&payload) {
                    continue;
                }
                pending.push(Record::new(
                    Some(Allocation {
                        payload,
                        bytes,
                        _reservation: None,
                    }),
                    &self.budget,
                )?);
            }
        }
        let bytes = |category| {
            pending
                .iter()
                .filter(|entry| entry.payload.category() == category)
                .try_fold(0_u64, |total, entry| total.checked_add(entry.bytes))
                .ok_or_else(|| invalid("clip residency size overflow"))
        };
        let sample_bytes = bytes(crate::AudioMemoryCategory::Samples)?;
        let metadata_bytes = bytes(crate::AudioMemoryCategory::Dsp)?;
        let mut owned = initial
            .is_none()
            .then(|| {
                self.budget
                    .reserve(crate::AudioMemoryCategory::Samples, sample_bytes)
            })
            .transpose()?;
        let sample_storage = match initial {
            Some((working_bytes, reservation)) => {
                if sample_bytes > working_bytes {
                    return Err(invalid("clip exceeded its memory reservation"));
                }
                reservation
            }
            None => owned.as_mut().expect("new sample reservation"),
        };
        let mut metadata_storage = self
            .budget
            .reserve(crate::AudioMemoryCategory::Dsp, metadata_bytes)?;
        for entry in pending.iter_mut() {
            entry._reservation = Some(match entry.payload.category() {
                crate::AudioMemoryCategory::Samples => sample_storage.split(entry.bytes),
                _ => metadata_storage.split(entry.bytes),
            });
        }
        self.allocations.append(pending);
        Ok(())
    }
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "audio bank",
        reason,
    }
}

#[cfg(test)]
#[path = "../tests/samples/clip_metadata.rs"]
mod metadata_tests;

#[cfg(test)]
#[path = "../tests/samples/stream_paths.rs"]
mod path_tests;

#[cfg(test)]
#[path = "../tests/samples/sample_registry.rs"]
mod tests;
